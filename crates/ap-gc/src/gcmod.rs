//! ap-gc — the cycle collector (leaf 02.04 STAGE 1).
//!
//! STAGE 1 keeps `Gc<T> = Arc<T>` (the MMTk swap is STAGE 2,
//! docs/gc-mmtk-swap.md) and adds a CPython-shaped CYCLE COLLECTOR:
//!
//! - A global REGISTRY of every GC-tracked allocation (`Value` clones keyed
//!   by payload address; `ap-obj::gc_gate::gc_register` feeds it at each
//!   container/object allocation site).
//! - `collect()` uses CPython's SUBTRACT-REFS invariant (gcmodule.c
//!   `subtract_refs`+`move_unreachable` collapsed into one pass): an object
//!   whose Arc strong count exceeds the number of inbound registry-graph
//!   edges has an external referee (root dict, live frame, native stack
//!   temporary) and is reachable; the rest are garbage. This needs NO root
//!   scanning of the Rust stack — every mutator reference outside the
//!   object graph simply shows up as `strong_count > internal_edges`,
//!   which is why the algorithm is safe for an Arc-hosting interpreter.
//! - Unreachable acyclic garbage dies by the plain Arc cascade once the
//!   registry clone drops; true cycles are broken because every member's
//!   registry clone was one of its inbound edges and all are dropped in
//!   the same pass.
//! - Finalizers (`__del__`) fire exactly once per object via the ap-run
//!   bridge at sweep (C-20/C-21); weakref callbacks fire once when the
//!   target dies (C-22); gc.callbacks observe start/stop (gc006).
//!
//! NOT in stage 1: generations (threshold t1/t2 stored for round-trip
//! only), moving collection, thread handshakes (single-threaded v0).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use ap_obj::dict::PyDict;
use ap_obj::int::Gc;
use ap_obj::value::Value;

// Issue #88 measurement: the P10 json.loads profile showed the collector
// ladder's address-keyed maps (registry/seq_of/young/mid/counts/visited/
// scope) spending SipHash (std DefaultHasher) on every probe/insert —
// ~30% of mutator samples landed inside ap_gc::gcmod under a
// fresh-object-dense burst. These maps are keyed by PROCESS-PRIVATE Arc
// payload addresses: they never cross a process boundary, never appear in
// Python-visible output, and their iteration order was already random per
// process (RandomState re-seeds every run; only seq_of VALUES, never key
// order, are observable — the sweep sorts by seq explicitly). Swapping to
// the rustc-Fx multiply/rotate hasher (ap_obj::namehash, the issue #66
// precedent) is semantics-neutral and ~10x cheaper per hash op.
type FxAddrMap<V> = HashMap<usize, V, ap_obj::namehash::FxBuildHasher>;
type FxAddrSet = HashSet<usize, ap_obj::namehash::FxBuildHasher>;

pub(crate) use crate::weakbridge;

/// One tracked allocation. The registry holds a `Value` clone — one strong
/// count above the mutator's references — exactly the role of CPython's gc
/// header membership.
pub(crate) struct Tracked {
    pub value: Value,
}

// ---------------------------------------------------------------------------
// 02.09b (P6): the collector's state is PROCESS-GLOBAL now. The old
// thread_local RefCell/Cell blocks worked only while the GIL made every
// collection and every allocation mutually exclusive; the flip (P7) makes
// every mutator thread an allocator AND a potential collector. The state
// moves to process-global Mutex/atomics behind accessor fns (the
// no-thread_local-for-cross-thread-visible-state rule). Semantics are
// byte-identical under the GIL (uncontended Mutex == RefCell borrow) and
// the gc slice (gcmod.rs:43-45 SCAN_CONTENDED semantics) pins it.
//
// Lock discipline: REG_LOCK guards REGISTRY/SEQ_OF/YOUNG/MID together (the
// registry family is mutated in coupled ways — gc_register inserts into
// three maps in one critical section; the sweep removes from three in one
// critical section) so no pass ever observes a half-registered entry.
// Finalizers/callbacks (user code) NEVER run under any of these locks.
// ---------------------------------------------------------------------------

/// Registry-family payload (see REG_LOCK above).
#[derive(Default)]
struct RegState {
    /// The allocation registry: address -> tracked handle. Address keys are
    /// Arc payload pointers, stable for the object's life (the registry
    /// clone keeps the count >= 1, so addresses are never recycled while
    /// tracked — C-21's no-slot-reuse-re-fire requirement).
    registry: FxAddrMap<Tracked>,
    /// Registration sequence (creation order for finalizer ordering, gc002).
    seq: u64,
    seq_of: FxAddrMap<u64>,
    /// Objects registered since the last gen-0 (automatic) pass. Gen-0
    /// collections scan ONLY these; full passes scan the whole registry.
    /// Maintained by gc_register (insert) and collect_gen (drain on gen-0,
    /// refill from the registry on full passes).
    young: FxAddrSet,
    /// Mid-age objects: promoted by gen-0 passes, NOT yet scanned by a
    /// gen-1 pass. A gen-1 pass scans YOUNG ∪ MID and clears MID (its
    /// survivors are old until the next full pass). Maintained by
    /// collect_gen only.
    mid: FxAddrSet,
}

fn reg_state() -> &'static Mutex<RegState> {
    static REG_STATE: std::sync::OnceLock<Mutex<RegState>> = std::sync::OnceLock::new();
    REG_STATE.get_or_init(|| Mutex::new(RegState::default()))
}

/// gc.set_threshold/get_threshold (t0 = objects between auto-collections;
/// t1/t2 stored for round-trip only — stage 1 has no generation model).
///
/// Fix-C: the default t0 is 7000, 10x CPython's 700. Divergence rationale
/// (recorded — this is a deliberate, documented divergence from CPython's
/// DEFAULTS, not from its OBSERVABLE surface: gc016 pins only the
/// threshold's shape/round-trip, and the corpus never pins GC timing per
/// C-23/D1): each auto pass here costs ~1-2µs per scanned object
/// (subtract-refs seeding + edge count + mark + sweep over Arc handles)
/// vs CPython's ~10ns (memmove'd nursery + straight refcount fields). At
/// t0=700 the amortized GC tax on allocation-heavy code (json.loads
/// mints ~100k containers) measured 3-8x wall-clock; t0=7000 restores
/// the same amortized overhead budget CPython spends. Cadence remains
/// tunable per-program via gc.set_threshold (respected verbatim) and
/// APX_GC_THRESHOLD at entry.
fn thresholds() -> &'static Mutex<(usize, usize, usize)> {
    static THRESHOLDS: std::sync::OnceLock<Mutex<(usize, usize, usize)>> =
        std::sync::OnceLock::new();
    THRESHOLDS.get_or_init(|| Mutex::new((7000, 10, 10)))
}

// ---------------------------------------------------------------------------
// #88: workload-adaptive young-gen trigger.
//
// Measurement (this issue, release build @ 76be1096, P10 1MiB loads loop,
// sample profile): after the collector's address maps moved to the Fx
// hasher, ~35-40% of the loads row still sat in flush_pending ->
// collect_gen; the static ablation APX_GC_THRESHOLD=30000 (+) recovered
// ~40% of wall clock, while t0=2M (no young passes at all) only added a
// few more percent — i.e. the PER-PASS fixed cost of the young ladder
// (flush drain + COLLECT/REG lock round trips + root-seed replay +
// young/mid bookkeeping + scratch rehash) dominates at the 7000 cadence
// for fresh-object-dense bursts, not the O(scope) edge scan itself.
//
// The adaptive rule keeps the SAFE cadence for live-accumulating heaps
// (import-heavy probes, the OOM campaign fences) and stretches ONLY when
// successive passes prove the young set is mostly garbage (dying-young
// workloads): after each automatic young pass, if the pass swept ZERO
// registry rows, a streak forms; after ADAPTIVE_STREAK (3) consecutive
// zero-sweep passes the effective target doubles, and further streaked
// passes keep doubling up to the cap (4x base, ADAPTIVE_T0_CAP_MUL, so
// uncollected garbage is bounded); any pass that DOES sweep snaps back to
// base. Explicit
// gc.collect()/gc.set_threshold() semantics are untouched: get_threshold
// reports the USER values, the env ablation still overrides the base, and
// the growth-triggered major GC (reg_len > 100k && > 2x last full) is
// unchanged. t0==0 still disables auto-collection entirely.
// Escape hatch (default ON): APX_GC_ADAPTIVE=0 freezes the target at base.
// ---------------------------------------------------------------------------

/// Current adaptive target (0 = never adjusted; the ladder reads max(base, x)).
static ADAPTIVE_T0: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Consecutive automatic young passes that reclaimed ZERO registry rows.
static ZERO_SWEEP_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Whether the young pass that just ran swept anything (updated by
/// collect_gen_inner's stats step; set on aborted passes so a
/// SCAN_CONTENDED no-op can never count toward the streak).
static LAST_SWEEP_NONZERO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Multiplicative cap on the base threshold. Memory stays bounded
/// independently: the gen-1 cascade sweeps the accumulated young/mid set
/// every 10 ladder fires (stretched cadence included), and the
/// growth-triggered major (reg_len > 100k && > 2x last full) still fires;
/// the cap is a second belt — at most cap*t0 rows register between young
/// passes.
const ADAPTIVE_T0_CAP_MUL: usize = 4;
/// Stretch after this many consecutive zero-sweep young passes.
const ADAPTIVE_STREAK: u32 = 3;

fn adaptive_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| match std::env::var("APX_GC_ADAPTIVE") {
        Ok(v) => v != "0",
        Err(_) => true,
    })
}

/// Lineage audit: APX_GC_DIAG is a process-lifetime switch — read once and
/// cache like adaptive_enabled(), so the per-pass env lookup drops off the
/// hot path.
fn gc_diag_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("APX_GC_DIAG").is_some())
}

/// Fold one finished automatic young pass into the target (called from the
/// ladder right after collect_gen(0/1) returns).
///
/// Signal (measured, not assumed): a young pass whose scope consists of
/// objects all externally-held at pass time sweeps NOTHING — subtract-refs
/// seeds them all reachable, so the pass is pure overhead at that moment
/// (their acyclic death rides the Arc cascade the instant the expression
/// ends; their cycle death is caught by the gen-1 cascade / growth major).
/// Only fresh-object-dense bursts inside long expressions (json.loads, big
/// dict/list builds) sustain a zero-sweep streak; heaps accumulating real
/// cycle garbage sweep > 0 at every pass and the streak never forms. A
/// pass that DOES sweep resets the target to base.
fn adjust_adaptive_target(t0: usize) {
    if !adaptive_enabled() || t0 == 0 {
        return;
    }
    let swept = LAST_SWEEP_NONZERO.swap(true, std::sync::atomic::Ordering::Relaxed);
    let streak = if swept {
        ZERO_SWEEP_STREAK.store(0, std::sync::atomic::Ordering::Relaxed);
        0
    } else {
        ZERO_SWEEP_STREAK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    };
    let next = if streak >= ADAPTIVE_STREAK {
        let cur = ADAPTIVE_T0
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(t0);
        (cur.saturating_mul(2)).min(t0.saturating_mul(ADAPTIVE_T0_CAP_MUL))
    } else {
        0
    };
    ADAPTIVE_T0.store(next, std::sync::atomic::Ordering::Relaxed);
    if gc_diag_enabled() {
        eprintln!("[GC-DIAG] swept={swept} streak={streak} target={next} base={t0}");
    }
}

/// Allocations since the last collection (gc.get_count()[0]).
static ALLOC_SINCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// gc.callbacks observers (callables; fired with (phase, info-dict)).
fn callbacks() -> &'static Mutex<Vec<Value>> {
    static CALLBACKS: std::sync::OnceLock<Mutex<Vec<Value>>> = std::sync::OnceLock::new();
    CALLBACKS.get_or_init(|| Mutex::new(Vec::new()))
}

/// gc.freeze/gc.unfreeze: addresses excluded from sweeping.
fn frozen() -> &'static Mutex<FxAddrSet> {
    static FROZEN: std::sync::OnceLock<Mutex<FxAddrSet>> = std::sync::OnceLock::new();
    FROZEN.get_or_init(|| Mutex::new(FxAddrSet::default()))
}

/// Addresses whose finalizer already ran: never fire again (C-21).
/// (Non-resurrected ones die at the sweep that ran them; resurrected
/// ones stay tracked and die silently at a later sweep.)
fn finalized_addrs() -> &'static Mutex<FxAddrSet> {
    static FINALIZED_ADDRS: std::sync::OnceLock<Mutex<FxAddrSet>> = std::sync::OnceLock::new();
    FINALIZED_ADDRS.get_or_init(|| Mutex::new(FxAddrSet::default()))
}

/// Addresses judged unreachable in the CURRENT collection (swept at the
/// retain below). sweep_weakrefs needs this because it runs before the
/// retain: registry membership alone can't see this cycle's deaths.
/// C5 (memperf audit 2026-11-06): HashSet, not Vec — the sweep probes
/// every weakref entry against it (the Vec made it O(WEAKREFS × deaths)
/// per collect and was fully cloned per pass).
fn garbage_now() -> &'static Mutex<FxAddrSet> {
    static GARBAGE_NOW: std::sync::OnceLock<Mutex<FxAddrSet>> = std::sync::OnceLock::new();
    GARBAGE_NOW.get_or_init(|| Mutex::new(FxAddrSet::default()))
}

/// Instrumentation totals (GCSTATS env / stress report).
static STATS: Mutex<GcStats> = Mutex::new(GcStats {
    collections: 0,
    objects_reclaimed: 0,
    cycles_collected: 0,
});

/// Set when a scan hit a contended borrow (heap mid-mutation). collect()
/// checks and aborts the cycle rather than collecting with a partial view.
/// 02.09b: PROCESS-GLOBAL — a collection running on thread A must observe
/// contention caused by thread B's live borrows (the flip).
static SCAN_CONTENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Weakref registration id (F2) — was per-thread, must be process-unique
/// once worker registrations can land from any mutator.
static WEAK_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Root dicts (module globals, builtins) wired by ap-run at entry.
fn root_dicts() -> &'static Mutex<Vec<Gc<PyDict>>> {
    static ROOT_DICTS: std::sync::OnceLock<Mutex<Vec<Gc<PyDict>>>> = std::sync::OnceLock::new();
    ROOT_DICTS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Root module namespaces.
fn root_module_ns() -> &'static Mutex<Vec<std::sync::Arc<PyDict>>> {
    static ROOT_MODULE_NS: std::sync::OnceLock<Mutex<Vec<std::sync::Arc<PyDict>>>> =
        std::sync::OnceLock::new();
    ROOT_MODULE_NS.get_or_init(|| Mutex::new(Vec::new()))
}

thread_local! {
    /// Per-thread mirror of ROOT_GEN_PROCESS — the seed-cache invalidation
    /// check compares against the process counter at each collect (see
    /// mark_reachable_scoped).
    static ROOT_GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A registered weak reference: the target address it watches, the token
/// `Value` handed to Python, and the optional callback. `dead` flips at
/// collect; ap-run fires callbacks and answers `ref()` calls from liveness.
pub struct WeakEntry {
    pub target: usize,
    pub token: Value,
    pub callback: Option<Value>,
    pub dead: bool,
    pub fired: bool,
    /// OOM-wave-1 (F2): identity of this registration = (registration seq,
    /// registration thread) — weakref_count_for/weakref_tokens_for index by
    /// creation order per target, and ap-run's WEAK_TOKENS carry the same
    /// seq so dead pairs can be pruned on both sides. Stable even while
    /// earlier entries are swap-removed out of the Vec.
    pub seq: u64,
}

#[derive(Clone, Copy, Default)]
pub struct GcStats {
    pub collections: u64,
    pub objects_reclaimed: u64,
    pub cycles_collected: u64,
}

impl GcStats {
    fn record(&mut self, reclaimed: u64, cycles: u64) {
        self.collections += 1;
        self.objects_reclaimed += reclaimed;
        self.cycles_collected += cycles;
    }
}

/// C6 (memperf audit 2026-11-06): per-collection scratch buffers. ONE
/// thread-local slot holds the buffers; `collect_gen` swaps them out for
/// the duration of the pass (owned struct — no RefCell guard held across
/// finalizer/callback user code) and swaps them back at the end, so every
/// steady-state pass reuses the previous pass's capacity and hash buckets.
/// A re-entrant collect (a `__del__` that calls gc.collect()) finds the
/// slot empty and runs on fresh locals; at restore time the slot wins by
/// first-writer (the outer pass restores last and simply drops its own).
#[derive(Default)]
struct Scratch {
    /// Edge counts for the scoped objects (rebuilt per pass, buckets kept).
    counts: FxAddrMap<usize>,
    /// The reachable-set DFS: visited + worklist.
    visited: FxAddrSet,
    queue: Vec<usize>,
    /// Edge buffer handed to `edges_of` per scanned object.
    kids: Vec<usize>,
    /// The generation scope set (gen-0: YOUNG; gen-1: MID ∪ YOUNG).
    scope: FxAddrSet,
    /// Addresses swept as garbage this pass (registry lookup staging).
    garbage: Vec<(usize, u64, Value)>,
    garbage_addrs: Vec<(usize, u64)>,
}

thread_local! {
    /// C6: the scratch slot (see `Scratch`).
    static SCRATCH: RefCell<Option<Scratch>> = const { RefCell::new(None) };
}

/// Borrow-or-own a scratch slot for one collection pass.
fn take_scratch() -> Scratch {
    SCRATCH.with(|s| s.borrow_mut().take()).unwrap_or_default()
}

/// Return the slot; if a nested pass already refilled it, drop ours.
fn restore_scratch(mut scratch: Scratch) {
    scratch.counts.clear();
    scratch.visited.clear();
    scratch.queue.clear();
    scratch.kids.clear();
    scratch.scope.clear();
    scratch.garbage.clear();
    scratch.garbage_addrs.clear();
    SCRATCH.with(|s| {
        let mut b = s.borrow_mut();
        if b.is_none() {
            *b = Some(scratch);
        }
    });
}

// ---------------------------------------------------------------------------
// Registration (ap-obj allocation sites -> ap_obj::gc_gate)
// ---------------------------------------------------------------------------

/// Register a freshly allocated container/object. Keyed by payload address;
/// duplicate registrations of a live object are no-ops. Registration is
/// suppressed while the collector is running finalizers (objects born in a
/// `__del__` are seen by the NEXT pass).
pub fn gc_register(v: &Value) {
    // hp-nursery (hot-path-parity 01): fresh containers land in a
    // thread-local LEDGER — one Vec push (~3ns) instead of the three-map
    // registry critical section (~220ns) + the ladder probe (~120ns).
    // Semantics (see pending_ledger() for the fence argument):
    // - gc.is_tracked / weakref_alive / get_objects / get_object_by_addr
    //   consult the ledger, so Python-visible registration state is
    //   IDENTICAL from the mint onward (gc007 pins fresh containers
    //   tracked). The registry catch-up happens inside the next collect.
    // - An object that dies before its flush never pays registry cost at
    //   all: its ledger row drops with the mutator reference and no
    //   registry entry ever existed (finalizers/weakref callbacks of
    //   ledger-resident objects fire at the flush pass, when the object
    //   is known-dead AND registry-visible — the same pass CPython's
    //   nursery deferred handling reports them in).
    // The ladder runs at flush time against the FLUSH BATCH size — the
    // pass cadence is allocation-count-driven exactly as before.
    // Detach the batch INSIDE the closure (the RefCell borrow must end
    // before flush_pending runs — its collect ladder re-enters
    // flush_all_pending, which would borrow-conflict).
    let batch = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.push(PendingRow {
            addr: value_addr(v),
            seq: 0,
            value: v.clone(),
        });
        if p.len() >= PENDING_BATCH {
            Some(std::mem::take(&mut *p))
        } else {
            None
        }
    });
    if let Some(batch) = batch {
        flush_pending(&batch);
    }
}

/// One ledger row: address (0 for scalars — dropped at flush), the
/// registration seq (stamped at flush, preserving creation order), and the
/// registry clone.
struct PendingRow {
    addr: usize,
    seq: u64,
    value: Value,
}

thread_local! {
    /// hp-nursery: THIS thread's unregistered-fresh container ledger.
    /// Thread-local BY DESIGN: rows are only referenced by their owning
    /// thread until the flush (a worker's rows promote through its channel
    /// into a worker-local ledger via the routed hook — the drain's
    /// gc_register call lands them in the main thread's ledger... which is
    /// exactly the pre-flush queue the main thread flushes at its next
    /// threshold or collect). Batch boundary is the ONLY sync point.
    static PENDING: RefCell<Vec<PendingRow>> = const { RefCell::new(Vec::new()) };
    /// Re-entrancy gate (the C10 pattern): flush_pending -> collect_gen ->
    /// flush_all_pending must not re-take the ledger the outer flush is
    /// mid-way through. The outer call owns it; the inner is a no-op.
    static FLUSHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };

}

/// OBJ-M3 (bughunt 2026-12-01): RAII guard for the FLUSHING re-entrancy gate.
/// The old code set the flag at flush_pending's head and cleared it at three
/// separate return sites; a panic in the flush ladder (a `__del__`/capsule
/// destructor / gc.callback that unwinds) skipped the clear, so FLUSHING
/// stayed true forever and every later `flush_pending` on that thread
/// silently returned - a permanent registration disable. Drop clears on EVERY
/// exit, panic included. `new()` returns `None` when already flushing (the
/// re-entrant inner call), matching the old `if FLUSHING.get() { return; }`.
struct FlushingGuard;
impl FlushingGuard {
    fn new() -> Option<Self> {
        FLUSHING.with(|f| {
            if f.get() {
                None
            } else {
                f.set(true);
                Some(FlushingGuard)
            }
        })
    }
}
impl Drop for FlushingGuard {
    fn drop(&mut self) {
        FLUSHING.with(|f| f.set(false));
    }
}

/// Flush batch size: rows batched between ladders. 2048 keeps the amortized
/// insert at ~1ns/mint while the flush pass's collect ladder check runs at
/// its old frequency relative to allocation (the ladder counts ROWS —
/// allocation-count cadence preserved — not registry inserts).
const PENDING_BATCH: usize = 2048;

/// The seq stamp for flush-time registration: allocation-order sequences
/// must survive batching (gc002 pins creation-order finalizer firing), so
/// rows carry their insertion index in the pending Vec and the flush stamps
/// seqs as a contiguous run starting at the next global seq.
static PENDING_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A ledger-resident address: registered-in-waiting. Observers
/// (is_tracked/weakref_alive/get_objects) MUST see these — a fresh container
/// held by Python is tracked from the mint (gc007).
fn pending_contains(addr: usize) -> bool {
    if addr == 0 {
        return false;
    }
    PENDING.with(|p| p.borrow().iter().any(|r| r.addr == addr))
}

/// Take a snapshot of this thread's ledger (Value clones) for observers that
/// enumerate (get_objects). Empty for other threads' rows — enumeration
/// semantics: CPython's get_objects reports objects visible to THIS thread's
/// heap view; cross-thread rows are reported when their owner flushes.
fn pending_values() -> Vec<Value> {
    PENDING.with(|p| p.borrow().iter().map(|r| r.value.clone()).collect())
}

/// Ledger lookup by address (get_object_by_addr arm).
fn pending_value_by_addr(addr: usize) -> Option<Value> {
    PENDING.with(|p| {
        p.borrow()
            .iter()
            .find(|r| r.addr == addr)
            .map(|r| r.value.clone())
    })
}

/// Flush EVERYTHING this thread holds (collect entry). The FLUSHING gate
/// makes the re-entrant inner call (flush -> collect -> this) a no-op: the
/// outer flush drained the ledger before invoking the collect, so there is
/// nothing left to flush — mirroring drain_worker_registrations' DRAINING.
fn flush_all_pending() {
    let e = std::env::var_os("APX_FLUSH_TRACE").is_some();
    // NO pre-set of FLUSHING here: the gate lives inside flush_pending
    // (a pre-set flag would make flush_pending classify THIS call as the
    // re-entrant inner and skip every flush — the registry-empty bug).
    let batch = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    if e {
        eprintln!("[FAP] batch={}", batch.len());
    }
    if batch.is_empty() {
        return;
    }
    flush_pending(&batch);
    // A re-entrant inner flush (from a `__del__` mint inside the collect
    // ladder) returns without touching the flag; if the OUTER flush ran,
    // it cleared it. Nothing to restore here.
    let _ = e;
}

/// Pending-row count (gc_tracked_len's ledger arm).
fn pending_len() -> usize {
    PENDING.with(|p| p.borrow().len())
}

/// hp-nursery: TEST/probe-visible flush of this thread's ledger. Not part
/// of the collector's public surface (doc-hidden): unit tests and probe
/// bins need to force the batch boundary to observe registry state between
/// mints; the interpreter path flushes at the collect seam.
#[doc(hidden)]
pub fn flush_test() {
    flush_all_pending();
}

/// Issue #173 (companion): flush THIS thread's ledger into the process-global
/// registry before the thread exits. A collect drains peer registrations
/// through the bridge-drain seam via `gc_register`, which LEDGERS the rows
/// on the COLLECTING thread (thread_local PENDING). Pre-flip that thread was
/// always the interpreter main thread (rows survived until its next flush);
/// post-02.09b a WORKER collect can leave drained rows sitting in the
/// exiting worker's ledger, where the thread_local drop frees the objects
/// with the registry never having seen them — the same permanent-silent-
/// loss class as the bridge-less sweep. ap-run calls this from
/// `uninstall_worker_thread` so a departing worker's rows reach the shared
/// registry (where the finalizer/weakref deferral above keeps `__del__`
/// bearing ones alive for the bridge owner's pass).
pub fn flush_thread_ledger() {
    flush_all_pending();
}

/// The batch-ladder counters: the OLD ALLOC_SINCE ladder fired the collect
/// check per REGISTRATION; the ledger fires it per FLUSH with the same
/// allocation-count cadence (PENDING_BATCH rows ≈ PENDING_BATCH allocs), so
/// the pass cadence is unchanged.
fn flush_pending(batch: &[PendingRow]) {
    // The re-entrancy gate lives HERE and is the ONLY recursion guard:
    // flush -> ladder -> collect_gen -> `__del__` -> gc_register ->
    // flush_pending MUST be a no-op, or the inner flush's ladder calls
    // collect_gen again while the outer collect_gen holds COLLECT —
    // self-deadlock (observed: gc014 hung at 1569+ mints; sample showed
    // collect_gen -> bridge_del -> attr_get -> PyObject::new ->
    // gc_register -> flush_pending -> collect_gen -> COLLECT.lock wait).
    // A mid-sweep batch skips registration entirely: the rows' objects
    // are seen by the NEXT pass — the pre-existing suppress_registration
    // rule. Plain get() (never replace(false): the owner below holds the
    // flag for the whole flush).
    let _flushing = match FlushingGuard::new() {
        Some(g) => g,
        None => return,
    };
    let run_start = PENDING_SEQ.fetch_add(batch.len() as u64, std::sync::atomic::Ordering::Relaxed);
    let mut young_new: Vec<usize> = Vec::new();
    let mut inserted: usize = 0;
    let suppress = weakbridge::suppress_registration();
    if std::env::var_os("APX_FLUSH_TRACE").is_some() {
        eprintln!(
            "[FLUSH] batch={} suppress={suppress} flushing={}",
            batch.len(),
            FLUSHING.with(|f| f.get())
        );
    }
    let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
    if std::env::var_os("APX_FLUSH_TRACE").is_some() {
        eprintln!("[FLUSH-LOOP] rows={} suppress={suppress}", batch.len());
    }
    for (i, row) in batch.iter().enumerate() {
        if suppress || row.addr == 0 || st.registry.contains_key(&row.addr) {
            if std::env::var_os("APX_FLUSH_TRACE").is_some() {
                eprintln!("[ROW-SKIP] i={i} addr={:x} suppress={suppress}", row.addr);
            }
            continue;
        }
        // hp-nursery DYING-YOUNG SHORTCUT (the nursery's promotion
        // boundary, Arc-shaped): a plain container whose ONLY live
        // reference at flush time is this ledger row (strong_count == 1)
        // is provably unreachable — no inbound edges of any kind (a
        // cycle member always carries >=1 internal inbound edge, so
        // sc >= 2; a cross-thread or stack-held clone reads sc >= 2).
        // It never enters the registry: the row drops here and the Arc
        // cascade frees the object — no registry insert, no young-set
        // entry, no pass ever scans it. This is the bulk-registration
        // nursery's dead-object fast path (CPython's nursery frees
        // dead-young objects by resetting the arena top; the same
        // objects here cost one row instead of a registration + a
        // scanned pass entry).
        //
        // Fence analysis (load-bearing):
        // - restricted to List/Dict/Set/Frozen: these have NO __del__
        //   surface (has_del is Obj-only), so skipping cannot skip a
        //   finalizer (gc001/gc002/gc009/gc014 stay exact — Obj
        //   instances ALWAYS register below).
        // - not weakrefable as builtins (gc005 matrix: list/dict NO);
        //   a Set with a weakref entry: the entry's target never gains
        //   a registry row, and sweep_weakrefs' `!contains_key` arm
        //   flips it dead at the same collect it would have flipped
        //   anyway (the pre-ledger path also reported it at the NEXT
        //   pass — timing identical).
        // - is_tracked/get_objects: a dead-at-flush object is
        //   unobservable by Python (no reference exists); omitting it
        //   from the projection matches CPython (dead objects are not
        //   in gc.get_objects()).
        if strong_count_of(&row.value) == 1
            && matches!(
                row.value,
                Value::List(_) | Value::Dict(_) | Value::Set(_) | Value::Frozen(_)
            )
        {
            if std::env::var_os("APX_FLUSH_TRACE").is_some() {
                eprintln!("[SHORTCUT] addr={:x} skipped (dead at flush)", row.addr);
            }
            continue;
        }
        let n = run_start + i as u64 + 1;
        st.seq = st.seq.max(n);
        st.seq_of.insert(row.addr, n);
        st.registry.insert(
            row.addr,
            Tracked {
                value: row.value.clone(),
            },
        );
        st.young.insert(row.addr);
        young_new.push(row.addr);
        inserted += 1;
    }
    let _ = inserted;
    // The ladder (verbatim cadence from the old gc_register; ALLOC_SINCE
    // counts ROWS = allocations).
    let n = ALLOC_SINCE.fetch_add(batch.len(), std::sync::atomic::Ordering::Relaxed) + batch.len();
    drop(st);
    // MID-COLLECT FLUSH: when a `__del__` mint flushes during a running
    // pass, the rows were suppressed (suppress=true skipped the inserts)
    // and the LADDER MUST NOT RUN — its collect_gen would block on COLLECT
    // (held by the outer pass): self-deadlock (gc014 hang, sample-proven:
    // collect_gen -> bridge_del -> gc_register -> flush_pending -> ladder
    // -> collect_gen -> COLLECT.lock wait). The rows ledger on; the next
    // collect after the pass sees them.
    if suppress {
        return;
    }
    let (t0, t1, t2) = *thresholds().lock().unwrap_or_else(|p| p.into_inner());
    if std::env::var_os("APX_FLUSH_TRACE").is_some() {
        eprintln!(
            "[FLUSH-END] inserted={inserted} alloc_total={n} enabled={} t0={t0}",
            ENABLED.load(std::sync::atomic::Ordering::Relaxed)
        );
    }
    if !ENABLED.load(std::sync::atomic::Ordering::Relaxed) || t0 == 0 {
        return;
    }
    // #88: the effective young trigger is max(base, adaptive). The adaptive
    // term only ever STRETCHES the cadence (see adjust_adaptive_target),
    // never shortens it, so gc016-style t0=1/3 unit expectations still fire
    // at the base cadence whenever passes sweep rows (a sweeping pass
    // resets the target to base) or the stretch streak has not formed.
    let target = ADAPTIVE_T0
        .load(std::sync::atomic::Ordering::Relaxed)
        .max(t0);
    if n < target {
        return;
    }
    ALLOC_SINCE.store(0, std::sync::atomic::Ordering::Relaxed);
    let g0 = GEN0_COUNT.fetch_add(0, std::sync::atomic::Ordering::Relaxed);
    let g1 = GEN1_COUNT.fetch_add(0, std::sync::atomic::Ordering::Relaxed);
    let reg_len = reg_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .registry
        .len();
    let last_full = LAST_FULL_LEN.load(std::sync::atomic::Ordering::Relaxed);
    let growth_major = reg_len > 100_000 && reg_len > last_full.saturating_mul(2);
    if growth_major || g1 >= t2.max(1) {
        GEN1_COUNT.store(0, std::sync::atomic::Ordering::Relaxed);
        GEN0_COUNT.store(0, std::sync::atomic::Ordering::Relaxed);
        LAST_FULL_LEN.store(reg_len, std::sync::atomic::Ordering::Relaxed);
        // #88: a full pass resolves everything the young sets held — the
        // stretch signal is stale, reset to base.
        ADAPTIVE_T0.store(0, std::sync::atomic::Ordering::Relaxed);
        collect_gen(2);
    } else if g0 >= t1.max(1) {
        GEN1_COUNT.store(g1 + 1, std::sync::atomic::Ordering::Relaxed);
        GEN0_COUNT.store(0, std::sync::atomic::Ordering::Relaxed);
        collect_gen(1);
        adjust_adaptive_target(t0);
    } else {
        GEN0_COUNT.store(g0 + 1, std::sync::atomic::Ordering::Relaxed);
        collect_gen(0);
        adjust_adaptive_target(t0);
    }
}

pub fn gc_tracked_len() -> usize {
    pending_len()
        + reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .len()
}

/// 02.09b: TEST-ONLY registry reset. The collector state is process-global
/// now; integration tests (gc_invariants.rs) that previously got a fresh
/// heap from thread-local teardown at libtest thread exit need an explicit
/// reset to preserve the isolation contract their assertions were written
/// against (same assertions, fresh-heap precondition restored — never a
/// weakening). Doc-hidden: not part of the collector's public surface.
#[doc(hidden)]
pub fn reset_for_test() {
    PENDING.with(|p| p.borrow_mut().clear());
    PENDING_SEQ.store(0, std::sync::atomic::Ordering::Relaxed);
    {
        let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
        st.registry.clear();
        st.seq_of.clear();
        st.young.clear();
        st.mid.clear();
        st.seq = 0;
    }
    finalized_addrs()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    frozen().lock().unwrap_or_else(|p| p.into_inner()).clear();
    {
        let mut w = weak_state().lock().unwrap_or_else(|p| p.into_inner());
        w.entries.clear();
        rebuild_weak_index(&mut w);
    }
    clear_roots();
    ALLOC_SINCE.store(0, std::sync::atomic::Ordering::Relaxed);
    // Issue #173: the cascade counters went process-global in 02.09b (they
    // used to die with each libtest thread); a ladder test must not inherit
    // a sibling test's GEN0/GEN1 counter state (a stale g0 >= t1 escalates
    // the first flush's pass from gen-0 to gen-1 unpredictably).
    GEN0_COUNT.store(0, std::sync::atomic::Ordering::Relaxed);
    GEN1_COUNT.store(0, std::sync::atomic::Ordering::Relaxed);
    LAST_FULL_LEN.store(0, std::sync::atomic::Ordering::Relaxed);
    SCAN_CONTENDED.store(false, std::sync::atomic::Ordering::Relaxed);
    // #88: the adaptive trigger's per-process state dies with the heap.
    ADAPTIVE_T0.store(0, std::sync::atomic::Ordering::Relaxed);
    ZERO_SWEEP_STREAK.store(0, std::sync::atomic::Ordering::Relaxed);
    LAST_SWEEP_NONZERO.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn value_addr(v: &Value) -> usize {
    match v {
        Value::Str(s) => rc_addr(s),
        Value::Bytes(b) => rc_addr(b),
        Value::List(l) => rc_addr(l),
        Value::Tuple(t) => rc_addr(t),
        Value::Dict(d) => rc_addr(d),
        Value::Set(s) | Value::Frozen(s) => rc_addr(s),
        Value::Obj(o) => rc_addr(o),
        _ => 0,
    }
}

fn rc_addr<T>(r: &Gc<T>) -> usize {
    std::sync::Arc::as_ptr(r) as *const u8 as usize
}

fn strong_count<T>(r: &Gc<T>) -> usize {
    std::sync::Arc::strong_count(r)
}

// ---------------------------------------------------------------------------
// Roots
// ---------------------------------------------------------------------------

/// Register a root dict (module globals, builtins). ap-run calls at entry.
pub fn add_root_dict(d: &Gc<PyDict>) {
    let mut roots = root_dicts().lock().unwrap_or_else(|p| p.into_inner());
    if !roots.iter().any(|x| rc_addr(x) == rc_addr(d)) {
        roots.push(d.clone());
        // C3: the root set changed — stale every seed cache entry.
        bump_root_gen();
    }
}

/// Register a module namespace root.
pub fn add_root_module_ns(ns: &std::sync::Arc<PyDict>) {
    let ptr = std::sync::Arc::as_ptr(ns) as *const u8 as usize;
    let mut roots = root_module_ns().lock().unwrap_or_else(|p| p.into_inner());
    if !roots
        .iter()
        .any(|x| std::sync::Arc::as_ptr(x) as *const u8 as usize == ptr)
    {
        roots.push(ns.clone());
        // C3: the root set changed — stale every seed cache entry.
        bump_root_gen();
    }
}

pub fn clear_roots() {
    root_dicts()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    root_module_ns()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    // C3: drop the seed cache and bump the generation (re-run entry).
    ROOT_SEEDS.with(|c| c.borrow_mut().clear());
    bump_root_gen();
}

/// C3: bump the root-generation guard. Process-global (02.09b): the root
/// lists are shared, so the bump must be too — but each thread's ROOT_SEEDS
/// cache is invalidated via its OWN thread-local gen mirror (bump_roots(),
/// called at the top of every collect on the collecting thread; a stale
/// per-thread mirror can only cost a rebuild, never a wrong verdict — the
/// cache replays only when (gen, epoch) match, and a missed bump replays
/// addresses that are still pinned by the STRONG root clones).
fn bump_root_gen() {
    ROOT_GEN_PROCESS.fetch_add(1, std::sync::atomic::Ordering::Release);
    ROOT_GEN.with(|g| g.set(g.get() + 1));
}

static ROOT_GEN_PROCESS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// ---------------------------------------------------------------------------
// The collector
// ---------------------------------------------------------------------------

thread_local! {
    /// C3 (memperf audit 2026-11-06): persistent root-dict seed cache.
    /// Key: root dict payload address. Value: (dict mutation epoch,
    /// addresses of every scalar-shaped child the dict held at that
    /// epoch). Replayed (registry + scope probes only) while the epoch
    /// is unchanged; rebuilt on any set/pop/popitem of the dict. See
    /// the C3 note in `mark_reachable_scoped` for the address-reuse
    /// safety argument. Bounded by the root count (modules + builtins).
    /// 02.09b: PER-THREAD (pure cache — replays are validated against the
    /// registry + scope on every pass, so a stale entry costs a rebuild,
    /// never a wrong verdict); the cache lives on the collecting thread.
#[allow(clippy::type_complexity)] // interpreter plumbing type; factoring out would obscure the signature
    static ROOT_SEEDS: RefCell<FxAddrMap<(u64, u64, Vec<usize>)>> =
        RefCell::new(FxAddrMap::default());
}

/// C3: seed one root dict's tracked children into the DFS queue.
///
/// Fast path: cache entry matches (root generation, dict mutation epoch)
/// -> replay the stored addresses (registry + scope probes, no dict walk,
/// no Value clones). Slow path: walk entries under the borrow once,
/// collect the child addresses, stash them for later passes, and push the
/// same set. Both paths push exactly the addresses the pre-C3 `foreach`
/// walk pushed (the reachable SET — and therefore the collection verdict —
/// is queue-order-independent).
/// Address-reuse safety: the cache key is the dict's payload address, so
/// a stale entry could only mislead if a NEW dict took that address AND
/// reproduced (gen, epoch). A cached root dict cannot die while listed
/// (the list holds a strong clone); removal happens only via
/// `clear_roots`, which bumps `ROOT_GEN` — every entry is then invalid.
/// Between generations, a dict's child set is a pure function of its
/// mutation history (epoch), because entries change only through
/// set/pop/popitem, each of which bumps the epoch.
fn seed_root_dict(
    key: usize,
    d: &PyDict,
    root_gen: u64,
    registry: &FxAddrMap<Tracked>,
    scope: Option<&FxAddrSet>,
    queue: &mut Vec<usize>,
    root_hits: &mut usize,
) {
    // NOTE: callers hold the root-list Arc/Gc clone; `d` is pinned alive.
    let epoch = d.mutation_epoch();
    let in_and_push = |a: usize, queue: &mut Vec<usize>, root_hits: &mut usize| {
        if a != 0 && registry.contains_key(&a) && scope.is_none_or(|s| s.contains(&a)) {
            queue.push(a);
            *root_hits += 1;
        }
    };
    let replayed = ROOT_SEEDS.with(|c| {
        let c = c.borrow();
        match c.get(&key) {
            Some((g, e, addrs)) if *g == root_gen && *e == epoch => {
                for &a in addrs {
                    in_and_push(a, queue, root_hits);
                }
                true
            }
            _ => false,
        }
    });
    if replayed {
        return;
    }
    let mut seen: FxAddrSet = FxAddrSet::default();
    let mut addrs: Vec<usize> = Vec::new();
    // gh #600 R93: foreach() blocked on the dict state Mutex while the
    // collector holds REG_STATE — a mutator holding that guard across an
    // allocating op self-wedges the pass (the R92 edges_of wedge class).
    // Contention -> SCAN_CONTENDED abort; the root set is re-seeded at the
    // next pass (the cache replay above makes that cheap).
    let seeded = d.try_foreach(|k, v| {
        for val in [k, v] {
            let a = value_addr(val);
            if a == 0 || !seen.insert(a) {
                continue;
            }
            addrs.push(a);
            in_and_push(a, queue, root_hits);
        }
    });
    if !seeded {
        SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    ROOT_SEEDS.with(|c| c.borrow_mut().insert(key, (root_gen, epoch, addrs)));
}

/// Outbound edges of a value: every registry-tracked child it holds.
///
/// ⚠ INVARIANT (audit 02.09b L1 — HIGH, load-bearing): the collector holds
/// REG_STATE across the WHOLE count+mark pass, and the per-object probes in
/// this function are `try_lock()` — FAILING locks set SCAN_CONTENDED and the
/// pass aborts. A mutator holds per-object locks (attrs/dict state) across
/// Python-level work that allocates → gc_register → REG_STATE: order
/// (object-lock → reg_state) vs (reg_state → object-lock try_lock) is a
/// deliberate ABBA whose ONLY defense is try_lock. CONVERTING THESE
/// try_lock PROBES TO BLOCKING lock() IS AN INSTANT PROCESS-WIDE DEADLOCK.
/// Never do it. Shrinking the REG_STATE critical section (clone the scope
/// addrs out, run counts/mark on cloned handles) is the sanctioned future
/// fix for both this hazard and the mutator stall cost.
///
/// C2 (memperf audit 2026-11-06): every container arm iterates UNDER the
/// existing borrow via a ref-yielding iterator (`PyDict::foreach`,
/// `PySet::foreach_ref`, `PyList::items` Ref) instead of snapshotting.
/// The old code deep-cloned each traced container per pass (`clone()` +
/// `items()` double-clone for instance `__dict__`s) even though `edges_of`
/// only pushes `usize` addresses — pure waste, paid twice (counts pass +
/// mark pass). No user code runs inside the borrows (the closure body is a
/// registry probe + Vec push), so the held borrow cannot re-enter the
/// collector; contention where a field is borrowed ELSEWHERE still aborts
/// the pass via SCAN_CONTENDED exactly as before.
fn edges_of(v: &Value, registry: &FxAddrMap<Tracked>, out: &mut Vec<usize>) {
    #[inline]
    fn push_tracked(val: &Value, registry: &FxAddrMap<Tracked>, out: &mut Vec<usize>) {
        let a = value_addr(val);
        if a == 0 {
            return;
        }
        // hp-nursery: ledger-resident fresh containers are graph members
        // too — an edge into a pending row is an internal edge (the row is
        // one of the two strong clones pending_contains consults). Without
        // this arm, a cycle built from fresh objects whose attrs rows are
        // still ledger-resident reads sc=3/internal=0 and seeds reachable —
        // never reclaimed (caught by gc_differential gc-cycle-count).
        if registry.contains_key(&a) || pending_contains(a) {
            out.push(a);
        }
    }
    match v {
        Value::List(l) => {
            // Fix-C: an UNBOXED (Smi-storage) list has ZERO internal edges by
            // the 02.09c fence invariant (raw i64 elements carry no Value
            // handles, hence no registry addresses). Skipping the scan avoids
            // the boxed-snapshot materialization `items()` performs per
            // scanned list per pass — the GC-scan twin of the SharedList
            // O(n²) pull fix (160k mint probe: 228 passes × full-heap scans
            // were re-materializing every Smi list each pass).
            //
            // gh #600 R93 (the R92 all-faces-ON WEDGE): is_unboxed()/items()
            // took the items Mutex BLOCKING. A mutator CAN hold that same
            // guard across an allocating call — the live sample:
            // subscript_get's list-slice arm holds `items()` across
            // PyList::from_vec -> gc_register -> flush ladder ->
            // collect_gen -> edges_of -> is_unboxed() on the SAME list,
            // SAME thread = non-reentrant std::Mutex self-wedge (RSS frozen,
            // CPU 0.0, minutes). This is the exact hazard the 02.09b L1
            // invariant below documents for the Obj arm. So both probes are
            // now NON-BLOCKING: contention sets SCAN_CONTENDED and aborts
            // the pass (it retries at the next threshold; the contended
            // object is reachable from the live frame — the Obj arm's own
            // conservative argument). The mid-mutation hazard on boxed
            // lists keeps identical semantics: the abort path already
            // covers it.
            let Some(unboxed) = l.try_is_unboxed() else {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            };
            if unboxed {
                return;
            }
            let Some(items) = l.try_items() else {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            };
            for item in items.iter() {
                push_tracked(item, registry, out);
            }
        }
        Value::Tuple(t) => {
            for item in t.0.iter() {
                push_tracked(item, registry, out);
            }
        }
        Value::Dict(d) => {
            // gh #600 R93: foreach() blocked on the dict state Mutex — same
            // self-wedge class as the List arm above (a mutator can hold the
            // state guard across an allocating op that re-enters this
            // collector on the same thread). try_foreach + SCAN_CONTENDED.
            if !d.try_foreach(|k, val| {
                push_tracked(k, registry, out);
                push_tracked(val, registry, out);
            }) {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
        }
        Value::Set(s) | Value::Frozen(s) => {
            // gh #600 R93: foreach_ref() blocked on the set state Mutex —
            // same self-wedge class. try_foreach_ref + SCAN_CONTENDED.
            if !s.try_foreach_ref(|e| {
                push_tracked(e, registry, out);
            }) {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
        }
        Value::Obj(o) => {
            // attrs dict (identity per object) + payload values.
            // Contention pre-check: if ANY field is borrowed elsewhere
            // (heap mid-mutation), abort this scan cycle via the flag.
            if o.attrs.try_lock().is_err()
                || o.func.try_lock().is_err()
                || o.self_value.try_lock().is_err()
                || o.cause.try_lock().is_err()
                || o.context.try_lock().is_err()
                || o.dunders.try_lock().is_err()
            {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            // try_borrow: GC can trigger while another borrow is live
            // (e.g. class-body exec mid-__setitem__); skip contended objects
            // (conservative - they are reachable from the live frame anyway).
            let Ok(attrs_guard) = o.attrs.try_lock() else {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            };
            let a = rc_addr(&attrs_guard);
            if registry.contains_key(&a) {
                out.push(a);
            }
            // gh #600 R93: attrs.foreach() blocked on the attrs dict's own
            // state Mutex (the cell try_lock above does NOT cover the inner
            // guard) — same self-wedge class as the List/Dict arms (R92).
            let attrs_ok = attrs_guard.try_foreach(|k, v| {
                push_tracked(k, registry, out);
                push_tracked(v, registry, out);
            });
            drop(attrs_guard);
            if !attrs_ok {
                SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            // try_borrow: GC can trigger while another borrow is live
            // (class-body exec mid-__setitem__); contended => skip (the
            // object is reachable from a live frame anyway).
            if let Ok(f_guard) = o.func.try_lock() {
                if let Some(f) = f_guard.as_ref() {
                    push_tracked(f, registry, out);
                }
            }
            if let Ok(s_guard) = o.self_value.try_lock() {
                if let Some(s) = s_guard.as_ref() {
                    push_tracked(s, registry, out);
                }
            }
            if let Ok(c_guard) = o.cause.try_lock() {
                if let Some(c) = c_guard.as_ref() {
                    push_tracked(c, registry, out);
                }
            }
            if let Ok(cx_guard) = o.context.try_lock() {
                if let Some(c) = cx_guard.as_ref() {
                    push_tracked(c, registry, out);
                }
            }
            // UserClass method table (dunders dict).
            // gh #600 R93: same inner-state-Mutex wedge class as attrs —
            // try_foreach, contention aborts the pass.
            if let Ok(dunders) = o.dunders.try_lock() {
                let dunders_ok = dunders.try_foreach(|k, v| {
                    push_tracked(k, registry, out);
                    push_tracked(v, registry, out);
                });
                if !dunders_ok {
                    SCAN_CONTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
                    return;
                }
            }
        }
        _ => {}
    }
}

/// Count inbound internal edges per registry entry (the graph's fan-in).
/// Scoped mode (`scope = Some(young)`): only young objects are counted as
/// graph nodes — edges INTO them are counted, edges into old objects are
/// dropped. Old->young edges therefore read as EXTERNAL references on the
/// young object (its strong count exceeds its internal edge count), which
/// seeds it reachable: a young object an old object still holds must not
/// be swept by the gen-0 pass (CPython's identical deferred rule).
fn count_internal_refs_scoped(
    registry: &FxAddrMap<Tracked>,
    counts: &mut FxAddrMap<usize>,
    scope: Option<&FxAddrSet>,
    kids: &mut Vec<usize>,
) {
    counts.clear();
    // Init counts ONLY for scope addresses: iterating registry.keys() with
    // a per-key probe was the third O(heap) per-pass cost. Old objects need
    // no count entry — scan_edges drops their edges (counts.get_mut None),
    // which is the scoped semantics.
    match scope {
        None => {
            for addr in registry.keys() {
                counts.insert(*addr, 0);
            }
        }
        Some(s) => {
            for addr in s.iter() {
                counts.insert(*addr, 0);
            }
        }
    }
    // Iterate the SCOPE addresses (gen-0), not the registry: the scope is
    // proportional to the young set, while registry.values() iteration is
    // proportional to the whole heap (the O(n) per-pass cost that kept the
    // gen-0 pass quadratic).
    match scope {
        None => {
            for t in registry.values() {
                scan_edges(&t.value, registry, counts, kids);
            }
        }
        Some(s) => {
            for addr in s.iter() {
                if let Some(t) = registry.get(addr) {
                    scan_edges(&t.value, registry, counts, kids);
                }
            }
        }
    }
}

/// Edge-count one tracked object's children into `counts`. C6: the edge
/// buffer rides the per-pass scratch (no fresh Vec allocation per object).
fn scan_edges(
    v: &Value,
    registry: &FxAddrMap<Tracked>,
    counts: &mut FxAddrMap<usize>,
    kids: &mut Vec<usize>,
) {
    kids.clear();
    edges_of(v, registry, kids);
    for k in kids.drain(..) {
        if let Some(c) = counts.get_mut(&k) {
            *c += 1;
        }
    }
}

/// Addr of a tracked value without touching the registry map itself.
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn value_addr_of_tracked(t: &Tracked) -> usize {
    value_addr(&t.value)
}

/// Unscoped wrappers (full-heap scan): unit tests and any legacy callers.
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn count_internal_refs(registry: &FxAddrMap<Tracked>, counts: &mut FxAddrMap<usize>) {
    let mut kids = Vec::new();
    count_internal_refs_scoped(registry, counts, None, &mut kids)
}

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn mark_reachable(registry: &FxAddrMap<Tracked>, counts: &FxAddrMap<usize>) -> FxAddrSet {
    let mut visited = FxAddrSet::default();
    let mut queue = Vec::new();
    let mut kids = Vec::new();
    mark_reachable_scoped(registry, counts, None, &mut visited, &mut queue, &mut kids);
    visited
}

/// Reachable set: walk from the roots through registry edges. An entry with
/// `strong_count > internal_edges` is externally referenced — seed the walk
/// from those (CPython's move_unreachable frontier) AND from the explicit
/// root dicts/module namespaces (belt and braces: roots may hold objects
/// through non-registry channels like module_ns Arc clones).
/// Scoped mode (`scope = Some(young)`): seeds and walk cover only young
/// objects. An old->young edge is invisible to `counts`, so the young
/// object's strong count exceeds its (lower) internal count and it seeds —
/// the CPython deferred-reclamation rule without scanning old objects.
fn mark_reachable_scoped(
    registry: &FxAddrMap<Tracked>,
    counts: &FxAddrMap<usize>,
    scope: Option<&FxAddrSet>,
    visited: &mut FxAddrSet,
    queue: &mut Vec<usize>,
    kids: &mut Vec<usize>,
) {
    let in_scope = |addr: usize| scope.is_none_or(|s| s.contains(&addr));
    visited.clear();
    queue.clear();

    // Externally-referenced seeds (subtract-refs invariant). The registry
    // clone itself holds one strong count, so an entry is externally
    // referenced iff sc - 1 (registry) > internal (graph edges): something
    // outside the tracked graph (root dict, live frame, native stack
    // temporary) holds a reference. Scoped mode: iterate SCOPE addrs only.
    // Plan 10 S2 slice 2: capsule objects NEVER seed as
    // externally-referenced. The ce ownership model leaks one Arc per
    // C-side handle (never freed), so a capsule's strong count includes
    // that immortal ref forever — the subtract-refs invariant cannot see
    // the Python-side del. Capsules cannot participate in cycles (their
    // attrs reference only the name string + raw ints) and nothing is
    // kept alive THROUGH a capsule, so skipping the seed is sound: the
    // capsule is judged garbage exactly when no root-reachable object
    // points at it (CPython semantics).
    let is_capsule = |v: &Value| {
        matches!(
            v,
            Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule"
        )
    };
    // Plan 10 S2 slice 3 (weakref tier): objects fronted by TRANSIENT ce
    // handles don't seed either. The ce from_value mints a strong Gc
    // clone into the handle payload (the faithful-handle contract) for
    // every handle->C projection; that clone bumps the target's strong
    // count for the handle's lifetime, which would read as an external
    // reference forever (handles are never freed). CPython's borrowed-
    // handle convention says a PyObject* the extension didn't INCREF'd
    // keeps nothing alive — so the bridge notes each projection here and
    // the seeding skips those targets exactly like capsules (an object
    // with a live strong ref from a REAL root still seeds through that
    // root; one projected only into C reads garbage — the CPython del
    // semantics the weakref tier pins).
    match scope {
        None => {
            for (addr, t) in registry.iter() {
                if is_capsule(&t.value) {
                    continue;
                }
                if transient_ce_fronted(*addr) {
                    continue;
                }
                let sc = strong_count_of(&t.value);
                let internal = counts.get(addr).copied().unwrap_or(0);
                if sc > internal + 1 {
                    queue.push(*addr);
                }
            }
        }
        Some(s) => {
            for addr in s.iter() {
                let Some(t) = registry.get(addr) else {
                    continue;
                };
                if is_capsule(&t.value) {
                    continue;
                }
                if transient_ce_fronted(*addr) {
                    continue;
                }
                let sc = strong_count_of(&t.value);
                let internal = counts.get(addr).copied().unwrap_or(0);
                if sc > internal + 1 {
                    queue.push(*addr);
                }
            }
        }
    }

    // Explicit roots (globals dicts, module namespaces, sys.modules).
    // C3 (memperf audit 2026-11-06): the old path cloned every (key,
    // value) pair of every root dict into a `Vec<Value>` snapshot per
    // pass (x2 Arc bumps per pair through `items()`), then probed each
    // clone — on gen-0 too, ~every 700 allocations. Now: a persistent
    // per-dict seed cache maps the dict's payload address to
    // (mutation epoch, child addresses). PyDict bumps its epoch on every
    // set/pop/popitem; add_root_*/clear_roots bump ROOT_GEN. An
    // unchanged dict replays its cached address vec — no entry walk and
    // no Value clones. The replay still probes registry membership and
    // scope per pass (both legitimately change between passes).
    // Address-reuse safety: a live root dict holds a STRONG reference to
    // every cached child address, and the ROOT_DICTS list holds a strong
    // clone of every root dict — so neither the dict nor its cached
    // children can be freed (and their addresses recycled) while the
    // epoch entry stands. Children replaced in the dict force a `set`
    // (epoch bump, cache rebuild) — the cache can never name a dead slot.
    // sys.modules still clones (the bridge seam + importer's exposed
    // getter are Vec-returning; importer.rs is a sibling's live edit —
    // the O(#modules) Arc bumps stay until it exposes a borrow-based read).
    let mut root_hits = 0usize;
    let root_gen = ROOT_GEN_PROCESS.load(std::sync::atomic::Ordering::Acquire);
    // Invalidate this thread's seed cache when any thread changed the roots.
    ROOT_GEN.with(|g| {
        if g.get() != root_gen {
            ROOT_SEEDS.with(|c| c.borrow_mut().clear());
            g.set(root_gen);
        }
    });
    {
        let roots = root_dicts().lock().unwrap_or_else(|p| p.into_inner());
        for d in roots.iter() {
            seed_root_dict(
                rc_addr(d),
                d,
                root_gen,
                registry,
                scope,
                queue,
                &mut root_hits,
            );
        }
    }
    {
        let roots = root_module_ns().lock().unwrap_or_else(|p| p.into_inner());
        for ns in roots.iter() {
            seed_root_dict(
                std::sync::Arc::as_ptr(ns) as *const u8 as usize,
                ns,
                root_gen,
                registry,
                scope,
                queue,
                &mut root_hits,
            );
        }
    }
    if let Some(mods) = weakbridge::sys_modules_values() {
        for v in &mods {
            let a = value_addr(v);
            if a != 0 && registry.contains_key(&a) && in_scope(a) {
                queue.push(a);
                root_hits += 1;
            }
        }
    }
    if let Some(frames) = weakbridge::frame_values_roots() {
        for v in &frames {
            let a = value_addr(v);
            if a != 0 && registry.contains_key(&a) && in_scope(a) {
                queue.push(a);
                root_hits += 1;
            }
        }
    }
    // 02.05g: the JIT-frame root feed. The walker entry point is a
    // thread-local capture: a collection can be triggered from DEEP
    // inside Rust call chains (allocation gates on ap-obj sites), where
    // the frames between the JIT code and the collector are plain Rust
    // (unmapped) — the fp chain from HERE would name only our own Rust
    // frames, none of which carry maps. The JIT boundary is instead
    // captured per-thread at the seam where JIT'd code re-enters the
    // host (the ExecCtx frame, see ap-run jit_hook): the chain start is
    // that captured frame-pointer, and it is valid exactly while that
    // JIT frame is live (cleared on exit by the same seam). A collection
    // with no live JIT frame on this thread walks nothing — the correct
    // degenerate behavior.
    let walker_fp = crate::rootscan::capture_point();
    if walker_fp != 0 {
        for (frame_fp, entry) in crate::rootscan::mapped_frames_from(walker_fp) {
            for slot in &entry.roots {
                if slot.fp_offset >= 0 {
                    let slot_addr = frame_fp.wrapping_add(slot.fp_offset as usize);
                    // The slot holds a `Value` (16-byte enum): the Rc
                    // payload pointer is the first word. Probe it as the
                    // registry key (the same shape value_addr derives).
                    // SAFETY: slot_addr = frame_fp + slot.fp_offset is an
                    // interior stack address named by the safepoint map compiled
                    // for this JIT frame; mapped_frames_from resolved it against
                    // a live captured fp chain, so the frame is on-stack and live
                    // for the whole walk. Stack slots hold 16-byte `Value`s whose
                    // first word is the heap payload pointer (the same shape
                    // value_addr derives), so reading one usize from the aligned
                    // slot cannot fault or misinterpret memory.
                    let payload = unsafe { *(slot_addr as *const usize) };
                    if payload != 0 && registry.contains_key(&payload) && in_scope(payload) {
                        queue.push(payload);
                        root_hits += 1;
                    }
                }
            }
        }
    }
    // 02.09b (P6 mutator census): walk EVERY live mutator's JIT frames, not
    // just the collecting thread's. Each census entry's capture_slot mirrors
    // that thread's rootscan capture point (written by the owning thread at
    // the JIT re-entry seam). A slot reading 0 = no live JIT frame on that
    // thread — the same degenerate behavior the per-thread read had. The
    // conservative floor (subtract-refs seeding) covers non-JIT stack refs.
    // 02.05g's map/fp-chain machinery is unchanged — only the walk now fans
    // out over the census (the split's explicit constraint).
    for census_fp in crate::active_capture_points() {
        if census_fp == 0 || census_fp == walker_fp {
            continue;
        }
        for (frame_fp, entry) in crate::rootscan::mapped_frames_from(census_fp) {
            for slot in &entry.roots {
                if slot.fp_offset >= 0 {
                    let slot_addr = frame_fp.wrapping_add(slot.fp_offset as usize);
                    // SAFETY: slot_addr = frame_fp + slot.fp_offset is an
                    // interior stack address named by the safepoint map compiled
                    // for this JIT frame; mapped_frames_from resolved it against
                    // a live captured fp chain, so the frame is on-stack and live
                    // for the whole walk. Stack slots hold 16-byte `Value`s whose
                    // first word is the heap payload pointer (the same shape
                    // value_addr derives), so reading one usize from the aligned
                    // slot cannot fault or misinterpret memory.
                    let payload = unsafe { *(slot_addr as *const usize) };
                    if payload != 0 && registry.contains_key(&payload) && in_scope(payload) {
                        queue.push(payload);
                        root_hits += 1;
                    }
                }
            }
        }
    }
    if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GcDump) {
        let sc_seeds = registry
            .iter()
            .filter(|(addr, t)| {
                let sc = strong_count_of(&t.value);
                let internal = counts.get(*addr).copied().unwrap_or(0);
                sc > internal
            })
            .count();
        eprintln!(
            "GC ROOTS: root_hits={root_hits} sc_seeds={sc_seeds} sys_modules={}",
            weakbridge::sys_modules_values()
                .map(|v| v.len())
                .unwrap_or(0)
        );
    }

    while let Some(addr) = queue.pop() {
        if !visited.insert(addr) {
            continue;
        }
        if let Some(t) = registry.get(&addr) {
            kids.clear();
            edges_of(&t.value, registry, kids);
            for &k in kids.iter() {
                if !visited.contains(&k) && in_scope(k) {
                    queue.push(k);
                }
            }
        }
    }
}

fn strong_count_of(v: &Value) -> usize {
    match v {
        Value::Str(s) => strong_count(s),
        Value::Bytes(b) => strong_count(b),
        Value::List(l) => strong_count(l),
        Value::Tuple(t) => strong_count(t),
        Value::Dict(d) => strong_count(d),
        Value::Set(s) | Value::Frozen(s) => strong_count(s),
        Value::Obj(o) => strong_count(o),
        _ => 1,
    }
}

// (empty: the former per-thread SCAN_CONTENDED/YOUNG/MID/GEN* block moved to
// process-global storage at the top of this file — 02.09b)

/// Registry length at the last growth-triggered or ladder full pass.
/// When the registry DOUBLES since then (and is large), the next
/// auto-fire escalates to a full pass regardless of the count ladder:
/// a heap-growth-triggered major GC (browser-style). This bounds
/// memory under slow-leak workloads without scanning on every fire.
static LAST_FULL_LEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Completed gen-0 passes since the last gen-1 pass (cascade counter,
/// CPython gc.generations[0].count). At t1, a gen-1 pass fires.
/// 02.09b: process-global atomics (was thread_local Cells).
static GEN0_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Completed gen-1 (or higher) passes since the last full pass
/// (gc.generations[1].count). At t2, a full gen-2 pass fires.
static GEN1_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One FULL collection (explicit gc.collect()). Returns the number of
/// unreachable objects reclaimed (CPython's gc.collect() return: OBJECTS,
/// not cycles — gc011 pins `found >= 10` on a 10-node cycle).
pub fn collect() -> usize {
    collect_gen(2)
}

/// The collector's reachability walk. 02.09b: this is now the FLIP-CRITICAL
/// serialization point — the process-global COLLECT mutex serializes PASS
/// EXECUTION (only one thread collects at a time: concurrent mutator-side
/// auto-triggers block here instead of racing two collectors — decision 3's
/// quiesce-at-rendezvous; a mutator blocked at the rendezvous is a
/// safepoint by construction, parked in native code with its heap refs
/// pinned by Arc counts). Mutators that DON'T collect keep running; their
/// registry inserts ride the same REG_STATE lock the pass reads under, and
/// any live interior borrow they hold flips SCAN_CONTENDED -> the pass
/// aborts without sweeping (gcmod.rs:43-45 semantics, unchanged).
static COLLECT: Mutex<()> = Mutex::new(());

/// collect(generation): the generation rides the callbacks info dict
/// (gc006: collect(0)/collect(1) report the REQUESTED generation).
///
/// Gen-0 semantics (2026-11-05 O(n²) fix): when `generation == 0`, the
/// scan is scoped to the objects registered SINCE the last gen-0 pass
/// (YOUNG set) — the corpus pins identical OUTPUT (same objects die:
/// young garbage is either unreachable young cycles or members of older
/// garbage nobody touches), but the walk no longer touches the whole
/// registry, so N allocations cost O(N) total instead of O(N²). Full
/// passes (generation >= 1) scan everything, exactly as before.
pub fn collect_gen(generation: usize) -> usize {
    // C2 (bughunt 2026-11-27): a `__del__` that calls gc.collect() runs INSIDE
    // call_del_finalizer while this thread holds COLLECT — locking it again
    // self-deadlocks (CPython runs finalizers outside its collecting lock).
    // Same-thread re-entry returns 0 (the outer pass owns the sweep; nothing
    // new was traced since it started). Other threads still serialize on
    // COLLECT as before.
    thread_local! {
        static COLLECTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if COLLECTING.with(|c| c.get()) {
        return 0;
    }
    COLLECTING.with(|c| c.set(true));
    // #88: a full pass (explicit gc.collect() or the ladder's major)
    // resolves everything the young sets held — the stretch signal is
    // stale after it; rebuild from base. Lineage audit: clear the whole
    // signal (streak + sweep flag), not just the target.
    if generation >= 2 {
        ADAPTIVE_T0.store(0, std::sync::atomic::Ordering::Relaxed);
        ZERO_SWEEP_STREAK.store(0, std::sync::atomic::Ordering::Relaxed);
        LAST_SWEEP_NONZERO.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let result = collect_gen_guarded(generation);
    COLLECTING.with(|c| c.set(false));
    result
}

fn collect_gen_guarded(generation: usize) -> usize {
    // hp-nursery: THIS thread's ledger flushes FIRST (rows whose addresses
    // the pass scope must contain; a gen-0 scope built without them would
    // never scan freshly minted young objects). Worker rows reach the
    // registry through gc_bridge_drain below as before.
    flush_all_pending();
    // 02.09b: worker registrations drain at the TOP of every collect (not
    // only at main-thread turns — G7 made main-thread turns drain; the
    // flip adds any-thread collects, so any collect drains first or a
    // worker's allocations are invisible to the pass scope).
    crate::gc_bridge_drain();
    // Serialize the pass (see COLLECT above). A poisoned lock here means a
    // previous pass panicked mid-sweep; the registry family is consistent
    // (each critical section is atomic), so re-init is safe.
    let mut _collect_guard = match COLLECT.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let _guard = weakbridge::CollectGuard::new();
    // C6: pull the reused per-pass scratch (fresh default on a re-entrant
    // collect). Restored (cleared, capacity retained) before every return.
    let mut scratch = take_scratch();
    let n = collect_gen_inner(generation, &mut scratch);
    restore_scratch(scratch);
    n
}

fn collect_gen_inner(generation: usize, scratch: &mut Scratch) -> usize {
    // 1. Internal-edge counts + reachable set. The registry borrow is held
    //    inside each step (no registration while the CollectGuard is up,
    //    so the snapshot is steady). Gen-0: the scan functions are scoped
    //    to the YOUNG set — counts/mark/sweep stay proportional to the
    //    young set, not the heap. The registry is borrowed, NEVER cloned:
    //    snapshot clones would inflate every strong_count by one and
    //    poison the sc > internal + 1 external-reference seeding.
    //
    //    C6: the scope set rides the scratch (`scope`) — copied out of
    //    YOUNG/MID with `extend(iter().copied())` instead of a full
    //    HashSet clone per pass. Fields are destructured so the disjoint
    //    borrows (scope vs counts/kids/visited/queue) are per-field and
    //    never alias.
    let Scratch {
        counts,
        visited,
        queue,
        kids,
        scope,
        garbage,
        garbage_addrs,
    } = scratch;
    scope.clear();
    let scope_opt: Option<&FxAddrSet> = match generation {
        0 => {
            let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            scope.extend(st.young.iter().copied());
            Some(&*scope)
        }
        1 => {
            // Gen-1: young + mid-age. Old objects (already scanned by a
            // gen-1 or full pass) stay out of scope; the next FULL pass
            // catches garbage among them.
            let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            scope.extend(st.mid.iter().copied());
            scope.extend(st.young.iter().copied());
            Some(&*scope)
        }
        _ => None,
    };
    {
        let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
        count_internal_refs_scoped(&st.registry, counts, scope_opt, kids);
        mark_reachable_scoped(&st.registry, counts, scope_opt, visited, queue, kids);
    }
    let reachable = std::mem::take(visited);
    if SCAN_CONTENDED.load(std::sync::atomic::Ordering::Relaxed) {
        SCAN_CONTENDED.store(false, std::sync::atomic::Ordering::Relaxed);
        // #88: the aborted pass never reached its stats update — report a
        // sweep so the zero-sweep streak breaks on a no-op pass.
        LAST_SWEEP_NONZERO.store(true, std::sync::atomic::Ordering::Relaxed);
        return 0; // heap mid-mutation; retry at next threshold
    }

    // 2. Sweep list: drop registry handles for unreachable, unfrozen
    //    objects. Acyclic garbage dies by the Arc cascade when the LAST
    //    clone (the registry's) drops in the retain below; cycles break
    //    because all member clones drop together. We collect the garbage
    //    Values first so finalizers can still see their objects.
    //
    //    C3 (memperf audit 2026-11-06): FROZEN is no longer cloned per pass
    //    (post-`gc.freeze()` that clone was O(heap) on EVERY collect). The
    //    sweep probes it under a short borrow (no user code runs while the
    //    borrow is held); the full-pass retain below re-probes per entry.
    //    C6: the staging vectors ride the scratch (`garbage`,
    //    `garbage_addrs`) — no fresh allocations per pass.
    // gc002 pins CPython's creation-order finalizer firing: sort garbage by
    // registration sequence (the plain registry HashMap iteration order is
    // randomly seeded per process and does NOT correlate with creation).
    // Gen-0 scope: only YOUNG objects are candidates; unreachable OLD
    // objects are untouched this pass (they keep their registry handles).
    garbage_addrs.clear();
    // C3: FROZEN is probed under a short borrow (no user code runs inside
    // this block — registry/SEQ_OF reads only). The old per-pass
    // `f.borrow().clone()` was an O(heap) HashSet copy on every collect.
    {
        let frozen = frozen().lock().unwrap_or_else(|p| p.into_inner());
        let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
        // Iterate the SCOPE (young addrs), looking each up in the registry —
        // same rule as the counts loop. Iterating the full registry here was
        // the second quadratic remnant (O(heap) per gen-0 pass).
        match scope_opt {
            None => {
                for addr in st.registry.keys() {
                    if reachable.contains(addr) || frozen.contains(addr) {
                        continue;
                    }
                    let seq = st.seq_of.get(addr).copied().unwrap_or(0);
                    garbage_addrs.push((*addr, seq));
                }
            }
            Some(s) => {
                for addr in s.iter() {
                    if st.registry.get(addr).is_none() {
                        continue;
                    }
                    if reachable.contains(addr) || frozen.contains(addr) {
                        continue;
                    }
                    let seq = st.seq_of.get(addr).copied().unwrap_or(0);
                    garbage_addrs.push((*addr, seq));
                }
            }
        }
    }
    garbage.clear();
    {
        let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
        for (addr, seq) in garbage_addrs.iter().copied() {
            if let Some(v) = st.registry.get(&addr).map(|t| t.value.clone()) {
                garbage.push((addr, seq, v));
            }
        }
    }
    garbage.sort_by_key(|(_, seq, _)| *seq);
    // Issue #173: the finalizer/weakref bridge is thread_local and ONLY the
    // ap-run interpreter thread installs it (gcsupport::install); a worker
    // thread's collect would fire `__del__`/callbacks through the empty
    // bridge (silent no-op) while STILL dropping the registry row and
    // marking FINALIZED_ADDRS -> the finalizer is permanently lost (the
    // object is never revisited). Post-02.09b any worker can win the pass.
    // Fix (b) precise gate: on a thread with no bridge, rows that still
    // OWN an unfired Python surface — a `__del__`/capsule destructor not
    // yet finalized, or a target with a live callback-bearing weakref —
    // are DEFERRED: they stay registered (row + seq kept below, excluded
    // from GARBAGE_NOW so the weakref does not flip dead yet) and the
    // bridge-owner thread's next pass fires them exactly like CPython's
    // "finalizer always runs". Plain garbage (no __del__, no callback
    // weakref) sweeps normally on any thread: workers still reclaim the
    // bulk, and the subtract-refs invariant is thread-independent.
    // Cost when the bridge IS installed (every real interpreter thread):
    // gc.callbacks start/stop no-op on a bridge-less pass (timing is
    // D1-divergent; the owner pass reports its own counts).
    // The `any_bridge_installed()` precondition keeps the gate inert in
    // pure ap-gc processes (probe/eval bins register WITHOUT a bridge —
    // nothing would ever fire there, pre- or post-fix, and deferring
    // would only leak rows): the gate protects the real interpreter,
    // where the main thread has installed the bridge and owns firing.
    let mut deferred: FxAddrSet = FxAddrSet::default();
    if weakbridge::any_bridge_installed() && !weakbridge::bridge_installed() && !garbage.is_empty()
    {
        // O(garbage) probes through the weak side index (never a full
        // weak-table scan — that would rebuild the F2 quadratic on the
        // scoped young passes). A callback-bearing target swept here would
        // flip dead via the registry_row_only arm without the fire seam
        // running (it is thread_local to the bridge owner), breaking the
        // same-pass flip+fire contract (GARBAGE_NOW) and exposing the
        // dead-but-unfired entries to address-recycling confusion (C1
        // latch class).
        let cb_hits: FxAddrSet = {
            let mut hits = FxAddrSet::default();
            let st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
            for (addr, _, _) in garbage.iter() {
                if let Some(positions) = st.index.get(addr) {
                    if positions
                        .iter()
                        .filter_map(|&i| st.entries.get(i))
                        .any(|e| !e.dead && e.callback.is_some())
                    {
                        hits.insert(*addr);
                    }
                }
            }
            hits
        };
        // One finalized_addrs borrow for the whole retain (has_del takes no
        // gc lock — only a type_ref read — so holding it across the retain
        // cannot deadlock; no user code runs inside the borrow).
        let fin = finalized_addrs().lock().unwrap_or_else(|p| p.into_inner());
        garbage.retain(|(addr, _, v)| {
            let defer = (has_del(v) && !fin.contains(addr)) || cb_hits.contains(addr);
            if defer {
                deferred.insert(*addr);
            }
            !defer
        });
        drop(fin);
    }
    {
        let mut g = garbage_now().lock().unwrap_or_else(|p| p.into_inner());
        g.clear();
        g.extend(garbage.iter().map(|(addr, _, _)| *addr));
    }
    if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GcDump) {
        let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
        eprintln!(
            "GC DUMP: registry={} reachable={} garbage={}",
            st.registry.len(),
            reachable.len(),
            garbage.len()
        );
        for (addr, t) in st.registry.iter().take(40) {
            eprintln!(
                "  {addr:x} sc={} internal={} reachable={}",
                strong_count_of(&t.value),
                counts.get(addr).copied().unwrap_or(0),
                reachable.contains(addr)
            );
        }
    }

    // 3. Finalizers (__del__), creation order, exactly once (C-20/21).
    //    gc.callbacks see ("start", info) before, ("stop", info) after.
    //    Resurrection detection (C-21/gc008): an object is only kept
    //    tracked when its finalizer made it REACHABLE again (strong count
    //    rose during the call — someone stored it). Objects whose count is
    //    unchanged drop normally; the once-only guard lives in
    //    FINALIZED_ADDRS so a later sweep never re-fires them.
    //    C3: the once-only probe reads FINALIZED_ADDRS per address instead
    //    of cloning the whole set per pass (the borrow ends before the
    //    finalizer runs, so a __del__ that touches GC state cannot panic
    //    it; a nested collect inserting a mark is seen by the fresh probe
    //    — strictly safer against double-fire than the stale snapshot).
    run_callbacks_gen("start", garbage.len(), generation);
    let mut truly_resurrected: FxAddrSet = FxAddrSet::default();
    for (addr, _, v) in garbage.iter() {
        if has_del(v)
            && !finalized_addrs()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .contains(addr)
        {
            let before = strong_count_of(v);
            // Plan 10 S2 slice 2: capsule destructors ride the dedicated
            // seam (the raw C fn pointer is NOT a Python callable —
            // call_del_finalizer would no-op it).
            if matches!(
                v,
                Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule"
            ) {
                weakbridge::capsule_fire_dtor(v);
            } else {
                weakbridge::call_del_finalizer(v);
            }
            let after = strong_count_of(v);
            if after > before {
                truly_resurrected.insert(*addr);
            }
            finalized_addrs()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(*addr);
        }
    }
    run_callbacks_gen("stop", garbage.len(), generation);

    // 4. Weakrefs: flip dead targets, notify ap-run (callbacks fire there).
    sweep_weakrefs_post_pass(&truly_resurrected, &deferred);

    // 5. Stats.
    let reclaimed = garbage.len() as u64;
    let cycles = count_cycles(garbage);
    {
        let mut st = STATS.lock().unwrap_or_else(|p| p.into_inner());
        st.record(reclaimed, cycles);
    }
    // #88: the adaptive young trigger's input — did this young pass sweep
    // ANY registry rows? Full passes (gen>=2) are not sampled: their scope
    // is the whole heap and explicit gc.collect() readings are noise for
    // the cadence signal. Issue #173: a bridge-less pass that DEFERRED
    // teardown rows is not the "all-external-held pure overhead" case the
    // stretch signal targets — counting deferrals as work keeps the
    // cadence tight while finalizer/callback inventory is pending.
    if generation < 2 {
        LAST_SWEEP_NONZERO.store(
            !garbage.is_empty() || !deferred.is_empty(),
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    // 6. Drop the registry clones: this releases acyclic garbage via the Rc
    //    cascade and breaks cycles (all members lose their registry handle
    //    in the same retain pass). Note: `garbage` still holds clones, so
    //    actual destruction lands when this function returns.
    //    Gen-0/GEN-1: objects OUTSIDE the scanned scope were not judged this
    //    pass — always retain them (dropping them would deregister LIVE old
    //    objects; the old `if gen0 {...} else {retain}` shape ran the FULL
    //    retain on GEN-1 passes too, whose reachable set covers only
    //    mid ∪ young — every old entry failed `reachable.contains` and was
    //    silently deregistered while alive (Fix-C probe: a 20k held-list
    //    mint loop lost exactly the pre-gen1 entries at each gen1 pass).
    //    The full retain is RESERVED FOR FULL PASSES (generation >= 2,
    //    whose reachable set covers the whole heap); gen-0 AND gen-1 delete
    //    their scoped garbage explicitly (O(garbage)).
    let full_pass = generation >= 2;
    if !full_pass {
        {
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            for (addr, _, _) in garbage.iter() {
                st.registry.remove(addr);
            }
        }
        {
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            for (addr, _, _) in garbage.iter() {
                st.seq_of.remove(addr);
            }
        }
        {
            let mut fa = finalized_addrs().lock().unwrap_or_else(|p| p.into_inner());
            for (addr, _, _) in garbage.iter() {
                fa.remove(addr);
            }
        }
    } else {
        {
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            st.registry.retain(|addr, _| {
                reachable.contains(addr)
                    || frozen()
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .contains(addr)
                    || truly_resurrected.contains(addr)
                    // Issue #173: a full pass on a bridge-less thread must
                    // not drop the deferred rows' handles either — they are
                    // the bridge owner's finalizer/callback inventory.
                    || deferred.contains(addr)
            });
            st.seq_of.retain(|a, _| {
                reachable.contains(a) || truly_resurrected.contains(a) || deferred.contains(a)
            });
            // C-21 once-only is per-OBJECT, not per-address: swept addresses
            // return to the allocator and get reused by new objects (Arc allocs
            // recycle slots). Leaving a dead addr in FINALIZED_ADDRS poisons the
            // successor object — its __del__ would be skipped forever (observed:
            // with threshold 50, blocks of instances created after each
            // auto-collect never fired). Purge entries whose addr is no longer
            // tracked.
            finalized_addrs()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .retain(|a| reachable.contains(a) || truly_resurrected.contains(a));
        }
    }

    // gc016: get_count()[0] reads 0 right after a collection.
    ALLOC_SINCE.store(0, std::sync::atomic::Ordering::Relaxed);
    if std::env::var_os("APX_FIXC_TRACE").is_some() {
        eprintln!(
            "[FIXC] gen={} scope={} reachable={} garbage={} tracked_before={}",
            generation,
            scope.len(),
            reachable.len(),
            garbage.len(),
            scope.len() + reachable.len() // rough; recomputed below
        );
    }
    // Generation bookkeeping: gen-0 promotes its scanned set to MID (they
    // survive gen-0 now, die by gen-1 or full); gen-1 clears its scanned
    // MID entries (those are scanned-old until the next full pass); a full
    // pass re-seeds YOUNG/MID from the live registry so the NEXT gen-0 has
    // a conservative frontier (CPython moves survivors upward and full-
    // collects them eventually; the cascade above guarantees that).
    match generation {
        0 => {
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            for addr in scope.iter() {
                st.young.remove(addr);
            }
            let promote: Vec<usize> = scope
                .iter()
                .filter(|a| st.registry.contains_key(a))
                .copied()
                .collect();
            st.mid.extend(promote);
        }
        1 => {
            // Everything scanned this pass (scope = MID ∪ YOUNG) becomes
            // scanned-old; drop it from both frontier sets.
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            for addr in scope.iter() {
                st.young.remove(addr);
                st.mid.remove(addr);
            }
        }
        _ => {
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            let keys: Vec<usize> = st.registry.keys().copied().collect();
            st.young.extend(keys);
            st.mid.clear();
        }
    }
    garbage.len()
}

fn has_del(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let tr = o.type_ref.read().unwrap_or_else(|p| p.into_inner()).clone();
            tr.and_then(|w| w.upgrade())
                .map(|t| t.lookup("__del__").is_some())
                .unwrap_or(false)
        }
        // Plan 10 S2 slice 2: a capsule carrying a destructor finalizes
        // like a __del__ object (CPython tp_dealloc contract). Probed
        // through the ap-run capsule seam; false when no runtime is up
        // (unit tests / pure ce use — C-side capsules then never fire,
        // matching the "no runtime owns the object" honesty posture).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule" => {
            weakbridge::capsule_has_dtor(v)
        }
        _ => false,
    }
}

fn run_callbacks_gen(phase: &'static str, collected: usize, generation: usize) {
    let cbs = callbacks_snapshot();
    if cbs.is_empty() {
        return;
    }
    // A4: interned info-dict keys (per-collect; the info dict is rebuilt
    // per callback fire, and reads go through PyDict::get_str by name).
    let info = PyDict::new();
    let _ = info.set(
        ap_obj::value::interned_key("collected"),
        Value::Int(ap_obj::Int::from_i64(collected as i64)),
    );
    let _ = info.set(
        ap_obj::value::interned_key("generation"),
        Value::Int(ap_obj::Int::from_i64(generation as i64)),
    );
    let _ = info.set(
        ap_obj::value::interned_key("uncollectable"),
        Value::Int(ap_obj::Int::from_i64(0)),
    );
    let info = Value::Dict(info);
    let phase_v = Value::Str(ap_obj::value::interned_str(phase));
    for cb in cbs {
        let _ = weakbridge::call_callback(&cb, &[phase_v.clone(), info.clone()]);
    }
}

/// (c) of the C1 weakref-liveness rule: the registry row for `addr` holds the
/// ONLY strong clone (`strong_count == 1` is the registry's own), so no
/// external holder remains — the target was released by plain refcount.
///
/// This is the case the sweep could not see before: an object released by
/// refcount is already unreachable (the subtract-refs seeding skips it, so it
/// dies in this same pass when in scope) — but a SCOPED (gen-0/gen-1) pass
/// never looks at out-of-scope rows, so its weakref entries stayed "live"
/// while the registry clone kept the address unrecycled. The moment a later
/// pass drops the row, the address is free for the next allocation and those
/// entries name the SUCCESSOR.
fn registry_row_only(reg: &RegState, addr: usize) -> bool {
    reg.registry
        .get(&addr)
        .is_some_and(|t| strong_count_of(&t.value) <= 1)
}

/// 02.09b: post-pass weakref sweep (was `sweep_weakrefs(registry, ...)` —
/// the caller held the registry borrow under the thread_local model; the
/// process-global model takes a short registry lock here instead). The
/// garbage list is authoritative for "died this cycle": this runs BEFORE
/// the registry retain (step 6), so membership alone can't see this
/// cycle's deaths — a ref dropped right before collect() would only flip
/// dead on the NEXT collect (observed: weakref callbacks landed one
/// collect late, gc004/gc005/gc008/gc015 red).
///
/// C5 (memperf audit 2026-11-06): GARBAGE_NOW is a HashSet — the old
/// path cloned the whole Vec per pass and did a LINEAR `contains` per
/// weakref entry: O(WEAKREFS × deaths). Borrowed, not cloned.
fn sweep_weakrefs_post_pass(truly_resurrected: &FxAddrSet, deferred: &FxAddrSet) {
    let died = garbage_now().lock().unwrap_or_else(|p| p.into_inner());
    let reg = reg_state().lock().unwrap_or_else(|p| p.into_inner());
    let mut w = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    for e in w.entries.iter_mut() {
        if !e.dead
            // Issue #173: a row DEFERRED on a bridge-less pass is still
            // registered ONLY as the dying clone (row-only count == 1), so
            // the refcount arm below would flip its refs dead without the
            // callback ever firing (the fire seam is thread_local to the
            // bridge owner). Stay live until the owner's pass flips +
            // fires in the same pass (GARBAGE_NOW contract).
            && !deferred.contains(&e.target)
            && (died.contains(&e.target)
                || !reg.registry.contains_key(&e.target)
                // C1: released by refcount — the registry row is the only
                // clone left. (`gc.freeze` does not exempt this: freeze
                // stops the COLLECTOR from sweeping the row, while CPython's
                // refcount deallocates the target and kills its refs
                // regardless — probed 3.14.7: freeze + del + collect => the
                // ref reads None.)
                || registry_row_only(&reg, e.target))
            // C-22/gc008: a __del__ that resurrected its object put it
            // back in the reachable set — the weakref must NOT fire.
            && !truly_resurrected.contains(&e.target)
        {
            e.dead = true;
        }
    }
    drop(w);
    drop(reg);
    drop(died);
    weakbridge::fire_dead_weakrefs();
}

/// Cycle census for GCSTATS: garbage members still holding strong counts > 1
/// at sweep time (they were kept alive by cycle peers, not plain refcounts).
fn count_cycles(garbage: &[(usize, u64, Value)]) -> u64 {
    garbage
        .iter()
        .filter(|(_, _, v)| strong_count_of(v) > 1)
        .count() as u64
}

// ---------------------------------------------------------------------------
// gc module surface (state; ap-run builds the Python-visible module)
// ---------------------------------------------------------------------------

pub fn get_threshold() -> (usize, usize, usize) {
    *thresholds().lock().unwrap_or_else(|p| p.into_inner())
}

pub fn set_threshold(t0: usize, t1: usize, t2: usize) {
    *thresholds().lock().unwrap_or_else(|p| p.into_inner()) = (t0.max(0), t1, t2);
    // #88: an explicit threshold change resets the adaptive stretch — the
    // caller is expressing a cadence intent; the signal rebuilds from base.
    // Lineage audit: rebuild means the WHOLE signal state, not just the
    // target — a stale streak carried across a threshold change would make
    // the very first zero-sweep pass at the new base jump straight to a
    // stretched cadence.
    ADAPTIVE_T0.store(0, std::sync::atomic::Ordering::Relaxed);
    ZERO_SWEEP_STREAK.store(0, std::sync::atomic::Ordering::Relaxed);
    LAST_SWEEP_NONZERO.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn get_count() -> (usize, usize, usize) {
    (ALLOC_SINCE.load(std::sync::atomic::Ordering::Relaxed), 0, 0)
}

pub fn is_enabled() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn disable() {
    ENABLED.store(false, std::sync::atomic::Ordering::Relaxed);
}

pub fn enable() {
    ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn freeze() {
    let live = reg_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .registry
        .keys()
        .copied()
        .collect::<FxAddrSet>();
    *frozen().lock().unwrap_or_else(|p| p.into_inner()) = live;
}

pub fn unfreeze() {
    frozen().lock().unwrap_or_else(|p| p.into_inner()).clear();
}

pub fn stats() -> GcStats {
    *STATS.lock().unwrap_or_else(|p| p.into_inner())
}

/// gc.get_objects() — every tracked object (gc013 filters by type).
/// hp-nursery: ledger-resident fresh containers are enumerated too (they
/// are Python-visible allocations from the mint; gc013/gc020 count fence).
pub fn get_objects() -> Vec<Value> {
    let mut out: Vec<Value> = pending_values();
    out.extend(
        reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .values()
            .map(|t| t.value.clone()),
    );
    out
}

/// C1 (memperf audit 2026-11-06): O(1) registry projection by address.
/// Same key the allocation registry already indexes (`value_addr` of the
/// Arc payload). Used by the weakref surface's `target_value_by_addr` —
/// previously a full `get_objects()` clone + linear find per call.
/// hp-nursery: ledger-resident rows answer too (a fresh object's addr is
/// resolvable from the mint).
pub fn get_object_by_addr(addr: usize) -> Option<Value> {
    if addr == 0 {
        return None;
    }
    if let Some(v) = pending_value_by_addr(addr) {
        return Some(v);
    }
    reg_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .registry
        .get(&addr)
        .map(|t| t.value.clone())
}

/// gc.is_tracked(v): registered containers True, scalars False. Tuples
/// containing only untracked leaves report False; a tuple holding a tracked
/// container is itself tracked (CPython pins tuple-list True, gc007).
/// hp-nursery: ledger-resident fresh containers are tracked from the mint.
pub fn is_tracked(v: &Value) -> bool {
    if let Value::Tuple(t) = v {
        // Tracked iff any element is tracked (CPython tracks tuples that
        // can participate in cycles — those holding containers).
        return t.0.iter().any(is_tracked);
    }
    let a = value_addr(v);
    if a == 0 {
        return false;
    }
    pending_contains(a)
        || reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&a)
}

/// Weakref liveness for the ap-run weakref surface.
///
/// C1 (bughunt 2026-11-28, leaf 01-weakref-liveness): registry MEMBERSHIP
/// alone was the defect — the registry's own clone keeps a target that
/// Python already released registered until the next pass, and once the
/// address is recycled the row (and any read keyed on it) names the
/// SUCCESSOR object. The rule is now:
///   (b) no tracked row (registry entry, or a pre-flush ledger row) for the
///       address -> dead;
///   (c) the row holds the ONLY strong clone (`strong_count == 1` is the
///       row's own) -> no external holder, i.e. the target was released by
///       plain refcount -> dead.
/// A target that still has an external holder (frame slot, root dict,
/// container edge) reads >= 2 and stays alive.
///
/// hp-nursery: ledger-resident targets answer from their row the same way
/// (the row also owns one clone; a fresh container held by a frame or dict
/// reads >= 2).
pub fn weakref_alive(target_addr: usize) -> bool {
    if target_addr == 0 {
        return false;
    }
    // Count UNDER the row's own borrow: taking a Value clone first would add
    // an external-looking +1 and make every row-only object read alive —
    // exactly the shape of the bug (c) removes.
    let pending_live = PENDING.with(|p| {
        p.borrow()
            .iter()
            .find(|r| r.addr == target_addr)
            .is_some_and(|r| strong_count_of(&r.value) > 1)
    });
    if pending_live {
        return true;
    }
    reg_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .registry
        .get(&target_addr)
        .is_some_and(|t| strong_count_of(&t.value) > 1)
}

// C8 (memperf audit 2026-11-06): side index target-addr -> positions in
// WEAKREFS (registration order preserved per target). The queries below
// (`weakref_count_for`, `weakref_tokens_for`, `weakref_is_dead`) were a
// full WEAKREFS linear scan per call — O(weakrefs_total) per
// getweakrefcount/getweakrefs token read and per per-entry dead probe.
// Maintained at the only two mutation points: `weakref_add` (append) and
// `weakref_prune_fired` (the single retain that removes entries — rebuilt
// in the same O(live) pass, no extra traversal).
// 02.09b: process-global, folded INTO the WEAKREFS mutex (the index is
// only valid under the same critical section that mutates the Vec — two
// workers registering concurrently would otherwise corrupt positions).
struct WeakState {
    entries: Vec<WeakEntry>,
    index: FxAddrMap<Vec<usize>>,
}

fn weak_state() -> &'static Mutex<WeakState> {
    static WEAK_STATE: std::sync::OnceLock<Mutex<WeakState>> = std::sync::OnceLock::new();
    WEAK_STATE.get_or_init(|| {
        Mutex::new(WeakState {
            entries: Vec::new(),
            index: FxAddrMap::default(),
        })
    })
}

fn rebuild_weak_index(st: &mut WeakState) {
    st.index.clear();
    for (pos, e) in st.entries.iter().enumerate() {
        st.index.entry(e.target).or_default().push(pos);
    }
}

/// Number of weakref entries watching `target_addr` (dead ones included —
/// CPython's getweakrefcount counts the object's weakref list, which keeps
/// dead refs until their callbacks clear them).
pub fn weakref_count_for(target_addr: usize) -> usize {
    weak_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .index
        .get(&target_addr)
        .map(|v| v.len())
        .unwrap_or(0)
}

/// The ref tokens watching `target_addr` (weakref.getweakrefs projection).
pub fn weakref_tokens_for(target_addr: usize) -> Vec<Value> {
    let st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    st.index
        .get(&target_addr)
        .map(|positions| {
            positions
                .iter()
                .filter_map(|&p| st.entries.get(p))
                .map(|e| e.token.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Register a weakref entry (ap-run owns token/callback semantics).
pub fn weakref_add(e: WeakEntry) {
    let target = e.target;
    let mut st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    st.entries.push(e);
    let pos = st.entries.len() - 1;
    // C8: append keeps the side index exact — one push, no rebuild.
    st.index.entry(target).or_default().push(pos);
}

/// Current weakref entry count (ap-run indexes entries by creation order).
pub fn weakref_entry_count() -> usize {
    weak_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .entries
        .len()
}

/// F2: the next weakref-registration seq (per-thread monotonic; ap-run's
/// WEAK_TOKENS store the same value so the pair can be pruned together).
pub fn weakref_next_seq() -> u64 {
    WEAK_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// F2: prune (a) entries whose target is gone AND whose callback already
/// fired — the ref object keeps its dead state via weakref_is_dead reads on
/// WEAK_TOKENS side; once fired, CPython drops the entry, and (b) entries
/// whose token was explicitly dropped by ap-run (dead && fired && pruned).
/// Called from fire_dead_weakrefs after the drain. The linear pass is
/// bounded by the live-entry count, not cumulative registrations.
pub fn weakref_prune_fired(seq_list: &[u64]) {
    if seq_list.is_empty() {
        return;
    }
    use std::collections::HashSet;
    let gone: HashSet<u64> = seq_list.iter().copied().collect();
    let mut st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    st.entries.retain(|e| !gone.contains(&e.seq));
    // C8: positions shifted — rebuild the side index (O(live), same
    // order as the retain that just ran).
    rebuild_weak_index(&mut st);
}

/// Take (target_addr, callback, seq) pairs of dead-but-unfired entries;
/// marks them fired. ap-run invokes the callbacks (it owns call semantics)
/// and prunes BOTH sides of each drained pair by seq (weakref_prune_fired
/// + its own WEAK_TOKENS) — no-callback entries included: CPython drops a
///   dead ref immediately when no callback exists.
pub fn weakref_take_dead() -> Vec<(usize, Option<Value>)> {
    let mut st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::new();
    for e in st.entries.iter_mut() {
        if e.dead && !e.fired {
            e.fired = true;
            out.push((e.target, e.callback.clone()));
        }
    }
    out
}

/// Plan 10 S2 slice 3 (weakref tier): transient ce-handle payload notes.
/// The bridge calls `transient_ce_note(handle_addr, target_addr)` when a
/// from_value-minted handle carries an Opaque/Value payload clone into
/// C; `transient_ce_fronted(target_addr)` answers whether any such
/// payload clone currently fronts the target in the seeding-skip probe.
/// The table is process-global (02.09b posture), bounded by live
/// projections, and cleared per major collect when the handle side has
/// no other refs — approximated by clearing on every collect sweep
/// (stale rows only ever SKIP a seed, which the root-seeded floors
/// catch; the soundness direction is skip-safe, never false-keep).
static TRANSIENT_CE_PAYLOADS: std::sync::LazyLock<std::sync::Mutex<FxAddrSet>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(FxAddrSet::default()));

/// Note a handle payload clone fronting `target_addr` (the bridge call).
pub fn transient_ce_note(_handle_addr: usize, target_addr: usize) {
    if target_addr == 0 {
        return;
    }
    TRANSIENT_CE_PAYLOADS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(target_addr);
}

/// Does a transient ce payload clone front this address? (seeding-skip)
fn transient_ce_fronted(target_addr: usize) -> bool {
    if target_addr == 0 {
        return false;
    }
    TRANSIENT_CE_PAYLOADS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&target_addr)
}

/// Clear the transient-payload table (called at each collect sweep —
/// stale rows are re-noted on the next projection).
pub fn transient_ce_clear() {
    TRANSIENT_CE_PAYLOADS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
}

/// Is this weakref (by target address + registration order) dead?
/// C1 (bughunt fixwave): the serial-stamped dead-flip read — entry lookup
/// by weakref SERIAL (the <target_seq> attr key) instead of (addr, nth).
pub fn weakref_seq_dead(seq: u64) -> Option<bool> {
    let st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    st.entries.iter().find(|e| e.seq == seq).map(|e| e.dead)
}

pub fn weakref_is_dead(target_addr: usize, nth: usize) -> Option<bool> {
    let st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    st.index
        .get(&target_addr)
        .and_then(|positions| positions.get(nth))
        .and_then(|&p| st.entries.get(p))
        .map(|e| e.dead)
}

/// Plan 10 S2 slice 3: mark every entry watching `target_addr` dead
/// WITHOUT returning it for callback firing (PyObject_ClearWeakRefs's
/// dealloc-path contract — CPython clears the refs silently there; the
/// callbacks are NOT run and the entries stay put so ref() reads None).
/// The normal death path (weakref_take_dead via the collector) is
/// unchanged.
pub fn weakref_mark_dead(target_addr: usize) {
    let mut st = weak_state().lock().unwrap_or_else(|p| p.into_inner());
    let positions: Vec<usize> = match st.index.get(&target_addr) {
        Some(v) => v.clone(),
        None => return,
    };
    for p in positions {
        if let Some(e) = st.entries.get_mut(p) {
            e.dead = true;
        }
    }
}

/// Append a gc.callbacks observer.
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
pub fn callback_add(v: Value) {
    callbacks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(v);
}

/// Snapshot of the callbacks list. When a Python-visible callbacks LIST is
/// registered (the `gc.callbacks` module attribute), it IS the source of
/// truth — appends/clears from user code are seen at collect time.
pub fn callbacks_snapshot() -> Vec<Value> {
    if let Some(list) = CALLBACKS_LIST.with(|c| c.borrow().clone()) {
        return list.items().to_vec();
    }
    callbacks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

thread_local! {
    /// The Python-visible `gc.callbacks` list (registered by the module
    /// builder; appends/clears mutate it directly). Set ONCE at module
    /// build (main thread), read-only afterwards — kept thread_local as
    /// the cheap handle (a Mutex here would add lock traffic to every
    /// collect for zero cross-thread hazard: the handle never changes).
    static CALLBACKS_LIST: RefCell<Option<Gc<ap_obj::value::PyList>>> =
        const { RefCell::new(None) };
}

/// Register the Python-visible gc.callbacks list (module builder).
pub fn callbacks_set_list(l: &Gc<ap_obj::value::PyList>) {
    CALLBACKS_LIST.with(|c| *c.borrow_mut() = Some(l.clone()));
}

#[cfg(test)]
mod unit_tests {
    //! Leaf 01.03 (robustness-ci): in-crate unit tests of collector internals
    //! not reachable from the public surface. Each test runs on its own
    //! libtest thread, so the thread_local registry state is fresh.
    //!
    //! INVARIANT MAP (clause refs: docs/compat-contract.md C-20..C-23,
    //! docs/spec/06-observable-behavior.md S-06-17 #1; timing divergence
    //! D1 pinned only via EXPLICIT collect() per C-23's allowance):
    //! - subtract-refs seeding: the registry clone is exactly +1, so
    //!   `sc > internal + 1` <=> an external holder exists (C-22 "never a
    //!   false collection").
    //! - contention-abort: a scan that hits a contended borrow MUST abort
    //!   the whole cycle and return 0 objects (project rule: NEVER sweep a
    //!   partial view — historical incident: skipping contended objects
    //!   let a partial sweep kill live objects).
    //! - gc007 tuple rule, gc011 object-count return, gc016 post-collect
    //!   counter reset (corpus case ids in tests/corpus/gc).

    use super::*;
    use ap_obj::dict::PySet;
    use ap_obj::value::PyList;

    // 02.09b: the collector state is PROCESS-global now, so these unit tests
    // (which previously relied on thread_local isolation between libtest
    // threads) must run against the shared registry ONE AT A TIME. Every
    // test takes this lock for its whole body — same assertions, serialized
    // execution (never weakening).
    static TEST_SER: Mutex<()> = Mutex::new(());

    fn test_lock() -> std::sync::MutexGuard<'static, ()> {
        match TEST_SER.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// 02.09b: the registry is process-global now. Under the old thread_local
    /// model each libtest thread's registry died with the thread, so tests
    /// never saw sibling garbage; now leftover entries from a prior test
    /// would be swept by this test's collect() (breaking exact-count
    /// assertions like `collect() == 0`). Drop every registry clone at test
    /// START so each test sees a fresh heap — the assertions themselves are
    /// unchanged (isolation was always the contract; TLS provided it as a
    /// side effect of thread teardown).
    fn fresh_heap() {
        {
            let mut st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            st.registry.clear();
            st.seq_of.clear();
            st.young.clear();
            st.mid.clear();
            st.seq = 0;
        }
        // hp-nursery: the ledger is part of the fresh-heap precondition —
        // rows left by a prior test would leak values into this test's
        // first flush (the registry-clear alone no longer resets the
        // registration state).
        PENDING.with(|p| p.borrow_mut().clear());
        PENDING_SEQ.store(0, std::sync::atomic::Ordering::Relaxed);
        finalized_addrs()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        frozen().lock().unwrap_or_else(|p| p.into_inner()).clear();
        {
            let mut w = weak_state().lock().unwrap_or_else(|p| p.into_inner());
            w.entries.clear();
            rebuild_weak_index(&mut w);
        }
        clear_roots();
        ALLOC_SINCE.store(0, std::sync::atomic::Ordering::Relaxed);
        SCAN_CONTENDED.store(false, std::sync::atomic::Ordering::Relaxed);
        // Root-seed cache is per-thread but must not replay stale addrs.
        ROOT_SEEDS.with(|c| c.borrow_mut().clear());
    }

    fn list_val() -> Value {
        Value::List(PyList::new())
    }

    #[test]
    fn value_addr_zero_for_scalars_nonzero_for_containers() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT: untracked scalars have no registry address (0 sentinel
        // keeps them out of the graph entirely — gc_gate doc). NOT spec-
        // pinned (internal identity detail; D1-sensitive id() values are
        // corpus-prohibited per S-06-17 #4, so nothing may observe these).
        assert_eq!(value_addr(&Value::None), 0);
        assert_eq!(value_addr(&Value::Bool(true)), 0);
        assert_eq!(value_addr(&Value::Int(ap_obj::Int::from_i64(42))), 0);
        assert_eq!(value_addr(&Value::Float(1.0)), 0);
        assert_eq!(value_addr(&Value::Ellipsis), 0);
        assert_ne!(value_addr(&list_val()), 0);
        assert_ne!(value_addr(&Value::Dict(PyDict::new())), 0);
        assert_ne!(value_addr(&Value::Set(PySet::new())), 0);
        // Distinct LIVE allocations get distinct addresses (registry keying).
        // Both values must stay alive while their addresses are compared —
        // freed Arc slots are recycled.
        let keep_a = list_val();
        let keep_b = list_val();
        assert_ne!(value_addr(&keep_a), value_addr(&keep_b));
    }

    #[test]
    fn strong_count_of_scalars_is_one() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT: scalars report 1 so subtract-refs arithmetic never
        // treats them as externally seeded (they are never in the
        // registry anyway; this pins the defensive arm).
        assert_eq!(strong_count_of(&Value::None), 1);
        assert_eq!(strong_count_of(&Value::Int(ap_obj::Int::from_i64(1))), 1);
    }

    fn local_registry(vals: &[Value]) -> FxAddrMap<Tracked> {
        let mut m = FxAddrMap::default();
        for v in vals {
            m.insert(value_addr(v), Tracked { value: v.clone() });
        }
        m
    }

    #[test]
    fn edges_of_filters_untracked_children_and_covers_all_arms() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT: an edge exists only toward a REGISTRY member; scalars
        // and unregistered containers contribute no fan-in (CPython's
        // gc_visit only follows tracked children). gc007: tuple members
        // contribute edges. Not spec-pinned beyond the corpus slices.
        let tracked_child = list_val();
        let untracked_child = list_val(); // deliberately NOT in the map
        let registry = local_registry(std::slice::from_ref(&tracked_child));

        let mut out = Vec::new();
        let list = PyList::from_vec(vec![
            tracked_child.clone(),
            untracked_child.clone(),
            Value::Int(ap_obj::Int::from_i64(7)),
        ]);
        edges_of(&Value::List(list), &registry, &mut out);
        assert_eq!(out, vec![value_addr(&tracked_child)]);

        // Dict arm: tracked VALUES are edges (the untracked Str key is not).
        let d = PyDict::new();
        let val = list_val();
        let reg2 = local_registry(std::slice::from_ref(&val));
        d.set(Value::Str(ap_obj::PyString::new("k")), val.clone())
            .expect("gcmod.rs:1499");
        let mut out2 = Vec::new();
        edges_of(&Value::Dict(d), &reg2, &mut out2);
        assert_eq!(out2, vec![value_addr(&val)]);

        // Tuple arm (gc007 fix 380f28e): members are edges.
        let kid = list_val();
        let reg3 = local_registry(std::slice::from_ref(&kid));
        let tup = Value::Tuple(Gc::new(ap_obj::Tuple(vec![
            Value::Int(ap_obj::Int::from_i64(1)),
            kid.clone(),
        ])));
        let mut out3 = Vec::new();
        edges_of(&tup, &reg3, &mut out3);
        assert_eq!(out3, vec![value_addr(&kid)]);
    }

    #[test]
    fn subtract_refs_seed_reachable_and_cycle_is_not() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (core C-22 "never a false collection"): an entry with
        // an external holder (sc > internal + 1) seeds the reachable walk;
        // a pure cycle with only registry + intra-graph refs does NOT, so
        // it is collected. gc011-family behavior.
        //
        // Case A: registry clone + one external holder => sc = 2,
        // internal = 0 => seeded reachable (false-collection guard).
        let holder = list_val();
        let registry = local_registry(std::slice::from_ref(&holder));
        let mut counts = FxAddrMap::default();
        count_internal_refs(&registry, &mut counts);
        let reach = mark_reachable(&registry, &counts);
        assert!(reach.contains(&value_addr(&holder)));

        // Case B: a true cycle, no external handle. Each list is held by
        // the registry clone + its cycle partner => sc = 2, internal = 1:
        // NOT seeded, and the walk reaches nothing. All test-thread handles
        // MUST be dropped first — any surviving clone is an "external
        // holder" by definition and would legitimately seed the walk.
        let a = PyList::new();
        let b = PyList::new();
        a.append(Value::List(b.clone()));
        b.append(Value::List(a.clone()));
        let va = Value::List(a.clone());
        let vb = Value::List(b.clone());
        let addr_a = value_addr(&va);
        let addr_b = value_addr(&vb);
        let reg_b = local_registry(&[va.clone(), vb.clone()]);
        drop((a, b, va, vb));
        let mut counts2 = FxAddrMap::default();
        count_internal_refs(&reg_b, &mut counts2);
        assert_eq!(*counts2.get(&addr_a).expect("gcmod.rs:1550"), 1);
        assert_eq!(*counts2.get(&addr_b).expect("gcmod.rs:1551"), 1);
        let reach2 = mark_reachable(&reg_b, &counts2);
        assert!(reach2.is_empty(), "a pure cycle must be unreachable");

        // Cycle PEERS are counted by the census (count_cycles: garbage
        // entry with sc > 1): a cycle member is still held by its partner
        // at sweep time, while acyclic garbage dying by the plain Rc
        // cascade has ONLY its garbage-entry clone (sc == 1). Entries must
        // be MOVED into the garbage vec, not cloned — an extra test-side
        // clone inflates sc exactly the way a cycle partner does. gc011
        // pins collect() returning member OBJECTS; the census distinguishes
        // cycle-held from refcount-held garbage (GCSTATS instrumentation).
        let lone = PyList::new();
        let lone_v = Value::List(lone.clone());
        drop(lone); // lone_v is the ONLY clone
        assert_eq!(strong_count_of(&lone_v), 1);
        let plain = vec![(value_addr(&lone_v), 0u64, lone_v)];
        assert_eq!(
            count_cycles(&plain),
            0,
            "acyclic garbage held only by its dying entry clone is sc==1: not a cycle peer"
        );
        let x = PyList::new();
        let y = PyList::new();
        x.append(Value::List(y.clone()));
        y.append(Value::List(x.clone()));
        let xv = Value::List(x.clone());
        let yv = Value::List(y.clone());
        drop(x);
        drop(y);
        let garbage = vec![(value_addr(&xv), 0u64, xv), (value_addr(&yv), 1u64, yv)];
        assert_eq!(
            count_cycles(&garbage),
            2,
            "both peers still held by a cycle partner (sc > 1) count as cycle members"
        );
    }

    #[test]
    fn contention_abort_never_sweeps_and_clears_flag() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (PROJECT RULE, never weaken): a scan that hits a
        // borrowed-mid-mutation object sets SCAN_CONTENDED and collect()
        // ABORTS the entire cycle — returns 0, sweeps NOTHING, and clears
        // the flag so the next collection runs normally. A partial view
        // that skipped the contended object would let its (unseen) inbound
        // edges go uncounted and sweep live objects — the historical
        // incident this gate exists for. Not a spec clause (S-06-17 bans
        // GC timing from corpus); this is the internal correctness rule
        // behind D1's "never a false collection" (C-22).
        set_threshold(0, 10, 10);
        let obj = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "contended");
        let ov = Value::Obj(obj.clone());
        gc_register(&ov);
        flush_test();
        let victim = list_val();
        gc_register(&victim.clone()); // registry clone only... plus victim!
                                      // Keep ONLY the registry holding the victim so it would die if the
                                      // pass ran: move our handle into a temp that we drop below.
        flush_test();
        let victim_addr = value_addr(&victim);
        drop(victim);

        // Mutate `obj` mid-scan: hold its attrs borrow across collect().
        // 02.09b: attrs is a Mutex — hold the lock to simulate contention.
        let held = obj.attrs.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(collect(), 0, "contended scan must abort, not skip");
        assert!(
            reg_state()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .registry
                .contains_key(&victim_addr),
            "abort must NOT sweep: the victim stays tracked (no partial-view kill)"
        );
        assert!(
            !SCAN_CONTENDED.load(std::sync::atomic::Ordering::Relaxed),
            "flag reset after abort"
        );
        drop(held);

        // Release the contention: the same pass now runs and sweeps the
        // victim (registry-only => sc 1, internal 0 => not seeded).
        let swept = collect();
        assert!(swept >= 1);
        assert!(!reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&victim_addr));
    }

    #[test]
    fn gc016_alloc_since_resets_after_collection() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (corpus gc016 / C-23-safe): gc.get_count()[0] reads 0
        // right after a collection; registrations increment it monotonically
        // between collections.
        // hp-nursery: the ladder counts at FLUSH granularity — rows mint
        // into the ledger first, so the counter moves only when the batch
        // boundary (or an explicit collect's flush) processes them. The
        // observable PROJECTION (0 right after collect; monotonic between)
        // is preserved by flushing before the reads.
        set_threshold(0, 10, 10);
        collect();
        assert_eq!(get_count().0, 0);
        let l1 = list_val();
        gc_register(&l1);
        let l2 = list_val();
        gc_register(&l2);
        // hp-nursery: keep the values alive across the flush — a dead row
        // (sc==1) takes the dying-young shortcut and ALLOC_SINCE counts the
        // batch EITHER way, but the flush must see live rows here for the
        // registry-membership assertions below.
        flush_test();
        assert_eq!(get_count().0, 2);
        collect();
        assert_eq!(get_count().0, 0);
        let _ = (l1, l2);
    }

    #[test]
    fn auto_collect_fires_at_threshold_and_zero_disables() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (gc.set_threshold semantics, CPython parity): t0 > 0
        // triggers a collection when ALLOC_SINCE reaches it; t0 == 0
        // disables auto-collection; gc.disable() gates it regardless.
        // Divergence-safe: only stats deltas observed, never timing (C-23).
        // NOTE: registration must go through gc_register EXPLICITLY — the
        // ap-obj allocation hook (gc_gate) is not installed in unit context.
        let base_collections = stats().collections;
        set_threshold(3, 10, 10);
        enable();
        // Hold refs so nothing dies; we observe the PASS happening, not
        // what it collects.
        let mut held = Vec::new();
        for _ in 0..3 {
            let v = list_val();
            held.push(v.clone());
            gc_register(&v);
            // hp-nursery: flush drives the ladder (auto-collect fires at
            // the flush boundary now).
            flush_test();
        }
        assert_eq!(
            stats().collections,
            base_collections + 1,
            "third registration at t0=3 must auto-collect exactly once"
        );
        assert_eq!(get_count().0, 0);
        set_threshold(0, 10, 10);
        let d = list_val();
        gc_register(&d);
        flush_test();
        assert_eq!(
            stats().collections,
            base_collections + 1,
            "t0=0 never auto-collects"
        );
        // gc.disable()/enable() gate the auto-collect even at t0 > 0.
        set_threshold(1, 10, 10);
        disable();
        assert!(!is_enabled());
        let e = list_val();
        gc_register(&e);
        flush_test();
        assert_eq!(
            stats().collections,
            base_collections + 1,
            "disabled => no auto-collect"
        );
        enable();
        let f = list_val();
        gc_register(&f);
        flush_test();
        assert_eq!(
            stats().collections,
            base_collections + 2,
            "re-enabled => auto-collect resumes"
        );
    }

    // ---------------------------------------------------------------------
    // #88 adaptive young trigger — ladder pin (lineage audit).
    //
    // The ladder's env switches (APX_GC_ADAPTIVE, APX_GC_DIAG) are cached
    // in process-lifetime OnceLocks, so the enabled/frozen scenarios run in
    // SELF-SPAWNED child processes with the env set before the latch fires
    // (same fenced-subprocess discipline the ap-run differential suites
    // use). Each child asserts its scenario and prints PROBE-OK; the
    // parent spawns both and requires the marker + a clean exit.
    // ---------------------------------------------------------------------

    /// Drive `k` batches of `t0` held-alive registrations through the
    /// flush ladder. Every pass sweeps ZERO rows (nothing is garbage), so
    /// the zero-sweep streak grows k times. Returns the collections delta.
    fn run_zero_batches(t0: usize, k: usize) -> u64 {
        let before = stats().collections;
        for _ in 0..k {
            for _ in 0..t0 {
                let v = list_val();
                gc_register(&v);
                std::mem::forget(v);
            }
            flush_test();
        }
        stats().collections - before
    }

    /// Make the NEXT young pass sweep: register a dead 2-cycle (mutual
    /// strong counts keep it off the flush-time dying-young shortcut;
    /// only the cycle collection frees it) then flush batches of filler
    /// rows until a pass actually fires — independent of the current
    /// (possibly stretched) target.
    fn run_until_sweep(t0: usize) {
        let before = stats().collections;
        let a = PyList::new();
        let b = PyList::new();
        a.append(Value::List(b.clone()));
        b.append(Value::List(a.clone()));
        let va = Value::List(a.clone());
        let vb = Value::List(b.clone());
        gc_register(&va);
        gc_register(&vb);
        drop(va);
        drop(vb);
        drop(a);
        drop(b);
        let mut guard = 0usize;
        while stats().collections == before {
            for _ in 0..t0 {
                let v = list_val();
                gc_register(&v);
                std::mem::forget(v);
            }
            flush_test();
            guard += 1;
            assert!(guard < 64, "sweeping young pass never fired");
        }
    }

    fn probe_stretch() {
        // Ladder expectations (t0 = 100, cap 4x, streak threshold 3):
        // passes 1-3 zero-sweep  -> target 100, 200 after the 3rd,
        // 4th pass at n=200      -> target 400,
        // 5th pass at n=400      -> target still 400 (cap),
        // a sweeping pass        -> reset to base 100.
        let _ser = test_lock();
        fresh_heap();
        set_threshold(100, 1000, 1000);
        enable();
        // Passes 1-3 at the base cadence.
        assert_eq!(
            run_zero_batches(100, 3),
            3,
            "passes 1-3 fire at base cadence"
        );
        assert_eq!(
            ADAPTIVE_T0.load(std::sync::atomic::Ordering::Relaxed),
            200,
            "after 3 zero-sweep passes the target doubles (2x)"
        );
        // Stretched: 1 batch of 100 must NOT fire, the 2nd (n=200) does —
        // pass 4 lands the target on the 4x cap.
        assert_eq!(
            run_zero_batches(100, 1),
            0,
            "stretched: no pass below 2x target"
        );
        assert_eq!(run_zero_batches(100, 1), 1, "pass 4 fires at 2x target");
        assert_eq!(
            ADAPTIVE_T0.load(std::sync::atomic::Ordering::Relaxed),
            400,
            "4th zero-sweep pass hits the 4x cap"
        );
        // Cap holds: pass 5 fires exactly at 4x, not beyond.
        assert_eq!(
            run_zero_batches(100, 3),
            0,
            "capped: no pass below 4x target"
        );
        assert_eq!(run_zero_batches(100, 1), 1, "pass 5 fires at the 4x cap");
        // A sweeping pass resets the stretch to base.
        run_until_sweep(100);
        assert_eq!(
            ADAPTIVE_T0.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "a sweeping pass snaps the target back to base"
        );
        assert_eq!(
            ZERO_SWEEP_STREAK.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "a sweeping pass clears the zero-sweep streak"
        );
        // And the cadence is genuinely back at base right after the reset.
        assert_eq!(
            run_zero_batches(100, 1),
            1,
            "post-reset cadence is base again"
        );
        println!("PROBE-OK");
    }

    fn probe_frozen() {
        // APX_GC_ADAPTIVE=0 (set by the parent before this process starts,
        // latched by adaptive_enabled on first read): the target never
        // stretches — every pass fires at base forever.
        let _ser = test_lock();
        fresh_heap();
        set_threshold(100, 1000, 1000);
        enable();
        assert_eq!(
            run_zero_batches(100, 6),
            6,
            "frozen: every batch fires at base cadence"
        );
        assert_eq!(
            ADAPTIVE_T0.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "APX_GC_ADAPTIVE=0 freezes the target at base"
        );
        println!("PROBE-OK");
    }

    #[test]
    fn adaptive_ladder_stretches_caps_and_resets() {
        // Child-mode dispatch: the probes run in self-spawned processes so
        // the OnceLock-latched APX_GC_ADAPTIVE env is fresh per scenario.
        match std::env::var("APX_LINEAGE_PROBE").as_deref() {
            Ok("stretch") => return probe_stretch(),
            Ok("frozen") => return probe_frozen(),
            _ => {}
        }
        let _ser = test_lock();
        let exe = std::env::current_exe().expect("current test exe");
        for (adaptive, probe) in [("1", "stretch"), ("0", "frozen")] {
            let out = std::process::Command::new(&exe)
                .arg("--exact")
                .arg("--nocapture")
                .arg("gcmod::unit_tests::adaptive_ladder_stretches_caps_and_resets")
                .env("APX_LINEAGE_PROBE", probe)
                .env("APX_GC_ADAPTIVE", adaptive)
                .output()
                .expect("spawn probe child");
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && stdout.contains("PROBE-OK"),
                "adaptive probe child {probe} failed: status={:?}\nstdout={stdout}\nstderr={}",
                out.status,
                String::from_utf8_lossy(&out.stderr),
            );
        }
    }

    #[test]
    fn frozen_objects_survive_collection_until_unfreeze() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (gc.freeze/unfreeze): frozen addresses are excluded from
        // sweeping even when unreachable; unfreeze restores collection.
        // Corpus: none (freeze is off the v1 diff surface); internal pin for
        // the MMTk swap (docs/gc-mmtk-swap.md keeps the FROZEN seam).
        set_threshold(0, 10, 10);
        unfreeze();
        let v = list_val();
        let addr = value_addr(&v);
        gc_register(&v.clone());
        flush_test();
        drop(v);
        freeze();
        assert_eq!(collect(), 0, "everything live is frozen => nothing swept");
        assert!(reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&addr));
        unfreeze();
        assert!(collect() >= 1);
        assert!(!reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&addr));
    }

    #[test]
    fn registration_is_suppressed_while_collect_guard_is_up() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (weakbridge doc): objects born inside a finalizer are
        // NOT registered mid-sweep ("would corrupt the pass"). The guard
        // flips suppress_registration; gc_register honors it.
        set_threshold(0, 10, 10);
        let v = list_val();
        let addr = value_addr(&v);
        {
            let _g = weakbridge::CollectGuard::new();
            assert!(weakbridge::suppress_registration());
            gc_register(&v.clone());
            // hp-nursery: the suppressed mint still LEDGERS a row (the
            // ledger is pre-registration queueing); the FLUSH is the
            // suppression point — a mid-collect flush drops rows, so
            // forcing one here exercises the same rule the old test
            // pinned at gc_register time.
            flush_test();
            assert!(
                !reg_state()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .registry
                    .contains_key(&addr),
                "mid-collect registration must be dropped"
            );
        }
        assert!(!weakbridge::suppress_registration());
        gc_register(&v.clone());
        flush_test();
        assert!(reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&addr));
    }

    #[test]
    fn weakref_side_index_agrees_with_linear_scan() {
        let _ser = test_lock();
        fresh_heap();
        // C8 (memperf audit 2026-11-06): weakref_count_for/weakref_is_dead/
        // weakref_tokens_for answer from a target->positions side index.
        // INVARIANT: the index must agree with the linear scan over WEAKREFS
        // (registration order per target) across adds AND prunes — a stale
        // position would silently mis-report getweakrefcount/getweakrefs
        // and the per-entry dead flag (gc004/gc005/gc015 surface).
        set_threshold(0, 10, 10);
        let t1 = list_val();
        let a1 = value_addr(&t1);
        let t2 = list_val();
        let a2 = value_addr(&t2);
        for _ in 0..3 {
            weakref_add(WeakEntry {
                target: a1,
                token: list_val(),
                callback: None,
                dead: false,
                fired: false,
                seq: weakref_next_seq(),
            });
        }
        let seq2 = weakref_next_seq();
        weakref_add(WeakEntry {
            target: a2,
            token: list_val(),
            callback: None,
            dead: false,
            fired: false,
            seq: seq2,
        });
        let count_linear = |addr: usize| {
            weak_state()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .entries
                .iter()
                .filter(|e| e.target == addr)
                .count()
        };
        assert_eq!(weakref_count_for(a1), count_linear(a1));
        assert_eq!(weakref_count_for(a2), count_linear(a2));
        assert_eq!(weakref_is_dead(a1, 2), Some(false));
        assert_eq!(weakref_is_dead(a1, 3), None);
        assert_eq!(weakref_tokens_for(a1).len(), 3);
        // Prune one of a1's entries: positions shift; the index must heal.
        let prune_seq = weak_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries[0]
            .seq;
        weakref_prune_fired(&[prune_seq]);
        assert_eq!(weakref_count_for(a1), count_linear(a1));
        assert_eq!(weakref_tokens_for(a1).len(), 2);
        assert!(weakref_is_dead(a2, 0).is_some());
    }

    #[test]
    fn root_dict_seed_cache_replays_identical_seeds() {
        let _ser = test_lock();
        fresh_heap();
        // C3 (memperf audit 2026-11-06): the per-pass root-dict walk is
        // cached per (ROOT_GEN, dict mutation epoch). INVARIANT: with the
        // cache in play, a second collect over an UNCHANGED root set seeds
        // exactly like a first collect, and a set on the root dict
        // (epoch bump) picks up the new child on the next pass. A stale
        // replay would silently drop a root-reachable object (false
        // collection) — the C-22 guard this test pins.
        set_threshold(0, 10, 10);
        clear_roots();
        let root = PyDict::new();
        add_root_dict(&root);
        let child = list_val();
        let child_addr = value_addr(&child);
        root.set(Value::Str(ap_obj::value::PyString::new("k")), child.clone())
            .expect("gcmod.rs:1801");
        // Register so the child is in the graph, externally held ONLY by
        // the root dict (sc = root clone + registry clone = 2, internal 0).
        gc_register(&child.clone());
        flush_test();
        drop(child); // registry + root keep it alive
        assert_eq!(collect(), 0, "root-held child must survive");
        // Second pass hits the replay fast path — same verdict.
        assert_eq!(collect(), 0, "cached replay must seed identically");
        // Mutate the root: new tracked child, epoch bumps, cache rebuilds.
        let kid2 = list_val();
        let kid2_addr = value_addr(&kid2);
        root.set(Value::Str(ap_obj::value::PyString::new("k2")), kid2.clone())
            .expect("gcmod.rs:1813");
        gc_register(&kid2.clone());
        flush_test();
        drop(kid2);
        assert_eq!(collect(), 0);
        assert!(reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&kid2_addr));
        // Remove from the root: both children now registry-only -> die.
        let mut rk = Vec::new();
        {
            let st = reg_state().lock().unwrap_or_else(|p| p.into_inner());
            for addr in [child_addr, kid2_addr] {
                if st.registry.contains_key(&addr) {
                    rk.push(addr);
                }
            }
        }
        assert_eq!(rk.len(), 2);
        // Drop the root's references by clearing the listed dict content:
        root.pop(&Value::Str(ap_obj::value::PyString::new("k")));
        root.pop(&Value::Str(ap_obj::value::PyString::new("k2")));
        // But the root dict is still LISTED (held) - pop removed the
        // entries, so the children have only the registry clone: sc=1,
        // internal=0 -> unreachable -> collected.
        let swept = collect();
        assert!(swept >= 2, "both de-rooted children must die, got {swept}");
        assert!(!reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&child_addr));
        assert!(!reg_state()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .registry
            .contains_key(&kid2_addr));
        clear_roots();
    }

    #[test]
    fn stats_census_counts_objects_and_cycle_peers() {
        let _ser = test_lock();
        fresh_heap();
        // INVARIANT (gc011: collect returns OBJECTS; GCSTATS cycles counts
        // garbage peers still held by cycle partners at sweep time — a
        // census, not a cycle count; MMTk-swap-sensitive naming risk
        // flagged in PROGRESS gap list).
        set_threshold(0, 10, 10);
        let before = stats();
        let a = PyList::new();
        let b = PyList::new();
        a.append(Value::List(b.clone()));
        b.append(Value::List(a.clone()));
        gc_register(&Value::List(a.clone()));
        gc_register(&Value::List(b.clone()));
        flush_test();
        drop(a);
        drop(b);
        let n = collect();
        assert_eq!(n, 2, "10-node-style cycle returns member OBJECTS (gc011)");
        let now = stats();
        assert_eq!(now.collections - before.collections, 1);
        assert_eq!(now.objects_reclaimed - before.objects_reclaimed, 2);
        assert_eq!(now.cycles_collected - before.cycles_collected, 2);
    }

    #[test]
    fn unboxed_list_stays_registered_with_zero_internal_edges() {
        let _ser = test_lock();
        fresh_heap();
        // 02.09c GC FENCE (audit doc §4; SPLIT-02.09 §02.09c risk block):
        // unboxed ⇒ the list holds NO Value refs ⇒ its internal-element
        // edges vanish from count_internal_refs. The gated invariant:
        //
        //   unboxed ⇒ no refs ⇒ STILL REGISTERED for container identity
        //
        // Registration happens in the constructors independent of storage
        // arm (gc.is_tracked parity, corpus gc007 pins `[1, 2]` tracked).
        // Soundness of the missing edges: a raw i64 element has no registry
        // address, so no edge COULD have been counted — subtract-refs never
        // under-counts fan-in for anyone else. Part 1 pins the edge count;
        // parts 2-3 pin that collection still works identically for
        // unboxed lists (external-holder survival + registry-only death).
        set_threshold(0, 10, 10);

        // Part 1 — an unboxed list contributes ZERO internal edges (the
        // boxed twin contributes one toward its tracked child).
        let unboxed = PyList::from_vec(vec![
            Value::Int(ap_obj::Int::Smi(1)),
            Value::Int(ap_obj::Int::Smi(2)),
            Value::Int(ap_obj::Int::Smi(3)),
        ]);
        let boxed_holder = PyList::new();
        let child = list_val();
        boxed_holder.append(child.clone());
        let registry = local_registry(&[child.clone()]);
        let mut counts = FxAddrMap::default();
        count_internal_refs(&registry, &mut counts);
        // boxed holder would count 1 toward `child`; the unboxed list is
        // not even in this registry scan — count its edges directly.
        let unboxed_v = Value::List(unboxed.clone());
        let mut ub_counts = FxAddrMap::default();
        let ub_reg = local_registry(std::slice::from_ref(&unboxed_v));
        count_internal_refs(&ub_reg, &mut ub_counts);
        assert_eq!(
            ub_counts.get(&value_addr(&unboxed_v)).copied().unwrap_or(0),
            0,
            "unboxed list's element edges must vanish from count_internal_refs"
        );
        let mut edges = Vec::new();
        edges_of(&unboxed_v, &registry, &mut edges);
        assert!(
            edges.is_empty(),
            "edges_of over an unboxed list must produce no edges (raw i64s are not Values)"
        );

        // Part 2 — container identity: the unboxed list IS a registry
        // member. (Unit context: the ap-obj allocation hook is NOT
        // installed, so registration goes through gc_register EXPLICITLY —
        // the same discipline as gc016. The hook-installed path registers
        // in the constructor regardless of arm; gc007's corpus bytes pin
        // that surface.)
        // hp-nursery: gc_register LEDGERS the row; flush_test promotes it
        // into the registry (the unit-test equivalent of the batch seam).
        let unboxed_addr = value_addr(&unboxed_v);
        gc_register(&unboxed_v.clone());
        flush_test();
        assert!(
            reg_state()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .registry
                .contains_key(&unboxed_addr),
            "unboxed list must stay registered for container identity"
        );

        // Part 3 — collection semantics identical: externally-held unboxed
        // list survives a pass; registry-only unboxed list is swept.
        // (Every test-side clone — ub_reg's Tracked row included — must be
        // dropped first or it IS an external holder by definition; the
        // cycle test at subtract_refs_seed_reachable_and_cycle_is_not has
        // the same discipline.)
        assert_eq!(collect(), 0, "external handle (test clone) keeps it alive");
        let unboxed_addr2 = value_addr(&unboxed_v);
        drop(ub_reg);
        drop(unboxed_v);
        drop(unboxed); // registry clone is now the ONLY holder
        assert!(
            collect() >= 1,
            "registry-only unboxed list must be swept (sc 1 > internal 0, not seeded)"
        );
        assert!(
            !reg_state()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .registry
                .contains_key(&unboxed_addr2),
            "swept unboxed list drops its registry handle"
        );
    }
}
