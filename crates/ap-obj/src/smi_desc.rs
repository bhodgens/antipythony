//! PERF-R2A: D2 flat-array smi-keyed dict descriptor + lock-free inline probe.
//!
//! A compact smi-keyed mirror that lives BESIDE the existing dict state
//! (`DictState` behind the `Mutex`) — a fail-closed cache, never a
//! replacement: every admission refusal (non-smi key, Bool/Float/Obj key,
//! non-i64 value, capacity/byte caps) drops the mirror and the dict serves
//! the generic boxed path. Nothing Python-visible changes: the mirror is
//! consulted ONLY through `PyDict::get_i64_raw` (PERF-R2B's seam), a hint
//! face — a stale or absent mirror costs a fallback, never a wrong answer.
//!
//! Reader contract (the D2 shape):
//!   * ONE flat open-addressed `slots` table of atomic i64 words (-1
//!     empty, -2 retired, >= 0 entry index) + two parallel entry arrays
//!     (`keys`: plain i64 words, `vals`: atomic i64 words).
//!   * The probe is the CPython recurrence (`i = 5i + 1 + perturb >>= 5`)
//!     over the FLAT table — no two-level indirection, no `Option<Entry>`
//!     tag match, no Mutex, no refcount bump on the read path.
//!   * Version validation instead of locking: the reader loads the owning
//!     dict's epoch + descriptor pointer before and re-checks both after;
//!     every mutation bumps the epoch (the dict's existing invariant), so
//!     a racing read retries (bounded), then falls back.
//!
//! Memory discipline (why the reader may hold raw words):
//!   * A generation's arrays are built at a FIXED entry capacity and
//!     in-place appends run strictly below it — the buffers never
//!     realloc, so published pointers never dangle.
//!   * Mutations that cannot update in place publish a NEW generation as
//!     an immutable `DescPub` box, swapped in through the dict's
//!     `AtomicPtr` (Release). The box and its generation Arc are tracked
//!     in the mirror and freed in `Drop for PyDict` (a reader can only
//!     hold `&self` — the dict cannot drop mid-access) or when the
//!     cumulative published-byte cap is exceeded (mirror permanently
//!     disabled for that dict — bounded memory).
//!   * Every field write of a published generation happens-before the
//!     Release slot-store that publishes it; readers Acquire the slot
//!     word first, so no key/value read races.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;

use crate::value::Value;

/// Cumulative published-generation byte cap per dict. Exceeding it
/// (pathological rebuild churn) permanently disables the mirror for that
/// dict — the generic boxed path serves, memory stays bounded.
pub const SMI_DESC_BYTE_CAP: u64 = 32 << 20;

/// Slot-table sentinel: empty.
pub const SLOT_EMPTY: i64 = -1;
/// Slot-table sentinel: retired (permanent miss — the entry is gone).
pub const SLOT_RETIRED: i64 = -2;

/// Minimum slot count (the dict's own table minimum).
const MIN_SLOTS: usize = 8;

/// Mirror build states. `Stable` = a live generation mirrors the dict
/// exactly (every dict entry is smi-keyed + i64-valued and present in the
/// generation); `Empty` = no mirror yet (fresh dict / emptied); `Unstable`
/// = dropped (admission refusal / divergence) — MUST NOT be served until
/// a rebuild re-publishes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MirrorState {
    #[default]
    Empty,
    Stable,
    Unstable,
}

/// One smi population operation resolved by the dict (value already
/// admitted: raw i64 payload extracted). Upsert semantics: the mirror is
/// a MAP (key -> raw value), so insert and overwrite reduce to the same
/// operation — probe, then in-place store or append.
#[derive(Debug, Clone, Copy)]
pub struct SmiOp {
    pub key: i64,
    pub value: i64,
}

/// Probe verdict. `Unknown` = cannot conclude (safety valve) — the caller
/// MUST take the generic boxed path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmiProbe {
    Hit(i64),
    Miss,
    Unknown,
}

/// Writer-side mirror: the live generation + state. Lives INSIDE
/// `DictState` — every mutation runs under the dict's state lock, in the
/// same critical sections that mutate the dict's own table. Also tracks
/// the published `DescPub` boxes (freed in `Drop for PyDict`).
#[derive(Default)]
pub struct SmiMirror {
    gen: Option<Arc<SmiDescInner>>,
    state: MirrorState,
    /// Published-so-far generation bytes (the byte-cap accounting).
    pub_bytes: u64,
    /// The last generation published as a `DescPub` (skip duplicate
    /// publishes of an unchanged generation).
    published: Option<Arc<SmiDescInner>>,
    /// All `DescPub` boxes ever published by this dict (raw pointers,
    /// `Box::from_raw`-freed in Drop). Readers only ever load the dict's
    /// `AtomicPtr` under a `&self` borrow, so a box is never observed
    /// after the dict (and its state lock) is gone.
    pubs: Vec<*mut DescPub>,
}

impl Clone for SmiMirror {
    fn clone(&self) -> Self {
        // A cloned mirror (the #172/#638 replay snapshots copy `DictState`)
        // copies the live-generation Arc but NEVER the publisher role: the
        // clone holds no DescPub boxes and is only ever read or dropped,
        // never served or mutated. A clone of `Stable` stays `Stable` for
        // read-only introspection, but its `published` marker is cleared
        // so a (never-expected) publish through the clone would re-publish.
        SmiMirror {
            gen: self.gen.clone(),
            state: self.state,
            pub_bytes: 0,
            published: None,
            pubs: Vec::new(),
        }
    }
}

impl std::fmt::Debug for SmiMirror {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmiMirror")
            .field("state", &self.state)
            .field(
                "live_entries",
                &self
                    .gen
                    .as_ref()
                    .map(|g| g.n_entries.load(Ordering::Relaxed)),
            )
            .field("pub_bytes", &self.pub_bytes)
            .field("pubs", &self.pubs.len())
            .finish()
    }
}

impl SmiMirror {
    /// Population: mirror one committed smi op incrementally.
    /// `Err(())` = the mirror cannot follow (needs a rebuild or a drop) —
    /// the caller falls back to [`SmiMirror::rebuild`] / `drop_mirror`.
    pub fn record(&mut self, op: SmiOp) -> Result<(), ()> {
        match self.state {
            MirrorState::Stable => self.apply_op(op),
            _ => Err(()),
        }
    }

    /// Full-set rebuild (population / post-resize / post-drop / post-pop).
    /// `entries` is the COMPLETE current smi view of the dict in insertion
    /// order; an empty set clears the mirror (an empty table serves
    /// permanent misses). The caller re-publishes afterwards.
    pub fn rebuild(&mut self, entries: &[(i64, i64)]) {
        if entries.is_empty() {
            // An empty dict still publishes an EMPTY-TABLE generation:
            // probes answer definitive Miss (the D2 use case keeps
            // serving; a cleared mirror would only abstain).
            self.gen = Some(Arc::new(SmiDescInner {
                slots: (0..MIN_SLOTS)
                    .map(|_| AtomicI64::new(SLOT_EMPTY))
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
                keys: UnsafeCell::new(Vec::with_capacity(MIN_SLOTS)),
                vals: UnsafeCell::new(Vec::with_capacity(MIN_SLOTS)),
                n_slots: MIN_SLOTS,
                cap: MIN_SLOTS,
                n_entries: AtomicU64::new(0),
                live: AtomicU64::new(1),
                tombstones: AtomicU64::new(0),
            }));
            self.state = MirrorState::Stable;
            return;
        }
        let n = entries.len();
        let n_slots = slots_for(n);
        let cap = entry_capacity_for(n);
        let mut keys = Vec::with_capacity(cap);
        let mut vals = Vec::with_capacity(cap);
        let slots: Vec<AtomicI64> = (0..n_slots).map(|_| AtomicI64::new(SLOT_EMPTY)).collect();
        for (ix, &(k, v)) in entries.iter().enumerate() {
            keys.push(k);
            vals.push(AtomicI64::new(v));
            if let Some(p) = find_empty_slot_arr(&slots, k, n_slots) {
                slots[p].store(ix as i64, Ordering::Relaxed);
            }
        }
        self.gen = Some(Arc::new(SmiDescInner {
            slots: slots.into_boxed_slice(),
            keys: UnsafeCell::new(keys),
            vals: UnsafeCell::new(vals),
            n_slots,
            cap,
            n_entries: AtomicU64::new(n as u64),
            live: AtomicU64::new(1),
            tombstones: AtomicU64::new(0),
        }));
        self.state = MirrorState::Stable;
    }

    fn apply_op(&mut self, op: SmiOp) -> Result<(), ()> {
        let gen = match self.gen.as_ref() {
            Some(g) => g.clone(),
            None => return Err(()),
        };
        match probe_entry(&gen, op.key) {
            Some(ix) => {
                // Overwrite: ONE Release store on the value word. A
                // concurrent reader sees either the old value (its epoch
                // re-check rejects — the dict's epoch bump lands AFTER
                // this write) or the new one.
                // SAFETY: writer-side value-word store (dict state lock
                // held); ix is a live entry index of this generation.
                let vals = unsafe { &*gen.vals.get() };
                vals[ix].store(op.value, Ordering::Release);
                Ok(())
            }
            None => {
                // Append strictly below the fixed capacity (no realloc —
                // the published pointers stay valid), then publish the
                // slot word Release. The slot-store happens AFTER the
                // entry words are in place, so an Acquire read of the
                // slot sees the entry.
                let ix = {
                    // SAFETY: writer-side mutation under the dict state
                    // lock; the append runs strictly below `cap` (checked
                    // first), so the buffers cannot move under a
                    // concurrent reader.
                    if (gen.keys_len() + 1) * 2 > gen.n_slots {
                        // Load guard: keep the slot table at <= 50% so an
                        // EMPTY sentinel always exists (the probe's
                        // termination guarantee). Caller rebuilds at the
                        // grown slot count.
                        return Err(());
                    }
                    // SAFETY: writer-lock-serialized access to the live generation's
                    // entry vectors (exclusive-writer discipline; readers never
                    // touch these cells — see the module-level memory discipline).
                    let keys = unsafe { &mut *gen.keys.get() };
                    let vals = unsafe { &mut *gen.vals.get() };
                    if keys.len() >= gen.cap {
                        return Err(()); // capacity reached: caller rebuilds
                    }
                    keys.push(op.key);
                    vals.push(AtomicI64::new(op.value));
                    keys.len() - 1
                };
                let p = match find_empty_slot_live(&gen, op.key) {
                    Some(p) => p,
                    None => {
                        // Slot table exhausted: roll back the
                        // (never-published) entry words — no slot word
                        // points at ix — and drop.
                        // SAFETY: writer-side truncation under the state
                        // lock; no published word references ix.
                        let keys = unsafe { &mut *gen.keys.get() };
                        let vals = unsafe { &mut *gen.vals.get() };
                        keys.truncate(ix);
                        vals.truncate(ix);
                        return Err(());
                    }
                };
                gen.slots[p].store(ix as i64, Ordering::Release);
                gen.n_entries.fetch_add(1, Ordering::Release);
                Ok(())
            }
        }
    }

    /// Remove a key (pop): retire the entry (permanent miss in this and
    /// every later read of THIS generation). `Ok(false)` = not mirrored.
    /// The caller re-publishes afterwards (a new DescPub whose table
    /// carries the tombstone).
    pub fn remove(&mut self, key: i64) -> Result<bool, ()> {
        let gen = match self.gen.as_ref() {
            Some(g) => g.clone(),
            None => return Err(()),
        };
        match probe_entry(&gen, key) {
            Some(ix) => {
                let p = probe_pos_of(&gen, ix);
                gen.slots[p].store(SLOT_RETIRED, Ordering::Release);
                gen.n_entries.fetch_sub(1, Ordering::Release);
                gen.tombstones.fetch_add(1, Ordering::Release);
                Ok(true)
            }
            None => Err(()), // divergence: fail closed
        }
    }

    /// Drop the mirror (admission refusal path). The live generation Arc
    /// is released; published DescPub boxes stay alive (tracked for Drop)
    /// until the dict dies or the byte cap forces a full teardown.
    pub fn drop_mirror(&mut self) {
        self.gen = None;
        self.state = MirrorState::Unstable;
    }

    /// Is the mirror servable?
    pub fn is_stable(&self) -> bool {
        self.state == MirrorState::Stable && self.gen.is_some()
    }

    /// Publish: snapshot the live generation as an immutable `DescPub`
    /// box and hand it back for the dict to swap into its `AtomicPtr`.
    /// `None` = nothing new to publish (unchanged generation) or no
    /// servable mirror. Byte-cap overflow returns `Err(())` — the caller
    /// drops the mirror and disables it permanently.
    pub fn publish(&mut self) -> Result<Option<*mut DescPub>, ()> {
        let gen = match (self.state, self.gen.as_ref()) {
            (MirrorState::Stable, Some(g)) => g.clone(),
            (MirrorState::Empty, _) => {
                // Mirror emptied: publish a NULL descriptor (readers fall
                // back) unless one was already published for this state.
                return Ok(None);
            }
            _ => return Ok(None),
        };
        if self
            .published
            .as_ref()
            .map(|p| Arc::ptr_eq(p, &gen))
            .unwrap_or(false)
        {
            return Ok(None); // unchanged generation already published
        }
        if self.pub_bytes == u64::MAX {
            return Ok(None); // permanently disabled (byte cap hit earlier)
        }
        let bytes = generation_bytes(&gen);
        self.pub_bytes += bytes;
        if self.pub_bytes > SMI_DESC_BYTE_CAP {
            // Disable permanently; boxes stay alive for straggler readers
            // until the dict's Drop frees them (bounded by the cap).
            self.teardown();
            return Err(());
        }
        // SAFETY: writer-lock-serialized access to the live generation's
        // entry vectors (exclusive-writer discipline; readers never
        // touch these cells — see the module-level memory discipline).
        let keys: *const i64 = unsafe { (*gen.keys.get()).as_ptr() };
        let vals: *const AtomicI64 = unsafe { (*gen.vals.get()).as_ptr() };
        let desc = DescPub {
            gen: gen.clone(),
            desc_mask: (gen.n_slots - 1) as u64,
            desc_slots: gen.slots.as_ptr(),
            desc_keys: keys,
            desc_vals: vals,
        };
        let boxed = Box::into_raw(Box::new(desc));
        self.pubs.push(boxed);
        self.published = Some(gen);
        Ok(Some(boxed))
    }

    /// Permanent DISABLE (byte cap exceeded): drop the live mirror, null
    /// the published pointer, and stop serving. The published DescPub
    /// boxes are NOT freed here — a reader that already loaded the
    /// pointer may still be dereferencing one; they stay alive (bounded:
    /// total published bytes never exceeded the cap) until
    /// [`SmiMirror::teardown_and_free`] runs from `Drop for PyDict`,
    /// where no reader can exist.
    pub fn teardown(&mut self) {
        self.gen = None;
        self.state = MirrorState::Unstable;
        self.published = None;
        self.pub_bytes = u64::MAX; // disabled permanently
    }

    /// Free every published box. `Drop for PyDict` ONLY (no reader can
    /// hold `&self` there, so no loaded pointer can race the free).
    pub fn teardown_and_free(&mut self) {
        self.gen = None;
        self.state = MirrorState::Unstable;
        self.published = None;
        self.pub_bytes = 0;
        for p in self.pubs.drain(..) {
            // SAFETY: each pointer came from `Box::into_raw` in `publish`
            // and is freed exactly once here, in Drop (the AtomicPtr is
            // unreachable — the dict is dropping).
            drop(unsafe { Box::from_raw(p) });
        }
    }

    /// Reader face: snapshot a Stable descriptor (Arc-pinned clone) for
    /// probe APIs that outlive a single access (PERF-R2B emission pins,
    /// tests). `Err(())` = no servable mirror. Runs under the state lock.
    pub fn snapshot(&mut self) -> Result<SmiDesc, ()> {
        match (self.state, self.gen.as_ref()) {
            (MirrorState::Stable, Some(g)) => {
                // SAFETY: writer-lock-serialized access to the live generation's
                // entry vectors (exclusive-writer discipline; readers never
                // touch these cells — see the module-level memory discipline).
                let keys: *const i64 = unsafe { (*g.keys.get()).as_ptr() };
                let vals: *const AtomicI64 = unsafe { (*g.vals.get()).as_ptr() };
                Ok(SmiDesc {
                    gen: g.clone(),
                    desc_mask: (g.n_slots - 1) as u64,
                    desc_slots: g.slots.as_ptr(),
                    desc_keys: keys,
                    desc_vals: vals,
                })
            }
            _ => Err(()),
        }
    }
}

/// The published, IMMUTABLE descriptor readers dereference through the
/// dict's `AtomicPtr<DescPub>`. Fields never change after publish; the
/// box lives until dict Drop / byte-cap teardown (both writer-serialized,
/// and no reader can hold `&PyDict` across either).
pub struct DescPub {
    /// The generation Arc keeps the arrays alive even after the writer
    /// moved on (readers may probe this descriptor while a newer one is
    /// already published).
    pub gen: Arc<SmiDescInner>,
    pub desc_mask: u64,
    pub desc_slots: *const AtomicI64,
    pub desc_keys: *const i64,
    pub desc_vals: *const AtomicI64,
}

// SAFETY: DescPub is immutable after publish; its words point into the
// Arc-pinned generation's arrays (never realloc'd in place). Readers
// perform plain word reads (mask/slots/keys) and atomic reads (vals) —
// safe cross-thread; the happens-before edge is the dict's AtomicPtr
// Release swap + epoch Release bump on the writer side, Acquire loads on
// the reader side.
unsafe impl Send for DescPub {}
unsafe impl Sync for DescPub {}

impl DescPub {
    /// The inline probe: cached-hash open addressing over the flat
    /// arrays. NO lock, NO refcount bump. `#[inline]` — the CLIF/wasm
    /// emission (PERF-R2B) transliterates this body.
    #[inline]
    pub fn probe_hashed(&self, key: i64, h: u64) -> SmiProbe {
        if self.gen.live.load(Ordering::Acquire) != 1 || self.desc_mask == u64::MAX {
            return SmiProbe::Unknown;
        }
        let mask = self.desc_mask as usize;
        let slots = self.desc_slots;
        let keys = self.desc_keys;
        let vals = self.desc_vals;
        let mut i = h as usize & mask;
        let mut perturb = h as usize;
        let mut steps = 0usize;
        loop {
            // SAFETY: `slots` is the published word array of the Arc-pinned
            // generation; `i` is masked to the table bounds.
            let s = unsafe { (*slots.add(i)).load(Ordering::Acquire) };
            if s == SLOT_EMPTY {
                return SmiProbe::Miss;
            }
            if s >= 0 {
                let ix = s as usize;
                // SAFETY: ix indexes the pinned generation's entry arrays
                // (slot words only ever point at published entry indexes;
                // the Acquire load above orders the entry-word reads after
                // the writer's Release slot-store).
                let k = unsafe { *keys.add(ix) };
                if k == key {
                    // SAFETY: vals is the pinned generation's atomic value
                    // array (same index space as keys).
                    let v = unsafe { &*vals.add(ix) };
                    return SmiProbe::Hit(v.load(Ordering::Acquire));
                }
            }
            // s == SLOT_RETIRED: permanent miss for this entry — keep
            // probing past the tombstone (entries displaced by the removed
            // key's insertion chain live further down the recurrence).
            steps += 1;
            if steps > mask + 1 {
                // Safety valve (a correct table always has an EMPTY slot
                // at <= 50% load; reaching here means corruption).
                return SmiProbe::Unknown;
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask;
        }
    }

    /// Generation identity (validation pins / tests).
    pub fn generation_id(&self) -> usize {
        Arc::as_ptr(&self.gen) as usize
    }

    /// Live-entry count observed through this descriptor.
    pub fn entries(&self) -> u64 {
        self.gen.n_entries.load(Ordering::Acquire)
    }
}

/// An owned (Arc-pinned) descriptor for APIs that outlive one access.
pub struct SmiDesc {
    gen: Arc<SmiDescInner>,
    desc_mask: u64,
    desc_slots: *const AtomicI64,
    desc_keys: *const i64,
    desc_vals: *const AtomicI64,
}

// SAFETY: as DescPub (same immutable-after-snapshot discipline; the Arc
// keeps the arrays alive for the holder).
unsafe impl Send for SmiDesc {}
unsafe impl Sync for SmiDesc {}

// SAFETY: readers never touch the UnsafeCell words directly — every
// read goes through DescPub/SmiDesc raw pointers (plain + atomic loads);
// the cells are writer-only under the dict state lock. The raw
// `*mut DescPub` boxes in SmiMirror are freed only under the same lock
// (Drop / byte-cap teardown), never across threads. This makes the
// MIRROR (not the reader surface) movable across threads — required for
// `DictState: Send+Sync` (PyDict lives in Arcs shared by workers).
unsafe impl Send for SmiMirror {}
unsafe impl Sync for SmiMirror {}

impl Clone for SmiDesc {
    fn clone(&self) -> Self {
        SmiDesc {
            gen: self.gen.clone(),
            desc_mask: self.desc_mask,
            desc_slots: self.desc_slots,
            desc_keys: self.desc_keys,
            desc_vals: self.desc_vals,
        }
    }
}

impl SmiDesc {
    /// The inline probe through an owned descriptor. SAME BODY as
    /// `DescPub::probe_hashed` — inlined here directly (a per-call
    /// temporary DescPub would pay an Arc clone per access).
    #[inline]
    pub fn probe_hashed(&self, key: i64, h: u64) -> SmiProbe {
        if self.gen.live.load(Ordering::Acquire) != 1 || self.desc_mask == u64::MAX {
            return SmiProbe::Unknown;
        }
        let mask = self.desc_mask as usize;
        let slots = self.desc_slots;
        let keys = self.desc_keys;
        let vals = self.desc_vals;
        let mut i = h as usize & mask;
        let mut perturb = h as usize;
        let mut steps = 0usize;
        loop {
            // SAFETY: `slots` is the published word array of the Arc-pinned
            // generation; `i` is masked to the table bounds.
            let s = unsafe { (*slots.add(i)).load(Ordering::Acquire) };
            if s == SLOT_EMPTY {
                return SmiProbe::Miss;
            }
            if s >= 0 {
                let ix = s as usize;
                // SAFETY: ix indexes the pinned generation's entry arrays.
                let k = unsafe { *keys.add(ix) };
                if k == key {
                    // SAFETY: vals is the pinned generation's atomic value
                    // array (same index space as keys).
                    let v = unsafe { &*vals.add(ix) };
                    return SmiProbe::Hit(v.load(Ordering::Acquire));
                }
            }
            steps += 1;
            if steps > mask + 1 {
                return SmiProbe::Unknown;
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask;
        }
    }

    /// Generation identity (validation pins / tests).
    pub fn generation_id(&self) -> usize {
        Arc::as_ptr(&self.gen) as usize
    }
}

// ---------------------------------------------------------------------------
// Generation internals
// ---------------------------------------------------------------------------

pub struct SmiDescInner {
    /// Flat slot table. -1 empty, -2 retired, >= 0 entry index.
    slots: Box<[AtomicI64]>,
    /// Entry keys: plain words. Written only by the writer (dict state
    /// lock), read by readers via published pointers. Fixed capacity —
    /// appends run strictly below it, so the buffer never moves.
    keys: UnsafeCell<Vec<i64>>,
    /// Entry values: atomic words (in-place overwrites publish here).
    vals: UnsafeCell<Vec<AtomicI64>>,
    /// Slot-table length (power of two; fixed at construction).
    n_slots: usize,
    /// Entry capacity (fixed at construction; appends below it).
    cap: usize,
    /// Live entry count (mirror bookkeeping).
    n_entries: AtomicU64,
    /// 1 = live (servable), 0 = torn down.
    live: AtomicU64,
    /// Tombstone count (load accounting).
    tombstones: AtomicU64,
}

impl Drop for SmiDescInner {
    fn drop(&mut self) {
        self.live.store(0, Ordering::Release);
    }
}

impl std::fmt::Debug for SmiDescInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmiDescInner")
            .field("n_slots", &self.n_slots)
            .field("cap", &self.cap)
            .field("n_entries", &self.n_entries.load(Ordering::Relaxed))
            .field("tombstones", &self.tombstones.load(Ordering::Relaxed))
            .finish()
    }
}

impl SmiDescInner {
    /// Current entry count (writer-side read).
    fn keys_len(&self) -> usize {
        // SAFETY: writer-side read (dict state lock held).
        unsafe { (*self.keys.get()).len() }
    }

    /// Live word bytes (byte-cap accounting).
    pub fn words_bytes(&self) -> u64 {
        let slots_b = self.slots.len() * std::mem::size_of::<AtomicI64>();
        // SAFETY: writer-side length read (dict state lock held).
        let n = unsafe { (*self.keys.get()).len() };
        let kv_b = n * (std::mem::size_of::<i64>() + std::mem::size_of::<AtomicI64>());
        (slots_b + kv_b) as u64
    }
}

// ---------------------------------------------------------------------------
// Probe/build helpers (writer side; all run under the dict state lock)
// ---------------------------------------------------------------------------

fn entry_capacity_for(n: usize) -> usize {
    let mut cap = 8usize;
    while cap < n {
        cap <<= 1;
    }
    cap
}

fn slots_for(entries: usize) -> usize {
    let mut slots = MIN_SLOTS;
    while slots < entries * 2 {
        slots <<= 1;
    }
    slots
}

fn generation_bytes(g: &Arc<SmiDescInner>) -> u64 {
    g.words_bytes()
}

fn find_empty_slot_arr(slots: &[AtomicI64], key: i64, n_slots: usize) -> Option<usize> {
    find_slot(slots, key, n_slots, SLOT_EMPTY)
}

fn find_empty_slot_live(gen: &SmiDescInner, key: i64) -> Option<usize> {
    find_slot(&gen.slots, key, gen.n_slots, SLOT_EMPTY)
}

/// Locate the slot word pointing at `want_ix` (remove path). One linear
/// walk under the writer lock; only on pop.
fn probe_pos_of(gen: &SmiDescInner, want_ix: usize) -> usize {
    for (i, s) in gen.slots.iter().enumerate() {
        if s.load(Ordering::Relaxed) == want_ix as i64 {
            return i;
        }
    }
    0 // unreachable for a mirrored entry
}

fn find_slot(slots: &[AtomicI64], key: i64, n_slots: usize, empty: i64) -> Option<usize> {
    let mask = n_slots - 1;
    let h = crate::hash::hash_i64(key) as u64;
    let mut i = h as usize & mask;
    let mut perturb = h as usize;
    let mut steps = 0usize;
    loop {
        if slots[i].load(Ordering::Acquire) == empty {
            return Some(i);
        }
        steps += 1;
        if steps > n_slots {
            return None;
        }
        perturb >>= 5;
        i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask;
    }
}

/// Writer-side probe for an entry index (under the dict state lock).
fn probe_entry(gen: &Arc<SmiDescInner>, key: i64) -> Option<usize> {
    let mask = gen.n_slots - 1;
    let h = crate::hash::hash_i64(key) as u64;
    let mut i = h as usize & mask;
    let mut perturb = h as usize;
    let mut steps = 0usize;
    loop {
        match gen.slots[i].load(Ordering::Acquire) {
            SLOT_EMPTY => return None,
            s if s >= 0 => {
                // SAFETY: writer-side read of the entry arrays (dict state
                // lock held); s indexes valid entries.
                let keys: &Vec<i64> = unsafe { &*gen.keys.get() };
                let k = keys[s as usize];
                if k == key {
                    return Some(s as usize);
                }
            }
            _ => {} // retired: keep probing
        }
        steps += 1;
        if steps > gen.n_slots {
            return None;
        }
        perturb >>= 5;
        i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask;
    }
}

/// Admission: `Some(raw)` when the value serves the i64 raw face (Smi
/// payload or Big with `to_i64()`). Bool/Float/Str/Obj/None refuse.
#[inline]
pub fn value_int_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => i.to_i64(),
        _ => None,
    }
}

/// Admission for keys: every i64-magnitude `Value::Int` is mirrored — the
/// Smi payload OR a Big with `to_i64() == Some` (PERF-R2C: the p09 shape's
/// keys mint as i64-band Bigs — `i * 2654435761 % 2**62` > SMI_MAX — and
/// refusing them left the mirror unpopulated for exactly the priced
/// workload). `Int::to_i64` is exact both ways (Smi payload; Big
/// magnitude-checked), so the mirrored raw key is lossless. Bool is NOT
/// admitted (`True == 1` collapse is the generic path's job).
#[inline]
pub fn key_smi(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => i.to_i64(),
        _ => None,
    }
}
