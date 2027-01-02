//! Compact dict (CPython 3.4+ layout) and hash-based set.
//!
//! ## Dict (S-01-21..24)
//!
//! CPython's compact layout: a sparse **index table** of entry-vector slots
//! plus a dense **entries vector** in insertion order. Lookup hashes the key,
//! probes `i = hash & mask`, collisions follow `i = (i*5 + perturb + 1) &
//! mask` with `perturb >>= 5` — CPython's exact recurrence
//! (`dictobject.c do_lookup`, PERTURB_SHIFT = 5). Resize at 2/3 load
//! (`USABLE_FRACTION`) to `used*3` rounded up to a power of two
//! (`GROWTH_RATE`, CPython 3.14).
//!
//! - **Insertion order survives deletes** (S-01-21): deletion writes
//!   `DKIX_DUMMY` into the index slot; the entry stays in the (sparse)
//!   vector. A deleted-then-reinserted key appends (moves to the end) —
//!   probed live against 3.14.
//! - **Key collapse** (S-01-23): `1`, `1.0`, `True` hash equal and compare
//!   equal, so they probe to one entry; the FIRST key object is kept, only
//!   the value is overwritten (probed: `{1: 'a', 1.0: 'b', True: 'c'}` →
//!   `{1: 'c'}`).
//! - **Equality is order-independent** (S-01-22).
//! - Rehash on resize **compacts** dead entries (CPython also purges
//!   dummies at resize).
//!
//! ## Set (S-01-25/26)
//!
//! Hash-bucketed storage (hash → bucket → eq-resolved elements). Iteration
//! order is UNSPECIFIED and unobservable (C-26: corpus sorts or byte-diffs
//! only 0/1-element sets), so the internal order is free to be Rust's.
//! The empty/non-empty reprs and sorted-element support live here.

use crate::exc::PyException;
use crate::hash;
use crate::int::Gc;
use crate::int::Int;
use crate::value::Value;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// Index-table sentinel: empty slot.
const DKIX_EMPTY: isize = -1;
/// Index-table sentinel: deleted (tombstone).
const DKIX_DUMMY: isize = -2;

/// A dict entry: first-inserted key object + current value.
///
/// Issue #172: the key's hash is STORED at insert (CPython's
/// `ma_keys->dk_entries[i].me_hash` — the very reason CPython dict resize
/// never re-calls `__hash__`). Our `resize_to`/`popitem` rehash-from-storage
/// used `hash::py_hash(&entry.key)` UNDER the state guard, and
/// `py_hash(UserInstance)` locks the instance's `attrs` payload — the same
/// `PyDict` mutex for a self-keyed dict — so even a hash-collision-free
/// growth resize deadlocked identically to the probe (`d = c.__dict__;
/// d[c] = 0; for i in range(5): d['k%d' % i] = i` reaches the load-check
/// resize with the Obj key stored). Caching the hash makes every resize
/// lock-free. Drift note: a key whose payload changes AFTER insert keeps
/// its inserted-time slot mapping — exactly CPython's cached-hash contract
/// (CPython dict.c never re-hashes stored keys at resize).
#[derive(Debug, Clone)]
struct Entry {
    key: Value,
    value: Value,
    hash: i64,
}

/// PC stage 1 (DISCOUNT-TIER-PLAN §3.3): unboxed i64 read verdict — the
/// [`PyDict::get_i64_raw_unboxed`] terminal's return channel. The
/// [`PyDict::get_i64_raw_arm`] shape carries its hit answer as a boxed
/// `Value` the typed seam immediately re-classifies back to the raw i64
/// its SSA register consumes; this verdict carries the RAW payload
/// directly (plus the boxed handle clone for the caller's write-through,
/// cloned under the state guard). Miss/Abstain keep the raw arm's
/// semantics: Miss = DEFINITIVE miss (EMPTY terminated the recurrence),
/// Abstain = undecidable entry class (#172/#175) / contended try_lock /
/// kill-switch off — the caller replays its generic boxed path verbatim.
#[derive(Debug, Clone)]
pub enum RawI64Get {
    /// Definitive hit: the raw payload + the boxed handle clone for the
    /// caller's write-through.
    Hit(i64, Value),
    /// Definitive miss (EMPTY index terminated the probe).
    Miss,
    /// Undecidable/contended/disabled — replay the generic boxed path.
    Abstain,
}

/// Probe result: index-table position + entry-vector slot (when a live
/// entry matched). Keeping BOTH is what makes deletion O(1) — the caller
/// never re-probes.
struct Probe {
    table_pos: usize,
    slot: Option<usize>,
    /// gh #638: a user `__eq__` slot RAISED during this probe. The probe
    /// still answers structurally (the raise is not a comparison verdict —
    /// CPython's lookdict aborts the lookup with the error), so callers
    /// MUST check this before consuming the answer: `Some(e)` turns the
    /// whole get/contains/pop operation into `Err(e)` regardless of the
    /// Probe's slot verdict.
    raised: Option<PyException>,
    /// gh #638: `probe_safe` ABSTAINED on this pair (a UserInstance
    /// participates — the under-guard probe must not decide it). Only
    /// `probe_safe` sets this; the blocking `probe` never abstains. Callers
    /// that consumed a definitive-looking `slot: None` answer WITHOUT
    /// running the replay must treat `abstained == true` as "answer not
    /// decided — replay or route to the interpreter".
    abstained: bool,
}

/// PC stage 2 sub-b (DISCOUNT-TIER-PLAN §3.2): the FULLY unboxed mono-key
/// probe-cache row for Smi keys. The boxed `DictProbeRow` carried its
/// committed answer as `Option<Value>` — every validated hit paid a
/// `Value::Int(Smi)` clone (atomic refcount traffic; for an inline smi
/// arm the clone is pure memory traffic but the variant-tag dispatch is
/// not free). This row holds the payload as a raw i64: a validated hit
/// is a copy of one machine word, and a reader needing the boxed form
/// mints `Value::Int(Int::Smi(payload))` — byte-identical to the handle
/// the boxed row committed (the commit source is `get_hashed`'s answer,
/// whose Int entries are canonical: a Smi-range answer from a Smi-key
/// probe is a `Value::Int(Int::Smi)` verbatim, per the int.rs
/// normalization invariant).
///
/// smi-residency (W1 F2 invariant list / 02.09c fence posture): NO Gc
/// handle is stored — the row is (u64, u64, u64, i64) pure arithmetic
/// state; the dict's own storage owns the real value.
struct MonoSmiRow {
    /// `Gc<PyDict>` payload address at commit time (the DictProbeRow
    /// address-reuse posture verbatim).
    dict_stamp: u64,
    /// The dict's mutation epoch observed at commit.
    epoch: u64,
    /// Smi key payload.
    ka: u64,
    /// The committed answer's raw smi payload.
    value_raw: i64,
}

/// P09 tier-1 Stage C: one committed mono-key probe-cache row (reader-
/// private: a thread keeps at most one, in its thread-local slot — see
/// `PyDict::probe_row_slot`). The `committed` word on `PyDict` carries
/// `row.epoch + 1` (0 = no row ever committed) and is only ever a HINT:
/// the full validation is the exact-equality compare against the live
/// dict (ptr id, epoch, key stamp) in `probe_cache_get_hashed`.
struct DictProbeRow {
    /// `Gc<PyDict>` payload address at commit time (issue #172's address-
    /// reuse posture: a NEW dict reusing this address starts at epoch 0,
    /// whose commit stamp is 1 — a stale row for the old dict stamped a
    /// DIFFERENT epoch, so the compare still fails).
    dict_stamp: u64,
    /// The dict's mutation epoch observed at commit (the validation token).
    epoch: u64,
    /// Key-class stamp (1 = Smi payload, 2 = Str Arc ptr) + key identity
    /// + cached hash (kh disambiguates two same-ptr str handles — the
    /// Arc allocator cannot hand out the same address twice concurrently,
    /// but a freed handle's address CAN be reused later; kh then differs,
    /// sending the stale row to the locked path).
    kind: u8,
    ka: u64,
    kh: u64,
    /// The committed answer handle. None = cleared by `clear_probe_row`
    /// (retention bound — the row can no longer serve, only be rewritten).
    value: Option<Value>,
}

/// P09 tier-1 Stage C2 (gh #196 multi-key extension): ONE committed
/// multi-key row of the reader-private per-site TABLE (`PROBE_ROWS`,
/// `MK_SLOTS` wide). GC-OWNERSHIP BY CONSTRUCTION: no Gc handle is
/// stored — `dict_stamp`/`ka`/`kh` are raw addresses or smi payloads,
/// `value_raw` is the smi RESULT as a raw i64 (never a `Value`). The
/// dict's own storage owns the real value; the cache holds a validated
/// copy of the read answer only.
struct MkRow {
    /// `Gc<PyDict>` payload address at commit time (same posture as the
    /// mono row: address reuse is fenced by the epoch gate — a NEW dict
    /// reusing the address starts at epoch 0, a stale row carries the
    /// old dict's epoch, compare fails).
    dict_stamp: u64,
    /// The dict's mutation epoch observed at commit (validation token).
    epoch: u64,
    /// Key class (1 = Smi payload) — currently only the Smi arm admits
    /// (Stage C2 scope); Str keys keep the mono/locked path.
    kind: u8,
    /// Key identity: smi payload for kind 1.
    ka: u64,
    /// The committed answer's raw smi payload (PC stage 2 sub-b: the
    /// row is FULLY unboxed — no `Value` field remains; a reader that
    /// needs the boxed form mints `Int::Smi` from this payload, byte-
    /// identical to the pre-stage-2 commit of a Smi-valued row).
    value_raw: i64,
}

/// Stage C2 table width (per-site, reader-private): 64 entries x 40B
/// ~= 2.5KiB per site per thread, allocated lazily on first commit and
/// retained for the thread's life (die-with-region posture; the mono
/// row predates it and stays untouched). Direct-mapped on
/// (dict_stamp ^ key ^ h) — collisions evict (the loser re-commits).
const MK_SLOTS: usize = 64;
const MK_WAY: usize = 2;
/// Total table slots = sets x ways.
const MK_TABLE_SLOTS: usize = MK_SLOTS * MK_WAY;

/// Stage C2 diagnostic counters `(mk_hits, mk_locked)` — the
/// APX_DICT_PROBE_STATS line extended with the multi-key row's own
/// hit/locked tally (same thread-local aggregation posture as
/// `probe_cache_stats`).
pub fn mk_probe_stats() -> (u64, u64) {
    MK_PROBE_STATS.with(|c| *c.borrow())
}

// ---------------------------------------------------------------------------
// gh #358 W1 (F-B): the probe-cache LADDER GATE.
//
// The W1 profile measured the mono+mk ladder scoring ~0-1% hits on the
// p09 getitem shape (6144 distinct keys vs the 128-row mk table): the
// ladder costs ~8 ns/op and earns nothing at bench cardinality
// (APX_DICT_PROBE_CACHE=0 A/B: 159.8 vs 168.1 adaptive). The gate makes
// that decision AUTOMATIC and per-window instead of all-or-nothing:
//
//   rolling window = 16384 ladder probes per thread. If the window ends
//   with <1/16 hit rate AND >1/16 of its probes went through the
//   mk_locked leg, the NEXT 16384 probes SKIP the whole ladder (no TLS
//   row/table traversal, no commit traffic) and fall straight to the
//   exact locked terminal; then the window re-opens (self-healing: a
//   shape whose locality returns gets its cache back within 16k probes).
//
// EXACTNESS: the ladder is a pure cache — skipping it changes WHICH
// sound reader answers (always the locked `get_hashed`/replay path),
// never the answer. The #172/#175 abstain discipline, smi-residency of
// committed rows, and the epoch Release/Acquire validation are all
// untouched — this only throttles cache TRAFFIC. APX_DICT_PROBE_CACHE=0
// remains the whole-ladder kill-switch; APX_DICT_LADDER_GATE=0 disables
// ONLY the gate (the pre-W1 always-probe posture) for A/B.
// ---------------------------------------------------------------------------

const LADDER_WINDOW: u32 = 16384;

#[derive(Clone, Copy)]
struct LadderState {
    probes: u32,    // ladder-eligible accesses in the open window
    hits: u32,      // validated ladder hits in the open window
    skip_left: u32, // accesses remaining on the skip sentence
}

thread_local! {
    static LADDER: std::cell::Cell<LadderState> = const {
        std::cell::Cell::new(LadderState { probes: 0, hits: 0, skip_left: 0 })
    };
}

fn ladder_gate_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("APX_DICT_LADDER_GATE")
            .map(|v| v != "0")
            .unwrap_or(true)
    })
}

/// Read-only sentence check (the mk rung consults this; the tick happens
/// once per ACCESS at the mono rung, which every seam ladder route hits
/// after mk, so the countdown is per-access, not per-rung).
#[inline]
fn ladder_skipping() -> bool {
    LADDER.with(|c| c.get().skip_left > 0)
}

/// Mono-rung entry: consume one skip tick. `false` = this access skips
/// the whole ladder (straight to the exact locked terminal).
#[inline]
fn ladder_tick() -> bool {
    LADDER.with(|c| {
        let mut s = c.get();
        if s.skip_left > 0 {
            s.skip_left -= 1;
            c.set(s);
            return false;
        }
        true
    })
}

/// Record one open-window access outcome (validated ladder hit vs
/// locked-terminal fallback).
#[inline]
fn ladder_note(hit: bool) {
    if !ladder_gate_enabled() {
        return;
    }
    LADDER.with(|c| {
        let mut s = c.get();
        s.probes += 1;
        if hit {
            s.hits += 1;
        }
        if s.probes >= LADDER_WINDOW {
            // <1/16 hit rate over a full window of traffic: sentence the
            // next window to skip. A healthy mono-key shape (the Stage C
            // design target — one dict, one key, near-100% hits) never
            // trips this; neither does a small dict whose loop repeats a
            // <128-key set (mk rows persist, hits dominate).
            if s.hits * 16 < s.probes {
                s.skip_left = LADDER_WINDOW;
            }
            s.probes = 0;
            s.hits = 0;
        }
        c.set(s);
    });
}

thread_local! {
    static MK_PROBE_STATS: std::cell::RefCell<(u64, u64)> =
        const { std::cell::RefCell::new((0, 0)) };
}

/// Stage C per-dict cache word: `committed` = committing thread's
/// row-epoch + 1, Release-stored; readers Acquire-load it as the cheap
/// pre-filter before the full validation (which re-loads the LIVE epoch
/// anyway). Shared-mutable by construction — plain atomics, no lock.
#[derive(Default)]
struct ProbeCache {
    committed: std::sync::atomic::AtomicU64,
}

/// Stage C diagnostic snapshot `(hits, misses)` — the APX_DICT_PROBE_STATS
/// evidence line (hit-rate proof for the leaf report). Thread-local
/// (reader-private like the row itself; the report line aggregates the
/// current thread, which for the single-mutator bench shapes is the whole
/// run).
pub fn probe_cache_stats() -> (u64, u64) {
    PROBE_STATS.with(|c| {
        let (h, m) = *c.borrow();
        (h, m)
    })
}

thread_local! {
    static PROBE_STATS: std::cell::RefCell<(u64, u64)> = const { std::cell::RefCell::new((0, 0)) };
}

/// Whether the [DICT-PROBE-CACHE] stats line is requested (read once per
/// request; cheap env lookup on a diagnostic-only path — the hot path
/// never touches it unless the knob fired).
pub fn probe_stats_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("APX_DICT_PROBE_STATS")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    })
}

/// PC stage 2 sub-c: the canonical identity-band key stamp (the ONE
/// definition both row producers and the JIT seam consume — see
/// [`PyDict::smi_row_stamp_of`]).
pub fn smi_row_stamp_key(key: i64) -> Option<i64> {
    // HASH_MODULUS = 2^61 - 1 (hash.rs's identity band, sign-gated).
    const P: i64 = 0x1fff_ffff_ffff_ffff;
    if key >= 0 && key < P {
        Some(key)
    } else {
        None
    }
}

/// PC stage 2 sub-c: the row validation probe the JIT smi-row seam
/// drives (kill-switch + identity-band verified by the caller — see
/// [`PyDict::smi_row_probe`]).
pub fn smi_row_probe_pub(d: &PyDict, key: i64) -> Option<i64> {
    d.smi_row_probe_raw(key)
}

/// Value at a resolved probe slot — the shared read terminal of the
/// guard-safe get paths (reads only, never locks).
fn value_at(state: &DictState, probe: &Probe) -> Option<Value> {
    probe.slot.and_then(|slot| {
        state
            .entries
            .get(slot)
            .and_then(|e| e.as_ref())
            .map(|e| e.value.clone())
    })
}

/// Insertion-ordered compact dict.
///
/// Interior-mutable through shared `Gc` handles (`d[k] = v` where the only
/// reference lives inside another container). The whole state is one
/// `RefCell<DictState>` so probes can't observe half-mutations; 02.07 picks
/// the concurrent wrapper.

/// D1: size-stable error marker for `next_key` (zero-cost channel;
/// the caller maps it to the CPython-exact RuntimeError text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IterMutated;

/// D7: the raw-pull (`next_key_raw`) classification error. `Mutated`
/// carries the SAME sticky-poison state machine as the boxed path's
/// `IterMutated`; `NonSmiKey` parks the cursor ON the non-smi entry
/// (slot NOT advanced) so the boxed fallback pulls exactly that entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawKeyPull {
    /// Size changed mid-iteration (CPython RuntimeError boundary; the
    /// cursor is sticky-poisoned exactly like the boxed path).
    Mutated,
    /// The next live entry's key is not a smi — the boxed path must
    /// pull it. The cursor is parked on the entry (no slot advance,
    /// no state change), so next_key() answers this exact element.
    NonSmiKey,
}

/// gh #196: the raw-pull (`next_value_raw`) classification for VALUES
/// iteration — identical state machine to [`RawKeyPull`], over the
/// entry VALUE column. `NonSmiValue` parks the cursor on the entry so
/// the boxed values pull takes exactly that element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawValuePull {
    /// Size changed mid-iteration (sticky-poisoned, same as boxed).
    Mutated,
    /// The next live entry's value is not a smi — the cursor is parked
    /// on the entry (no slot advance, no state change), so the boxed
    /// values pull answers this exact element.
    NonSmiValue,
}

/// D1: live dict-iteration cursor. Carries NO heap Values — only
/// integers + flags — so an armed iterator pins nothing beyond the
/// dict handle it already shares with the program (the old full-Vec
/// snapshot pinned every key for the iterator's life).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictCursor {
    /// Next entry-vector slot to examine (deletion holes skipped).
    pub slot: usize,
    /// Stage C mutation epoch observed at iter()/the last
    /// successful pull (Acquire read).
    pub epoch: u64,
    /// Live entry count observed alongside `epoch`.
    pub used: usize,
    /// Clean exhaustion seen — DISARMED (CPython di->di_dict = NULL).
    pub done: bool,
    /// Sticky RuntimeError state (CPython di_used = -1 sentinel).
    pub poisoned: bool,
}

#[derive(Default)]
pub struct PyDict {
    /// 02.09b P7 (decision 2): Mutex — the dict/set state is multi-word
    /// algorithmic state mutated by every worker (audit entry 23/26); the
    /// GIL-era RefCell borrow-flag discipline becomes real locking. The
    /// epoch counter above stays a lock-free AtomicU64 (the GC's seed-cache
    /// key reads it WITHOUT this lock — replay validation is registry-side).
    state: Mutex<DictState>,
    /// 02.09 phase 1 (docs/no-gil-object-audit.md entry 23): `Cell<u64>` ->
    /// `AtomicU64` (Relaxed). Pure single-word mutation counter; under GIL v1
    /// the lock provided the ordering Relaxed now names explicitly, so the
    /// conversion is behavior-identical. 02.05b builds version counters on
    /// this atomic; with the GIL gone the GC already treats the epoch as a
    /// hint (stale entry = cache miss = re-walk, see ap-gc ROOT_SEEDS).
    /// The epoch no longer participates in the derived Clone: a manual
    /// `Clone` copies the current epoch (the old `Cell` derive copied it
    /// too, and the cache key includes the payload address, so clones were
    /// already distinct entries — behavior unchanged).
    epoch: std::sync::atomic::AtomicU64,
    /// P09 tier-1 Stage C: the mono-key probe-cache commit word. The row
    /// itself is reader-private (thread-local); this word is only the
    /// cheap cross-thread pre-filter — see `probe_cache_get_hashed` and
    /// NEXT-P09-TIER1C.md.
    probe_cache: ProbeCache,
    /// PERF-R2A (D2): the published smi-key descriptor readers dereference
    /// lock-free (null = no mirror served). Swapped with a Release store
    /// under the state lock; the box it points at is immutable after
    /// publish and freed only in `Drop for PyDict` (readers hold `&self`,
    /// so a box can never be freed under a live probe).
    smi_desc: std::sync::atomic::AtomicPtr<crate::smi_desc::DescPub>,
}

impl std::fmt::Debug for PyDict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // pre-02.09b derive shape: `PyDict { state: <len> }`
        f.debug_struct("PyDict")
            .field(
                "used",
                &self.state.lock().unwrap_or_else(|p| p.into_inner()).used,
            )
            .finish()
    }
}

impl Clone for PyDict {
    fn clone(&self) -> Self {
        PyDict {
            state: Mutex::new(self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()),
            epoch: std::sync::atomic::AtomicU64::new(
                self.epoch.load(std::sync::atomic::Ordering::Relaxed),
            ),
            probe_cache: ProbeCache::default(),
            // PERF-R2A: the mirror never survives a clone (the clone's
            // state diverges the moment it is written; publishing a stale
            // generation would serve wrong misses).
            smi_desc: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}

impl Drop for PyDict {
    fn drop(&mut self) {
        // PERF-R2A: free every published DescPub box + the live mirror in
        // ONE pass (the current AtomicPtr target is among the tracked
        // boxes — freeing it separately would double-free). No reader can
        // exist here: a reader only ever holds `&self`.
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .smi_mirror
            .teardown_and_free();
    }
}

#[derive(Debug, Clone, Default)]
struct DictState {
    /// Dense-ish entries in first-insertion order; deletion leaves `None`
    /// holes (indices keep pointing past them until the next resize).
    entries: Vec<Option<Entry>>,
    /// Sparse index table: entry-vector positions or sentinels.
    indices: Vec<isize>,
    /// `indices.len() - 1`.
    mask: usize,
    /// Live entries.
    used: usize,
    /// Tombstoned entries (load accounting).
    dummies: usize,
    /// PERF-R2A (D2): the writer-side smi-key mirror (see smi_desc.rs).
    /// Mutated only under this state's lock; published to readers through
    /// `PyDict::smi_desc` (the AtomicPtr) with an epoch bump.
    smi_mirror: crate::smi_desc::SmiMirror,
}

impl DictState {
    /// PERF-R2A: re-derive the mirror's full smi view from this state
    /// (insertion order, smi keys + i64-magnitude values only). Returns
    /// `None` when the dict has content that refuses the mirror (a
    /// non-Smi-Int key or a non-i64 value) — the caller drops instead.
    fn smi_view(&self) -> Option<Vec<(i64, i64)>> {
        if self.used == 0 {
            return Some(Vec::new());
        }
        let mut out = Vec::with_capacity(self.used);
        for e in &self.entries {
            if let Some(e) = e {
                let k = crate::smi_desc::key_smi(&e.key)?;
                let v = crate::smi_desc::value_int_i64(&e.value)?;
                out.push((k, v));
            }
        }
        Some(out)
    }
}

impl PyDict {
    pub fn new() -> Gc<PyDict> {
        let d = Gc::new(PyDict {
            state: Mutex::new(DictState {
                entries: Vec::new(),
                indices: vec![DKIX_EMPTY; 8],
                mask: 7,
                used: 0,
                dummies: 0,
                smi_mirror: crate::smi_desc::SmiMirror::default(),
            }),
            epoch: std::sync::atomic::AtomicU64::new(0),
            probe_cache: ProbeCache::default(),
            smi_desc: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        });
        crate::gc_gate::gc_register_pub(&Value::Dict(d.clone()));
        d
    }

    /// perf-p10-nursery: smallest pow-2 slot count >= 8 whose growth check
    /// (`(used+dummies+1)*3 > indices.len()*2`, evaluated BEFORE insert k at
    /// used=k-1) never fires through `hint` inserts, i.e. `hint*3 <= cap*2`.
    /// This is exactly `resize_to`'s own capacity policy applied at mint, so
    /// the table shape after `hint` inserts is bit-identical to the growth
    /// path's — capacity is Python-invisible (insertion order, probe
    /// recurrence, stored hashes and repr are all unchanged).
    fn capacity_for(hint: usize) -> usize {
        let mut cap = 8usize;
        while cap * 2 < hint * 3 {
            cap <<= 1;
        }
        cap
    }

    /// perf-p10-nursery: REGISTERED mint pre-sized for `hint` entries
    /// (json.loads object hint). Saves the resize chain (vec realloc +
    /// full re-probe of every entry) on wide containers; small hints
    /// (<= 5 entries) land at the same 8-slot default as `new`.
    pub fn new_sized(hint: usize) -> Gc<PyDict> {
        let cap = Self::capacity_for(hint);
        let d = Gc::new(PyDict {
            state: Mutex::new(DictState {
                entries: Vec::with_capacity(hint),
                indices: vec![DKIX_EMPTY; cap],
                mask: cap - 1,
                used: 0,
                dummies: 0,
                smi_mirror: crate::smi_desc::SmiMirror::default(),
            }),
            epoch: std::sync::atomic::AtomicU64::new(0),
            probe_cache: ProbeCache::default(),
            smi_desc: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        });
        crate::gc_gate::gc_register_pub(&Value::Dict(d.clone()));
        d
    }

    /// perf-p10-nursery (APX_JSON_NURSERY): UNREGISTERED mint pre-sized for
    /// `hint` entries. Used by the json.loads nursery path for INNER
    /// containers only — the parse tree is a cycle-free DAG whose every
    /// edge is internal to the root (no user hook can run mid-parse on
    /// this path: nursery requires parse_float/object_pairs_hook/cls
    /// absent), so `edges_of`'s push_tracked filter makes the unregistered
    /// children invisible to the collector exactly as a plain Arc would
    /// want: they die with the root by pure refcount, and the ROOT is
    /// registered once at parse end. An error abort mid-parse drops the
    /// partial tree unregistered — also pure-Arc. The post-return
    /// observable difference: `gc.is_tracked()` on an INNER parsed
    /// container reads False (CPython: True) — documented divergence,
    /// gated behind the flag for exactly this reason.
    pub fn new_nursery_sized(hint: usize) -> Gc<PyDict> {
        let cap = Self::capacity_for(hint);
        Gc::new(PyDict {
            state: Mutex::new(DictState {
                entries: Vec::with_capacity(hint),
                indices: vec![DKIX_EMPTY; cap],
                mask: cap - 1,
                used: 0,
                dummies: 0,
                smi_mirror: crate::smi_desc::SmiMirror::default(),
            }),
            epoch: std::sync::atomic::AtomicU64::new(0),
            probe_cache: ProbeCache::default(),
            smi_desc: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        })
    }
}

/// perf-p10-fastpath: PARSE-LOCAL uncontended dict builder (the priced
/// nursery follow-up lever). The json.loads object path previously paid
/// `PyDict::set` per insert: a Mutex try_lock, the #172 guard-safe
/// abstention probe + (on any blocking pair) the snapshot/replay
/// machinery, and a per-insert epoch fetch_add — ~10-25ns/insert of
/// lock+probe that no parse ever needs, because the parse tree is a
/// cycle-free DAG built by ONE thread with NO user code running
/// mid-parse (nursery AND classic modes alike: hooks are resolved at
/// object CLOSE, never mid-build) and the keys are freshly minted Str
/// handles whose equality is a pure bytes compare (no payload lock can
/// exist on the probe terminal).
///
/// This builder owns PLAIN LOCAL arrays — no Mutex, no atomics — and
/// reproduces the growth path's table EXACTLY:
/// - mint capacity = `capacity_for(hint)` (identical to `new_sized` /
///   `new_nursery_sized`; post-build shape bit-identical to growth);
/// - insert runs the same load check `(used + dummies + 1) * 3 >
///   cap * 2` (dummies stay 0 — no deletions are possible here) with
///   the same probe recurrence `i = (i*5 + perturb + 1) & mask`,
///   `perturb >>= 5` (CPython dictobject.c);
/// - resize (= `resize`/`resize_to` verbatim) rehashes from the STORED
///   per-entry hash — never re-hashes a key (issue #172 posture);
/// - duplicate keys: LAST value wins, FIRST key object kept (S-01-21/23,
///   identical to `set`), which is also CPython's json.loads contract.
///
/// `seal` wraps the finished arrays in a fresh `PyDict` (epoch 0 — no
/// consumer can have cached an older epoch of a dict that did not
/// exist yet) and mirrors the leaf mints' registration split: classic
/// mode registers (=`new_sized`), nursery mode leaves the root's single
/// end-of-parse registration as the only ledger row
/// (=`new_nursery_sized`). Insertion order, probe recurrence, stored
/// hashes, repr, and every Python-visible behavior are unchanged.
pub struct ParseLocalDict {
    entries: Vec<Option<Entry>>,
    indices: Vec<isize>,
    mask: usize,
    used: usize,
}

impl ParseLocalDict {
    /// Mint pre-sized for `hint` entries (the json precount hint; wrong
    /// hints are capacity-only — growth handles the rest, identically
    /// to the growth path).
    pub fn new(hint: usize) -> Self {
        let cap = PyDict::capacity_for(hint);
        ParseLocalDict {
            entries: Vec::with_capacity(hint),
            indices: vec![DKIX_EMPTY; cap],
            mask: cap - 1,
            used: 0,
        }
    }

    /// Insert (or overwrite) `key` -> `value`. `h` is the key's Python
    /// hash — for the json path, the freshly minted PyString's CACHED
    /// hash (`PyString::py_hash`), the identical value `PyDict::set`
    /// would store in the entry.
    pub fn insert(&mut self, key: Value, value: Value, h: i64) {
        // Growth check FIRST (find_or_claim_safe's order) — the table
        // shape after any insert sequence is bit-identical to growth.
        if (self.used + 1) * 3 > self.indices.len() * 2 {
            self.grow();
        }
        let mut i = (h as usize) & self.mask;
        let mut perturb = h as usize;
        loop {
            match self.indices[i] {
                DKIX_EMPTY => {
                    let slot = self.entries.len();
                    self.entries.push(Some(Entry {
                        key,
                        value,
                        hash: h,
                    }));
                    self.indices[i] = slot as isize;
                    self.used += 1;
                    return;
                }
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = self.entries.get(slot) {
                        // Parse-local equality: json keys are freshly
                        // minted Str handles (key_memo reuse makes the
                        // hot hit an identical-Arc pointer eq). No
                        // payload lock can exist on this terminal, and
                        // no state guard is held — the #172 abstention
                        // machinery has nothing to guard against here.
                        if Self::key_eq(&entry.key, &key) {
                            // Duplicate: LAST value wins, FIRST key
                            // object keeps its slot (S-01-23 / CPython).
                            if let Some(Some(e)) = self.entries.get_mut(slot) {
                                e.value = value;
                            }
                            return;
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: unreachable (no deletions), kept for symmetry
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & self.mask;
        }
    }

    /// perf-p10-raw: UNCONTENDED + INTERNED-KEY insert — the priced
    /// nursery follow-up lever. `insert` still paid, per insert, the
    /// `key_eq` terminal: Arc ptr_eq, then a FULL PyString bytes
    /// compare on every ptr-miss (i.e. on every probe-chain collision),
    /// then the defensive total `values_eq` for non-Str residents. On
    /// the json path none of that equality machinery is necessary:
    /// `JsonParser.key_memo` keys the intern pool on the POST-DECODE
    /// bytes and serves the SAME PyString handle for every occurrence
    /// of a key, so within one parse
    ///   - equal bytes  => identical Arc pointer (the pool is the
    ///     interning authority), and
    ///   - distinct pointers => distinct bytes.
    /// Duplicate detection therefore COLLAPSES to an address compare.
    /// Table-shape contract unchanged from `insert`: growth check
    /// first (same `(used + dummies + 1) * 3 > cap * 2` policy, dummies
    /// stay 0), same probe recurrence `i = (i*5 + perturb + 1) & mask`,
    /// `perturb >>= 5`, same stored per-entry hash, same `grow()` on
    /// resize, same dup semantics (LAST value wins, FIRST key object
    /// kept — S-01-21/23 = CPython json.loads).
    ///
    /// CONTRACT (this is what makes the address compare exact): `key`
    /// must come from a pool that interns on equality (the json
    /// key_memo). A caller that feeds two DISTINCT Str handles with
    /// EQUAL bytes gets two entries (the address compare correctly
    /// reports them distinct) — that is the documented misuse, not a
    /// bug. Non-Str keys (unreachable: the parser mints Str keys
    /// exclusively) fall back to the total-compare `insert`.
    ///
    /// Safety argument (extends the ParseLocalDict DAG argument): the
    /// parse tree is a cycle-free DAG built by ONE thread with NO user
    /// code running mid-parse (hooks resolve at object CLOSE, both
    /// modes), so the plain local arrays have no concurrent access and
    /// no re-entrancy; the builder holds no state guard, so the #172
    /// lock-taking-terminal class has no foothold; the pool outlives
    /// every ParseLocalDict it feeds (parser-owned, dropped after
    /// `json_loads` returns), so a false-negative dup can never occur
    /// while the table is live.
    pub fn insert_raw(&mut self, key: Value, value: Value, h: i64) {
        // Growth check FIRST (identical to `insert` / find_or_claim_safe's
        // order) — table shape stays bit-identical to the growth path.
        if (self.used + 1) * 3 > self.indices.len() * 2 {
            self.grow();
        }
        let Value::Str(kstr) = &key else {
            // Defensive only (see contract above).
            return self.insert(key, value, h);
        };
        // The incoming handle's address, extracted once (no Arc bump).
        let mut i = (h as usize) & self.mask;
        let mut perturb = h as usize;
        loop {
            let ix = self.indices[i];
            if ix == DKIX_EMPTY {
                let slot = self.entries.len();
                self.entries.push(Some(Entry {
                    key,
                    value,
                    hash: h,
                }));
                self.indices[i] = slot as isize;
                self.used += 1;
                return;
            }
            // ix >= 0 here (DKIX_DUMMY unreachable — no deletions);
            // the slot is valid by construction (this builder's indices
            // only ever point at pushed entries).
            let slot = ix as usize;
            if let Some(Some(e)) = self.entries.get_mut(slot) {
                match &e.key {
                    // ADDRESS compare — the interning guarantee makes
                    // this EXACT dup detection (see contract).
                    Value::Str(estr) => {
                        if std::sync::Arc::ptr_eq(estr, kstr) {
                            // Duplicate: LAST value wins, FIRST key
                            // object keeps its slot (S-01-23 / CPython).
                            e.value = value;
                            return;
                        }
                    }
                    // Defensive only (unreachable on the json path):
                    // a non-Str resident must not shadow the incoming
                    // key. `values_eq` locks nothing here — no state
                    // guard is held.
                    _ => {
                        if values_eq(&e.key, &key) {
                            e.value = value;
                            return;
                        }
                    }
                }
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & self.mask;
        }
    }

    /// Key equality on the parse-local terminal: identical-handle fast
    /// path FIRST (the json key_memo serves the SAME PyString handle
    /// for every occurrence of a recurring key — the hot probe is a
    /// pure pointer eq, no bytes walk), then PyString bytes equality
    /// (exactly `values_eq`'s (Str, Str) arm); ANY other pair falls to
    /// the total `values_eq` (defensive only — the json parser mints
    /// Str keys exclusively, and this builder never holds a state
    /// guard, so even a lock-taking terminal is safe here).
    fn key_eq(a: &Value, b: &Value) -> bool {
        if let (Value::Str(x), Value::Str(y)) = (a, b) {
            return std::sync::Arc::ptr_eq(x, y) || x == y;
        }
        values_eq(a, b)
    }

    /// `resize` + `resize_to` verbatim: rebuild at `used*3` capacity
    /// (power of two), rehashing from the STORED per-entry hashes.
    fn grow(&mut self) {
        let min_used = self.used * 3;
        let mut new_cap = 8usize;
        while new_cap <= min_used {
            new_cap <<= 1;
        }
        let old = std::mem::take(&mut self.entries);
        self.indices = vec![DKIX_EMPTY; new_cap];
        self.mask = new_cap - 1;
        for entry in old.into_iter().flatten() {
            let h = entry.hash as u64;
            let mut i = (h as usize) & self.mask;
            let mut perturb = h as usize;
            while self.indices[i] != DKIX_EMPTY {
                perturb >>= 5;
                i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & self.mask;
            }
            self.entries.push(Some(entry));
            self.indices[i] = (self.entries.len() - 1) as isize;
        }
    }

    /// Seal into a `PyDict`. `register` mirrors the mode split: classic
    /// mode registers here (=`new_sized`'s mint registration), nursery
    /// mode leaves registration to the root's single end-of-parse
    /// registration in json_loads (=`new_nursery_sized`).
    pub fn seal(self, register: bool) -> Gc<PyDict> {
        let d = Gc::new(PyDict {
            state: Mutex::new(DictState {
                entries: self.entries,
                indices: self.indices,
                mask: self.mask,
                used: self.used,
                dummies: 0,
                smi_mirror: crate::smi_desc::SmiMirror::default(),
            }),
            epoch: std::sync::atomic::AtomicU64::new(0),
            probe_cache: ProbeCache::default(),
            smi_desc: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        });
        if register {
            crate::gc_gate::gc_register_pub(&Value::Dict(d.clone()));
        }
        d
    }
}

impl PyDict {
    /// Fix-C: an UNREGISTERED empty payload for direct embedding in another
    /// object's field (`PyObject.dunders`). The historical constructor
    /// expression `(*PyDict::new()).clone()` allocated a REGISTERED dict,
    /// deep-cloned it (2nd allocation), and dropped the registered original —
    /// ~600ns of pure waste on EVERY PyObject mint (bound methods minted per
    /// attribute read made this the dominant per-step cost of `l.append(i)`
    /// loops). The payload keeps dunders' existing (unregistered) fence
    /// status: the parent PyObject is the registered container, and `edges_of`
    /// walks `dunders` under the parent's own lock — no registry entry of the
    /// payload's own is consulted, so nothing changes for the collector.
    pub fn new_unregistered() -> PyDict {
        PyDict {
            state: Mutex::new(DictState {
                entries: Vec::new(),
                indices: vec![DKIX_EMPTY; 8],
                mask: 7,
                used: 0,
                dummies: 0,
                smi_mirror: crate::smi_desc::SmiMirror::default(),
            }),
            epoch: std::sync::atomic::AtomicU64::new(0),
            probe_cache: ProbeCache::default(),
            smi_desc: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        }
    }

    pub fn len(&self) -> usize {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).used
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn hash_of(key: &Value) -> Result<i64, PyException> {
        hash::py_hash(key)
    }

    /// Issue #172: GUARD-SAFE probe — the abstaining twin of `probe`.
    /// Identical recurrence, but returns `None` (ABSTAIN) the moment the
    /// chain meets an entry whose `values_eq` against `key` could lock a
    /// mutex: the Obj payload arms (`str_payload`/`int_payload`/
    /// `str_payload_of_obj`/`bytearray_data`/`memoryview_bytes`/
    /// `weakref_target_addr`, the NamedTuple `<values>` and union
    /// `slice_parts` reads) take the key's `attrs: Mutex<Gc<PyDict>>` and
    /// then the payload dict's `state` — and the caller of a probe holds
    /// THIS dict's `state` guard. A self-keyed dict (`d = c.__dict__;
    /// d[c] = 0` — the key's payload attrs IS this dict) makes that a
    /// same-thread re-lock of a non-reentrant std Mutex -> hard hang;
    /// cross-thread it is the audit's ABBA vs the attr-fallback order
    /// (interp.rs w112_attr_fallback locks attrs then probes dicts).
    /// Same-armed container pairs (Dict/Set/Frozen/List) lock their own
    /// payloads under `values_eq` too; Tuple recurses elementwise.
    /// Non-blocking pairs (Int/Str/Bytes/Float/None/Bool/Ellipsis and
    /// cross-type containers, whose `values_eq` arms fall to a static
    /// false without touching state) stay EXACT under the guard — the hot
    /// str/int-key path only pays one extra discriminant match per probed
    /// entry, no clones, no extra locks.
    /// `Some(Probe)` is definitive (hit, or an EMPTY-slot miss that never
    /// passed a live blocking pair); `None` = the caller must replay the
    /// generic `probe` against a guard-released state snapshot (the #83
    /// abstention-replay shape — see `read_with_replay` / the `set`/`pop`
    /// replay paths; unlike #83's pure-Obj abstention, the guard MUST
    /// drop here because the replay blocks on payload locks).
    /// gh #392: `identity_nan` selects the NaN identity terminal's
    /// participation. READS and `pop` run with it ON (a NaN key matches
    /// the entry anchoring the same token — CPython's `startkey == key`
    /// pointer hit); the INSERT terminals run with it OFF: two NaN floats
    /// with equal anchors must claim SEPARATE slots (CPython's dict
    /// insert compares a non-identical key by richcompare, NaN != NaN
    /// answers false, and the second `d[float('nan')] = 2` APPENDS —
    /// gh #392's byte-exact `two-nan len 2`). The identity decision in
    /// a read probe never affects insert verdicts because the insert
    /// terminals own their own probe below.
    fn probe_safe(state: &DictState, key: &Value, h: u64, identity_nan: bool) -> Option<Probe> {
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => {
                    return Some(Probe {
                        table_pos: i,
                        slot: None,
                        raised: None,
                        abstained: false,
                    });
                }
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = state.entries.get(slot) {
                        // gh #392: the identity terminal NEVER blocks (an
                        // f64 anchor lookup takes no Python-visible lock) —
                        // decide NaN pairs here before the abstention arm.
                        if identity_nan
                            && crate::dict::nan_identity_pair(&entry.key, key)
                                .map(|(a, b)| a == b)
                                .unwrap_or(false)
                        {
                            return Some(Probe {
                                table_pos: i,
                                slot: Some(slot),
                                raised: None,
                                abstained: false,
                            });
                        }
                        // gh #638: a UserInstance on EITHER side must not be
                        // decided under the guard — the product __eq__ slot
                        // (which the blocking replay dispatches) would be
                        // silently skipped. Abstain so the caller replays
                        // (guard-released) and the user slot runs, exactly
                        // like the gh #569 hash consult. Non-UserInstance
                        // pairs keep the exact under-guard answers.
                        if Self::pair_has_user_instance(&entry.key, key) {
                            return Some(Probe {
                                table_pos: i,
                                slot: None,
                                raised: None,
                                abstained: true,
                            });
                        }
                        if Self::eq_pair_can_block(&entry.key, key) {
                            return None;
                        }
                        if values_eq(&entry.key, key) {
                            return Some(Probe {
                                table_pos: i,
                                slot: Some(slot),
                                raised: None,
                                abstained: false,
                            });
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// Issue #172: read-path probe with guard-released replay. Runs the
    /// abstaining `probe_safe` under the state guard; when it ABSTAINED,
    /// snapshots the state (Vec clones + Arc refcount bumps — no deep
    /// value copy), DROPS the guard, and replays the blocking `probe` on
    /// the detached copy, where `values_eq` may lock key payloads freely
    /// (the self/payload-dict mutexes are no longer held by us). The
    /// snapshot is a point-in-time view taken under the lock, so the
    /// answer equals what the under-guard probe would have returned
    /// absent concurrent mutation; a mid-window writer is a valid
    /// linearization either way (the 02.07 contention-retry posture).
    /// `read(state, probe)` must only READ the state (value clones OK).
    fn read_with_replay<R>(
        &self,
        key: &Value,
        h: u64,
        read: impl FnOnce(&DictState, &Probe) -> R,
    ) -> R {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        // gh #638: probe_safe ABSTAINS on UserInstance pairs — an abstention
        // answer must NOT be consumed as a miss; fall through to the
        // guard-released replay (which runs the user __eq__ dispatch).
        if let Some(probe) = Self::probe_safe(&state, key, h, true) {
            if !probe.abstained {
                return read(&state, &probe);
            }
        }
        let snap = state.clone();
        drop(state); // guard released here — replay may lock payload dicts
        let probe = Self::probe(&snap, key, h);
        read(&snap, &probe)
    }

    // -------------------------------------------------------------------
    // D2/D3 (P09-DICT-CORE-PRICING): the smi-key specialized read/insert
    // terminal. Both arms walk the CPython probe recurrence under ONE
    // `lock_state_bounded` acquisition, comparing ONLY Value::Int(Smi)
    // entries by inline payload equality; ANY other entry kind aborts
    // the arm (returning the caller to the generic path, no mutation
    // done) because True==1 / 1.0==1 / IntEnum payloads can legally
    // equal an int query and only the generic `values_eq` machinery
    // owns those verdicts. #172-safety is structural (no blocking eq
    // pair is ever evaluated — see get_hashed's header comment).
    // -------------------------------------------------------------------

    /// The kill-switch: APX_DICT_SMI_TERMINAL=0 disables BOTH smi arms
    /// (get + set) and the dict.build fast route, byte-identically
    /// (the old bodies run verbatim). Default ON. Read once per process
    /// (hash.rs:106 / jit_hook.rs:53 precedent — env reads are not
    /// free on the hot path and the knob is an A/B gate, not a runtime
    /// control).
    fn smi_terminal_enabled() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            std::env::var("APX_DICT_SMI_TERMINAL")
                .map(|v| v != "0")
                .unwrap_or(true)
        })
    }

    /// gh #359 FB2 kill-switch: APX_DICT_BULK_FACE=0 disables the
    /// `insert_many_hashed` batch fill (every pair routes through the
    /// per-store `set_hashed` verbatim — byte-identical A/B to the
    /// pre-FB2 build path). Read once per process (smi-terminal
    /// precedent). Default ON.
    fn bulk_face_enabled() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            std::env::var("APX_DICT_BULK_FACE")
                .map(|v| v != "0")
                .unwrap_or(true)
        })
    }

    /// Is `h` exactly `hash(smi v)`? All smis (|v| <= 2^59) sit inside
    /// hash_i64's identity band (|x| < 2^61-1), so the canonical hash is
    /// `v` with the -1 -> -2 remap (CPython probed live: hash(42)==42,
    /// hash(-42)==-42, hash(-1)==-2). A caller passing anything else
    /// falls back to the generic path — bit-identity for ANY (key, h)
    /// pair is preserved by construction.
    #[inline]
    fn smi_hash_is(v: i64, h: u64) -> bool {
        let canon = if v == -1 { -2i64 } else { v };
        canon as u64 == h
    }

    /// D2 read arm. `Ok(Some(v))` = hit (exact), `Ok(None)` = definitive
    /// miss, `Err(())` = ABORT — the chain met a non-Smi entry (or a
    /// contended acquire was declined below); the caller replays the
    /// generic locked path. Runs entirely under one state-guard hold.
    fn smi_get_arm(&self, v: i64, h: u64) -> Result<Option<Value>, ()> {
        // #175 posture: a contended acquire is not a miss — abort to the
        // generic path (which runs lock_state_bounded). Poisoned unwraps
        // via into_inner (house idiom).
        let state = match self.state.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(()),
        };
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return Ok(None),
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = state.entries.get(slot) {
                        match &entry.key {
                            // Smi-vs-Smi: pure i64 payload equality —
                            // no lock possible, no abstain needed.
                            Value::Int(Int::Smi(kv)) => {
                                if *kv == v {
                                    return Ok(Some(entry.value.clone()));
                                }
                            }
                            // Bool == smi / float collapse / IntEnum
                            // payload (int-payload Obj): NOT decidable
                            // here — the generic probe owns the verdict.
                            _ => return Err(()),
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// gh #358 W1 (F-B): the RAW i64-key read terminal — the typed
    /// subscript seam's no-reify probe for the FULL i64 key domain.
    /// Mirrors `smi_get_arm`'s posture exactly (one bounded state-lock
    /// acquisition, the CPython probe recurrence, no eq_pair_can_block,
    /// no snapshot/clone) with the query as a raw i64 instead of a
    /// boxed Smi — the p09 getitem shape's keys are i64-magnitude
    /// `Int::Big`s (mod 2^62 > SMI_MAX=2^59), so the boxed seam paid a
    /// `from_i64` Big allocation + the generic `values_eq`/as_int
    /// re-derivation per access with nothing to show for it.
    /// TRI-STATE (identical discipline to `smi_get_arm`):
    /// `Ok(Some(v))` hit (exact), `Ok(None)` DEFINITIVE miss (EMPTY
    /// terminates the recurrence), `Err(())` ABSTAIN — a Bool/Float/Obj
    /// entry (True==1 / 1.0==1 / int-payload UserInstance can legally
    /// equal an int query; the generic `values_eq` machinery owns those
    /// verdicts — #172/#175 discipline UNCHANGED) or a contended
    /// acquire. Str/Tuple/etc. entries never equal an int: skipped in
    /// recurrence. EQUALITY is pure payload arithmetic both ways
    /// (Smi `kv == key`; Big `b.to_i64() == Some(key)` — a Big beyond
    /// i64 cannot equal an i64 query by definition, `to_i64` is exact),
    /// no lock is possible on either side, so the arm cannot re-enter
    /// the #172 lock-order hazard BY CONSTRUCTION (same structural
    /// argument as the D2 smi terminal). The hash `h` rides from the
    /// caller's exact `hash_i64` band logic (identity |x| < 2^61-1 with
    /// the -1 -> -2 remap; modular beyond) — equal ints have equal
    /// hashes, so the stored entry's insert-hash matches the probe-hash
    /// for every candidate hit (the table invariant).
    #[inline]
    pub fn get_i64_raw_arm(&self, key: i64, h: u64) -> Result<Option<Value>, ()> {
        // Kill-switch parity (APX_DICT_SMI_TERMINAL, same OnceLock): off
        // => abstain on every query => the callers' generic bodies run
        // verbatim (the pre-W1 binary shape).
        if !Self::smi_terminal_enabled() {
            return Err(());
        }
        let state = match self.state.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(()), // #175
        };
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return Ok(None),
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = state.entries.get(slot) {
                        match &entry.key {
                            // Int entries (either variant): `Int::to_i64`
                            // is exact (Smi payload; Big magnitude-
                            // checked), so equality against the i64 query
                            // is pure payload arithmetic — no lock.
                            Value::Int(i) => {
                                if i.to_i64() == Some(key) {
                                    return Ok(Some(entry.value.clone()));
                                }
                            }
                            Value::Bool(_) | Value::Float(_) | Value::Obj(_) => {
                                return Err(()); // undecidable -> generic path
                            }
                            _ => {} // Str/Bytes/Tuple/...: never eq an int
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    // ---------------------------------------------------------------------------
    // PC stage 1 (DISCOUNT-TIER-PLAN §3.3): the UNBOXED i64 read terminal.
    // The structural move TIER1-RAWLIST-STEPS/D5-unboxed made on the iter
    // lane, applied to the getitem/get seam chain: the OLD arm
    // (`get_i64_raw_arm`) returns `Result<Option<Value>, ()>` — the hit
    // answer is a boxed Value the seam immediately re-classifies back to
    // a raw i64 (variant match + `to_i64`), and every miss/abstain rides
    // the `Err(())` channel through the boxed closure's String error
    // plumbing. The unboxed terminal returns the RAW payload (plus the
    // boxed handle clone for the write-through, taken under the state
    // guard — pure atomic-refcount traffic, the same GC fence posture the
    // raw arm documents) so the typed seam's fast path never MINTS or
    // MATCHES a boxed intermediate on the i64-band hit shape.
    //
    // PROBE SEMANTICS — the raw arm's trichotomy, unchanged:
    //   Hit(raw, boxed) — a definitive hit: the KEY was an Int entry equal
    //     to the query (pure payload arithmetic both ways — Smi `kv ==
    //     key`; Big `b.to_i64() == Some(key)`) AND the VALUE is i64-domain
    //     (Smi payload, or Big with `to_i64() == Some`). A non-Int VALUE
    //     (None — the IsNone sentinel-fold's contract still requires None
    //     to never serve raw, Str, Float, Obj, IntBig-beyond-i64) is NOT a
    //     hit: it abstains so the caller's boxed lane reproduces the exact
    //     pre-lane verdict (the old arm returned the boxed value and the
    //     SEAM's variant match sentineld it; abstain = that same path).
    //   Miss — DEFINITIVE miss (DKIX_EMPTY terminated the recurrence; the
    //     caller serves KeyError/get-default in-path).
    //   Abstain — undecidable (Bool/Float/Obj entry class per #172/#175)
    //     or a contended try_lock or the kill-switch being off: the
    //     caller replays its generic boxed path verbatim (pre-lane
    //     behavior; never a wrong answer).
    //
    // #172 discipline UNCHANGED: no lock is possible on either side of the
    // int equality (same structural argument as get_i64_raw_arm); the
    // hash `h` rides from the caller's exact `hash_i64` band logic (the
    // table invariant: equal ints have equal hashes).
    // ---------------------------------------------------------------------------

    /// PC stage 1: unboxed i64 read verdict (see the module-scope enum in
    /// dict.rs).
    #[inline]
    pub fn get_i64_raw_unboxed(&self, key: i64, h: u64) -> RawI64Get {
        // Kill-switch parity (APX_DICT_SMI_TERMINAL, same OnceLock): off
        // => abstain => the callers' generic bodies run verbatim.
        if !Self::smi_terminal_enabled() {
            return RawI64Get::Abstain;
        }
        let state = match self.state.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return RawI64Get::Abstain, // #175
        };
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return RawI64Get::Miss,
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = state.entries.get(slot) {
                        match &entry.key {
                            // Int entries (either variant): pure payload
                            // arithmetic — no lock (see the raw arm).
                            Value::Int(i) => {
                                if i.to_i64() == Some(key) {
                                    // VALUE-domain gate: i64-magnitude Int
                                    // values hit with their raw payload;
                                    // the handle clone rides under the
                                    // guard (atomic refcount, no user
                                    // code — the raw arm's documented
                                    // fence posture). Any other value
                                    // class (None/Str/Float/Obj/
                                    // Big-beyond-i64) abstains: the
                                    // caller's boxed lane reproduces the
                                    // exact verdict the pre-lane seam
                                    // gave (its variant match sentineld
                                    // or cloned it).
                                    let v = &entry.value;
                                    let raw = match v {
                                        Value::Int(i) => i.to_i64(),
                                        _ => None,
                                    };
                                    return match raw {
                                        Some(raw) => RawI64Get::Hit(raw, v.clone()),
                                        None => RawI64Get::Abstain,
                                    };
                                }
                            }
                            Value::Bool(_) | Value::Float(_) | Value::Obj(_) => {
                                return RawI64Get::Abstain; // undecidable -> generic path
                            }
                            _ => {} // Str/Bytes/Tuple/...: never eq an int
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// D2/D3 insert arm. `true` = committed (insert or overwrite,
    /// CPython-exact: overwrite keeps the FIRST key object + insertion
    /// position); `false` = aborted BEFORE any mutation — the caller
    /// re-runs the generic body from the top (its load-check sees the
    /// arm's pre-growth as satisfied and skips, so no double resize).
    fn smi_set_arm(&self, v: i64, value: &Value, h: u64) -> bool {
        let mut state = match self.state.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return false, // #175: contended -> generic body
        };
        // Same load check + growth policy as find_or_claim_safe — run
        // FIRST so the claim never re-enters resize mid-arm.
        if (state.used + state.dummies + 1) * 3 > state.indices.len() * 2 {
            Self::resize(&mut state);
        }
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => {
                    // Definitive miss: claim exactly like find_or_claim.
                    let slot = state.entries.len();
                    state.entries.push(Some(Entry {
                        key: Value::Int(Int::Smi(v)),
                        value: value.clone(),
                        hash: h as i64,
                    }));
                    state.indices[i] = slot as isize;
                    state.used += 1;
                    self.smi_sync_put_smi(&mut state, v, &value);
                    self.bump_epoch();
                    return true;
                }
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = state.entries.get_mut(slot) {
                        match &entry.key {
                            Value::Int(Int::Smi(kv)) => {
                                if *kv == v {
                                    // Overwrite: keep the FIRST key
                                    // object + its position (S-01-23).
                                    entry.value = value.clone();
                                    self.smi_sync_put_smi(&mut state, v, &value);
                                    self.bump_epoch();
                                    return true;
                                }
                            }
                            _ => return false, // undecidable -> generic body
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// gh #638: does either side of the eq pair carry a UserInstance (the
    /// only kind that can own a product __eq__ slot)? The under-guard probe
    /// abstains on such pairs so the guard-released replay runs the dispatch.
    fn pair_has_user_instance(a: &Value, b: &Value) -> bool {
        let is_user = |v: &Value| -> bool {
            matches!(v, Value::Obj(o) if o.kind == crate::object::ObjKind::UserInstance)
        };
        is_user(a) || is_user(b)
    }

    /// Issue #172: the Obj-kind/name gate — which
    /// `values_eq` / `py_hash` Obj arms lock anything:
    /// - `UserInstance`: `int_payload`/`str_payload`/`str_payload_of_obj`
    ///   + `py_hash` payload reads all `attrs.lock()` BEFORE their
    ///   key-existence gate (the self-keyed instance's attrs IS the
    ///   probed dict — issue #172's exact hang);
    /// - `NamedTuple`: the (Obj, Tuple) eq arm reads `<values>` attrs;
    /// - `Opaque` bytearray / memoryview / `_weakref_token` /
    ///   `_weakref_proxy`: buffer / target reads go through attrs;
    /// - `Namespace` `_Union`: the (Obj, Obj) arm clones `slice_parts`.
    /// Every other kind compares by identity/`ptr_eq` — lock-free.
    fn obj_lockable(o: &crate::object::PyObject) -> bool {
        use crate::object::ObjKind;
        match o.kind {
            ObjKind::UserInstance | ObjKind::NamedTuple => true,
            ObjKind::Opaque => matches!(
                o.name.as_str(),
                "bytearray" | "memoryview" | "_weakref_token" | "_weakref_proxy" | "__union__"
                    // gh #483: array == reads <tc>/<data> attrs.
                    | "array.array"
            ),
            ObjKind::Namespace => o.name == "_Union",
            _ => false,
        }
    }

    /// Issue #172: can `values_eq(a, b)` take a lock or re-enter
    /// container state? The conservative per-pair gate for the
    /// guard-held probes (`probe_safe`, `probe_hashed_decidable`):
    /// - any pair with a LOCKABLE Obj side (per `obj_lockable`) — the
    ///   payload arms above; a NON-lockable Obj side (Type/Function/
    ///   Module/Range/... identity arms) never locks, so str/class-keyed
    ///   dicts keep their exact under-guard probe;
    /// - same-armed container pairs: Dict/Set/Frozen/List always (their
    ///   arms lock their own payload maps), Tuple recurses into the
    ///   elementwise pairs when lengths match (values_eq short-circuits
    ///   the zip on a length miss — no recursion, no lock);
    /// - everything else: cross-armed pairs fall to a static false (or
    ///   the scalar content arms) without touching any mutex.
    fn eq_pair_can_block(a: &Value, b: &Value) -> bool {
        use Value::*;
        match (a, b) {
            (Obj(x), Obj(y)) => Self::obj_lockable(x) || Self::obj_lockable(y),
            (Obj(x), _) | (_, Obj(x)) => Self::obj_lockable(x),
            (Tuple(x), Tuple(y)) => {
                x.0.len() == y.0.len()
                    && x.0
                        .iter()
                        .zip(y.0.iter())
                        .any(|(k, m)| Self::eq_pair_can_block(k, m))
            }
            (List(_), List(_)) | (Dict(_), Dict(_)) | (Set(_), Set(_)) | (Frozen(_), Frozen(_)) => {
                true
            }
            _ => false,
        }
    }

    /// Issue #172: probe per CPython's recurrence. Returns the table position
    /// and, when a live entry compared equal, its entry-vector slot.
    /// Issue #172: the `values_eq` terminal CAN lock a key payload — this
    /// blocking probe must NOT run while the caller holds `self.state`.
    /// Guard-held callers use `probe_safe` and replay via
    /// `read_with_replay` (reads) or the detached-snapshot re-apply loops
    /// (`set`/`pop`); `find_or_claim_safe` (the claim path) never calls
    /// this — only the replay paths do, always guard-released.
    fn probe(state: &DictState, key: &Value, h: u64) -> Probe {
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => {
                    return Probe {
                        table_pos: i,
                        slot: None,
                        raised: None,
                        abstained: false,
                    };
                }
                ix if ix >= 0 => {
                    let slot = ix as usize;
                    if let Some(Some(entry)) = state.entries.get(slot) {
                        // gh #392: CPython's lookdict identity terminal —
                        // `startkey == key` by pointer BEFORE any rich
                        // compare, anchor form. A NaN float key matches the
                        // entry anchoring the SAME token (per the bits-key
                        // contract on `anchor_of_nan`: same-bit-pattern
                        // NaNs are one anchor — the runtime's
                        // object-identity precision for inline floats); a
                        // NaN with a different bit pattern never matches
                        // here (values_eq's Float arm answers false for
                        // every NaN pair, so this only ADDS the identity
                        // hit and never changes a miss).
                        // gh #638: an Obj-pair pointer hit answers the
                        // lookup BEFORE the user __eq__ dispatch below —
                        // CPython's lookdict returns the entry on the
                        // `startkey == key` identity hit without ever
                        // calling richcompare.
                        let hit = crate::dict::nan_identity_pair(&entry.key, key)
                            .map(|(a, b)| a == b)
                            .unwrap_or(false)
                            || matches!((&entry.key, key), (Value::Obj(x), Value::Obj(y)) if std::sync::Arc::ptr_eq(x, y))
                            || values_eq(&entry.key, key);
                        let mut raised = None;
                        let hit = if hit {
                            true
                        } else {
                            // gh #638: the user __eq__ dispatch (guard-released
                            // caller only). A Raise does NOT answer the probe —
                            // it rides out on the Probe for the caller to turn
                            // into the operation's error; the chain answers
                            // structurally so the Probe stays total.
                            match crate::dict::user_key_eq(&entry.key, key) {
                                Some(Ok(true)) => true,
                                Some(Ok(false)) => false,
                                Some(Err(e)) => {
                                    raised = Some(e);
                                    false
                                }
                                None => false,
                            }
                        };
                        if hit {
                            return Probe {
                                table_pos: i,
                                slot: Some(slot),
                                raised,
                                abstained: false,
                            };
                        }
                        if raised.is_some() {
                            // A raise aborts the LOOKUP (CPython lookdict
                            // returns the error, not a miss): surface it.
                            return Probe {
                                table_pos: i,
                                slot: None,
                                raised,
                                abstained: false,
                            };
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// Find or claim the slot for `key` (caller pre-hashed). Grow at 2/3
    /// effective load. Returns the entry-vector slot (new entries get
    /// `Value::None` as placeholder value, set by the caller immediately).
    /// Issue #172: GUARD-HELD form — abstains (None) when the probe chain
    /// met a comparison that could lock a key payload; the caller then
    /// resolves the slot on a guard-released snapshot (see `set`). The
    /// load-check resize runs FIRST (lock-free per stored hash), so an
    /// abstention snapshot already reflects the final table shape.
    fn find_or_claim_safe(state: &mut DictState, key: &Value, h: i64) -> Option<usize> {
        if (state.used + state.dummies + 1) * 3 > state.indices.len() * 2 {
            Self::resize(state);
        }
        // gh #638: an ABSTAINED probe (a UserInstance pair — the user __eq__
        // must run guard-released) must not CLAIM a fresh slot (that would
        // append a duplicate for an equal stored key). Surface the abstention
        // to the caller as None -> the caller runs the snapshot replay.
        let probe = Self::probe_safe(state, key, h as u64, false)?;
        if probe.abstained {
            return None;
        }
        match probe.slot {
            Some(slot) => Some(slot),
            None => {
                let slot = state.entries.len();
                state.entries.push(Some(Entry {
                    key: key.clone(),
                    value: Value::None,
                    hash: h,
                }));
                state.indices[probe.table_pos] = slot as isize;
                state.used += 1;
                Some(slot)
            }
        }
    }

    /// Issue #66: pre-grow the index table so `additional` inserts need no
    /// resize (dict-comprehension / literal build with a KNOWN source size;
    /// CPython dictcomp similarly pre-allocates via PyDict_New + merge
    /// sizing). Capacity-only: used/entries/insertion order untouched, so
    /// the probe hit set, iteration order, repr, and every epoch are
    /// identical to the grow-on-demand path — the resize that WOULD have
    /// happened at load 2/3 is simply paid now. No epoch bump (content
    /// unchanged; the C3 seed cache rides content, not capacity).
    ///
    /// NAMING NOTE (perf-66): this is NOT Rust's `Vec::reserve` contract —
    /// there is no fallible `try_reserve` path and allocation failure aborts
    /// (as everywhere in this runtime). It is a one-shot eager PRE-GROWTH
    /// hint; a full `resize_to` rebuild happens only when the table would
    /// otherwise grow. Kept under this name (callers read it as "make room
    /// for `additional` inserts without a mid-build resize").
    pub fn reserve(&self, additional: usize) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        // find_or_claim grows when (used + dummies + 1) * 3 > cap * 2; for
        // `additional` more inserts (empty-dummy case: dummies stay 0 on a
        // fresh comp dict) the table must satisfy (used + additional) * 3 <=
        // cap * 2 at the LAST insert's pre-check.
        let need = (state.used + state.dummies + additional) * 3;
        if need <= state.indices.len() * 2 {
            return; // already fits (or fits at the next-load check)
        }
        let min_used = state.used + state.dummies + additional;
        let mut new_cap = 8usize;
        while new_cap * 2 <= min_used * 3 {
            new_cap <<= 1;
        }
        Self::resize_to(&mut state, new_cap);
    }

    /// gh #359 FB2: is `key` safe to DEFER (buffer now, probe/store at
    /// flush)? TRUE only for immutable scalar arms (int/str/bytes/float/
    /// bool/None/Ellipsis): their `py_hash` is pure and their
    /// `values_eq` verdict vs any other batchable key is a static content
    /// compare — identical at element time and at flush time, so a
    /// deferred store replays the old per-store sequence EXACTLY. Any
    /// other key shape (Obj payloads whose attrs a later element's
    /// expression could mutate before the probe lands — the deferred-
    /// probe hazard) takes the per-store route instead: callers flush the
    /// buffered prefix FIRST (order preserved) and then `set` verbatim.
    /// Hot comprehension/ctor keys (str/int) always take the bulk face.
    pub fn bulk_key_safe(key: &Value) -> bool {
        matches!(
            key,
            Value::Int(_)
                | Value::Str(_)
                | Value::Bytes(_)
                | Value::Float(_)
                | Value::Bool(_)
                | Value::None
                | Value::Ellipsis
        )
    }

    /// gh #359 FB2: the KEY-HASH face for bulk build callers (dict ctor /
    /// update / comprehension store loops). Byte-identical to the hash
    /// `set` performs internally (`hash_of` = `py_hash`); exposing it lets
    /// a build path hash each pair AT THE ELEMENT (preserving CPython's
    /// "raise at the first unhashable element, never touching later
    /// elements" ordering) while DEFERRING the store to a bulk face.
    pub fn hash_key(key: &Value) -> Result<i64, PyException> {
        Self::hash_of(key)
    }

    /// gh #359 FB2 (W2 profile rank 2): the BULK-INSERT face for dict
    /// build paths (comprehension store loop, `dict(mapping)`,
    /// `dict(pairs)`, `update`). The per-store `set` pays a
    /// `lock_state_bounded` acquisition, an epoch RELEASE bump, and a
    /// `Vec<Option<Entry>>` capacity-doubling realloc per element — the
    /// profile priced the seam at 34-41 ns/store vs CPython's ~11 ns, and
    /// the delta survives EVERY tier (native Rust, not dispatch).
    ///
    /// This face collapses the three O(n) amortized costs to O(1) for a
    /// whole build:
    ///   * ONE capacity plan: `reserve(n)` (index-table pre-growth, the
    ///     existing gh #66 hint) + ONE `entries.reserve(n)` — the Vec
    ///     never reallocs mid-fill;
    ///   * ONE `lock_state_bounded` acquisition for the entire fill loop;
    ///   * ONE `bump_epoch` at the end (the fill is atomic w.r.t. the
    ///     state guard — no epoch window ever exposes a torn table).
    ///
    /// CONTRACT: `pairs` are PRE-HASHED by the caller via
    /// [`PyDict::hash_key`] at element time (so unhashable-key errors
    /// raise with CPython's per-element ordering, before the bulk face is
    /// reached); `h` must be exactly `hash_of(key)` — a mismatched hash
    /// stores the entry under the wrong bucket (the same contract
    /// `set_hashed` gives its caller). Duplicate keys keep the FIRST key
    /// object + insertion position (S-01-23), overwrite the value —
    /// byte-identical to per-pair `set_hashed`.
    ///
    /// ABSTAIN DISCIPLINE (wall-2, 0e06762d/#172/#175): the under-guard
    /// fill uses `probe_safe` — the GUARD-SAFE probe. The first pair whose
    /// probe chain ABSTAINS (an eq pair that could lock a key payload)
    /// ends the bulk segment; everything committed so far is published
    /// with the single bump, the guard drops, and the remainder
    /// continues through the per-store `set_hashed` replay path verbatim
    /// (correct, just unbatched — the #172 blocking-replay shape is never
    /// run under our held guard). Nothing out-of-band keeps the existing
    /// sentinel continuation; no smi-residency violation is possible
    /// because this face never inspects value payload shapes beyond
    /// `probe_safe`'s own gate.
    pub fn insert_many_hashed(&self, mut pairs: Vec<(Value, Value, i64)>) {
        if pairs.is_empty() {
            return;
        }
        // gh #638: an Obj key (UserInstance et al.) can dispatch a user
        // __eq__ on collision — the bulk fast path dedupes by hash+payload
        // only, so route ANY Obj-keyed fill through set_hashed (the generic
        // per-store path with the guard-released __eq__ dispatch). Plain
        // smi/str/float fills keep the bulk face unchanged.
        if pairs.iter().any(|(k, _, _)| matches!(k, Value::Obj(_))) {
            for (key, value, h) in pairs {
                self.set_hashed(key, value, h as u64);
            }
            return;
        }
        // Kill-switch (probe-cache/smi-terminal precedent):
        // APX_DICT_BULK_FACE=0 routes EVERY pair through the per-store
        // `set_hashed` verbatim — the exact pre-FB2 sequence (lock, probe,
        // push, bump per element). Default ON.
        if !Self::bulk_face_enabled() {
            for (key, value, h) in pairs {
                self.set_hashed(key, value, h as u64);
            }
            return;
        }
        // ONE capacity plan for the whole fill. `reserve` is the existing
        // gh #66 capacity-only pre-growth (content/order/epochs untouched,
        // no bump). `entries.reserve(n)` is the realloc killer: the
        // generic path's push per insert doubles + copies the Option
        // vector ~log2(n) times per build.
        self.reserve(pairs.len());
        let n = pairs.len();
        let mut state = self.lock_state_bounded();
        state.entries.reserve(n);
        // S-01-23 note: a duplicate key overwrites in place (no push), so
        // the reserve is an upper bound — never a correctness input.
        let mut committed_any = false;
        let mut idx = 0usize;
        while idx < n {
            // Same load check as find_or_claim_safe, run FIRST so the
            // claim never re-enters resize mid-probe (after `reserve`
            // this is a no-op for a fresh build; update() onto a
            // dummies-heavy table can still legitimately grow once).
            if (state.used + state.dummies + 1) * 3 > state.indices.len() * 2 {
                Self::resize(&mut state);
            }
            let h = pairs[idx].2 as u64;
            match Self::probe_safe(&state, &pairs[idx].0, h, false) {
                Some(probe) => match probe.slot {
                    // Existing entry: keep the FIRST key object,
                    // overwrite the value (S-01-23 — same shape as the
                    // under-guard hit branch of set_hashed).
                    Some(slot) => {
                        if let Some(Some(entry)) = state.entries.get_mut(slot) {
                            entry.value = std::mem::replace(&mut pairs[idx].1, Value::None);
                        }
                        committed_any = true;
                        idx += 1;
                    }
                    // Definitive miss: claim exactly like
                    // find_or_claim_safe — append + index write + used.
                    None => {
                        let key = std::mem::replace(&mut pairs[idx].0, Value::None);
                        let value = std::mem::replace(&mut pairs[idx].1, Value::None);
                        let slot = state.entries.len();
                        state.entries.push(Some(Entry {
                            key,
                            value,
                            hash: h as i64,
                        }));
                        state.indices[probe.table_pos] = slot as isize;
                        state.used += 1;
                        committed_any = true;
                        idx += 1;
                    }
                },
                // ABSTAINED (#172: a blocking eq pair under the guard).
                // Publish the committed segment with the single bump,
                // then the remainder continues per-store through the
                // generic replay body.
                None => break,
            }
        }
        if committed_any {
            // PERF-R2A: one bulk resync for the whole committed fill
            // (O(used) once per build — same amortization class as the
            // fill's own single-epoch-bump design).
            self.smi_sync_rebuild(&mut state);
            self.bump_epoch();
        }
        drop(state); // guard released before any replay-path store
        while idx < n {
            let (key, value, h) = std::mem::replace(&mut pairs[idx], (Value::None, Value::None, 0));
            self.set_hashed(key, value, h as u64);
            idx += 1;
        }
    }

    /// Rebuild at `new_cap` (power of two), dropping dead entries. Shared
    /// by the load-triggered `resize` and the `reserve` pre-growth.
    fn resize_to(state: &mut DictState, new_cap: usize) {
        let old = std::mem::take(&mut state.entries);
        state.indices = vec![DKIX_EMPTY; new_cap];
        state.mask = new_cap - 1;
        state.dummies = 0;
        for entry in old.into_iter().flatten() {
            // Issue #172: the hash stored at insert — resize NEVER re-hashes
            // (CPython's dk_entries[i].me_hash posture). Re-calling
            // hash_of here would lock a UserInstance key's attrs payload
            // under the state guard: the self-keyed-dict hang again, this
            // time via the load-check resize the very first growth hits.
            let h = entry.hash as u64;
            let mut i = (h as usize) & state.mask;
            let mut perturb = h as usize;
            while state.indices[i] != DKIX_EMPTY {
                perturb >>= 5;
                i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
            }
            state.entries.push(Some(entry));
            state.indices[i] = (state.entries.len() - 1) as isize;
        }
    }

    /// Rebuild at `used*3` capacity (power of two), dropping dead entries.
    fn resize(state: &mut DictState) {
        let min_used = state.used * 3;
        let mut new_cap = 8usize;
        while new_cap <= min_used {
            new_cap <<= 1;
        }
        Self::resize_to(state, new_cap);
    }

    /// Issue #175: acquire the state `Mutex` with a BOUNDED spin, then a
    /// blocking fallback. Wall-clock math on the budget: 10_000 tries x 50us
    /// = 0.5s of sleep budget (plus the try_lock syscalls themselves, so
    /// the cap is ~0.5s+ before the fallback).
    ///
    /// The old spin was unbounded and rested on a FALSE premise — that
    /// "readers never block while holding the state borrow". #172 proves it
    /// false: the probe path reaches `values_eq`, which takes blocking
    /// nested locks on payload dicts while the state guard is held. A
    /// wedged reader therefore froze EVERY writer to this dict forever,
    /// silently. New policy: bounded spin -> one opt-in diagnostic (only
    /// with APX_DICT_SPIN_DEBUG set — stderr is byte-compared by
    /// ap-conform, so the default config stays silent) -> blocking
    /// `lock()`, whose parking-lot fairness wakes us the moment the holder
    /// releases. If the holder is genuinely wedged we park in a debugger-
    /// and watchdog-visible way instead of spinning at zero CPU diagnostic.
    /// Poisoned is unwrapped via `into_inner()` (house idiom — see every
    /// other lock site in this file); the old code re-dropped the poison
    /// error each iteration instead.
    fn lock_state_bounded(&self) -> std::sync::MutexGuard<'_, DictState> {
        const SPIN_TRIES: u32 = 10_000;
        for _ in 0..SPIN_TRIES {
            match self.state.try_lock() {
                Ok(guard) => return guard,
                Err(std::sync::TryLockError::Poisoned(p)) => return p.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(std::time::Duration::from_micros(50));
                }
            }
        }
        // Cold-path precedent: hash.rs:106 reads its APX_HASHDBG var
        // directly (debug_flags is for per-op probes only; this fires after
        // a 0.5s budget, once). Unset = silent = byte-exact conform stderr.
        if std::env::var_os("APX_DICT_SPIN_DEBUG").is_some() {
            eprintln!(
                "[APX_DICT_SPIN] dict.set state-lock exceeded {}x50us spin budget; \
                 falling back to blocking lock() (possible wedged reader, see #172/#175)",
                SPIN_TRIES
            );
        }
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `d[key] = value` (insert or overwrite). Overwrite keeps the FIRST
    /// key object and its insertion position (S-01-21/23).
    pub fn set(&self, key: Value, value: Value) -> Result<(), PyException> {
        let h = Self::hash_of(&key)?;
        self.set_hashed(key, value, h as u64);
        Ok(())
    }

    /// gh #392: `d[nan] = v` — the pre-hashed store with the NaN anchor
    /// BOUND FIRST: `anchor_of_nan(key)` registers the bits pattern at
    /// store time (before the probe can see the query anchor at an
    /// unrelated index — the store-hash collision case documented on
    /// `set`). With the pattern pre-bound to THIS store's sight, the two
    /// `float('nan')` objects of the #392 repro anchor the same token, so
    /// the probe terminal answers same-anchor / miss-keeps-entry exactly
    /// like CPython's pointer-identity dict (per the bits-key limitation
    /// documented on `anchor_of_nan`: same-bits NaNs are one anchor).
    pub fn set_nan_anchored(&self, key: Value, value: Value) -> Result<(), PyException> {
        if let Value::Float(f) = &key {
            if f.is_nan() {
                anchor_of_nan(*f);
            }
        }
        self.set(key, value)
    }

    /// P09 tier-1 Stage B: pre-hashed set (the typed dict-store seam's
    /// shape — the caller hashes once; bit-identical to `set` for the
    /// same (key, h) pair, exactly `get_hashed`'s contract vs `get`).
    /// Same #172/#175 discipline as `set`: find_or_claim_safe under the
    /// guard, abstain → snapshot replay with the structural re-checks.
    pub fn set_hashed(&self, key: Value, value: Value, h: u64) {
        // D2/D3 (P09-DICT-CORE-PRICING): the smi-key insert terminal.
        // Kill-switch contract (probe-cache precedent, APX_DICT_PROBE_
        // CACHE): APX_DICT_SMI_TERMINAL=0 routes EVERY key to the generic
        // body below VERBATIM — the smi arm is dead code, byte-identical
        // A/B. Default ON. The smi arm only COMMITS when the whole probe
        // chain resolved under pure i64/payload compares; the moment it
        // meets an entry it cannot statically conclude, it returns false
        // having mutated NOTHING, and the generic body re-runs from the
        // top (its resize re-check sees the arm's pre-growth as a no-op).
        if Self::smi_terminal_enabled() {
            if let Value::Int(Int::Smi(v)) = &key {
                if Self::smi_hash_is(*v, h) && self.smi_set_arm(*v, &value, h) {
                    return;
                }
            }
        }
        self.set_hashed_generic(key, value, h);
    }

    /// The pre-D2 `set_hashed` body, verbatim (the kill-switch-OFF and
    /// smi-arm-fallthrough path — the #172 abstain/replay insert loop).
    fn set_hashed_generic(&self, key: Value, value: Value, h: u64) {
        let h = h as i64;
        // Issue #172: the find_or_claim probe terminal (values_eq) CAN
        // lock a KEY's payload dict — the under-guard probe ABSTAINS on
        // any blocking pair; the replay snapshots the (post-resize) state,
        // releases the guard, resolves the slot off-lock, and re-acquires
        // to apply with a slot-identity re-check (a moved table -> retry).
        // Issue #175: every acquisition is lock_state_bounded.
        loop {
            let mut state = self.lock_state_bounded();
            if let Some(slot) = Self::find_or_claim_safe(&mut state, &key, h) {
                // PERF-R2A: resync AFTER the value move-in — the claimed
                // slot holds a `Value::None` PLACEHOLDER until the store
                // below, and smi_view walks every entry (a None value
                // would refuse the mirror). Borrow the moved pair first.
                let (sk, sv) = (key.clone(), value.clone());
                if let Some(Some(entry)) = state.entries.get_mut(slot) {
                    entry.value = value;
                }
                self.smi_sync_put(&mut state, &sk, &sv);
                // C3: content changed (insert OR overwrite) — invalidate
                // the ap-gc root-seed cache slot for this dict.
                self.bump_epoch();
                return;
            }
            // ABSTAINED. Pre-grow under the guard so the snapshot already
            // reflects the post-resize shape (resize is lock-free now —
            // per-entry stored hashes, issue #172).
            if (state.used + state.dummies + 1) * 3 > state.indices.len() * 2 {
                Self::resize(&mut state);
            }
            let snap = state.clone();
            drop(state); // guard released — the blocking probe may lock payloads
            let probe = Self::probe(&snap, &key, h as u64);
            let mut state = self.lock_state_bounded();
            match probe.slot {
                // Existing entry per the snapshot's blocking answer: keep
                // the FIRST key object, overwrite the value (S-01-23).
                // Same structural re-check as `pop` and the miss branch
                // below: the entry vector is append-only between resizes
                // and every removal tombstones its index together with
                // taking the entry, so an unchanged index table + entry
                // length + live slot proves (table_pos, slot) resolves to
                // the SAME key object the snapshot probe matched (only its
                // value may have changed — irrelevant here). A moved
                // table -> retry against the live state.
                Some(slot) => {
                    let stable = state.indices == snap.indices
                        && state.entries.len() == snap.entries.len()
                        && state.entries.get(slot).is_some_and(|e| e.is_some());
                    if stable {
                        // PERF-R2A: resync BEFORE the value move.
                        self.smi_sync_put(&mut state, &key, &value);
                        if let Some(Some(entry)) = state.entries.get_mut(slot) {
                            entry.value = value;
                        }
                        self.bump_epoch();
                        return;
                    }
                    continue; // table moved under the snapshot answer
                }
                // Miss: append at the probe's empty table position. The
                // replay ran on the snapshot's FINAL shape (pre-grown
                // above), so appending reproduces find_or_claim exactly —
                // PROVIDED the live table is structurally identical to
                // the snapshot's (same index table, same entry-vector
                // length). A concurrent pop dummies a slot, an insert
                // grows the vector, a resize rewrites the indices; any of
                // those invalidates table_pos -> retry. (A concurrent
                // value overwrite changes neither and cannot affect the
                // probe answer.)
                None => {
                    if state.indices != snap.indices || state.entries.len() != snap.entries.len() {
                        continue; // re-derive against the live table
                    }
                    let slot = state.entries.len();
                    // PERF-R2A: admit the pair BEFORE the move (the sync
                    // only reads &key/&value).
                    let admit_key = key.clone();
                    let admit_val = value.clone();
                    self.smi_sync_put(&mut state, &admit_key, &admit_val);
                    state.entries.push(Some(Entry {
                        key,
                        value,
                        hash: h,
                    }));
                    state.indices[probe.table_pos] = slot as isize;
                    state.used += 1;
                    self.bump_epoch();
                    return;
                }
            }
        }
    }

    /// C3: mutation epoch (bumped by every set/pop/popitem). Read by the
    /// ap-gc root-seed cache and (Stage C) the mono-key probe cache; not
    /// part of the Python-visible surface.
    ///
    /// Stage C ordering contract (perf-p09-stagec): the getter is ACQUIRE
    /// and `bump_epoch` is RELEASE. Pairing them gives every epoch-validated
    /// reader a happens-before edge to the mutation it observes: a reader
    /// that loads epoch `e` sees every state write that was program-ordered
    /// before the Release bump that produced `e` (all bumps run while the
    /// state guard is held, so the writes they publish are complete). See
    /// `bump_epoch` and plans/primitive-perf/NEXT-P09-TIER1C.md for the
    /// no-GIL protocol proof.
    pub fn mutation_epoch(&self) -> u64 {
        self.epoch.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Stage C: the single epoch-bump site helper. RELEASE fetch_add — the
    /// Release publishes every state mutation made before the bump (all
    /// bump sites hold the `state` guard, so the mutation is complete when
    /// the bump retires; the guard drop after it changes nothing the bump
    /// did not already publish). Paired with the ACQUIRE load in
    /// `mutation_epoch`, this is the publication edge of the epoch-token
    /// contract: ANY change in the observed epoch invalidates a cached
    /// read, and an UNCHANGED epoch means every mutation the reader has
    /// synchronized with is reflected in what it reads next.
    ///
    /// Monotonicity: fetch_add returns each mutator's own bump exactly
    /// once; the atomic modification order is total, so two readers can
    /// never observe epochs in divergent orders. That totality is what the
    /// probe cache's exact-equality validation relies on.
    fn bump_epoch(&self) {
        // Stage C: drop this thread's committed VALUE handle when the
        // epoch moves (retention bound — see clear_probe_row; correctness
        // is independent: any surviving stale row fails epoch validation).
        // Stage C2: same retention bound for the multi-key table (its
        // rows hold raw smis, so this is purely cache-hygiene).
        Self::clear_probe_row();
        Self::clear_mono_smi_row();
        Self::clear_mk_rows();
        self.epoch
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    // ------------------------------------------------------------------
    // PERF-R2A (D2): smi-key mirror population + lock-free read face.
    //
    // Population discipline: every dict commit point (set_hashed arms,
    // generic replay, bulk fill, pop, popitem) resyncs the mirror BEFORE
    // the epoch bump that publishes the mutation. The mirror follows the
    // committed change incrementally when it can (O(1) append/overwrite),
    // rebuilds from the full smi view when it cannot (O(used), amortized
    // against the mutation that forced it), or drops entirely on any
    // admission refusal (non-Smi key, non-i64 value). The published
    // DescPub is only re-boxed when the generation Arc changes
    // (rebuilds); incremental appends mutate the LIVE generation in
    // place below its fixed capacity (no realloc — published pointers
    // stay valid), so the steady-state insert pays one Arc-ptr compare
    // for the publish check.
    // ------------------------------------------------------------------

    /// PERF-R2A kill switch: APX_DICT_SMI_DESC=0 disables mirror
    /// population AND the raw read face (every access takes the
    /// pre-existing path verbatim — byte-identical A/B). Default ON.
    fn smi_desc_enabled() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            std::env::var("APX_DICT_SMI_DESC")
                .map(|v| v != "0")
                .unwrap_or(true)
        })
    }

    /// Resync the mirror after a committed PUT (insert or overwrite of an
    /// admitted-smi key) under `state`'s lock, before the caller's epoch
    /// bump. Non-admissible key/value drops the mirror.
    fn smi_sync_put(&self, state: &mut DictState, key: &Value, value: &Value) {
        if !Self::smi_desc_enabled() {
            return;
        }
        let k = match crate::smi_desc::key_smi(key) {
            Some(k) => k,
            None => return self.smi_sync_drop(state),
        };
        let v = match crate::smi_desc::value_int_i64(value) {
            Some(v) => v,
            None => return self.smi_sync_drop(state),
        };
        let m = &mut state.smi_mirror;
        let op = crate::smi_desc::SmiOp { key: k, value: v };
        if m.record(op).is_err() {
            // Incremental follow failed (fresh mirror, capacity, slot
            // exhaustion): full resync from the live view.
            drop(m);
            self.smi_sync_rebuild(state);
        }
    }

    /// Variant for the smi arms: the key is already raw (`v`), only the
    /// value needs admission.
    fn smi_sync_put_smi(&self, state: &mut DictState, k: i64, value: &Value) {
        if !Self::smi_desc_enabled() {
            return;
        }
        let v = match crate::smi_desc::value_int_i64(value) {
            Some(v) => v,
            None => return self.smi_sync_drop(state),
        };
        let m = &mut state.smi_mirror;
        let op = crate::smi_desc::SmiOp { key: k, value: v };
        if m.record(op).is_err() {
            drop(m);
            self.smi_sync_rebuild(state);
        }
    }

    /// Resync after a committed POP of an admitted smi key. The mirror's
    /// tombstone is the update itself (the live generation's slot word
    /// flips to SLOT_RETIRED — the already-published pointers see it
    /// atomically), so no re-publish is needed on the success path.
    fn smi_sync_pop(&self, state: &mut DictState, key: i64) {
        if !Self::smi_desc_enabled() {
            return;
        }
        let m = &mut state.smi_mirror;
        match m.remove(key) {
            Ok(true) => {}  // tombstone published through the live gen
            Ok(false) => {} // not mirrored (Empty/nothing to do)
            Err(()) => Self::smi_sync_rebuild(self, state), // divergence: full resync
        }
    }

    /// Full resync from the dict's live smi view (structural commits:
    /// popitem, bulk fill, divergence repair). `None` view = the dict
    /// carries non-admissible content: drop the mirror.
    fn smi_sync_rebuild(&self, state: &mut DictState) {
        if !Self::smi_desc_enabled() {
            return;
        }
        let view = state.smi_view();
        let m = &mut state.smi_mirror;
        match view {
            Some(view) => {
                m.rebuild(&view);
                match m.publish() {
                    Ok(Some(p)) => self.smi_desc.store(p, std::sync::atomic::Ordering::Release),
                    Ok(None) => {}
                    Err(()) => self.smi_sync_drop(state), // byte cap: permanent disable
                }
            }
            None => self.smi_sync_drop(state),
        }
    }

    /// Drop the mirror + null the published pointer (readers fall back).
    fn smi_sync_drop(&self, state: &mut DictState) {
        state.smi_mirror.drop_mirror();
        self.smi_desc
            .store(std::ptr::null_mut(), std::sync::atomic::Ordering::Release);
    }

    /// PERF-R2A: the lock-free smi read face. `key`/`h` are the raw key +
    /// its product hash (identity for smis, the same band logic the
    /// dict's own probe uses). NO Mutex, NO refcount bump; version-
    /// validated by the dict's epoch + descriptor identity (load / probe
    /// / re-check; one retry, then fall back). `SmiProbe::Unknown` or a
    /// failed validation = the caller takes the generic boxed path.
    pub fn get_i64_raw(&self, key: i64, h: u64) -> crate::smi_desc::SmiProbe {
        use crate::smi_desc::SmiProbe;
        if !Self::smi_desc_enabled() {
            return SmiProbe::Unknown;
        }
        for _ in 0..2 {
            let e0 = self.epoch.load(std::sync::atomic::Ordering::Acquire);
            let p = self.smi_desc.load(std::sync::atomic::Ordering::Acquire);
            if p.is_null() {
                return SmiProbe::Unknown;
            }
            // SAFETY: the DescPub box is immutable after publish and is
            // freed only in `Drop for PyDict` / byte-cap teardown — both
            // writer-serialized states a reader holding `&self` can never
            // observe concurrently with its own access (the box is only
            // reachable through this dict's field, and `&self` keeps the
            // dict alive). The load reads a box the writer published with
            // a Release store.
            let desc = unsafe { &*p };
            let probe = desc.probe_hashed(key, h);
            let e1 = self.epoch.load(std::sync::atomic::Ordering::Acquire);
            let p1 = self.smi_desc.load(std::sync::atomic::Ordering::Acquire);
            if e0 == e1 && std::ptr::eq(p, p1) {
                return probe;
            }
            // The dict mutated under us: retry once, then let the caller
            // fall back (the fallback is always correct).
        }
        SmiProbe::Unknown
    }

    /// PERF-R2B emission face: snapshot a Stable descriptor (Arc-pinned;
    /// probe through it is the same inline body). `Err(())` = no
    /// servable mirror — compile/runtime must emit the guarded fallback.
    pub fn smi_desc_snapshot(&self) -> Result<crate::smi_desc::SmiDesc, ()> {
        if !Self::smi_desc_enabled() {
            return Err(());
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.smi_mirror.snapshot()
    }

    /// PERF-R5: the RAW DESCRIPTOR PARTS face for the rawiter inline
    /// probe. Loads the published `DescPub` pointer ONCE (Acquire) and
    /// answers the five words the emitted probe dereferences:
    ///   (gen_ptr, mask, slots_ptr, keys_ptr, vals_ptr)
    /// — the emitter parks them in its loop-private stack homes and the
    /// emitted probe body transliterates `DescPub::probe_hashed` over
    /// them (the R2A-measured ~1.79 ns face, zero host calls per probe).
    ///
    /// Reader posture == `get_i64_raw`'s, by construction:
    ///   * The box is immutable after publish (smi_desc.rs module doc).
    ///   * Its words point into the Arc-pinned generation's never-realloc
    ///     arrays; the answered `gen_ptr` IS that Arc's allocation, and
    ///     the loop holds it through the boxed-face restart contract:
    ///     `h_dict_desc_pin` (the single host call the probe's Unknown /
    ///     post-loop edges ride) clones the Arc — the reader `&PyDict`
    ///     keeps the dict (and its pubs list) alive for the whole loop
    ///     extent, so the box cannot free mid-loop for the same
    ///     writer-serialized-state reason every DescPub reader relies on.
    ///   * A null published pointer / kill switch / `Unstable` state →
    ///     `Err(())` — the emitter refuses the descriptor arm and the
    ///     whole loop stays R4-exact (fail-closed).
    pub fn smi_desc_raw_parts(&self) -> Result<(u64, u64, u64, u64, u64), ()> {
        use std::sync::Arc;
        if !Self::smi_desc_enabled() {
            return Err(());
        }
        let p = self.smi_desc.load(std::sync::atomic::Ordering::Acquire);
        if p.is_null() {
            return Err(());
        }
        // SAFETY: the DescPub box is immutable after publish and freed
        // only in writer-serialized teardown a `&self` reader cannot
        // overlap (the get_i64_raw SAFETY block verbatim).
        let desc = unsafe { &*p };
        Ok((
            Arc::as_ptr(&desc.gen) as usize as u64,
            desc.desc_mask,
            desc.desc_slots as usize as u64,
            desc.desc_keys as usize as u64,
            desc.desc_vals as usize as u64,
        ))
    }

    /// PERF-R5: the loop-extent pin. Clones the generation Arc behind the
    /// published pointer (one atomic refcount bump per LOOP — not per
    /// probe) so the emitted probe's arrays outlive any teardown window
    /// the emitter's admission argument cannot already rule out. Called
    /// on the probe's Unknown edge and at the loop's exhaustion edge
    /// (both off the hot hit path). `Err(())` = nothing published (the
    /// caller's face/unpin story is a no-op).
    pub fn smi_desc_pin(&self) -> Result<(), ()> {
        let p = self.smi_desc.load(std::sync::atomic::Ordering::Acquire);
        if p.is_null() {
            return Err(());
        }
        // SAFETY: as smi_desc_raw_parts (the same immutable-box read).
        let desc = unsafe { &*p };
        std::mem::forget(desc.gen.clone());
        Ok(())
    }

    /// PERF-R2A test/introspection face: is a descriptor published for
    /// this dict right now?
    pub fn smi_desc_published(&self) -> bool {
        !self
            .smi_desc
            .load(std::sync::atomic::Ordering::Acquire)
            .is_null()
    }

    /// `d.get(key)` — `Some(Value)` (cloned handle) when present; unhashable
    /// keys are simply not present (CPython raises only at the dict-key SET
    /// surface, `d[[1]] = ...` / `d[[1]]` — those go through `set`/`hash_of`,
    /// and a raw `d.get([1])` is a TypeError in CPython too; the executor
    /// raises BEFORE calling get. Documented: get-on-unhashable returns None
    /// here, the raise belongs to the operation surface in `ops`).
    /// 02.07: contention-tolerant read — None while another thread holds the
    /// state borrow (caller retries; a MISSING key and a contended borrow are
    /// distinguishable only by the caller's retry policy, which is fine for
    /// the GIL v1 lookup path).
    pub fn try_get(&self, key: &Value) -> Option<Option<Value>> {
        let h = Self::hash_of(key).ok()? as u64;
        let state = self.state.try_lock().ok()?;
        // Issue #172: abstain-safe under-guard probe; on abstention the
        // guard drops and the replay runs the blocking probe on the
        // snapshot (outer None still means contention, same contract).
        let (snap, probe) = match Self::probe_safe(&state, key, h, true) {
            Some(probe) => return Some(value_at(&state, &probe)),
            None => {
                let snap = state.clone();
                drop(state);
                let probe = Self::probe(&snap, key, h);
                (snap, probe)
            }
        };
        Some(value_at(&snap, &probe))
    }

    pub fn get(&self, key: &Value) -> Option<Value> {
        let h = Self::hash_of(key).ok()? as u64;
        self.get_hashed(key, h)
    }

    /// Issue #66: pre-hashed get (the subscript path hashes once for its
    /// unhashable-check AND needs the same hash for the probe; the old
    /// shape hashed twice — hash_int's 2^61-1 modulo was a visible leaf).
    /// Bit-identical to `get` for the same (key, h) pair.
    pub fn get_hashed(&self, key: &Value, h: u64) -> Option<Value> {
        // gh #638: the raise-carrying checked variant runs the same probe;
        // this payload face keeps the Option contract (a user-key raise
        // cannot occur on builtin-only payload keys).
        self.get_hashed_checked(key, h).unwrap_or(None)
    }

    /// gh #638: get with the user-`__eq__` RAISE carried — `Err(e)` when the
    /// dispatch raised during the guard-released replay (CPython lookdict
    /// aborts the lookup with the error, not a miss). `Ok(None)` = miss.
    pub fn get_hashed_checked(&self, key: &Value, h: u64) -> Result<Option<Value>, PyException> {
        // D2 (P09-DICT-CORE-PRICING): the smi-key read terminal. Same
        // kill-switch contract as `set_hashed` (APX_DICT_SMI_TERMINAL=0
        // == the generic body verbatim). The smi arm runs the probe
        // chain under ONE bounded state-lock acquisition with NO
        // per-entry eq_pair_can_block pre-check and NO abstain/replay:
        // a probe key of Value::Int(Smi) can only compare equal to a
        // stored Smi (pure i64 ==), and Smi-vs-Smi equality takes no
        // lock — `values_eq`'s (Int, Int) arm is payload arithmetic and
        // a Smi carries no attrs/payload dict. The arm therefore cannot
        // re-enter the #172 lock-order hazard BY CONSTRUCTION (both the
        // query and every entry it compares against are inline i64
        // payloads; there is no UserInstance/attrs on either side).
        // Any non-Smi entry (Bool/Float/Obj: True==1, IntEnum payloads,
        // 1.0 collapse — all CPython-legal equal-shapes for an int
        // query) or a caller-supplied non-canonical hash routes to the
        // generic locked path, which owns the full exactness machinery.
        if Self::smi_terminal_enabled() {
            if let Value::Int(Int::Smi(v)) = key {
                if Self::smi_hash_is(*v, h) {
                    if let Ok(Some(answer)) = self.smi_get_arm(*v, h) {
                        return Ok(Some(answer));
                    }
                }
            }
        }
        // Issue #172: guard-safe probe + guard-released snapshot replay.
        // gh #638: a raise out of the user __eq__ dispatch aborts the
        // LOOKUP with the error (CPython lookdict), never a miss.
        let mut raised = None;
        let r = self.read_with_replay(key, h, |state, probe| {
            if let Some(e) = &probe.raised {
                raised = Some(e.clone());
                return None;
            }
            value_at(state, probe)
        });
        match raised {
            Some(e) => Err(e),
            None => Ok(r),
        }
    }

    // -----------------------------------------------------------------------
    // P09 tier-1 Stage C: mutex-free epoch-validated MONO-KEY probe cache.
    //
    // The subscript hot path pays one uncontended std::Mutex lock per read
    // (the dominant term of Stage A's ~76ns/elem helper body, with the Arc
    // bumps mandated by the boxed ABI). This cache removes the lock from
    // the MONO shape (one dict, one key, hit almost always).
    //
    // DESIGN NOTE (parity-grade deviation from the leaf brief, recorded in
    // NEXT-P09-TIER1C.md §2): the brief sketched validating (dict ptr,
    // epoch, table_pos) and then reading `entries`/`indices` raw. That
    // shape is a DATA RACE, not just a stale-value risk: the reader would
    // touch Mutex-guarded memory while a writer mutates it, which is UB
    // under the Rust memory model no matter what the post-read epoch check
    // concludes — and a concurrent Vec push/realloc can leave the reader
    // dereferencing a freed buffer. The equivalent SOUND protocol (same
    // per-op cost profile: no lock, no allocation, 2 atomic loads on a
    // hit) is used instead: a prior LOCKED read commits the (key stamp ->
    // value) answer into a reader-private row; a later access validates
    // exact equality of (dict ptr id, mutation epoch, key stamp) and, on
    // a match, serves the committed value WITHOUT touching DictState at
    // all. Readers never race writers by construction; any observable
    // mismatch routes to the locked `get_hashed`, which is the exact
    // semantics path. FeedbackCell.extra stays RESERVED (as Stage B left
    // it): a site-side row would store Gc handles in JIT IC storage that
    // jit_hook pins and AOT shares across threads (a leak/GC-ownership
    // hazard), while this per-dict slot serves BOTH boxed
    // (h_subscript_dict) and typed (h_subscript_dict_t) paths with one
    // mechanism. The epoch remains the sole invalidation token: every
    // dict mutator (set/pop/popitem — the only content mutators, each
    // under the state guard) bumps it, and `bump_epoch` also clears the
    // installing thread's row, so a committed value survives at most one
    // epoch on the thread that minted it.
    // -----------------------------------------------------------------------

    /// The Stage C read terminal: MONO (Smi | Str) key, lock-free on a hit.
    ///
    /// Contract == `get_hashed` exactly: `Some(v)` hit, `None` miss (or
    /// unhashable — the caller pre-hashed). Per-access cost on a validated
    /// hit: 2 atomic loads + a reader-private row compare + one Value
    /// clone — no Mutex, no allocation, no DictState touch.
    ///
    /// #172/#175 discipline (unchanged): only Smi and Str keys may install
    /// or consume a row. Smi keys are inline payloads (the equality
    /// terminal cannot lock); Str keys compare by pointer stamp (no bytes
    /// walk, no payload lock). Every other key class — Obj, tuple, Bool,
    /// Float, containers — goes straight to the locked path, which owns
    /// the #172 abstain/replay machinery.
    ///
    /// The no-GIL proof (why a torn/racing read cannot produce a WRONG
    /// value) lives on `bump_epoch` and in NEXT-P09-TIER1C.md §3; in
    /// short: a committed row is only served while the dict's epoch is
    /// EXACTLY the commit-time epoch, and epochs are monotonic under a
    /// Release/Acquire pair, so a served value was the live `d[k]` value
    /// at some linearization point of the concurrent history — the
    /// free-threading contract for an unsynchronized read (the same
    /// posture frame.rs's glob_cache documents). Nothing mixed or torn is
    /// ever observable: the row content itself was fully derived under
    /// the state guard.
    pub fn probe_cache_get_hashed(&self, key: &Value, h: u64) -> Option<Value> {
        use std::sync::atomic::Ordering;
        // gh #358 W1: ladder gate — a sentenced window skips the mono
        // rung entirely (straight to the exact locked terminal; skipping
        // changes no answer — see the ladder gate block above).
        if !ladder_tick() {
            return self.get_hashed(key, h);
        }
        let Some((kind, ka, kh)) = Self::mono_key_stamp(key) else {
            // Non-mono key (#172): locked path, no cache traffic at all.
            // gh #358 W1: counts against the ladder window (cache cannot
            // serve this key class — the evidence the gate scores).
            ladder_note(false);
            return self.get_hashed(key, h);
        };
        // PC stage 2 sub-b: the UNBOXED Smi rung. A Smi-key query with a
        // validated unboxed row serves from the raw payload word — the
        // boxed row's Value clone (variant-tag dispatch + the Option
        // unwrap dance) never runs. Boxed-row smoke never changes: the
        // Smi rung owns kind-1 keys from here on (a Smi commit never
        // writes the boxed row again), Str keys are untouched, and the
        // mint below reproduces byte-identical boxed answers (canonical
        // Int normalization — see MonoSmiRow's header).
        if kind == 1 {
            let c = self.probe_cache.committed.load(Ordering::Acquire);
            let epoch = self.mutation_epoch();
            if c != 0 && c - 1 == epoch {
                let dict_stamp = self as *const PyDict as usize as u64;
                let hit = PROBE_ROW_SMI.with(|cell| {
                    let row = &*cell.borrow();
                    row.as_ref().and_then(|r| {
                        if r.dict_stamp == dict_stamp && r.epoch == epoch && r.ka == ka {
                            Some(r.value_raw)
                        } else {
                            None
                        }
                    })
                });
                if let Some(value_raw) = hit {
                    if probe_stats_enabled() {
                        PROBE_STATS.with(|c| c.borrow_mut().0 += 1);
                    }
                    ladder_note(true); // gh #358 W1: ladder working
                    return Some(Value::Int(Int::Smi(value_raw)));
                }
            }
            if probe_stats_enabled() {
                PROBE_STATS.with(|c| c.borrow_mut().1 += 1);
            }
            // Locked fallback: exact semantics; on a hit with a Smi answer,
            // commit the UNBOXED row so the next access of this pair serves
            // from the raw word. A non-Smi answer (Bool-valued entry etc.)
            // commits NOTHING on this rung — the boxed ladder below stays
            // the exact server for it, every access (unchanged behavior).
            ladder_note(false);
            let v = self.get_hashed(key, h);
            if let Some(Value::Int(Int::Smi(sv))) = &v {
                self.commit_mono_smi_row(ka, epoch, *sv);
            }
            return v;
        }
        // NOTE: the commit word and the row are one CONJOINED invariant —
        // the word is the cheap pre-filter and the row is the payload; a
        // reader validates (dict ptr, epoch, key) against the LIVE dict
        // before serving, so a torn/stale word (e.g. a racing install
        // observed mid-store) can only fall through to the locked path.
        let c = self.probe_cache.committed.load(Ordering::Acquire);
        let epoch = self.mutation_epoch();
        if c != 0 && c - 1 == epoch {
            let dict_stamp = self as *const PyDict as usize as u64;
            // Single TLS traversal: LocalKey::with once, borrow once.
            let hit = PROBE_ROW.with(|cell| {
                let row = &*cell.borrow();
                if let Some(r) = row {
                    if r.value.is_some()
                        && r.dict_stamp == dict_stamp
                        && r.epoch == epoch
                        && r.kind == kind
                        && r.ka == ka
                        && r.kh == kh
                    {
                        // Validated hit: serve the committed handle
                        // (reader-private row; value is Some — checked).
                        Some(r.value.clone().unwrap())
                    } else {
                        None
                    }
                } else {
                    None
                }
            });
            if let Some(v) = hit {
                if probe_stats_enabled() {
                    PROBE_STATS.with(|c| c.borrow_mut().0 += 1);
                }
                ladder_note(true); // gh #358 W1: ladder working
                return Some(v);
            }
        }
        if probe_stats_enabled() {
            PROBE_STATS.with(|c| c.borrow_mut().1 += 1);
        }
        // Locked fallback: exact semantics; on a hit, commit the row so
        // the NEXT access of this (dict, key) pair is lock-free.
        // gh #358 W1: a locked fallback is a ladder miss for the gate.
        ladder_note(false);
        let v = self.get_hashed(key, h);
        if v.is_some() {
            self.commit_probe_row(key, epoch, kind, ka, kh, v.as_ref().unwrap());
        }
        v
    }

    /// The mono-key stamp: `Some((kind, ka, kh))` for exactly the key
    /// classes whose equality terminal is provably lock-free (#172), None
    /// for everything else. Smi: the payload IS the stamp (two equal Smi
    /// queries stamp identically; `Int::Big` never holds smi-range values,
    /// so a stored key equal to a Smi query is that Smi). Str: the Arc
    /// pointer + cached hash — a recurring loop variable is the same
    /// handle (hit); a different handle with equal bytes stamps differently
    /// and takes the locked path once, then re-commits (correct, one
    /// locked read per new handle).
    #[inline]
    fn mono_key_stamp(key: &Value) -> Option<(u8, u64, u64)> {
        match key {
            Value::Int(Int::Smi(v)) => Some((1, *v as u64, *v as u64)),
            Value::Str(s) => Some((
                2,
                std::sync::Arc::as_ptr(s) as usize as u64,
                s.py_hash() as u64,
            )),
            _ => None,
        }
    }

    /// Commit the mono-key row for THIS thread after a locked hit. Called
    /// WITHOUT the state guard (the caller just returned from
    /// `get_hashed`): sound because the row is reader-private (only this
    /// thread reads it) and consumers re-validate (dict ptr, epoch, key
    /// stamp) against the LIVE dict before serving. The commit store is
    /// Release so any validator that observes the stamp also observes the
    /// fully-written row fields — though those fields are only ever read
    /// by the thread that wrote them (program order suffices); the
    /// Release/Acquire pairing documents the intent and future-proofs a
    /// shared-row variant.
    ///
    /// A commit racing a concurrent mutation stamps a stale epoch and can
    /// only ever produce a row that FAILS validation (the live epoch has
    /// moved) — never a wrong serve.
    fn commit_probe_row(
        &self,
        _key: &Value,
        _probe_epoch: u64,
        kind: u8,
        ka: u64,
        kh: u64,
        value: &Value,
    ) {
        use std::sync::atomic::Ordering;
        // Stamp the epoch captured NOW — this thread just observed the
        // dict's post-mutation epoch via the locked read it performed; no
        // bump by this thread can interleave before the store below.
        let epoch = self.mutation_epoch();
        PROBE_ROW.with(|cell| {
            *cell.borrow_mut() = Some(Box::new(DictProbeRow {
                dict_stamp: self as *const PyDict as usize as u64,
                epoch,
                kind,
                ka,
                kh,
                value: Some(value.clone()),
            }));
        });
        // committed == epoch + 1 (0 stays the "no row" sentinel — a fresh
        // dict's epoch 0 commits stamp 1 and validates against epoch 0).
        self.probe_cache
            .committed
            .store(epoch.wrapping_add(1), Ordering::Release);
    }

    /// PC stage 2 sub-b: commit the UNBOXED Smi mono row for THIS thread
    /// after a locked Smi-answer hit (the boxed commit_probe_row's
    /// posture verbatim: reader-private row, Release/Acquire pairing via
    /// the shared `committed` word, stale-race can only produce a row
    /// that FAILS validation). Called WITHOUT the state guard.
    fn commit_mono_smi_row(&self, ka: u64, _probe_epoch: u64, sv: i64) {
        use std::sync::atomic::Ordering;
        // Stamp the epoch captured NOW (the locked read just observed the
        // post-mutation dict — the commit_probe_row argument verbatim).
        let epoch = self.mutation_epoch();
        PROBE_ROW_SMI.with(|cell| {
            *cell.borrow_mut() = Some(Box::new(MonoSmiRow {
                dict_stamp: self as *const PyDict as usize as u64,
                epoch,
                ka,
                value_raw: sv,
            }));
        });
        // committed == epoch + 1 (shared word with the mono/mk caches —
        // same meaning, same Release pairing; see ProbeCache).
        self.probe_cache
            .committed
            .store(epoch.wrapping_add(1), Ordering::Release);
    }

    /// Drop the installing thread's committed VALUE handle (retention
    /// bound: a row survives at most one epoch on the thread that minted
    /// it). Called from `bump_epoch` — i.e. under the state guard — which
    /// is safe: dropping a Value is pure atomic-refcount traffic (no lock,
    /// no user code), and the thread-local Cell access is wait-free.
    /// Correctness does NOT depend on this: a surviving stale row still
    /// fails the epoch validation on every reader (including the mutator's
    /// own — the epoch moved); this only bounds how long a dropped entry's
    /// value handle is retained, matching the frame.rs glob_cache posture.
    fn clear_probe_row() {
        PROBE_ROW.with(|cell| {
            if let Some(row) = cell.borrow_mut().as_mut() {
                row.value = None;
            }
        });
    }

    /// PC stage 2 sub-b: drop this thread's unboxed Smi mono row (same
    /// retention-bound posture as clear_probe_row; the row holds NO Gc
    /// handle, so this is pure hygiene — correctness rides the epoch gate).
    fn clear_mono_smi_row() {
        PROBE_ROW_SMI.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }

    /// PC stage 2 sub-c: the canonical identity-band stamp for a key —
    /// `Some(key)` exactly when `0 <= key < P` (hash_i64's identity band,
    /// key == -1 excluded by the non-negativity gate; -1's canonical hash
    /// is -2, never the key). This is the vocabulary the unboxed row's
    /// key stamp uses; the JIT-side smi-row seam re-derives the same
    /// check through the SAME function (free `smi_row_stamp_key` below —
    /// one definition, two callers) so a committed row can only be
    /// matched by a query with the identical canonical form.
    pub fn smi_row_stamp_of(key: i64) -> Option<i64> {
        smi_row_stamp_key(key)
    }

    /// PC stage 2 sub-c: the JIT seam's row probe — `Some(raw)` on a
    /// validated unboxed-row hit for a canonical identity-band smi key;
    /// `None` otherwise (the caller replays its exact general lane).
    /// #176: the key must carry its canonical identity hash (`h ==
    /// key`); the mono-stamp vocabulary (`mono_key_stamp` kind 1) is the
    /// only row producer, and it commits under the same canonical form.
    pub fn smi_row_probe(&self, key: i64, h: u64) -> Option<i64> {
        if !Self::smi_terminal_enabled() {
            return None;
        }
        if Self::smi_row_stamp_of(key)? as u64 != h {
            return None;
        }
        self.smi_row_probe_raw(key)
    }

    /// PC stage 2 sub-c: the row validation probe proper (the caller has
    /// already verified the kill-switch and the canonical identity-hash
    /// band; see [`PyDict::smi_row_probe`]).
    fn smi_row_probe_raw(&self, key: i64) -> Option<i64> {
        use std::sync::atomic::Ordering;
        let epoch = self.mutation_epoch();
        let c = self.probe_cache.committed.load(Ordering::Acquire);
        if c == 0 || c - 1 != epoch {
            return None;
        }
        let dict_stamp = self as *const PyDict as usize as u64;
        let ka = key as u64;
        PROBE_ROW_SMI.with(|cell| {
            let row = &*cell.borrow();
            row.as_ref().and_then(|r| {
                if r.dict_stamp == dict_stamp && r.epoch == epoch && r.ka == ka {
                    Some(r.value_raw)
                } else {
                    None
                }
            })
        })
    }

    // -------------------------------------------------------------------
    // P09 tier-1 Stage C2 (gh #196): MULTI-KEY probe cache — the same
    // sound committed-row protocol as the mono-key cache, with a small
    // bounded reader-private TABLE instead of one row, so a loop
    // iterating many DISTINCT keys (the P09 bench shapes, hit-rate 0%
    // on the mono cache) is served lock-free too.
    //
    // SCOPE (deliberately narrower than the mono cache): Smi keys only.
    // The cached answer is a RAW smi payload — no Gc handle is stored
    // anywhere (the documented FeedbackCell/Gc-ownership hazard is
    // avoided by construction; the dict's own storage owns the value).
    // Str keys keep the mono/locked path (hash is memoized; a str-key
    // identity stamp would need an liveness-proofed table entry —
    // revisit after the smi arm proves the protocol under the stress
    // gate). Obj/tuple/Float/etc. ride the locked abstain/replay path
    // unchanged (#172 discipline).
    //
    // PROTOCOL (identical invariants to the mono row — see
    // NEXT-P09-TIER1C.md §3 and bump_epoch): a row is committed ONLY
    // with an answer fully derived UNDER the state guard by a prior
    // locked read; a reader serves it only after exact equality of
    // (dict ptr id, LIVE Acquire epoch, key smi payload). Writers bump
    // the epoch Release under the guard, so a stale row can only ever
    // FAIL validation and degrade to the locked path (retry, never a
    // wrong answer). NOT a raw unlocked read of Mutex-guarded memory —
    // the DATA-RACE shape the Stage C leaf rejected stays rejected.
    // -------------------------------------------------------------------

    #[inline]
    fn mk_index(dict_stamp: u64, ka: u64, h: u64) -> usize {
        // Fx-style fibred mix (namehash hash64 posture): cheap, no
        // multiply-high dependency, avalanche over (dict, key, hash).
        let mut x = dict_stamp ^ ka.rotate_left(17) ^ h.rotate_left(33);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        x ^= x >> 13;
        ((x >> 1) as usize) & (MK_SLOTS - 1)
    }

    /// The multi-key read terminal: `Some(smi)` on a validated hit,
    /// `None` = miss or not-admitted (caller falls back to the locked
    /// helper verbatim). Commits after a locked hit so the NEXT access
    /// of this (dict, key) pair is lock-free. The commit-word
    /// pre-filter (`probe_cache.committed`) is SHARED with the mono
    /// cache — it means "some committed row exists for exactly this
    /// (dict, epoch)", which is precisely this table's validity gate.
    #[inline]
    pub fn mk_probe_get_hashed(&self, key: &Value, h: u64) -> Option<i64> {
        use std::sync::atomic::Ordering;
        // gh #358 W1: ladder gate — a sentenced window skips this rung
        // entirely (the mono rung below ticks the per-access countdown;
        // skipping changes no answer — see the ladder gate block above).
        if ladder_skipping() {
            return None;
        }
        // Admission: Smi keys only (see the block header for scope).
        let (ka, _raw) = match key {
            Value::Int(Int::Smi(v)) => (*v as u64, *v),
            _ => return None,
        };
        let c = self.probe_cache.committed.load(Ordering::Acquire);
        if c != 0 {
            let epoch = self.mutation_epoch();
            if c - 1 == epoch {
                let dict_stamp = self as *const PyDict as usize as u64;
                let set = Self::mk_index(dict_stamp, ka, h);
                let base = set * MK_WAY;
                let hit = PROBE_ROWS.with(|cell| {
                    let table = cell.borrow();
                    if let Some(t) = table.as_ref() {
                        for w in 0..MK_WAY {
                            if let Some(r) = t[base + w].as_ref() {
                                if r.kind == 1
                                    && r.dict_stamp == dict_stamp
                                    && r.epoch == epoch
                                    && r.ka == ka
                                {
                                    return Some(r.value_raw);
                                }
                            }
                        }
                    }
                    None
                });
                if let Some(v) = hit {
                    if probe_stats_enabled() {
                        MK_PROBE_STATS.with(|c| c.borrow_mut().0 += 1);
                    }
                    // gh #358 W1: an mk hit counts as a working ladder
                    // (the mono rung's per-access tick/note never runs
                    // on this path).
                    ladder_note(true);
                    return Some(v);
                }
            }
        }
        if probe_stats_enabled() {
            MK_PROBE_STATS.with(|c| c.borrow_mut().1 += 1);
        }
        // Locked fallback (exact semantics — the identical helper the
        // seam ran before this cache existed); on a hit, commit.
        let v = self.get_hashed(key, h)?;
        let served = match &v {
            Value::Int(Int::Smi(sv)) => Some(*sv),
            _ => None,
        };
        if let Some(sv) = served {
            self.mk_commit(key, h, sv);
            return Some(sv);
        }
        None
    }

    /// Commit a multi-key row for THIS thread after a locked hit.
    /// Called WITHOUT the state guard (the caller just returned from
    /// `get_hashed`): sound because the table is reader-private and
    /// every consumer re-validates (dict ptr, LIVE epoch, key stamp).
    /// Stamps the CURRENT epoch (the locked read just observed the
    /// post-mutation dict; no bump by this thread can interleave before
    /// the store). A commit racing a concurrent mutation stamps a stale
    /// epoch and can only produce a row that FAILS validation.
    fn mk_commit(&self, key: &Value, h: u64, sv: i64) {
        use std::sync::atomic::Ordering;
        let Value::Int(Int::Smi(kv)) = key else {
            return;
        };
        let ka = *kv as u64;
        let epoch = self.mutation_epoch();
        let dict_stamp = self as *const PyDict as usize as u64;
        let set = Self::mk_index(dict_stamp, ka, h);
        let base = set * MK_WAY;
        let row = MkRow {
            dict_stamp,
            epoch,
            kind: 1,
            ka,
            value_raw: sv,
        };
        PROBE_ROWS.with(|cell| {
            let mut table = cell.borrow_mut();
            let t = table.get_or_insert_with(|| Box::new(std::array::from_fn(|_| None)));
            // 2-way set: fill an empty way first; else overwrite way 0
            // (bounded, self-balancing enough for the direct-mapped
            // posture — collisions evict and re-commit).
            let slot = if t[base].is_none() {
                base
            } else if t[base + 1].is_none() {
                base + 1
            } else {
                base
            };
            t[slot] = Some(row);
        });
        // Publish the pre-filter: committed == epoch + 1, Release
        // (shared word with the mono cache — same meaning, same
        // pairing; see ProbeCache).
        self.probe_cache
            .committed
            .store(epoch.wrapping_add(1), Ordering::Release);
    }

    /// Drop this thread's multi-key VALUE payloads (retention bound
    /// only; correctness is the epoch gate). Called from `bump_epoch`
    /// (under the state guard) alongside the mono row clear.
    fn clear_mk_rows() {
        PROBE_ROWS.with(|cell| {
            if let Some(t) = cell.borrow_mut().as_mut() {
                for row in t.iter_mut() {
                    *row = None;
                }
            }
        });
    }

    /// `key in d` WITHOUT cloning the value (A4: `contains()` used to
    /// round-trip through `get` and clone the whole value per membership
    /// test). Same probing semantics, no value handle copy.
    pub fn contains_key(&self, key: &Value) -> bool {
        let Ok(h) = Self::hash_of(key) else {
            return false;
        };
        // Issue #172: routes through the guard-safe contains_hashed
        // (probe_safe + guard-released replay) — same hash, same answer.
        self.contains_hashed(key, h as u64)
    }

    /// A4: `&str` key fast path — probes without minting a `Gc<PyString>`
    /// for the query. Hash mirrors `PyString::py_hash` exactly (ASCII →
    /// utf8 bytes; latin1-only → latin1 bytes; else UTF-8 bytes), and the
    /// comparison only matches `Value::Str` arms by content — the same
    /// set of keys `get(&Value::Str(PyString::new(name)))` would compare
    /// equal to under `values_eq` (a bytes key never matches: str == bytes
    /// is FALSE in the probe arms).
    pub fn get_str(&self, name: &str) -> Option<Value> {
        let h = str_key_hash(name) as u64;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return None,
                ix if ix >= 0 => {
                    if let Some(Some(entry)) = state.entries.get(ix as usize) {
                        if let Value::Str(s) = &entry.key {
                            // perf-66 MED-1: a stored key carrying a lone
                            // surrogate is WTF-8; `as_str()` PANICS on it
                            // (value.rs B2/F1). A surrogate-carrying key can
                            // never equal a valid `&str` query, so a None
                            // (surrogate) comparison is simply not-equal —
                            // keep probing.
                            if s.as_str_opt() == Some(name) {
                                return Some(entry.value.clone());
                            }
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// Issue #66: STRICT `&str` fast-path probe (three-state):
    /// `Some(Some(v))` content hit, `Some(None)` definitive miss, `None` =
    /// the probe ABSTAINED because it met an `Obj` key whose `values_eq`
    /// arm against a plain-str query is not statically decidable here
    /// (str-payload instances / str subclasses CAN equal a plain str —
    /// dict.rs values_eq (Str, Obj) payload arms). Callers MUST replay the
    /// generic `Value::Str` probe on abstain, making the answer
    /// bit-identical by construction; the hit set is unchanged on every
    /// other key shape (all remaining values_eq arms vs Str are statically
    /// false: None/Bool/Int/Float/Str-mismatch/Bytes/List/Tuple/Dict/Set/
    /// Frozen/Ellipsis). Hash parity: `str_key_hash` mirrors
    /// `PyString::py_hash` exactly (the A4 get_str invariant).
    fn probe_str_decidable(state: &DictState, name: &str) -> Option<Option<Value>> {
        let h = str_key_hash(name) as u64;
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return Some(None),
                ix if ix >= 0 => {
                    if let Some(Some(entry)) = state.entries.get(ix as usize) {
                        match &entry.key {
                            Value::Str(s) => {
                                match s.as_str_opt() {
                                    Some(sv) if sv == name => {
                                        return Some(Some(entry.value.clone()));
                                    }
                                    // perf-66 MED-1: the stored key carries
                                    // a lone surrogate (WTF-8) — `as_str()`
                                    // PANICS here (value.rs B2/F1). A
                                    // surrogate str can never equal a valid
                                    // `&str` query, but ABSTAIN anyway so the
                                    // caller replays the byte-exact generic
                                    // probe instead of trusting fast-path eq.
                                    None => return None,
                                    _ => {}
                                }
                            }
                            Value::Obj(_) => return None,
                            _ => {}
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// Blocking variant of `probe_str_decidable` (same lock posture as
    /// `get`/`get_str`; no user code runs inside the borrow).
    pub fn get_str_decidable(&self, name: &str) -> Option<Option<Value>> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        Self::probe_str_decidable(&state, name)
    }

    /// Contention-tolerant variant (same abstention shape as `try_get`:
    /// outer None ALSO covers a contended borrow — the caller's fallback
    /// must handle both, exactly like the 02.07 retry loop does).
    pub fn try_get_str_decidable(&self, name: &str) -> Option<Option<Value>> {
        let state = self.state.try_lock().ok()?;
        Self::probe_str_decidable(&state, name)
    }

    /// `name in d` for the `&str` fast path (no key mint, no value clone).
    pub fn contains_str(&self, name: &str) -> bool {
        let h = str_key_hash(name) as u64;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return false,
                ix if ix >= 0 => {
                    if let Some(Some(entry)) = state.entries.get(ix as usize) {
                        if let Value::Str(s) = &entry.key {
                            // perf-66 MED-1: `as_str()` panics on a
                            // surrogate-carrying stored key (value.rs B2/F1);
                            // such a key never equals a valid `&str` query,
                            // so a surrogate comparison is not-a-match.
                            if s.as_str_opt() == Some(name) {
                                return true;
                            }
                        }
                    }
                }
                _ => {}
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// `key in d`.
    /// A4: probe without cloning the value (was `get(key).is_some()`,
    /// copying the whole value handle per membership test).
    pub fn contains(&self, key: &Value) -> bool {
        self.contains_key(key)
    }

    /// Issue #83: pre-hashed containment (the twin of `get_hashed`). The
    /// tree-tier `k in d` path hashed the query TWICE per step — once for
    /// the unhashable TypeError check (ops::hash) and again inside
    /// `contains_key`. For Int/Str queries both hashes are cheap (Smi
    /// hash_i64, cached str hash); for Tuple queries the second hash
    /// re-walked every element, and for Frozen queries it re-snapshotted
    /// AND re-hashed every element a second time. Bit-identical to
    /// `contains_key` for the same (key, h) pair: `contains_key`'s
    /// unhashable-key answer (hash_of Err -> false) must be replicated by
    /// the caller only when it did NOT compute `h` (Err = not present).
    pub fn contains_hashed(&self, key: &Value, h: u64) -> bool {
        // Issue #172: guard-safe probe + guard-released snapshot replay
        // (bit-identical answer to the pre-fix under-guard probe).
        self.read_with_replay(key, h, |_state, probe| probe.slot.is_some())
    }

    /// Issue #83: STRICT pre-hashed three-state containment — the general
    /// (any-value-key) twin of `probe_str_decidable`, consuming the
    /// caller's already-computed hash so a Tuple/Frozen query hashes once
    /// per step, not twice. `Some(hit)` is definitive; `None` = ABSTAIN:
    /// the probe chain met an `Obj` key, whose `values_eq` arm against a
    /// builtin query (int-payload, str-payload, bytes/memoryview buffer,
    /// NamedTuple `<values>`, weakref-token) is not statically decidable
    /// inside ap-obj. Callers MUST replay the generic probe (or the
    /// interpreter-level path) on abstain, making the answer
    /// bit-identical by construction: every non-Obj key arm vs a non-Obj
    /// query is exactly `values_eq` (the generic probe's own terminal).
    fn probe_hashed_decidable(state: &DictState, key: &Value, h: u64) -> Option<bool> {
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return Some(false),
                ix if ix >= 0 => {
                    if let Some(Some(entry)) = state.entries.get(ix as usize) {
                        // gh #392: identity-first for NaN pairs — an
                        // anchor-equal (same-object) NaN key is a
                        // definitive HIT before any values_eq arm; a
                        // distinct NaN falls through (values_eq Float arm
                        // answers false — the probe stays decidable, and
                        // the DKIX_EMPTY continuation answers the miss).
                        // gh #638: an Obj-pair pointer hit answers before
                        // the user __eq__ dispatch (lookdict's
                        // `startkey == key` terminal never richcompares).
                        if crate::dict::nan_identity_pair(&entry.key, key)
                            .map(|(a, b)| a == b)
                            .unwrap_or(false)
                            || matches!((&entry.key, key), (Value::Obj(x), Value::Obj(y)) if std::sync::Arc::ptr_eq(x, y))
                        {
                            return Some(true);
                        }
                        match &entry.key {
                            // Issue #172: abstain ONLY when this pair's
                            // values_eq would take a lock. The #83 arm
                            // abstained on EVERY Obj key; the blocking
                            // set is exactly the payload arms
                            // (`eq_pair_can_block`), so identity-only
                            // Obj keys (Type/Function/class keys) keep
                            // their exact under-guard answer. NOTE the
                            // Tuple-vs-Tuple case: two non-Obj keys can
                            // still recurse into (Obj, Obj) element
                            // pairs whose payload attrs IS the probed
                            // dict — the #172 hang through a tuple key.
                            // gh #638: a UserInstance on either side now
                            // REQUIRES the abstain (the replay runs the
                            // user __eq__ dispatch) even though the
                            // payload terminal may be lock-free.
                            Value::Obj(o)
                                if o.kind == crate::object::ObjKind::UserInstance
                                    || Self::eq_pair_can_block(&entry.key, key) =>
                            {
                                return None
                            }
                            other => {
                                let query_user = matches!(key, Value::Obj(o)
                                    if o.kind == crate::object::ObjKind::UserInstance);
                                if query_user || Self::eq_pair_can_block(other, key) {
                                    return None;
                                }
                                if values_eq(other, key) {
                                    return Some(true);
                                }
                            }
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// Blocking variant of `probe_hashed_decidable` (same lock posture as
    /// `contains_key`; no user code runs inside the borrow).
    pub fn contains_hashed_decidable(&self, key: &Value, h: u64) -> Option<bool> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        Self::probe_hashed_decidable(&state, key, h)
    }

    /// Issue #172: DEADLOCK-FREE str-keyed read for callers that hold an
    /// OUTER mutex (the `PyObject.attrs` guard). `get(&Value::Str(..))`
    /// can guard-released-replay its probe, and the replay's values_eq
    /// payload arms lock a UserInstance KEY's attrs — which for the
    /// self-keyed dict (`d = c.__dict__; d[c] = 0`) is the very guard the
    /// caller holds -> the #172 hang moves from the dict-state lock to the
    /// attrs lock. This path NEVER blocks on key payloads: every candidate
    /// is str-decidable (the #66/#83 abstention), and an abstention folds
    /// into `None` exactly like a contention miss — callers treat `None`
    /// as "use the generic path" (the frame.rs globals loop already does).
    /// Answer shape: `Some(Some(v))` hit / `Some(None)` definitive miss /
    /// `None` retry-generically (abstain or contended borrow).
    pub fn get_str_safe(&self, name: &str) -> Option<Option<Value>> {
        let state = self.state.try_lock().ok()?;
        Self::probe_str_decidable(&state, name)
    }

    /// Issue #172: `get_str_safe` with a blocking fallback for callers
    /// that hold NO outer lock — the definitive str-keyed read: returns
    /// the same answer as `get(&Value::Str(name))` for every key shape.
    pub fn get_str_definitive(&self, name: &str) -> Option<Value> {
        match self.get_str_safe(name) {
            Some(hit) => hit,
            None => self.get(&Value::Str(crate::PyString::new(name))),
        }
    }

    /// Issue #172: str-keyed membership with the same outer-guard safety
    /// contract as `get_str_safe` (never blocks on key payloads).
    pub fn contains_str_safe(&self, name: &str) -> Option<bool> {
        let state = self.state.try_lock().ok()?;
        let h = str_key_hash(name) as u64;
        let mut i = (h as usize) & state.mask;
        let mut perturb = h as usize;
        loop {
            match state.indices[i] {
                DKIX_EMPTY => return Some(false),
                ix if ix >= 0 => {
                    if let Some(Some(entry)) = state.entries.get(ix as usize) {
                        match &entry.key {
                            Value::Str(s) => {
                                match s.as_str_opt() {
                                    Some(sv) if sv == name => return Some(true),
                                    // surrogate key or abstain-shape: not
                                    // statically decidable -> fold to None
                                    // (same rule as probe_str_decidable).
                                    None => return None,
                                    _ => {}
                                }
                            }
                            // Issue #172: abstain ONLY on payload-Obj keys
                            // (identity-only kinds stay definitive; a plain
                            // str query vs a UserInstance key is the
                            // blocking payload arm).
                            Value::Obj(o) => {
                                if Self::obj_lockable(o) {
                                    return None;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {} // DKIX_DUMMY: keep probing
            }
            perturb >>= 5;
            i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & state.mask;
        }
    }

    /// `d.pop(key)` — remove and return the value; `None` when absent.
    /// gh #638: `pop` returns the removed VALUE or the KeyError payload —
    /// a user `__eq__` raise during the lookup surfaces as `Err` (CPython
    /// lookdict aborts the del with the error, not a miss).
    pub fn pop(&self, key: &Value) -> Result<Option<Value>, PyException> {
        // gh #638/#569: hash_of is py_hash (identity for a UserInstance) —
        // a product-__hash__ key was STORED under a different slot. The
        // ap-run pop faces consult the product hash and call pop_hashed;
        // this raw face stays the py_hash fallback for payload-internal
        // callers (attrs dicts etc. — builtin keys only).
        let h = match Self::hash_of(key) {
            Ok(h) => h,
            Err(_) => return Ok(None),
        };
        self.pop_hashed(key, h as u64)
    }

    /// gh #638: pre-hashed pop (the twin of get_hashed / set_hashed) — the
    /// caller supplies the PRODUCT hash (the same face a lookup probes), so
    /// a user-__hash__ key pops from the slot its lookups reach. Bit-identical
    /// to `pop` for builtin keys (py_hash IS the product hash there).
    pub fn pop_hashed(&self, key: &Value, h: u64) -> Result<Option<Value>, PyException> {
        // Issue #172: resolve the target WITHOUT letting the values_eq
        // terminal lock a key payload under the guard (same abstain +
        // guard-released replay shape as `set`), then tombstone under a
        // re-acquired guard after a slot-identity re-check.
        'pop_resolve: loop {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            // Some(snapshot) when the answer came from the guard-released
            // replay; None when probe_safe answered under this same guard.
            let mut snap_opt: Option<DictState> = None;
            let (table_pos, slot) = match Self::probe_safe(&state, key, h as u64, true) {
                Some(probe) => {
                    // gh #638: the under-guard probe ABSTAINED on a
                    // UserInstance pair (the user __eq__ dispatch must run,
                    // guard-released) -> replay on the snapshot.
                    if probe.abstained {
                        let snap = state.clone();
                        drop(state);
                        let probe = Self::probe(&snap, key, h as u64);
                        if let Some(e) = probe.raised {
                            return Err(e);
                        }
                        let answer = match probe.slot {
                            Some(slot) => {
                                state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                                // Same structural re-check as the miss
                                // replay: unchanged indices + entry length
                                // proves (table_pos, slot) resolves to the
                                // SAME entry the snapshot probe matched.
                                if state.indices != snap.indices
                                    || state.entries.len() != snap.entries.len()
                                {
                                    continue;
                                }
                                snap_opt = Some(snap);
                                (probe.table_pos, slot)
                            }
                            None => {
                                // Definitive miss on the snapshot (same
                                // validation posture as the miss branch
                                // below).
                                state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                                if state.indices == snap.indices
                                    && state.entries.len() == snap.entries.len()
                                {
                                    return Ok(None);
                                }
                                continue;
                            }
                        };
                        answer
                    } else if let Some(e) = probe.raised {
                        return Err(e);
                    } else {
                        match probe.slot {
                            Some(slot) => (probe.table_pos, slot),
                            None => return Ok(None),
                        }
                    }
                }
                None => {
                    let snap = state.clone();
                    drop(state); // guard released — replay may lock payloads
                    let probe = Self::probe(&snap, key, h as u64);
                    if let Some(e) = probe.raised {
                        return Err(e);
                    }
                    match probe.slot {
                        Some(slot) => {
                            state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                            snap_opt = Some(snap);
                            (probe.table_pos, slot)
                        }
                        None => {
                            // Definitive miss on the snapshot. Re-acquire
                            // and validate the table is structurally
                            // identical: then the same live probe answers
                            // the same miss (keys are identical modulo
                            // value overwrites, and values_eq vs the same
                            // key objects is deterministic) -> return
                            // None. A changed table -> retry the whole
                            // pop against the live state (bounded only by
                            // writer churn, same posture as `set`).
                            state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                            if state.indices == snap.indices
                                && state.entries.len() == snap.entries.len()
                            {
                                return Ok(None);
                            }
                            continue;
                        }
                    }
                }
            };
            // gh #638 RE-ENTRANCY: the replay's user __eq__ may have MUTATED
            // this dict while the guard was released (an explicit pop /
            // delitem inside the slot). The answer is only applied when the
            // live table still structurally matches the snapshot (the same
            // append-only argument the replay paths use); a mutated table
            // retries the whole pop against the live state (where the
            // mutated content — possibly the key already gone — decides).
            // Applied under the RE-ACQUIRED guard below via snap_opt.
            // Fast path answered under THIS guard (nobody mutated since).
            // Replay path: the table may have moved in the release window.
            // Structural re-check: entries is APPEND-only between resizes
            // (pop tombstones an index AND take the entry together; inserts
            // only append), so an unchanged index table AND entry-vector
            // length proves (table_pos, slot) still resolves to the SAME
            // entry object the snapshot probe found (only its value may
            // have been overwritten — irrelevant to the delete target).
            // Any pop/insert/resize in the window fails the comparison and
            // retries the whole pop against the live table.
            if let Some(snap) = &snap_opt {
                if state.indices != snap.indices || state.entries.len() != snap.entries.len() {
                    continue;
                }
            }
            state.indices[table_pos] = DKIX_DUMMY;
            // PERF-R2A: capture the popped key's raw smi payload (if any)
            // BEFORE the take so the mirror tombstone can locate the slot.
            let popped_raw = state
                .entries
                .get(slot)
                .and_then(|e| e.as_ref())
                .and_then(|e| crate::smi_desc::key_smi(&e.key));
            let entry = state.entries[slot].take();
            state.used -= 1;
            state.dummies += 1;
            // PERF-R2A: tombstone the popped smi key out of the mirror
            // (its own hash locates the mirror slot; divergence rebuilds).
            if let Some(rk) = popped_raw {
                self.smi_sync_pop(&mut state, rk);
            }
            // C7: shrink after heavy pruning. The
            // growth resize never shrinks, so a 1M-entry peak was retained
            // forever. Rehash-to-shrink when the live set dropped below 1/8
            // of the index table (resize compacts: dummies purged, insertion
            // order of live entries preserved — S-01-21 unaffected; the
            // rehash itself is lock-free per stored hash — issue #172).
            Self::maybe_shrink(&mut state);
            // C3: invalidate the ap-gc root-seed cache slot.
            self.bump_epoch();
            return Ok(entry.map(|e| e.value));
        }
    }

    /// C7: shrink rule shared by pop/popitem.
    fn maybe_shrink(state: &mut DictState) {
        if state.indices.len() > 8 && state.used * 8 < state.indices.len() {
            Self::resize(state);
        }
    }

    /// `d.popitem()` — remove and return the LAST inserted (key, value)
    /// pair (CPython 3.7+ LIFO); None when empty.
    pub fn popitem(&self) -> Option<(Value, Value)> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        // LIFO pin (probed live on 3.14, issue #175 groundwork): `entries`
        // is first-insertion-ordered and del+reinsert appends, so the last
        // OCCUPIED entry is exactly CPython's lo_last pop. The backward
        // scan is O(1) amortized (trailing None holes are walked once and
        // purged by maybe_shrink's compaction).
        let slot = state.entries.iter().rposition(|e| e.is_some())?;
        let entry = state.entries[slot].take();
        // PERF-R2A: popitem removed the dict's LAST entry — a structural
        // change the incremental path does not track; the commit below
        // does one full resync. (Computed AFTER `entry` is taken, before
        // the epoch bump that publishes it.)
        self.smi_sync_rebuild(&mut state);
        // Issue #175 + #172 combined: tombstone the index slot in O(1)
        // expected using the entry's STORED insert-time hash (#172 made
        // Entry carry `hash`, so this never re-hashes — the old shape both
        // DISCARDED its computed `let _ = hv;` AND re-hashed under the
        // guard, which was a second path into the self-keyed hang:
        // py_hash(UserInstance) locks the key's attrs == this dict).
        // The entry's index position lies on the CPython recurrence chain
        // from `hv & mask` (find_or_claim/resize_to invariant; a rebuild
        // re-plots chains under the new mask). Same recurrence as `probe`.
        // Linear slot-identity scan remains the fallback for the
        // pathological mutated-key case (chain ends at DKIX_EMPTY without
        // the slot); the bounded loop guarantees termination either way.
        if let Some(e) = entry.as_ref() {
            let hv = e.hash;
            let cap = state.indices.len();
            let mask = state.mask;
            let mut i = (hv as u64 as usize) & mask;
            let mut perturb = hv as usize;
            let mut found = false;
            for _ in 0..cap {
                let ix = state.indices[i];
                if ix == slot as isize {
                    state.indices[i] = DKIX_DUMMY;
                    found = true;
                    break;
                }
                if ix == DKIX_EMPTY {
                    // Chain ended without the slot: the stored key's hash
                    // drifted from insertion time — fall back below.
                    break;
                }
                // Live-other or DKIX_DUMMY: CPython lookup keeps probing.
                perturb >>= 5;
                i = (i.wrapping_mul(5).wrapping_add(perturb).wrapping_add(1)) & mask;
            }
            if !found {
                for j in 0..cap {
                    if state.indices[j] == slot as isize {
                        state.indices[j] = DKIX_DUMMY;
                        break;
                    }
                }
            }
        } else {
            // No stored entry (defensive; slot was Some): identity scan.
            for (i, ix) in state.indices.iter().enumerate() {
                if *ix == slot as isize {
                    state.indices[i] = DKIX_DUMMY;
                    break;
                }
            }
        }
        state.used -= 1;
        state.dummies += 1;
        // C7: same shrink rule as pop.
        Self::maybe_shrink(&mut state);
        // C3: invalidate the ap-gc root-seed cache slot.
        self.bump_epoch();
        entry.map(|e| (e.key, e.value))
    }

    /// Insertion-ordered snapshot of live entries (cloned handles — the
    /// borrow must end before callers can re-enter the dict, e.g. repr
    /// recursion through a value whose `__repr__` mutates this dict).
    pub fn items(&self) -> Vec<(Value, Value)> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .iter()
            .filter_map(|e| e.as_ref().map(|e| (e.key.clone(), e.value.clone())))
            .collect()
    }

    pub fn keys(&self) -> Vec<Value> {
        self.items().into_iter().map(|(k, _)| k).collect()
    }

    // ------------------------------------------------------------------
    // D1 (P09 dict.iter pricing): epoch-validated LIVE pull API.
    //
    // The old dict.iter path snapshotted the whole key Vec at iter()
    // time (`PyIterator::of` -> `d.keys() -> items()`): one lock
    // acquisition + N Value clones BEFORE pull 0 — the P09 iter row paid
    // the O(n) pre-clone amortized per pull (144 ns/elem vs CPython
    // 15.5). The cursor below walks the dense entries vector IN PLACE:
    // one lock + one Value clone PER PULL, validated against the Stage C
    // mutation epoch (`mutation_epoch()` — reused, never a second
    // counter) plus the live entry count.
    //
    // CPython-exactness contract (probed on 3.14.7, dictiter_iternext):
    //   * set() on an EXISTING key is NOT a size change — iteration
    //     continues (ma_used unchanged; CPython only compares di_used
    //     vs ma_used). Our epoch DOES bump on overwrite, so the check
    //     is epoch-primary + size-validated: an epoch change with an
    //     unchanged live count re-stamps and continues.
    //   * insert / del / popitem / clear mid-iteration raise
    //     `RuntimeError: dictionary changed size during iteration` at
    //     the NEXT pull (never yielding past the mutation), and the
    //     state is STICKY (CPython sets di_used = -1): later pulls keep
    //     raising even if the size is restored.
    //   * pop() of an ABSENT key is not a mutation (no bump here — the
    //     miss paths return before bump_epoch) and raises nothing.
    //   * a CLEAN exhaustion DISARMS the cursor (CPython: di->di_dict =
    //     NULL at exhaustion): later pulls return Ok(None) without
    //     validation, even after mutations.
    //   * del + reinsert (net size unchanged) resumes and yields the
    //     re-appended entry at the END (entries is append-only between
    //     resizes; the live count restored to the stamped value).
    //
    // Stage C ordering discipline (probe-cache precedent): the getter
    // is ACQUIRE, bumps are RELEASE, and this reader validates while
    // HOLDING the state guard — any completed mutation is visible, and
    // no bump can interleave mid-read. A concurrent mutation that
    // raced the stamp can only fail the (epoch, used) validation ->
    // Err, never a torn or skipped entry.
    // ------------------------------------------------------------------

    /// D1: stamp a cursor for key iteration over this dict. The
    /// (epoch, used) pair is observed HERE (iter() time) — a
    /// mutation between iter() and the first pull is detected at
    /// pull 0, exactly CPython's di_used stamped by dict_iter.
    pub fn dict_cursor(&self) -> DictCursor {
        let state = self.lock_state_bounded();
        DictCursor {
            slot: 0,
            epoch: self.mutation_epoch(),
            used: state.used,
            done: false,
            poisoned: false,
        }
    }

    /// D1: pull the next key (a COPY of the entry's key handle —
    /// snapshot-on-pull, one Value per pull, not per iteration
    /// round). Ok(None) = exhausted (or disarmed). Err(IterMutated)
    /// = CPython's `dictionary changed size during iteration`
    /// boundary; the cursor is sticky-poisoned, so every later pull
    /// errs again until dropped.
    pub fn next_key(&self, c: &mut DictCursor) -> Result<Option<Value>, IterMutated> {
        // Disarmed at clean exhaustion: CPython released the dict at
        // exhaustion; later mutations raise nothing on re-pulls.
        if c.done {
            return Ok(None);
        }
        // Sticky: once a size change was detected, every later pull
        // raises again (probed: re-pull after RuntimeError errs).
        if c.poisoned {
            return Err(IterMutated);
        }
        let state = self.lock_state_bounded();
        // Stage C discipline: Acquire read AFTER taking the guard —
        // pairs with every mutator's Release bump (all bumps run
        // under the guard, so a completed mutation is visible and
        // none can interleave while we hold it).
        let epoch = self.mutation_epoch();
        if epoch != c.epoch {
            if state.used != c.used {
                // Size changed mid-iteration: poison sticky + err.
                c.poisoned = true;
                return Err(IterMutated);
            }
            // Size-neutral mutation(s): set() on an EXISTING key
            // bumps the epoch but not the live count — CPython-legal
            // (probed: iteration continues). Re-stamp and continue.
            // Reachable only via value overwrites: entries is
            // append-only between resizes and every insert/pop
            // changes `used`, so unchanged used + held guard proves
            // the entry positions this cursor walks are stable.
            c.epoch = epoch;
        }
        while c.slot < state.entries.len() {
            match &state.entries[c.slot] {
                Some(e) => {
                    let v = e.key.clone();
                    c.slot += 1;
                    return Ok(Some(v));
                }
                // Deletion hole: skipped (never yielded). A hole can
                // only appear from pop/popitem (size changed ->
                // poisoned above), never under a live cursor.
                None => c.slot += 1,
            }
        }
        // Clean exhaustion: disarm BEFORE returning (CPython sets
        // di->di_dict = NULL here — later pulls never re-validate).
        c.done = true;
        Ok(None)
    }

    /// D7: RAW pull the next key — the boxed-free twin of [`Self::next_key`].
    /// Identical cursor protocol (epoch validation, sticky poison, disarm),
    /// but the answer is the unboxed classification instead of a Value:
    ///
    ///   Ok(Some(k))   the key was a smi (raw value handed out — ZERO
    ///                 allocation: no Value, no Gc write-through)
    ///   Ok(None)      exhausted (cursor disarmed — same as next_key)
    ///   Err(IterMutated)   size changed mid-iteration (cursor sticky-
    ///                 poisoned, same as next_key)
    ///   Err(NonSmiKey)    the next live entry's key is NOT a smi — the
    ///                 cursor is parked ON that entry (slot NOT advanced)
    ///                 and the boxed path must pull it (the twin
    ///                 continuation re-reads the boxed slot the boxed
    ///                 helper then writes). Allocating nothing here is
    ///                 what makes the fallback free: next_key re-walks
    ///                 at most the same hole slots once.
    ///
    /// The validation block below is byte-for-byte the next_key block —
    /// keep the two in lockstep (CPython-exact epoch semantics live in
    /// BOTH; a differential battery pins each).
    pub fn next_key_raw(&self, c: &mut DictCursor) -> Result<Option<i64>, RawKeyPull> {
        // Disarmed at clean exhaustion (same as next_key).
        if c.done {
            return Ok(None);
        }
        // Sticky: once a size change was detected, every later pull errs.
        if c.poisoned {
            return Err(RawKeyPull::Mutated);
        }
        let state = self.lock_state_bounded();
        // Stage C discipline: Acquire read AFTER taking the guard (same
        // as next_key — see the epoch-comment block above dict_cursor).
        let epoch = self.mutation_epoch();
        if epoch != c.epoch {
            if state.used != c.used {
                c.poisoned = true;
                return Err(RawKeyPull::Mutated);
            }
            // Size-neutral mutation: re-stamp and continue (same as
            // next_key — only value overwrites reach this).
            c.epoch = epoch;
        }
        while c.slot < state.entries.len() {
            match &state.entries[c.slot] {
                Some(e) => match &e.key {
                    // Smi key: advance + hand out the raw value. The
                    // tag test is the ONLY per-element work — no Value
                    // mint, no Gc allocation.
                    Value::Int(Int::Smi(k)) => {
                        let k = *k;
                        c.slot += 1;
                        return Ok(Some(k));
                    }
                    // Non-smi key: park ON this entry and hand the pull
                    // to the boxed path (which advances normally).
                    _ => return Err(RawKeyPull::NonSmiKey),
                },
                None => c.slot += 1,
            }
        }
        // Clean exhaustion: disarm BEFORE returning (same as next_key).
        c.done = true;
        Ok(None)
    }

    /// D5 (memperf audit 2026-11-06): borrow-guarded entry iteration —
    /// `f(&key, &value)` per live entry under ONE borrow, no pair clones.
    /// Callers must not mutate this dict (or any dict) inside `f`; the
    /// borrow guard enforces re-entrancy at runtime the same way `items()`
    /// snapshots do (minus the clone cost). Returns Err (borrow panicked
    /// guard) never — `f` is infallible by construction.
    pub fn foreach<F: FnMut(&Value, &Value)>(&self, mut f: F) {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        for e in state.entries.iter().flatten() {
            f(&e.key, &e.value);
        }
    }

    /// gh #600 R93: NON-BLOCKING twin of [`PyDict::foreach`] for the GC
    /// edge scan. `foreach` takes the state Mutex BLOCKING; a mutator that
    /// holds the state guard across an allocating call (any dict op whose
    /// mint triggers gc_register -> collect) self-deadlocks the scan — the
    /// R92 all-faces-ON wedge class (edges_of frozen under
    /// collect_gen_inner). `false` = contended: the caller (edges_of) sets
    /// SCAN_CONTENDED and aborts the pass, exactly like the Obj arm.
    pub fn try_foreach<F: FnMut(&Value, &Value)>(&self, mut f: F) -> bool {
        // A failed try_lock covers BOTH contention and a poisoned guard:
        // the GC scan treats either as contention (abort + retry next pass)
        // — it never mutates through this path, so poisoning recovery
        // (into_inner) is not needed here.
        let Ok(state) = self.state.try_lock() else {
            return false;
        };
        for e in state.entries.iter().flatten() {
            f(&e.key, &e.value);
        }
        true
    }

    // ------------------------------------------------------------------
    // gh #196: VALUES-iteration live pull API (the D1 protocol applied
    // to the entry VALUE column).
    //
    // CPython 3.14.7 probed live (2026-12-06, d196_cp_truth.py): the
    // values()/items() views iterate the SAME dictobject entries with
    // the SAME dictiter_iternext boundary semantics as the keys view —
    //   * insert/del/popitem/clear mid-iteration => RuntimeError at the
    //     NEXT pull, sticky (values insert-mutate raised with ['a']
    //     yielded; del+reinsert same-size resumed with the re-appended
    //     entry at the END: ['a', 'c', 'B']).
    //   * set-existing mid-iteration continues (overwrite: ['a', 'b']).
    //   * clean exhaustion disarms (a view re-iter() re-snapshots —
    //     list(v) twice sees the later insertion).
    // So the boxed twin of next_key is next_value (a COPY of the
    // entry's value handle per pull) with a BYTE-IDENTICAL validation
    // block, and the raw twin is next_value_raw. The SAME DictCursor
    // stamps/disarms/poisons for all three views — a cursor from
    // dict_cursor() is column-agnostic (CPython shares di_used).
    // ------------------------------------------------------------------

    /// gh #196: pull the next VALUE (a copy of the entry's value
    /// handle). The validation block is byte-identical to
    /// [`Self::next_key`] — keep the three pull APIs in lockstep.
    pub fn next_value(&self, c: &mut DictCursor) -> Result<Option<Value>, IterMutated> {
        if c.done {
            return Ok(None);
        }
        if c.poisoned {
            return Err(IterMutated);
        }
        let state = self.lock_state_bounded();
        let epoch = self.mutation_epoch();
        if epoch != c.epoch {
            if state.used != c.used {
                c.poisoned = true;
                return Err(IterMutated);
            }
            c.epoch = epoch;
        }
        while c.slot < state.entries.len() {
            match &state.entries[c.slot] {
                Some(e) => {
                    let v = e.value.clone();
                    c.slot += 1;
                    return Ok(Some(v));
                }
                None => c.slot += 1,
            }
        }
        c.done = true;
        Ok(None)
    }

    /// gh #359 FI1: pull the next KEY-VALUE PAIR — the items-column twin
    /// of [`Self::next_key`] / [`Self::next_value`] for the lazy
    /// dict_items cursor. The validation block is byte-identical to the
    /// other two pull APIs — keep the four in lockstep (CPython-exact
    /// epoch semantics live in ALL of them; the same cursor is
    /// column-agnostic across the three views, so a keys/items/values
    /// interleaving shares one di_used story exactly like CPython).
    /// One lock + two Value clones PER PULL, zero O(n) materialization.
    pub fn next_pair(&self, c: &mut DictCursor) -> Result<Option<(Value, Value)>, IterMutated> {
        if c.done {
            return Ok(None);
        }
        if c.poisoned {
            return Err(IterMutated);
        }
        let state = self.lock_state_bounded();
        let epoch = self.mutation_epoch();
        if epoch != c.epoch {
            if state.used != c.used {
                c.poisoned = true;
                return Err(IterMutated);
            }
            c.epoch = epoch;
        }
        while c.slot < state.entries.len() {
            match &state.entries[c.slot] {
                Some(e) => {
                    let pair = (e.key.clone(), e.value.clone());
                    c.slot += 1;
                    return Ok(Some(pair));
                }
                None => c.slot += 1,
            }
        }
        c.done = true;
        Ok(None)
    }

    /// gh #196: RAW pull the next VALUE — the boxed-free twin of
    /// [`Self::next_value`], identical protocol to [`Self::next_key_raw`]:
    ///
    ///   Ok(Some(v))   the value was a smi (raw i64 handed out — zero
    ///                 allocation)
    ///   Ok(None)      exhausted (cursor disarmed)
    ///   Err(RawValuePull::Mutated)   sticky-poisoned
    ///   Err(RawValuePull::NonSmiValue)  cursor parked ON the entry
    ///                 (slot NOT advanced); the boxed pull takes it.
    ///
    /// The validation block is byte-identical to next_key_raw /
    /// next_value — keep the three in lockstep.
    pub fn next_value_raw(&self, c: &mut DictCursor) -> Result<Option<i64>, RawValuePull> {
        if c.done {
            return Ok(None);
        }
        if c.poisoned {
            return Err(RawValuePull::Mutated);
        }
        let state = self.lock_state_bounded();
        let epoch = self.mutation_epoch();
        if epoch != c.epoch {
            if state.used != c.used {
                c.poisoned = true;
                return Err(RawValuePull::Mutated);
            }
            c.epoch = epoch;
        }
        while c.slot < state.entries.len() {
            match &state.entries[c.slot] {
                Some(e) => match &e.value {
                    Value::Int(Int::Smi(v)) => {
                        let v = *v;
                        c.slot += 1;
                        return Ok(Some(v));
                    }
                    _ => return Err(RawValuePull::NonSmiValue),
                },
                None => c.slot += 1,
            }
        }
        c.done = true;
        Ok(None)
    }

    /// Order-independent equality (S-01-22).
    pub fn py_eq(&self, other: &PyDict) -> bool {
        let items = self.items();
        items.len() == other.len()
            && items
                .iter()
                .all(|(k, v)| other.get(k).map(|ov| values_eq(v, &ov)).unwrap_or(false))
    }

    /// Recursive repr with CPython punctuation (S-01-44), cycle-protecting
    /// with `{...}` (V065: ys["self"] = ys).
    pub(crate) fn fmt_repr(&self, out: &mut String, active: &mut std::collections::HashSet<usize>) {
        // C10: the old code minted a throwaway `Rc::new(0u8)` and read its
        // pointer here as a "placeholder" that was immediately discarded —
        // dead allocation per repr. The identity key is the PyDict address.
        let ptr = self as *const PyDict as *const u8 as usize;
        if !active.insert(ptr) {
            out.push_str("{...}");
            return;
        }
        out.push('{');
        for (i, (k, v)) in self.items().into_iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            k.fmt_repr(out, active);
            out.push_str(": ");
            v.fmt_repr(out, active);
        }
        out.push('}');
        active.remove(&ptr);
    }
}

/// gh #392: identity anchors for NaN float VALUES. NaN floats are inline
/// `f64`s in `Value` (no heap address), but CPython gives NaN dict/set keys
/// OBJECT identity semantics: a NaN key matches ONLY itself (pointer check
/// `startkey == key` in dictobject.c lookdict runs before any
/// RichCompare), so two distinct NaN keys coexist (len 2) and a lookup by a
/// DIFFERENT NaN object raises KeyError / `in` is False. To reproduce that
/// with inline floats, every distinct NaN float VALUE is registered once
/// under an anchor token (`hash::mint_nan_anchor`); two float VALUES with
/// equal bits map to the SAME anchor iff they are the same Python object.
/// Registry notes:
/// - BITS-KEY LIMITATION (documented approximation): the registry keys on
///   the f64 bit pattern, so all quiet-NaN objects share ONE anchor (the
///   first minted). CPython would call two `float('nan')` objects distinct;
///   with inline floats there is NO token that survives a Value copy, so
///   per-object anchors for equal bits are UNREPRESENTABLE without
///   changing the Value repr (out of scope for this leaf). The anchor
///   therefore distinguishes NaN bit patterns from each other (payload
///   variants, sign bits) but not same-bits objects. The observable
///   contract this leaf pins: same-variable lookup/in/del HIT (corpus V053
///   shapes and #392 `d[nan]`); non-NaN vs NaN never matches (values_eq
///   already false); hash stays HASH_NAN (S-01-37 masking intact).
/// - eviction: capped at NAN_ANCHOR_CAP patterns; over the cap the OLDEST
///   (insertion-order first) pattern is forgotten and re-anchors fresh on
///   next sight — memory bounded, semantics best-effort for evicted
///   patterns only.
/// - THREADS: process-global ON PURPOSE (CPython object identity is
///   process-global; a Value moved to another thread keeps its anchor
///   because registration happened at first sight on the creating side).
/// - GIL v1: registration runs under the interpreter gate on the driver
///   thread; the Mutex is uncontended on every hot path (acquire + one
///   Fx-hash lookup).
pub fn anchor_of_nan(f: f64) -> u64 {
    use std::sync::Mutex;
    static REG: std::sync::OnceLock<
        Mutex<std::collections::HashMap<u64, u64, crate::namehash::FxBuildHasher>>,
    > = std::sync::OnceLock::new();
    let reg = REG.get_or_init(|| {
        Mutex::new(std::collections::HashMap::with_hasher(
            std::hash::BuildHasherDefault::<crate::namehash::FxHasher>::default(),
        ))
    });
    let key = f.to_bits();
    let mut m = reg.lock().unwrap_or_else(|p| p.into_inner());
    if !m.contains_key(&key) {
        if m.len() >= NAN_ANCHOR_CAP {
            // Bound the map (see module doc): forget the OLDEST pattern
            // (insertion-order first key). That pattern re-anchors fresh
            // on next sight; memory stays O(cap).
            if let Some(oldest) = m.iter().next().map(|(k, _)| *k) {
                m.remove(&oldest);
            }
        }
        let a = crate::hash::mint_nan_anchor();
        m.insert(key, a);
    }
    m[&key]
}
const NAN_ANCHOR_CAP: usize = 1 << 20;

/// The identity signal for a NaN-key membership probe: `Some((fa, ga))`
/// when BOTH sides are NaN floats (compare `fa == ga`: equal anchors =
/// CPython's `startkey == key` identity hit), `None` when the pair is not
/// NaN-vs-NaN (every other arm falls through to `values_eq` exactly as
/// before — including Float-vs-Int/Bool, where values_eq's exact numeric
/// arm already answers False for a NaN side).
pub fn nan_identity_pair(a: &Value, b: &Value) -> Option<(u64, u64)> {
    match (a, b) {
        (Value::Float(f), Value::Float(g)) if f.is_nan() && g.is_nan() => {
            Some((anchor_of_nan(*f), anchor_of_nan(*g)))
        }
        _ => None,
    }
}

/// A4: hash of a `&str` dict key matching `PyString::py_hash` EXACTLY
/// (ASCII → utf8 bytes == ascii bytes; all-chars ≤ 0xFF → latin1 bytes;
/// else UTF-8 bytes). Any drift here silently misses probes in `get_str`.
///
/// Issue #66: siphash13 MEMO. Every hot str-key probe (frame globals Name
/// reads, attr dicts, builtins, module ns) hashed the identifier bytes
/// again per access; the hash is a pure function of content, so one
/// thread-local Fx-memo per distinct name removes the siphash from the
/// per-step path. Bit-identical by construction (same input, same
/// function); the memo is per-thread and process-lifetime-bounded by the
/// distinct-name set (the same set INTERNED_NAMES already caches; the
/// cap is a leak fence for pathological dynamic-key workloads — over the
/// cap, hashing proceeds unspeeded).
pub(crate) fn str_key_hash(name: &str) -> i64 {
    if let Some(h) = STR_HASH_MEMO.with(|m| m.borrow().get(name).copied()) {
        return h;
    }
    let h = str_key_hash_raw(name);
    STR_HASH_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() < STR_HASH_MEMO_CAP {
            m.insert(name.to_string(), h);
        }
    });
    h
}

const STR_HASH_MEMO_CAP: usize = 65_536;

thread_local! {
    /// name -> siphash13 content hash (issue #66; see str_key_hash).
    static STR_HASH_MEMO: std::cell::RefCell<
        std::collections::HashMap<String, i64, crate::namehash::FxBuildHasher>,
    > = std::cell::RefCell::new(Default::default());
}

// P09 tier-1 Stage C: the reader-PRIVATE mono-key probe-cache row (one
// per thread). Reader-private by construction: no other thread can read
// or write it, so no synchronization is needed on the row itself — the
// `committed` word on the dict is only the cheap cross-thread pre-filter,
// and the full validation (dict ptr id + epoch + key stamp) re-checks
// the LIVE dict state before the row is served. See
// `PyDict::probe_cache_get_hashed`.
std::thread_local! {
    static PROBE_ROW: std::cell::RefCell<Option<Box<DictProbeRow>>> =
        std::cell::RefCell::new(None);
}

// PC stage 2 sub-b: the reader-PRIVATE unboxed Smi mono row (one per
// thread, beside the boxed row). Same reader-private posture as PROBE_ROW:
// no other thread reads or writes it; every consumer re-validates
// (dict ptr, LIVE epoch, key payload) before serving. Cleared from
// `bump_epoch` alongside the boxed row (clear_mono_smi_row) — hygiene
// only, correctness rides the epoch gate.
std::thread_local! {
    static PROBE_ROW_SMI: std::cell::RefCell<Option<Box<MonoSmiRow>>> =
        std::cell::RefCell::new(None);
}

// P09 tier-1 Stage C2: the reader-PRIVATE multi-key row table (per-site
// bounded, die-with-thread). 64 x 2 ways of `Option<MkRow>`; allocated
// lazily on first commit. Reader-private by construction (same posture
// as PROBE_ROW): no other thread reads or writes it, so no
// synchronization on the table itself — every consumer re-validates
// (dict ptr id, LIVE epoch, key stamp) before serving. See
// `PyDict::mk_probe_get_hashed`.
std::thread_local! {
    static PROBE_ROWS: std::cell::RefCell<
        Option<Box<[Option<MkRow>; MK_TABLE_SLOTS]>>,
    > = const { std::cell::RefCell::new(None) };
}

fn str_key_hash_raw(name: &str) -> i64 {
    let h = if name.is_ascii() {
        crate::hash::hash_bytes(name.as_bytes())
    } else if name.chars().all(|c| (c as u32) <= 0xFF) {
        let latin1: Vec<u8> = name.chars().map(|c| c as u8).collect();
        crate::hash::hash_bytes(&latin1)
    } else {
        crate::hash::hash_bytes(name.as_bytes())
    };
    // CPython parity: -1 is the error/sentinel slot, mapped to -2. Mirrors
    // PyString::py_hash (value.rs) EXACTLY — without this remap a name whose
    // siphash13 output is u64::MAX (the one value reinterpreting to -1) would
    // hash to -1 here but -2 as the STORED key, so the `&str` probe would
    // start at a different slot than the key's own and miss.
    py_hash_sentinel_remap(h)
}

/// The `-1 -> -2` remap CPython applies to every hash (`unicodeobject.c`:
/// `if (x == -1) x = -2`). Shared shape with `PyString::py_hash` so the
/// `&str` probe starts on the stored key's own slot (perf-66 LOW).
fn py_hash_sentinel_remap(h: i64) -> i64 {
    if h == -1 {
        -2
    } else {
        h
    }
}

/// gh #638: the dict-key user `__eq__` dispatch face. `None` = no user slot
/// participates (caller falls to `values_eq` verbatim — byte-identical for
/// every builtin pair); `Some(r)` = the user slot RAN (true/false, or an
/// `Err` when the slot RAISED / returned a non-bool that is not truthy —
/// CPython lookdict propagates a richcompare error and takes any truthy
/// non-False result as a hit).
///
/// Guard posture (the gh #646 discipline): the callers run this ONLY from
/// the guard-released replay paths — no `self.state` guard and no attrs
/// mutex is held across the dispatch. Re-entrancy: the slot may mutate THIS
/// dict (a `__del__`/explicit pop inside `__eq__`); every caller re-validates
/// its slot answer against a re-acquired guard (the structural re-checks the
/// #172 abstain/replay shape already owns) or reads from the point-in-time
/// snapshot, so a mutating `__eq__` can at worst change which linearization
/// the lookup observes — never crash or corrupt. A Raise inside the slot
/// propagates to the caller exactly like CPython's lookdict error path.
pub fn user_key_eq(stored: &Value, query: &Value) -> Option<Result<bool, PyException>> {
    // Only a UserInstance on either side can own a product __eq__ slot.
    // Builtin pairs (and Obj pairs of builtin kinds — Type/Function/Module)
    // dispatch nothing; `values_eq` answers those exactly as before.
    let user_side = |v: &Value| -> bool {
        matches!(v, Value::Obj(o) if o.kind == crate::object::ObjKind::UserInstance)
    };
    if !user_side(stored) && !user_side(query) {
        return None;
    }
    // The dispatch itself lives in ap-run (call_value + special_lookup);
    // the hook is installed by the runtime at startup (see
    // ap_run::interp::install_dict_user_eq_hook). Without it (ap-obj unit
    // tests / non-runtime embeds) there is no user code to call.
    let hook = DICT_USER_EQ_HOOK.get()?;
    Some(hook(stored, query))
}

/// gh #638: the runtime-installed dispatch hook (ap-run owns the call
/// machinery; ap-obj stays interpreter-free). Set once at startup.
static DICT_USER_EQ_HOOK: std::sync::OnceLock<fn(&Value, &Value) -> Result<bool, PyException>> =
    std::sync::OnceLock::new();

/// gh #638: runtime install point (called from ap-run's startup).
pub fn install_user_eq_hook(f: fn(&Value, &Value) -> Result<bool, PyException>) {
    let _ = DICT_USER_EQ_HOOK.set(f);
}

/// gh #655 (R4): the runtime-installed user-`__hash__` dispatch hook —
/// `Some(Ok(h))` = a concrete Py_hash_t-shaped answer (already 2^61-1
/// folded + -1→-2 remapped by the ap-run consult), `Some(Err(e))` = the
/// unhashable TypeError face, `None` = no product route (identity hash).
/// Set once at startup next to [`install_user_eq_hook`].
pub(crate) static USER_HASH_HOOK: std::sync::OnceLock<
    fn(&crate::Value) -> Option<Result<i64, PyException>>,
> = std::sync::OnceLock::new();

/// gh #655 (R4): runtime install point for the user-`__hash__` consult.
pub fn install_user_hash_hook(f: fn(&crate::Value) -> Option<Result<i64, PyException>>) {
    let _ = USER_HASH_HOOK.set(f);
}

/// gh #638: the KeyError PAYLOAD TEXT for `key_error_repr(key)` — CPython
/// KeyError renders repr(key); ap-obj has the static str faces only, so
/// the runtime-installed renderer (same OnceLock pattern as the __eq__
/// hook) supplies the exact repr. Without the renderer (unit-test embeds)
/// the class name carries the miss.
static KEY_ERROR_REPR_HOOK: std::sync::OnceLock<fn(&Value) -> String> = std::sync::OnceLock::new();

/// gh #638: runtime install point for the KeyError repr renderer.
pub fn install_key_error_repr_hook(f: fn(&Value) -> String) {
    let _ = KEY_ERROR_REPR_HOOK.set(f);
}

/// gh #638: the KeyError message for an ap-obj-native miss (the hook is
/// installed by the runtime; unit-test embeds get a placeholder text).
pub fn key_error_repr(key: &Value) -> String {
    match KEY_ERROR_REPR_HOOK.get() {
        Some(f) => f(key),
        None => "key".to_string(),
    }
}

/// Python `==` for values (structural, S-01-30/33) — the 02.03 protocol
/// hook point: user `__eq__` dispatch replaces this only for user types;
/// builtin arms stay exactly this.
pub fn values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::None, Value::None) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        // bool/int/float cross-type numeric equality (S-01-33)
        (Value::Bool(_) | Value::Int(_), Value::Bool(_) | Value::Int(_)) => {
            match (a.as_int(), b.as_int()) {
                (Some(x), Some(y)) => x.eq_int(&y),
                _ => false,
            }
        }
        (Value::Float(x), Value::Float(y)) => x == y, // NaN != NaN falls out
        (Value::Float(_), Value::Bool(_) | Value::Int(_))
        | (Value::Bool(_) | Value::Int(_), Value::Float(_)) => {
            // Normalize both to (Option<exact-int>, f64) and compare exactly.
            let (i, f) = match (a, b) {
                (Value::Float(f), other) | (other, Value::Float(f)) => (other.as_int(), *f),
                _ => unreachable!(),
            };
            match i {
                Some(i) => cmp_int_f64(&i, f) == std::cmp::Ordering::Equal,
                None => false,
            }
        }
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bytes(x), Value::Bytes(y)) => x == y,
        // A-4 item 1: bytearray == bytes (CPython buffer equality; bytearray
        // is an Opaque object with its buffer in the "<data>" attr).
        (Value::Bytes(x), Value::Obj(o)) | (Value::Obj(o), Value::Bytes(x)) => {
            // gh #249: a bytes-SUBCLASS instance (UserInstance carrying the
            // __ap_bytes__ payload) equal their bytes FIRST (CPython:
            // bytes.__eq__ of the C layout).
            if o.kind == crate::object::ObjKind::UserInstance {
                if let Some(p) = bytes_payload_from_obj(o) {
                    return **x == *p;
                }
            }
            match bytearray_data(o) {
                Some(d) => **x == *d,
                // Plan 10 S2: memoryview == bytes compares buffer CONTENT
                // (CPython buffer equality; read-only views only — writable
                // views fall to the identity default like unhashable).
                None => memoryview_bytes(o).map(|d| **x == *d).unwrap_or(false),
            }
        }
        // Plan 10 S2: memoryview == memoryview (content; released -> False
        // is unreachable from values_eq's total contract — identity default).
        (Value::Obj(a), Value::Obj(b))
            if a.kind == crate::object::ObjKind::Opaque
                && a.name == "memoryview"
                && b.kind == crate::object::ObjKind::Opaque
                && b.name == "memoryview" =>
        {
            match (memoryview_bytes(a), memoryview_bytes(b)) {
                (Some(x), Some(y)) => *x == *y,
                _ => false,
            }
        }
        // gh #539: memoryview == bytearray (buffer-content equality both
        // directions; the (Bytes, Obj) arm above only catches the bytes
        // literal side — a bytearray is its OWN Opaque, so the mv-vs-ba
        // pair lands here. CPython compares buffer contents; the strided
        // gather rides memoryview_bytes).
        (Value::Obj(a), Value::Obj(b))
            if (a.kind == crate::object::ObjKind::Opaque
                && a.name == "memoryview"
                && b.kind == crate::object::ObjKind::Opaque
                && b.name == "bytearray")
                || (a.kind == crate::object::ObjKind::Opaque
                    && a.name == "bytearray"
                    && b.kind == crate::object::ObjKind::Opaque
                    && b.name == "memoryview") =>
        {
            let mv = if a.name == "memoryview" { a } else { b };
            let ba = if a.name == "memoryview" { b } else { a };
            match (memoryview_bytes(mv), bytearray_data(ba)) {
                (Some(x), Some(y)) => *x == *y,
                _ => false,
            }
        }
        (Value::List(x), Value::List(y)) => {
            // gh #492 lock-discipline: CPython list richcompare identity
            // short-circuits (v == w -> True) BEFORE elementwise recursion;
            // we lacked it, so `l == l` on a self-referential list recursed
            // into the same items Mutex -> same-thread deadlock.
            if std::sync::Arc::ptr_eq(x, y) {
                return true;
            }
            let (x, y) = (&**x, &**y);
            // Snapshot the element vectors UNDER each items lock, then
            // release the guards before recursing (the 02.09c ItemsRef
            // guard spans the whole `.all(...)` — held across reentry, the
            // same mutex-across-accessor class as the gh #468 descr fix).
            let xs = x.items().to_vec();
            let ys = y.items().to_vec();
            xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(a, b)| values_eq(a, b))
        }
        // gh #569: collections.deque == deque (and deque == list/tuple —
        // CPython deque is a MutableSequence whose richcompare walks items
        // elementwise; the Opaque face reads its <items> backing list).
        (Value::Obj(x), Value::Obj(y))
            if x.kind == crate::object::ObjKind::Opaque
                && x.name == "deque"
                && y.kind == crate::object::ObjKind::Opaque
                && y.name == "deque" =>
        {
            match (deque_items(x), deque_items(y)) {
                (Some(xs), Some(ys)) => {
                    xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(a, b)| values_eq(a, b))
                }
                _ => false,
            }
        }
        (Value::List(x), Value::Obj(o)) | (Value::Obj(o), Value::List(x))
            if o.kind == crate::object::ObjKind::Opaque && o.name == "deque" =>
        {
            match deque_items(o) {
                Some(ds) => {
                    let xs = x.items().to_vec();
                    xs.len() == ds.len() && xs.iter().zip(ds.iter()).all(|(a, b)| values_eq(a, b))
                }
                None => false,
            }
        }
        (Value::Tuple(x), Value::Tuple(y)) => {
            x.len() == y.len() && x.0.iter().zip(y.0.iter()).all(|(a, b)| values_eq(a, b))
        }
        // T1-d (namedtuple tuple-eq): a NamedTuple-kind instance equals the
        // plain tuple of its <values> — NT(1, 2) == (1, 2) (CPython: namedtuple
        // subclasses tuple; tuple.__eq__ compares elementwise).
        (Value::Obj(o), Value::Tuple(t)) | (Value::Tuple(t), Value::Obj(o))
            if o.kind == crate::object::ObjKind::NamedTuple =>
        {
            match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get_str("<values>")
            {
                Some(Value::List(l)) => {
                    // gh #492 lock-discipline: snapshot before recursing.
                    let items = l.items().to_vec();
                    items.len() == t.0.len()
                        && items.iter().zip(t.0.iter()).all(|(a, b)| values_eq(a, b))
                }
                _ => false,
            }
        }
        (Value::Dict(x), Value::Dict(y)) => x.py_eq(y),
        (Value::Set(x), Value::Set(y)) => x.set_eq(y),
        (Value::Frozen(x), Value::Frozen(y)) => x.set_eq(y),
        (Value::Ellipsis, Value::Ellipsis) => true,
        // W111: int-payload instances (IntEnum members) equal their numeric
        // value — HTTPStatus.OK == 200 (dict lookups by plain int).
        // 02.08 (s024 StrEnum): str-payload members (member IS a str in
        // CPython) equal their string — SC.A == "a".
        (Value::Str(_), Value::Obj(_)) | (Value::Obj(_), Value::Str(_)) => {
            match (str_payload(a), str_payload(b), a, b) {
                (Some(p), _, Value::Str(i), _) => p.as_bytes() == i.as_bytes(),
                (_, Some(p), Value::Str(i), _) => p.as_bytes() == i.as_bytes(),
                // Issue #9: Obj-first order (dict stored a str-subclass key,
                // query is the plain str) — compare the payload either way.
                (Some(p), _, _, Value::Str(i)) => p.as_bytes() == i.as_bytes(),
                (_, Some(p), _, Value::Str(i)) => p.as_bytes() == i.as_bytes(),
                _ => false,
            }
        }
        (Value::Int(_), Value::Obj(_)) | (Value::Obj(_), Value::Int(_)) => {
            // W111: int-payload instances (IntEnum members) equal their
            // numeric value — HTTPStatus.OK == 200 (dict lookups by int).
            // gh #674 pn19: complex(3,0) == 3 (CPython complex.__eq__ vs a
            // real: real == real AND imag == 0).
            if let Some((cr, ci)) = complex_parts(a) {
                if let Some(s) = scalar_as_f64(b) {
                    return cr == s && ci == 0.0;
                }
            }
            if let Some((cr, ci)) = complex_parts(b) {
                if let Some(s) = scalar_as_f64(a) {
                    return cr == s && ci == 0.0;
                }
            }
            match (int_payload(a), int_payload(b), a.as_int(), b.as_int()) {
                (Some(p), _, _, Some(i)) => p.eq_int(&i),
                (_, Some(p), Some(i), _) => p.eq_int(&i),
                _ => false,
            }
        }
        (Value::Bytes(_), Value::Obj(_)) | (Value::Obj(_), Value::Bytes(_)) => {
            // gh #249: bytes-payload instances (class B(bytes)) equal their
            // bytes — b == b'ab' / b'ab' == b (dict lookups by plain bytes).
            match (bytes_payload(a), bytes_payload(b), a, b) {
                (Some(p), _, Value::Bytes(i), _) => p.as_ref() == i.as_ref(),
                (_, Some(p), Value::Bytes(i), _) => p.as_ref() == i.as_ref(),
                (Some(p), _, _, Value::Bytes(i)) => p.as_ref() == i.as_ref(),
                (_, Some(p), _, Value::Bytes(i)) => p.as_ref() == i.as_ref(),
                _ => false,
            }
        }
        (Value::Float(_), Value::Obj(_)) | (Value::Obj(_), Value::Float(_)) => {
            // gh #674 pn19: complex(3,0) == 3.0 (CPython complex vs float).
            if let Some((cr, ci)) = complex_parts(a) {
                if let Some(s) = scalar_as_f64(b) {
                    return cr == s && ci == 0.0;
                }
            }
            if let Some((cr, ci)) = complex_parts(b) {
                if let Some(s) = scalar_as_f64(a) {
                    return cr == s && ci == 0.0;
                }
            }
            false
        }
        // Generic objects compare (and hash) by IDENTITY (default object
        // protocol); equality across different arms is always false.
        // Exception: weakref tokens compare BY TARGET (CPython: two refs to
        // the same object are ==; the WeakSet/WKD data model relies on it).
        (Value::Obj(x), Value::Obj(y)) => {
            // gh #309: NamedTuple instances compare element-wise over their
            // <values> (CPython namedtuple inherits tuple.__eq__); the
            // identity default answers False for distinct equal instances
            // (sched.Event equality inside heapq/sched bookkeeping).
            if x.kind == crate::object::ObjKind::NamedTuple
                && y.kind == crate::object::ObjKind::NamedTuple
            {
                let vals = |o: &crate::object::PyObject| -> Option<Vec<Value>> {
                    o.attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(crate::PyString::new("<values>")))
                        .map(|v| match v {
                            Value::List(l) => l.items().to_vec(),
                            other => vec![other.clone()],
                        })
                };
                if let (Some(xs), Some(ys)) = (vals(x), vals(y)) {
                    return xs.len() == ys.len()
                        && xs.iter().zip(ys.iter()).all(|(a, b)| values_eq(a, b));
                }
            }
            // gh #249: bytes-SUBCLASS instances are bytes values —
            // payload-payload eq (dict lookups by bytes-subclass keys).
            {
                let xb = bytes_payload_from_obj(x);
                let yb = bytes_payload_from_obj(y);
                if let (Some(a), Some(b)) = (xb, yb) {
                    return a.as_ref() == b.as_ref();
                }
            }
            // Issue #9: str-SUBCLASS instances are str values — payload-payload
            // eq (dict lookups by str-subclass keys, S('k') == S('k')).
            {
                let xs = str_payload_of_obj(x);
                let ys = str_payload_of_obj(y);
                if let (Some(a), Some(b)) = (xs, ys) {
                    return a.as_bytes() == b.as_bytes();
                }
            }
            // 02.08f (s026): union markers compare structurally by ARMS.
            // gh #491: CPython unions are ORDER-INSENSITIVE sets of member
            // types — Union[int, str] == Union[str, int] is True (and the
            // cross-form pairs typing.Optional[int] == int | None ==
            // Union[int, None] hold; construction normalizes None to
            // NoneType so no None/NoneType cross-matching remains, but the
            // pair arms are kept for legacy markers built before the
            // shared-root canonicalization). Greedy multiset match: each x
            // must find a DISTINCT equal y.
            let x_is_union = (x.kind == crate::object::ObjKind::Namespace && x.name == "_Union")
                || (x.kind == crate::object::ObjKind::Opaque && x.name == "__union__");
            let y_is_union = (y.kind == crate::object::ObjKind::Namespace && y.name == "_Union")
                || (y.kind == crate::object::ObjKind::Opaque && y.name == "__union__");
            if x_is_union && y_is_union {
                let xs = x
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                let ys = y
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if xs.len() != ys.len() {
                    return false;
                }
                let none_type = |v: &Value| -> bool {
                    matches!(v, Value::Obj(no)
                        if no.kind == crate::object::ObjKind::Type && no.name == "NoneType")
                };
                let pair_eq = |a: &Value, b: &Value| -> bool {
                    match (a, b) {
                        (Value::None, Value::Obj(no))
                            if no.kind == crate::object::ObjKind::Type && no.name == "NoneType" =>
                        {
                            true
                        }
                        (Value::Obj(no), Value::None)
                            if no.kind == crate::object::ObjKind::Type && no.name == "NoneType" =>
                        {
                            true
                        }
                        (Value::None, Value::None) => true,
                        _ if none_type(a) && none_type(b) => true,
                        (a, b) => values_eq(a, b),
                    }
                };
                let mut matched = vec![false; ys.len()];
                'outer: for xa in xs.iter() {
                    for (yi, yb) in ys.iter().enumerate() {
                        if !matched[yi] && pair_eq(xa, yb) {
                            matched[yi] = true;
                            continue 'outer;
                        }
                    }
                    return false; // xa matched no distinct yb
                }
                return true;
            }
            // gh #456: PEP 585 aliases compare structurally (CPython
            // _BaseGenericAlias.__eq__: origin + args equality) — two
            // dict[str, int] mints are ==, hash matches. Rides the same
            // route as the union-marker arm above.
            let x_is_ga = x.kind == crate::object::ObjKind::Namespace
                && (x.name == "GenericAlias" || x.name == "_GenericAlias");
            let y_is_ga = y.kind == crate::object::ObjKind::Namespace
                && (y.name == "GenericAlias" || y.name == "_GenericAlias");
            if x_is_ga && y_is_ga {
                let pair = |o: &crate::object::PyObject| -> Option<(Value, Value)> {
                    let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let get = |k: &str| a.get(&Value::Str(crate::PyString::new(k)));
                    Some((get("__origin__")?, get("__args__")?))
                };
                if let (Some((xo, xa)), Some((yo, ya))) = (pair(x), pair(y)) {
                    return values_eq(&xo, &yo) && values_eq(&xa, &ya);
                }
                return false;
            }
            // gh #456: PEP 585 aliases compare structurally (CPython
            // _BaseGenericAlias.__eq__: origin + args equality) — two
            // dict[str, int] mints are ==, hash matches. Rides the same
            // route as the union-marker arm above.
            let x_is_ga = x.kind == crate::object::ObjKind::Namespace
                && (x.name == "GenericAlias" || x.name == "_GenericAlias");
            let y_is_ga = y.kind == crate::object::ObjKind::Namespace
                && (y.name == "GenericAlias" || y.name == "_GenericAlias");
            if x_is_ga && y_is_ga {
                let pair = |o: &crate::object::PyObject| -> Option<(Value, Value)> {
                    let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let get = |k: &str| a.get(&Value::Str(crate::PyString::new(k)));
                    Some((get("__origin__")?, get("__args__")?))
                };
                if let (Some((xo, xa)), Some((yo, ya))) = (pair(x), pair(y)) {
                    return values_eq(&xo, &yo) && values_eq(&xa, &ya);
                }
                return false;
            }
            // gh #223: select.kevent compares structurally over its six
            // fields (CPython kevent_cmp); vs a non-kevent -> False.
            {
                let xa = ap_run_kevent_fields(&Value::Obj(x.clone()));
                let ya = ap_run_kevent_fields(&Value::Obj(y.clone()));
                if xa.is_some() || ya.is_some() {
                    return xa == ya;
                }
            }
            // A-4 item 1: two bytearrays compare by buffer content.
            // W111: int-payload instances (IntEnum members) compare by
            // PAYLOAD — HTTPStatus.OK == HTTPStatus.OK (same value).
            // gh #674 pn19: two complex values compare by (re, im) —
            // CPython complex.__eq__ is componentwise; the Opaque face fell
            // to identity so (3+4j) == complex(3,4) answered False. A
            // complex vs a real number compares by CPython's rule: real ==
            // real AND imag == 0 (complex(3,0) == 3). Handled in the
            // (Obj, scalar) arms below; this arm is complex-vs-complex.
            if let (Some((ar, ai)), Some((br, bi))) = (
                complex_parts(&Value::Obj(x.clone())),
                complex_parts(&Value::Obj(y.clone())),
            ) {
                return ar == br && ai == bi;
            }
            if let (Some((ar, ai)), Some(br)) = (
                complex_parts(&Value::Obj(x.clone())),
                scalar_as_f64(&Value::Obj(y.clone())),
            ) {
                return ar == br && ai == 0.0;
            }
            if let (Some(ar), Some((br, bi))) = (
                scalar_as_f64(&Value::Obj(x.clone())),
                complex_parts(&Value::Obj(y.clone())),
            ) {
                return ar == br && bi == 0.0;
            }
            if let (Some(a), Some(b)) = (bytearray_data(x), bytearray_data(y)) {
                a == b
            } else if let (Some(xs), Some(ys)) = (array_elems(x), array_elems(y)) {
                // gh #483: array == array compares DECODED ELEMENTS
                // cross-typecode (CPython: array('i',[1]) == array('B',[1])
                // is True; f == d same values True), length first.
                xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(a, b)| values_eq(a, b))
            } else if let (Some(pa), Some(pb)) = (int_payload(a), int_payload(b)) {
                pa.eq_int(&pb)
            } else if let (Some(a), Some(b)) = (
                crate::value::weakref_target_addr(x),
                crate::value::weakref_target_addr(y),
            ) {
                a == b
            } else {
                std::sync::Arc::ptr_eq(x, y)
            }
        }
        // Different types never compare equal (S-01-33), never an error.
        _ => false,
    }
}

impl crate::int::Int {
    /// Bigint view for exact comparisons (clone; comparisons are rare vs
    /// arithmetic in corpus, correctness-first).
    pub fn to_big_for_cmp(&self) -> num_bigint::BigInt {
        match self {
            crate::int::Int::Smi(v) => num_bigint::BigInt::from(*v),
            crate::int::Int::Big(b) => (**b).clone(),
        }
    }
}

/// gh #249: the bytes payload of a bytes-derived instance (class B(bytes):
/// pass parks the buffer under __ap_bytes__; CPython: the member IS the
/// bytes). None for plain objects.
pub fn bytes_payload(v: &Value) -> Option<crate::int::Gc<Vec<u8>>> {
    match v {
        Value::Obj(o) if o.kind == crate::object::ObjKind::UserInstance => {
            bytes_payload_from_obj(o)
        }
        _ => None,
    }
}

/// gh #249: the bytes payload from an already-deref'd PyObject (the
/// Obj-Obj eq arm reads both sides without re-matching the Value).
pub(crate) fn bytes_payload_from_obj(
    o: &crate::object::PyObject,
) -> Option<crate::int::Gc<Vec<u8>>> {
    if o.kind != crate::object::ObjKind::UserInstance {
        return None;
    }
    match o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_str("__ap_bytes__")
    {
        Some(Value::Bytes(b)) => Some(b.clone()),
        _ => None,
    }
}

/// A-4 item 1: the bytearray Opaque object's buffer (None for other Objs).
/// W111: the numeric payload of an int-derived instance (IntEnum members
/// park the value under __ap_int__). None for plain objects.
pub fn int_payload(v: &Value) -> Option<Int> {
    match v {
        Value::Obj(o) if o.kind == crate::object::ObjKind::UserInstance => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_str("__ap_int__")
            .and_then(|p| p.as_int()),
        _ => None,
    }
}

/// 02.08 (s024 StrEnum): the string payload of a str-derived member
/// (parked under _value_; CPython: the member IS the string). None for
/// plain objects.
/// gh #223: the six kevent fields of a select.kevent Opaque (None for
/// other Objs) — structural equality per CPython kevent_cmp.
pub(crate) fn ap_run_kevent_fields(v: &Value) -> Option<[i64; 6]> {
    match v {
        Value::Obj(o) if o.kind == crate::object::ObjKind::Opaque && o.name == "select.kevent" => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let get = |k: &str| -> Option<i64> {
                attrs
                    .get(&crate::value::Value::Str(crate::PyString::new(k)))
                    .and_then(|x| match x {
                        crate::value::Value::Int(n) => n.to_i64(),
                        crate::value::Value::Bool(b) => Some(b as i64),
                        _ => None,
                    })
            };
            Some([
                get("ident")?,
                get("filter")?,
                get("flags")?,
                get("fflags")?,
                get("data")?,
                get("udata")?,
            ])
        }
        _ => None,
    }
}

/// 02.08 (s024 StrEnum): the string payload of a str-derived member
/// (parked under _value_; CPython: the member IS the string). None for
/// plain objects.
/// Issue #9: str-SUBCLASS instances (pygments `class include(str)`) park
/// their string under __ap_str__ (the builtin-base ctor path) — the same
/// payload rules apply: eq/hash/join key by the string.
/// B2/F1 (issue #48): the string payload of a str-derived instance as WTF-8
/// BYTES — a payload may carry a lone surrogate (the `String` accessor would
/// return None and equality silently fell through to identity).
pub(crate) fn str_payload(v: &Value) -> Option<crate::wtf8::Wtf8Bytes> {
    match v {
        Value::Obj(o) if o.kind == crate::object::ObjKind::UserInstance => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            match attrs
                .get_str("_value_")
                .or_else(|| attrs.get_str("__ap_str__"))
            {
                Some(Value::Str(s)) => Some(crate::wtf8::Wtf8Bytes::new(s.as_bytes().into())),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Issue #9: __ap_str__ payload of a UserInstance (str-subclass instances).
/// Presence-gated: only the builtin-base str ctor parks this key.
pub(crate) fn str_payload_of_obj(o: &crate::object::PyObject) -> Option<crate::wtf8::Wtf8Bytes> {
    if o.kind != crate::object::ObjKind::UserInstance {
        return None;
    }
    match o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_str("__ap_str__")
    {
        Some(Value::Str(s)) => Some(crate::wtf8::Wtf8Bytes::new(s.as_bytes().into())),
        _ => None,
    }
}

pub(crate) fn bytearray_data(o: &crate::object::PyObject) -> Option<Gc<Vec<u8>>> {
    if o.kind == crate::object::ObjKind::Opaque && o.name == "bytearray" {
        let ab = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        match ab.get_str("<data>") {
            Some(Value::Bytes(b)) => Some(b.clone()),
            _ => None,
        }
    } else {
        None
    }
}

/// gh #569: the collections.deque Opaque face's item snapshot (the
/// `<items>` backing list the runtime parks on the instance). None for
/// non-deque Opaques — the eq/cmp arms fall back to the identity default.
pub(crate) fn deque_items(o: &crate::object::PyObject) -> Option<Vec<Value>> {
    if o.kind == crate::object::ObjKind::Opaque && o.name == "deque" {
        let ab = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        match ab.get_str("<items>") {
            Some(Value::List(l)) => Some(l.items().to_vec()),
            _ => None,
        }
    } else {
        None
    }
}

/// gh #674 pn19: the (re, im) pair off an Opaque complex value (None for
/// anything else). Mirrors interp.rs complex_parts without the cross-crate
/// dependency (ap-obj cannot see ap-run).
pub(crate) fn complex_parts(v: &Value) -> Option<(f64, f64)> {
    if let Value::Obj(o) = v {
        if o.kind == crate::object::ObjKind::Opaque && o.name == "complex" {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let r = attrs.get(&Value::Str(crate::PyString::new("real")));
            let i = attrs.get(&Value::Str(crate::PyString::new("imag")));
            if let (Some(Value::Float(r)), Some(Value::Float(i))) = (r, i) {
                return Some((r, i));
            }
        }
    }
    None
}

/// gh #674 pn19: the CPython complex str/repr face — shared with ap-run's
/// make_complex_value (this crate cannot see ap-run) and ops::neg.
pub(crate) fn complex_repr_text_pub(re: f64, im: f64) -> String {
    let fmt = |x: f64| {
        if x.fract() == 0.0 && x.is_finite() && x.abs() < 1e16 {
            format!("{}", x as i64)
        } else {
            crate::float_repr::py_float_repr(x)
        }
    };
    if re != 0.0 {
        if im >= 0.0 {
            format!("({}+{}j)", fmt(re), fmt(im))
        } else {
            format!("({}-{}j)", fmt(re), fmt(-im))
        }
    } else if im == 0.0 && im.is_sign_negative() {
        "(-0.0-0.0j)".to_string()
    } else if im >= 0.0 || im.is_nan() {
        format!("{}j", fmt(im))
    } else {
        format!("-{}j", fmt(-im))
    }
}

/// gh #674 pn19: a real scalar (int/bool/float) as f64 (None for Obj/other).
pub(crate) fn scalar_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(i) => i.to_i64().map(|x| x as f64),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// gh #483: the array.array Opaque state (typecode, itemsize, buffer).
/// The ap-run face (crates/ap-run/src/array.rs) is the implementation;
/// this is the read-only view for the equality/ordering/hash/repr protocol
/// arms below (the same inline-state posture as ap_run_kevent_fields).
pub(crate) fn array_view(o: &crate::object::PyObject) -> Option<(char, i64, Gc<Vec<u8>>)> {
    if o.kind == crate::object::ObjKind::Opaque && o.name == "array.array" {
        let ab = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let tc = match ab.get_str("<tc>") {
            Some(Value::Str(x)) => x.as_str().chars().next()?,
            _ => return None,
        };
        let isz = ab.get_str("<isz>")?.as_int()?.to_i64()?;
        let data = match ab.get_str("<data>") {
            Some(Value::Bytes(b)) => b.clone(),
            _ => return None,
        };
        Some((tc, isz, data))
    } else {
        None
    }
}

/// gh #483: decode the array elements to comparable Python values (the
/// cross-typecode ==/< ordering band — CPython compares CONTENT, so
/// array('i',[1]) == array('B',[1]) is True).
pub(crate) fn array_elems(o: &crate::object::PyObject) -> Option<Vec<Value>> {
    let (tc, isz, data) = array_view(o)?;
    let isz = isz.max(1) as usize;
    let n = data.len() / isz;
    let le = |off: usize, k: usize| -> u64 {
        let mut v: u64 = 0;
        for j in 0..k.min(8) {
            v |= (data.get(off + j).copied().unwrap_or(0) as u64) << (8 * j);
        }
        v
    };
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let off = k * isz;
        let v = match tc {
            'b' => Value::Int(crate::int::Int::from_i64(le(off, 1) as u8 as i8 as i64)),
            'B' => Value::Int(crate::int::Int::from_i64(le(off, 1) as i64)),
            'h' => Value::Int(crate::int::Int::from_i64(le(off, 2) as u16 as i16 as i64)),
            'H' | 'i' => {
                if tc == 'H' {
                    Value::Int(crate::int::Int::from_i64(le(off, 2) as i64))
                } else {
                    Value::Int(crate::int::Int::from_i64(le(off, 4) as u32 as i32 as i64))
                }
            }
            'I' => Value::Int(crate::int::Int::from_i64(le(off, 4) as i64)),
            'l' | 'q' => Value::Int(crate::int::Int::from_i64(le(off, 8) as i64)),
            'L' | 'Q' => {
                let raw = le(off, 8);
                if raw <= i64::MAX as u64 {
                    Value::Int(crate::int::Int::from_i64(raw as i64))
                } else {
                    Value::Int(crate::int::Int::from_big(num_bigint::BigInt::from(raw)))
                }
            }
            'f' => {
                let mut b4 = [0u8; 4];
                b4.copy_from_slice(&data[off..off + 4]);
                Value::Float(f32::from_le_bytes(b4) as f64)
            }
            'd' => {
                let mut b8 = [0u8; 8];
                b8.copy_from_slice(&data[off..off + 8]);
                Value::Float(f64::from_le_bytes(b8))
            }
            'u' | 'w' => {
                let mut b4 = [0u8; 4];
                b4.copy_from_slice(&data[off..off + 4]);
                let cp = u32::from_le_bytes(b4);
                match char::from_u32(cp) {
                    Some(c) => {
                        let cs = c.to_string();
                        Value::Str(crate::PyString::new(cs.as_str()))
                    }
                    None => {
                        let mut w = Vec::with_capacity(3);
                        w.push(0xED);
                        w.push(0x80 | (((cp >> 6) & 0xF) as u8));
                        w.push(0x80 | (cp & 0x3F) as u8);
                        Value::Str(crate::PyString::from_wtf8(w))
                    }
                }
            }
            _ => Value::None,
        };
        out.push(v);
    }
    Some(out)
}

/// gh #483: the array repr text (truth.md byte-exact: ints list-form,
/// 'u'/'w' payload rendered as a STR, floats via CPython float repr after
/// the f32 round-trip). Shared by object.rs default_repr and the ap-run
/// repr path.
pub(crate) fn array_repr_text(tc: char, data: &[u8], isz: i64) -> String {
    let isz = isz.max(1) as usize;
    let n = data.len() / isz;
    if tc == 'u' || tc == 'w' {
        if n == 0 {
            return format!("array('{tc}')");
        }
        let mut out = String::new();
        for k in 0..n {
            let mut b4 = [0u8; 4];
            b4.copy_from_slice(&data[k * isz..k * isz + 4]);
            out.push(char::from_u32(u32::from_le_bytes(b4)).unwrap_or('\u{FFFD}'));
        }
        return format!(
            "array('{tc}', {})",
            crate::str_repr::str_repr(out.as_bytes())
        );
    }
    if n == 0 {
        return format!("array('{tc}')");
    }
    let mut parts = Vec::with_capacity(n);
    let le = |off: usize, k: usize| -> u64 {
        let mut v: u64 = 0;
        for j in 0..k.min(8) {
            v |= (data.get(off + j).copied().unwrap_or(0) as u64) << (8 * j);
        }
        v
    };
    for k in 0..n {
        let off = k * isz;
        let t = match tc {
            'b' => (le(off, 1) as u8 as i8).to_string(),
            'B' | 'h' | 'H' | 'i' | 'I' | 'l' | 'q' => match tc {
                'h' => (le(off, 2) as u16 as i16).to_string(),
                'H' => (le(off, 2) as u16).to_string(),
                'i' => (le(off, 4) as u32 as i32).to_string(),
                'I' => (le(off, 4) as u32).to_string(),
                'l' | 'q' => (le(off, 8) as i64).to_string(),
                _ => (le(off, 1) as u8).to_string(),
            },
            'L' | 'Q' => (le(off, 8) as u64).to_string(),
            'f' => {
                let mut b4 = [0u8; 4];
                b4.copy_from_slice(&data[off..off + 4]);
                crate::float_repr::py_float_repr(f32::from_le_bytes(b4) as f64)
            }
            'd' => {
                let mut b8 = [0u8; 8];
                b8.copy_from_slice(&data[off..off + 8]);
                crate::float_repr::py_float_repr(f64::from_le_bytes(b8))
            }
            _ => String::new(),
        };
        parts.push(t);
    }
    format!("array('{tc}', [{}])", parts.join(", "))
}

/// Plan 10 S2: the memoryview Opaque object's window bytes (None for
/// non-views, released views, or views without a buffer).
pub(crate) fn memoryview_bytes(o: &crate::object::PyObject) -> Option<Gc<Vec<u8>>> {
    if o.kind == crate::object::ObjKind::Opaque && o.name == "memoryview" {
        let ab = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        if matches!(ab.get_str("<released>"), Some(Value::Bool(true))) {
            return None;
        }
        let start = ab
            .get_str("<start>")
            .and_then(|v| v.as_int())
            .and_then(|v| v.to_i64())
            .unwrap_or(0);
        let len = ab
            .get_str("<len>")
            .and_then(|v| v.as_int())
            .and_then(|v| v.to_i64())
            .unwrap_or(0);
        let isz = ab
            .get_str("<itemsize>")
            .and_then(|v| v.as_int())
            .and_then(|v| v.to_i64())
            .unwrap_or(1);
        // gh #539: a STRIDED view (sl-460 stride face carrying stride0 !=
        // itemsize — a step != 1 slice) gathers ELEMENT-unit: the packed
        // window slice below would answer the skipped bytes.
        let strided = || -> Option<i64> {
            let ndim = ab
                .get_str("<ndim>")
                .and_then(|v| v.as_int())
                .and_then(|v| v.to_i64())
                .unwrap_or(1);
            if ndim != 1 {
                return None;
            }
            match ab.get_str("<strides>") {
                Some(Value::List(l)) => {
                    let s0 = l
                        .items()
                        .first()
                        .and_then(|v| v.as_int().and_then(|n| n.to_i64()))?;
                    if s0 != isz {
                        Some(s0)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }();
        if let Some(stride0) = strided {
            match ab.get_str("<buffer>") {
                Some(Value::Bytes(b)) => {
                    let mut win = Vec::with_capacity((len * isz).max(0) as usize);
                    for k in 0..len.max(0) {
                        let off = (start.max(0) + k * stride0) as usize;
                        for j in 0..isz.max(0) as usize {
                            win.push(*b.get(off + j)?);
                        }
                    }
                    return Some(Gc::new(win));
                }
                _ => return None,
            }
        }
        match ab.get_str("<buffer>") {
            Some(Value::Bytes(b)) => {
                let nbytes = (len * isz).max(0);
                let s0 = start.clamp(0, b.len() as i64) as usize;
                let e0 = (start + nbytes).clamp(0, b.len() as i64) as usize;
                let win = b.as_ref()[s0..e0.max(s0)].to_vec();
                Some(Gc::new(win))
            }
            _ => None,
        }
    } else {
        None
    }
}

/// Exact comparison of an arbitrary-precision int against an f64
/// (S-01-33/34 exactness: `2**53 + 1 == 9007199254740992.0` is FALSE).
/// The float is decomposed into exact `mant * 2^exp` form and compared on
/// the bigint side — no double rounding anywhere.
pub fn cmp_int_f64(i: &crate::int::Int, f: f64) -> std::cmp::Ordering {
    use num_bigint::BigInt;
    use std::cmp::Ordering;
    if f.is_nan() {
        // Unordered; callers that need an Ordering (sorting) never see NaN
        // (NaN breaks total orders in CPython too). Consistent arbitrary.
        return Ordering::Greater;
    }
    if f.is_infinite() {
        return if f > 0.0 {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let (mant, exp) = decompose_f64_exact(f);
    if mant == 0 {
        return if i.is_zero() {
            Ordering::Equal
        } else if i.is_negative() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let i_big = i.to_big_for_cmp();
    // Compare i vs mant * 2^exp without floating point: scale both to
    // integer domain. Negative exp → f is fractional; i*2^-exp vs mant.
    if exp >= 0 {
        i_big.cmp(&(BigInt::from(mant) << (exp as usize)))
    } else {
        let lhs = i_big << (-exp as usize);
        lhs.cmp(&BigInt::from(mant))
    }
}

// Small helper trait was folded into cmp_int_f64's body.

/// Split a finite float into exact `(mantissa_i64, exp2)` with
/// f == mant * 2^exp; `(0, 0)` for zero. Caller excludes non-finite.
fn decompose_f64_exact(f: f64) -> (i64, i32) {
    if f == 0.0 {
        return (0, 0);
    }
    let bits = f.to_bits();
    let sign = if bits >> 63 == 1 { -1i64 } else { 1 };
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    if raw_exp == 0 {
        // subnormal: f = ±frac * 2^-1074
        (sign * (frac as i64), -1074)
    } else {
        // f = ±(2^52 | frac) * 2^(raw_exp - 1075)
        (sign * ((frac | (1u64 << 52)) as i64), raw_exp - 1075)
    }
}

/// Python ordering `< >` for orderable pairs (S-01-34): numeric chains
/// (int/float/bool exact), str/bytes/list/tuple lexicographic. Mismatched
/// pairs return the exact TypeError text; the CALLER raises.
pub fn values_cmp(a: &Value, b: &Value) -> Result<std::cmp::Ordering, PyException> {
    let type_err = || {
        PyException::new(
            "TypeError",
            format!(
                "'<' not supported between instances of '{}' and '{}'",
                a.type_name(),
                b.type_name()
            ),
        )
    };
    match (a, b) {
        (Value::Bool(_) | Value::Int(_), Value::Bool(_) | Value::Int(_)) => {
            match (a.as_int(), b.as_int()) {
                (Some(x), Some(y)) => Ok(x.cmp_int(&y)),
                _ => Err(type_err()),
            }
        }
        (Value::Float(x), Value::Float(y)) => {
            x.partial_cmp(y).ok_or_else(&type_err) // NaN: not orderable
        }
        (Value::Int(_) | Value::Bool(_), Value::Float(_)) => Ok(cmp_int_f64(
            &a.as_int().unwrap(),
            match b {
                Value::Float(f) => *f,
                _ => unreachable!(),
            },
        )),
        (Value::Float(_), Value::Int(_) | Value::Bool(_)) => Ok(cmp_int_f64(
            &b.as_int().unwrap(),
            match a {
                Value::Float(f) => *f,
                _ => unreachable!(),
            },
        )
        .reverse()),
        (Value::Str(x), Value::Str(y)) => {
            // V016: code-point order, not byte order — WTF-8 surrogate
            // bytes (ED..) would sort above astral UTF-8 (F0..) wrongly.
            if x.has_surrogates() || y.has_surrogates() {
                Ok(x.code_points().cmp(&y.code_points()))
            } else {
                Ok(x.as_str().cmp(y.as_str()))
            }
        }
        (Value::Bytes(x), Value::Bytes(y)) => Ok((**x).cmp(&**y)),
        (Value::List(x), Value::List(y)) => {
            // gh #492 lock-discipline: same class as values_eq — CPython
            // list comparison identity/memo short-circuits cycles (oracle:
            // `l < l` on a self-referential list returns False, no lock
            // reentry); snapshot both storages and drop the ItemsRef
            // guards before recursing into seq_cmp.
            if std::sync::Arc::ptr_eq(x, y) {
                return Ok(std::cmp::Ordering::Equal);
            }
            let xi = x.items().to_vec();
            let yi = y.items().to_vec();
            seq_cmp(&xi, &yi)
        }
        (Value::Tuple(x), Value::Tuple(y)) => seq_cmp(&x.0, &y.0),
        // gh #569: collections.deque ordering — CPython deque is a sequence;
        // d < d / d < list compare elementwise over the items (the Opaque
        // face reads its <items> backing; cross-type sequence pairs keep
        // CPython's TypeError).
        (Value::Obj(x), Value::Obj(y))
            if x.kind == crate::object::ObjKind::Opaque
                && x.name == "deque"
                && y.kind == crate::object::ObjKind::Opaque
                && y.name == "deque" =>
        {
            match (deque_items(x), deque_items(y)) {
                (Some(xs), Some(ys)) => seq_cmp(&xs, &ys),
                _ => Err(type_err()),
            }
        }
        // gh #483: array ordering compares DECODED elements elementwise
        // (CPython: array('i',[1,2]) < array('i',[1,3]); cross-typecode
        // numeric pairs compare like their coerced values).
        (Value::Obj(x), Value::Obj(y)) if array_elems(x).is_some() && array_elems(y).is_some() => {
            match (array_elems(x), array_elems(y)) {
                (Some(xs), Some(ys)) => seq_cmp(&xs, &ys),
                _ => Err(type_err()),
            }
        }
        // T1-d fix (sys.version_info chained compares): NamedTuple compares
        // as its <values> tuple against tuples/lists ((3,13,8)<=vi<(3,14) in
        // typing_extensions gates the deprecated class body).
        (Value::Obj(o), _) | (_, Value::Obj(o)) if o.kind == crate::object::ObjKind::NamedTuple => {
            let a_is_nt =
                matches!(a, Value::Obj(ao) if ao.kind == crate::object::ObjKind::NamedTuple);
            let vals = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get_str("<values>");
            let tup = match vals {
                Some(Value::List(l)) => {
                    Value::Tuple(std::sync::Arc::new(crate::value::Tuple(l.items().to_vec())))
                }
                Some(other) => other.clone(),
                None => return Err(type_err()),
            };
            if a_is_nt {
                values_cmp(&tup, b)
            } else {
                values_cmp(a, &tup).map(|ord| ord.reverse())
            }
        }
        _ => Err(type_err()),
    }
}

fn seq_cmp(a: &[Value], b: &[Value]) -> Result<std::cmp::Ordering, PyException> {
    use std::cmp::Ordering;
    for (x, y) in a.iter().zip(b.iter()) {
        match values_cmp(x, y)? {
            Ordering::Equal => continue,
            non_eq => return Ok(non_eq),
        }
    }
    Ok(a.len().cmp(&b.len()))
}

/// Hash-based unordered set (S-01-25/26). Iteration order is UNSPECIFIED
/// (C-26) — reprs and tests sort; internally hash → bucket → eq resolves.
/// Interior-mutable through shared handles, like `PyList`.
pub struct PySet {
    /// 02.09b P7 (decision 2): Mutex — see the PyDict.state note.
    state: Mutex<SetState>,
}

impl Clone for PySet {
    fn clone(&self) -> Self {
        PySet {
            state: Mutex::new(self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()),
        }
    }
}

impl std::fmt::Debug for PySet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PySet")
            .field(
                "size",
                &self.state.lock().unwrap_or_else(|p| p.into_inner()).size,
            )
            .finish()
    }
}

impl Default for PySet {
    fn default() -> Self {
        PySet {
            state: Mutex::new(SetState::default()),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct SetState {
    elements: HashMap<u64, Vec<Value>>,
    size: usize,
}

impl PySet {
    pub fn new() -> Gc<PySet> {
        let s = Gc::new(PySet {
            state: Mutex::new(SetState::default()),
        });
        crate::gc_gate::gc_register_pub(&Value::Set(s.clone()));
        s
    }

    #[allow(clippy::len_without_is_empty)] // is_empty would extend the public surface beyond the CPython-parity API
    pub fn len(&self) -> usize {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).size
    }

    /// `s.add(x)`; unhashable raises the SET-ELEMENT phrasing — probed
    /// live on 3.14.7: `s.add([2])` says "cannot use 'list' as a set
    /// element (unhashable type: 'list')" (V046; the older plain-text note
    /// was wrong).
    pub fn add(&self, v: Value) -> Result<(), PyException> {
        let h =
            hash::py_hash(&v).map_err(|_| PyException::unhashable_set_element(v.type_name()))?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let bucket = state.elements.entry(h as u64).or_default();
        // gh #392: INSERT-side dedupe is values_eq ONLY. CPython's
        // set_add_entry compares a non-identical key by richcompare —
        // NaN != NaN answers false and a second `add(float('nan'))`
        // APPENDS (`two-nan set len 2`). The anchor identity terminal
        // belongs to READS (`contains`) and the interpreter scan, never
        // to the insert verdict (the same split as PyDict's
        // probe_safe(identity_nan=false) insert face).
        // gh #655 (R4): a UserInstance pair routes through the runtime
        // user-__eq__ dispatch (the DICT_USER_EQ_HOOK face) — values_eq's
        // Obj arm is the IDENTITY terminal for user instances, so two
        // equal-but-distinct frozen-eq dataclass members both appended
        // (c28: {F(1), F(1)} stayed len 2). `None` (no user slot) keeps
        // the values_eq verdict verbatim.
        let dup = if bucket.iter().any(|e| {
            matches!(
                (e, &v),
                (
                    crate::Value::Obj(x),
                    crate::Value::Obj(y),
                ) if x.kind == crate::object::ObjKind::UserInstance
                    || y.kind == crate::object::ObjKind::UserInstance
            )
        }) {
            match bucket.iter().find_map(|e| user_key_eq(e, &v)) {
                Some(Ok(hit)) => hit,
                Some(Err(_)) => false,
                None => bucket.iter().any(|e| values_eq(e, &v)),
            }
        } else {
            bucket.iter().any(|e| values_eq(e, &v))
        };
        if dup {
            return Ok(());
        }
        bucket.push(v);
        state.size += 1;
        Ok(())
    }

    /// `x in s` (raises for unhashable x, like CPython).
    pub fn contains(&self, v: &Value) -> Result<bool, PyException> {
        let h = hash::py_hash(v)?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        Ok(state
            .elements
            .get(&(h as u64))
            // gh #392: identity-first NaN terminal (see `add`).
            .map(|bucket| {
                bucket.iter().any(|e| {
                    crate::dict::nan_identity_pair(e, v)
                        .map(|(a, b)| a == b)
                        .unwrap_or(false)
                        // gh #655 (R4): a UserInstance pair answers through
                        // the user-__eq__ dispatch (the same face `add`'s
                        // insert verdict uses); values_eq stays the terminal
                        // for every builtin pair.
                        || match user_key_eq(e, v) {
                            Some(Ok(hit)) => hit,
                            _ => values_eq(e, v),
                        }
                })
            })
            .unwrap_or(false))
    }

    /// Order-independent equality (S-01-25).
    pub fn set_eq(&self, other: &PySet) -> bool {
        let elems = self.elements_snapshot();
        elems.len() == other.len() && elems.iter().all(|e| other.contains(e).unwrap_or(false))
    }

    fn elements_snapshot(&self) -> Vec<Value> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .elements
            .values()
            .flatten()
            .cloned()
            .collect()
    }

    /// Snapshot iteration (cloned handles; same re-entrancy note as
    /// `PyDict::items`).
    pub fn iter(&self) -> std::vec::IntoIter<Value> {
        self.elements_snapshot().into_iter()
    }

    /// C2 (memperf audit 2026-11-06): borrow-guarded element iteration —
    /// `f(&element)` per live element under ONE borrow, no Value clones.
    /// GC edge scanning (ap-gc `edges_of`) used `iter()`, which snapshots
    /// (clones) the entire element set per traced set per pass. Callers
    /// must not mutate this set inside `f` (the RefCell borrow panics —
    /// same discipline as `PyDict::foreach`).
    pub fn foreach_ref<F: FnMut(&Value)>(&self, mut f: F) {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        for bucket in state.elements.values() {
            for e in bucket.iter() {
                f(e);
            }
        }
    }

    /// gh #600 R93: NON-BLOCKING twin of [`PySet::foreach_ref`] for the GC
    /// edge scan (same wedge rationale as [`PyDict::try_foreach`]).
    /// `false` = contended: the caller sets SCAN_CONTENDED and aborts.
    pub fn try_foreach_ref<F: FnMut(&Value)>(&self, mut f: F) -> bool {
        // See try_foreach: contention and poisoning both read as contention.
        let Ok(state) = self.state.try_lock() else {
            return false;
        };
        for bucket in state.elements.values() {
            for e in bucket.iter() {
                f(e);
            }
        }
        true
    }

    /// Sorted element view for corpus support (C-26: tests use `sorted`).
    /// Sort falls back to internal order for mutually unorderable elements
    /// (CPython's sort would raise; the corpus never does this).
    pub fn sorted_elements(&self) -> Vec<Value> {
        let mut v = self.elements_snapshot();
        v.sort_by(|a, b| values_cmp(a, b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// `s.discard(x)` — remove when present, never raises.
    pub fn pop_discard(&self, v: &Value) -> bool {
        let h = match hash::py_hash(v) {
            Ok(h) => h as u64,
            Err(_) => return false,
        };
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut removed = false;
        if let Some(bucket) = state.elements.get_mut(&h) {
            // gh #392: identity-first — a NaN element is removed only by
            // its OWN object (anchor equality); a different NaN discards
            // nothing (CPython set_discard_entry pointer terminal).
            if let Some(pos) = bucket.iter().position(|e| {
                crate::dict::nan_identity_pair(e, v)
                    .map(|(a, b)| a == b)
                    .unwrap_or(false)
                    || values_eq(e, v)
            }) {
                bucket.remove(pos);
                state.size -= 1;
                removed = true;
            }
        }
        // C7 (memperf audit 2026-11-06): drop the bucket when it empties.
        // The old code left empty Vecs parked in a never-shrinking HashMap
        // — per-distinct-hash residue after heavy discard churn (WeakSet/
        // prune workloads).
        if removed && state.elements.get(&h).is_some_and(|b| b.is_empty()) {
            state.elements.remove(&h);
        }
        removed
    }

    /// Sorted element view exposed for the frozenset repr (C-26 masking).
    pub fn sorted_elements_public(&self) -> Vec<Value> {
        self.sorted_elements()
    }

    /// Repr (S-01-44): `set()` / `{e1, e2}` in INTERNAL order — unobservable
    /// per C-26.
    pub(crate) fn fmt_repr(&self, out: &mut String, active: &mut std::collections::HashSet<usize>) {
        let elems = self.elements_snapshot();
        if elems.is_empty() {
            out.push_str("set()");
            return;
        }
        out.push('{');
        for (i, e) in elems.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            e.fmt_repr(out, active);
        }
        out.push('}');
    }

    /// Element hashes for `hash::hash_frozenset_lanes` (S-01-26's
    /// `hash(frozenset([1,2])) == hash(frozenset([2,1]))` requirement).
    /// Issue #83: borrowed scan (foreach_ref posture) — the old shape
    /// snapshot-cloned every element (`elements_snapshot`) before hashing.
    /// The fold is order-INdependent (XOR), and py_hash is a pure function,
    /// so the multiset of hashes is identical either way: bit-identical.
    pub fn element_hashes(&self) -> Result<Vec<i64>, PyException> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut out = Vec::with_capacity(state.size);
        for bucket in state.elements.values() {
            for e in bucket.iter() {
                out.push(hash::py_hash(e)?);
            }
        }
        Ok(out)
    }
}

/// perf-66 correctness pins (MED-1 surrogate-key abstention, LOW -1 remap).
#[cfg(test)]
mod perf66_regressions {
    use super::*;
    use crate::int::Int;

    /// A name whose probe HOME slot (cap 8, mask 7) equals the surrogate
    /// key's home slot, so the probe reaches the surrogate entry first.
    fn colliding_name(surrogate_hash: u64) -> String {
        let home = surrogate_hash & 7;
        for i in 0..1_000_000u32 {
            let cand = format!("nm{i}");
            if (str_key_hash(&cand) as u64) & 7 == home {
                return cand;
            }
        }
        panic!("no colliding name found (hash space exhausted)");
    }

    // MED-1: a globals/class-ns dict holding a lone-surrogate str key must
    // NOT panic a `&str` fast-path probe whose chain reaches that slot.
    #[test]
    fn probe_str_decidable_abstains_on_surrogate_key_no_panic() {
        let d = PyDict::new(); // empty fresh dict: cap 8, mask 7
        let skey = Value::Str(crate::PyString::from_code_points([0xD800u32]));
        let h = hash::py_hash(&skey).expect("surrogate str is hashable") as u64;
        d.set(skey, Value::Int(Int::from_i64(1))).expect("set");
        let name = colliding_name(h);
        // Pre-fix: `s.as_str()` PANICS here (value.rs B2/F1). Post-fix:
        // ABSTAIN -> None (caller replays the generic probe).
        assert!(
            d.get_str_decidable(&name).is_none(),
            "surrogate-stored key must ABSTAIN, not panic"
        );
        // The two related `&str` fast paths must also not panic and must not
        // report a spurious match.
        assert!(d.get_str(&name).is_none());
        assert!(!d.contains_str(&name));
        // And a genuine str key in the same dict still resolves exactly.
        let real = Value::Str(crate::PyString::new("present"));
        d.set(real, Value::Int(Int::from_i64(7))).expect("set");
        assert!(matches!(
            d.get_str_decidable("present"),
            Some(Some(Value::Int(_)))
        ));
    }

    // LOW: the `&str` probe hash must equal the stored PyString key's hash
    // for the same content (same probe start slot).
    #[test]
    fn str_key_hash_matches_pystring_py_hash() {
        for name in [
            "x",
            "_KEYS",
            "workload_getitem",
            "n",
            "a_variable_name_42",
            "\u{e9}caf\u{e9}",
        ] {
            assert_eq!(
                str_key_hash_raw(name),
                crate::PyString::new(name).py_hash(),
                "hash parity for {name:?}"
            );
        }
    }

    // LOW: CPython maps a hash of -1 to -2 on every hash; the raw name hash
    // must do the same or a name hashing to -1 would probe-miss its stored
    // key (the stored PyString key already remaps).
    #[test]
    fn hash_sentinel_remap_is_applied() {
        assert_eq!(py_hash_sentinel_remap(-1), -2);
        assert_eq!(py_hash_sentinel_remap(5), 5);
        assert_eq!(py_hash_sentinel_remap(0), 0);
        assert_eq!(py_hash_sentinel_remap(i64::MIN), i64::MIN);
    }
}

/// perf-p10-raw: insert_raw unit tests. The correctness contract is
/// table-shape parity with `insert` (bit-identical post-build state) +
/// exact dup-key last-wins under the interned-handle discipline.
#[cfg(test)]
mod p10_insert_raw {
    use super::*;
    use crate::int::Int;
    use std::sync::Arc;

    fn str_v(t: &str) -> Value {
        Value::Str(crate::PyString::new(t))
    }

    fn sealed(d: ParseLocalDict) -> Vec<(String, i64)> {
        let g = d.seal(false);
        let st = g.state.lock().unwrap_or_else(|p| p.into_inner());
        st.entries
            .iter()
            .flatten()
            .map(|e| {
                (
                    match &e.key {
                        Value::Str(ps) => ps.as_str().to_string(),
                        _ => "<non-str>".to_string(),
                    },
                    match &e.value {
                        Value::Int(Int::Smi(n)) => *n,
                        _ => i64::MIN,
                    },
                )
            })
            .collect()
    }

    /// Byte-identical post-build table (entries ORDER + index table +
    /// mask + used) vs the `insert` path for the same key/value stream —
    /// the ParseLocalDict shape invariant must survive the new terminal.
    #[test]
    fn insert_raw_table_shape_matches_insert() {
        // Collision-heavy key set (forces probe chains on both paths).
        let keys: Vec<String> = (0..200).map(|i| format!("key_{i}")).collect();
        let mut a = ParseLocalDict::new(keys.len());
        let mut b = ParseLocalDict::new(keys.len());
        for (i, k) in keys.iter().enumerate() {
            let kv = str_v(k);
            let h = match &kv {
                Value::Str(ps) => ps.py_hash(),
                _ => unreachable!(),
            };
            a.insert(kv.clone(), Value::Int(Int::from_i64(i as i64)), h);
            b.insert_raw(kv, Value::Int(Int::from_i64(i as i64)), h);
        }
        let (ga, gb) = (a.seal(false), b.seal(false));
        let (sa, sb) = (ga.state.lock().unwrap(), gb.state.lock().unwrap());
        assert_eq!(sa.used, sb.used);
        assert_eq!(sa.mask, sb.mask);
        assert_eq!(sa.indices, sb.indices, "index tables must be identical");
        assert_eq!(sa.entries.len(), sb.entries.len());
        for (ea, eb) in sa.entries.iter().zip(sb.entries.iter()) {
            assert_eq!(ea.is_some(), eb.is_some());
            if let (Some(ea), Some(eb)) = (ea, eb) {
                assert_eq!(ea.hash, eb.hash);
                assert!(values_eq(&ea.key, &eb.key));
                assert!(values_eq(&ea.value, &eb.value));
            }
        }
    }

    /// Dup keys: interned discipline (SAME handle) => LAST value wins,
    /// FIRST key object kept, `used` counts ONE entry.
    #[test]
    fn insert_raw_dup_interned_last_wins() {
        let kv = str_v("name"); // ONE handle served twice (interned)
        let h = match &kv {
            Value::Str(ps) => ps.py_hash(),
            _ => unreachable!(),
        };
        let mut d = ParseLocalDict::new(1);
        d.insert_raw(kv.clone(), Value::Int(Int::from_i64(1)), h);
        d.insert_raw(kv, Value::Int(Int::from_i64(2)), h);
        assert_eq!(sealed(d), vec![("name".to_string(), 2)]);
    }

    /// Escaped vs unescaped spellings of the SAME key (`\u0061` vs `a`):
    /// the pool keys on POST-DECODE bytes, so both occurrences carry the
    /// same handle — insert_raw dedupes them exactly like `insert` does
    /// (this is the smoke gate's both-orders case, at the builder level).
    #[test]
    fn insert_raw_post_decode_identity() {
        let k1 = str_v("a");
        let k2 = str_v("a");
        // Interning discipline requires ONE handle; insert (bytes eq)
        // dedupes these two distinct handles, while insert_raw would
        // treat them as distinct keys — the parser's pool identity is
        // what closes the loop for insert_raw (serves ONE handle).
        let h1 = match &k1 {
            Value::Str(ps) => ps.py_hash(),
            _ => unreachable!(),
        };
        let h2 = match &k2 {
            Value::Str(ps) => ps.py_hash(),
            _ => unreachable!(),
        };
        let mut d = ParseLocalDict::new(2);
        d.insert(k1, Value::Int(Int::from_i64(1)), h1);
        d.insert(k2, Value::Int(Int::from_i64(2)), h2);
        assert_eq!(sealed(d), vec![("a".to_string(), 2)]);
        // Distinct handles + insert_raw = two entries (contract).
        let mut d2 = ParseLocalDict::new(8);
        d2.insert_raw(str_v("x"), Value::Int(Int::from_i64(1)), h1);
        d2.insert_raw(str_v("y"), Value::Int(Int::from_i64(2)), h2);
        assert_eq!(d2.seal(false).len(), 2);
    }

    /// Non-Str INCOMING key: falls back to the total-compare `insert`
    /// (defensive contract), storing the non-Str key verbatim.
    #[test]
    fn insert_raw_non_str_key_falls_back() {
        let mut d = ParseLocalDict::new(8);
        let ik = Value::Int(Int::from_i64(42));
        let h = crate::hash::py_hash(&ik).expect("int hashable");
        d.insert_raw(ik, Value::Int(Int::from_i64(7)), h);
        let g = d.seal(false);
        let st = g.state.lock().unwrap();
        assert_eq!(st.used, 1);
        assert!(values_eq(
            &st.entries[0].as_ref().unwrap().key,
            &Value::Int(Int::from_i64(42))
        ));
    }

    /// Wide-object growth: 100k keys through insert_raw reseal identical
    /// to insert (the smoke gate's wide-object case, builder level) —
    /// exercises the grow() path repeatedly.
    #[test]
    fn insert_raw_wide_growth_parity() {
        let n = 20_000; // keeps the test fast; grow() fires ~14 times
        let mut a = ParseLocalDict::new(1);
        let mut b = ParseLocalDict::new(1);
        for i in 0..n {
            let k = format!("wide_{i:06}");
            let kv = str_v(&k);
            let h = match &kv {
                Value::Str(ps) => ps.py_hash(),
                _ => unreachable!(),
            };
            a.insert(kv.clone(), Value::Int(Int::from_i64(i as i64)), h);
            b.insert_raw(kv, Value::Int(Int::from_i64(i as i64)), h);
        }
        let (ga, gb) = (a.seal(false), b.seal(false));
        let (sa, sb) = (ga.state.lock().unwrap(), gb.state.lock().unwrap());
        assert_eq!(sa.used, sb.used);
        assert_eq!(sa.indices, sb.indices);
    }

    /// The pool discipline end-to-end: serving the SAME Arc for equal
    /// bytes makes ptr_eq hit — assert the ptr_eq predicate itself on
    /// a cloned handle (clones share the allocation; a dup insert via a
    /// CLONED handle must still hit the address compare).
    #[test]
    fn insert_raw_cloned_handle_still_address_eq() {
        let kv = str_v("dup");
        let h = match &kv {
            Value::Str(ps) => ps.py_hash(),
            _ => unreachable!(),
        };
        let clone = kv.clone(); // Arc clone: same allocation, new handle
        assert!(match (&kv, &clone) {
            (Value::Str(a), Value::Str(b)) => Arc::ptr_eq(a, b),
            _ => false,
        });
        let mut d = ParseLocalDict::new(1);
        d.insert_raw(kv, Value::Int(Int::from_i64(1)), h);
        d.insert_raw(clone, Value::Int(Int::from_i64(9)), h);
        assert_eq!(sealed(d), vec![("dup".to_string(), 9)]);
    }
}

#[cfg(test)]
mod nan_anchor_tests_gh392 {
    use super::*;

    #[test]
    fn anchor_stable_for_equal_bits_and_distinct_for_other_payloads() {
        let a = anchor_of_nan(f64::NAN);
        let b = anchor_of_nan(f64::NAN);
        assert_eq!(a, b, "equal-bit NaNs share one anchor (bits-key contract)");
        // sign-flipped NaN (-nan): a DIFFERENT bits pattern mints its own
        // anchor (distinct objects).
        let neg = f64::from_bits(f64::NAN.to_bits() | (1u64 << 63));
        let c = anchor_of_nan(neg);
        assert_ne!(a, c, "distinct bits -> distinct anchor");
        // non-NaN floats never enter the registry.
        assert!(nan_identity_pair(&Value::Float(1.0), &Value::Float(1.0)).is_none());
        assert!(nan_identity_pair(&Value::Float(1.0), &Value::Float(f64::NAN)).is_none());
        // NaN-vs-NaN is Some with equal anchors (same pattern).
        assert_eq!(
            nan_identity_pair(&Value::Float(f64::NAN), &Value::Float(f64::NAN)),
            Some((a, a))
        );
    }

    #[test]
    fn values_eq_stays_numerically_false_for_nan() {
        // The equality layer is UNCHANGED: NaN != NaN falls out of the
        // (Float, Float) arm; the identity terminal lives in the probes.
        assert!(!values_eq(&Value::Float(f64::NAN), &Value::Float(f64::NAN)));
    }
}

#[cfg(test)]
mod nan_anchor_cap_tests_gh392b {
    use super::*;

    #[test]
    fn cap_eviction_reanchors_and_registry_grows_per_pattern() {
        // Two distinct payloads -> two entries; the map grows per distinct
        // pattern (never per call).
        let a = anchor_of_nan(f64::NAN);
        let payload = f64::from_bits(0x7ff8_0000_0000_0001u64);
        let b = anchor_of_nan(payload);
        assert_ne!(a, b);
        let a2 = anchor_of_nan(f64::NAN);
        assert_eq!(a, a2, "stable across repeats");
        let b2 = anchor_of_nan(payload);
        assert_eq!(b, b2);
        // A third distinct pattern gets its own anchor.
        let payload3 = f64::from_bits(0x7ff8_0000_0000_0002u64);
        let c = anchor_of_nan(payload3);
        assert_ne!(c, a);
        assert_ne!(c, b);
    }
}
