//! Iterator protocol for the v0 executor (task brief §2: for-loop iterators
//! over range, str, list, tuple, dict keys, set; enumerate/zip/generator
//! resumption; StopIteration plumbing S-02-17).
//!
//! Each iterator carries a SNAPSHOT of what it walks (values cloned as
//! handles — mutation-during-iteration is UB in CPython too) plus a cursor.
//! The executor holds iterators in `Interpreter::iterators` keyed by u64 id;
//! `Value::Obj(ObjKind::Iterator)` is the opaque handle.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::exc_hier::ExceptionValue;
use crate::Flow;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

/// T121-bisect fix: set once, process-wide, when the FIRST iter(callable,
/// sentinel) iterator is created. pull_iter's CallFn probe acquires the
/// SHARED process-global iterators Mutex + the iterator's state Mutex on
/// EVERY loop step; workloads that never create a CallFn iterator (the
/// overwhelmingly common case) paid that extra global-lock traffic on all
/// workers for nothing — 4 workers x 60k loop steps measurably collapsed
/// the T121 scaling ratio (bisect leaf 2026-11-19). Gated: probe only when
/// a CallFn iterator can exist.
pub static CALLFN_ITER_EXISTS: AtomicBool = AtomicBool::new(false);

/// Called when a CallFn iterator is created (builtins iter(callable, sent)).
pub fn note_callfn_iter_created() {
    CALLFN_ITER_EXISTS.store(true, Ordering::Release);
}

/// Iterator state. Every variant's `next` yields Some(value) or ends.
pub enum IterState {
    /// Index cursor into a SNAPSHOT — EXCEPT `Shared`: list/tuple sources
    /// carry the container's own Arc (G1: a for-loop over a 100MB list used
    /// to clone the whole container per iter(); now the iterator shares the
    /// backing store and clones only the yielded VALUE per step).
    Seq(Vec<Value>, usize),
    /// G1: index cursor sharing the ORIGINAL container's backing Arc. The
    /// RefCell borrow per step mirrors PyList aliasing semantics (append
    /// during iteration is visible — same UB-in-CPython caveat as snapshots,
    /// but no full-container clone per iter()).
    SharedList(Gc<PyList>, usize),
    /// G1: tuple variant (immutable; the Arc shares the backing Vec).
    SharedTuple(Gc<Tuple>, usize),
    /// range: integer cursor with start/stop/step.
    ///
    /// #176: `big` is the DORMANT bigint-cursor escape hatch (zero writers
    /// today — `builtin_range` clamps bigint bounds to the i64 extremes, the
    /// documented v0 divergence). The i64 cursor is CPython-exact WITHOUT it:
    /// every reachable stop is an i64 (clamped), and the pull arm terminates
    /// the iteration the moment `cur + step` would overflow i64 (see the
    /// domain argument there). Wiring `big` would only matter if bigint
    /// stop values became representable — residual, tracked in #176.
    Range {
        cur: i64,
        stop: i64,
        step: i64,
        big: Option<(Int, Int, Int)>,
    },
    /// Dict key iteration (insertion order).
    ///
    /// D1 (P09): LIVE epoch-validated cursor — replaced the old
    /// `DictKeys(std::vec::IntoIter<Value>)` full-Vec snapshot (one lock
    /// + N Value clones at iter() time, amortized per pull; the P09 iter
    /// row's 144 ns/elem). The cursor walks `PyDict::next_key`'s pull
    /// API in place: one lock + one Value clone PER PULL, validated
    /// against the Stage C mutation epoch + live count.
    ///
    /// Error channel: `next_key` can reject (CPython's
    /// `RuntimeError: dictionary changed size during iteration` at the
    /// pull boundary). `PyIterator::next` returns `Option<Value>`, so
    /// the rejection parks in `DictCursorError` on the iterator (see
    /// `PyIterator::take_dict_error`) and the PULL SITES convert it:
    /// interp.rs pull_iter_inner / bytecode_interp.rs ForNext fast path
    /// / builtins.rs next_registered map it to Flow::Raise — the
    /// state is STICKY, so every later pull of this iterator errs
    /// again (probed CPython 3.14.7 behavior). Exhaustion disarms the
    /// cursor (done flag inside DictCursor) and re-pulls answer None
    /// — no error, mutation-after-exhaustion included.
    DictCursor(Gc<ap_obj::dict::PyDict>, ap_obj::dict::DictCursor),
    /// gh #196 (raw-pull extension): dict VALUES iteration — the
    /// `for v in d.values()` shape. The old route (builtins_modules
    /// native_iter's dict-view arm) snapshotted the full values Vec at
    /// iter() time (one lock + N Value clones BEFORE pull 0 — the
    /// exact pre-D1 cost dict.iter paid). This arm keeps the LIVE
    /// epoch-validated cursor over the entry VALUE column instead:
    /// same D1 protocol (sticky RuntimeError boundary, disarm at
    /// exhaustion), one lock + one Value clone PER PULL. The cursor
    /// is column-agnostic (CPython shares di_used across the three
    /// view types), so the SAME dict_cursor() stamp serves.
    DictValuesCursor(Gc<ap_obj::dict::PyDict>, ap_obj::dict::DictCursor),
    /// gh #359 FI1 (W2 profile rank 4): LAZY dict_items view iteration —
    /// the `for k, v in d.items()` / `for kv in d.items()` shape. The old
    /// route snapshotted the whole `(key, value)` Vec at view-iterate time
    /// AND minted one fresh tuple per pair eagerly (6144 GC tuple allocs +
    /// 2×6144 Value clones BEFORE pull 0 — the flat ~237 ns/op wall that
    /// survived every tier). This arm pulls the entry PAIR column
    /// in place through `PyDict::next_pair` (the byte-identical
    /// validation-block twin of next_key/next_value — same D1 protocol:
    /// sticky RuntimeError boundary, disarm at exhaustion, one lock +
    /// two Value clones PER PULL).
    ///
    /// REUSED RESULT TUPLE: the third field is the previous pull's
    /// `Value::Tuple([k, v])` payload. CPython's dict_itemiterator reuses
    /// its one di_pair slot whenever the consumer dropped it (refcnt==1)
    /// — a fresh tuple only when the yielded pair is still referenced.
    /// The exact mirror is `Arc::get_mut` on the parked handle: Some =
    /// uniquely held (consumer released it) → write both slots in place,
    /// zero allocation; None = still referenced (e.g. `list(d.items())`
    /// keeps every element) → mint a fresh tuple, byte-identical to the
    /// old eager tuples. `is`-identity across iterations therefore
    /// matches CPython (probe: CP yields the SAME tuple object per loop
    /// unless the element is retained).
    DictItemsCursor(
        Gc<ap_obj::dict::PyDict>,
        ap_obj::dict::DictCursor,
        Option<Value>,
    ),
    /// M05 (memperf wave M2): lazy char iteration over a str — the old arm
    /// eagerly minted one PyString per code point at iter() time (a 10MB
    /// string cost 10M GC allocations before the for-loop's first step).
    /// Cursor is a BYTE offset into the str; each next() decodes exactly one
    /// char and mints its Value (same order + element types as the old
    /// chars().map().collect() snapshot).
    StrChars(Gc<PyString>, usize),
    /// M05: lazy byte iteration over bytes — cursor over the shared Gc<Vec<u8>>
    /// (old arm eagerly boxed one Smi per byte at iter() time).
    BytesCursor(Gc<Vec<u8>>, usize),
    /// M05: set/frozenset cursor over the SHARED set handle. The element
    /// snapshot (one handle-clone Vec, built once at the first pull — not at
    /// iter() time) preserves the exact old `s.iter().collect()` order;
    /// per-element Values are existing handles cloned lazily per step.
    /// None = not yet snapshotted (an empty set must not re-snapshot per pull).
    SetCursor(Gc<ap_obj::dict::PySet>, Option<Vec<Value>>, usize),
    /// A suspended generator's id (executor resumes its frame).
    Generator(u64),
    /// enumerate wrapper over an inner iterator id.
    Enumerate { inner: u64, counter: i64 },
    /// zip over several inner iterators.
    Zip(Vec<u64>),
    /// 02.08 stdlib iterators (itertools.count/cycle/repeat/..., enumerate/
    /// zip re-landing, str/keys views). State is self-contained; `next`
    /// delegates to builtins_modules (own file, no interp access needed).
    Native(Box<crate::builtins_modules::NativeIterState>),
    /// 02.08f (s020): iter(callable, sentinel) — call the parked callable
    /// until it produces the sentinel (tokenize.tokenize's
    /// iter(readline, b"")). Exhaustion = sentinel seen.
    CallFn {
        func: Value,
        sentinel: Value,
        done: bool,
    },
    /// gh #222: a USER ITERATOR OBJECT — __iter__() returned an object (often
    /// `self`) whose __next__ answers pulls (email.feedparser.BufferedSubFile,
    /// csv.reader-style classes). The old path re-entered iterable_of on the
    /// result, which re-called __iter__ on the same object -> infinite
    /// recursion (stack overflow on any `for x in obj` whose __iter__ returns
    /// self). Pulls route through pull_iter's interp special-case (calls
    /// obj.__next__ per step; StopIteration = exhaustion).
    UserNext { obj: Value },
}

/// A materialized iterator.
// T121-perf: 64-byte alignment — four workers' range-iterator `state`
// Mutexes were landing on shared cache lines (adjacent Gc allocations),
// so every `next()` pull on the hot for-loop trafficked a line owned by a
// peer CPU. Alignment puts each iterator's lock on its own line; the
// Mutex itself stays (iterators legally cross threads, 02.09b P7 d2).
#[repr(align(64))]
pub struct PyIterator {
    /// 02.09b P7 (decision 2): Mutex — iterators legally cross threads
    /// (queue/T103); next() state is interior-mutable shared state.
    pub state: Mutex<IterState>,
    /// T121-perf: lock-free mirror of the Range cursor (live when
    /// `range_active`). `next()` for a Range answers from this atomic with
    /// Relaxed ordering and never takes the state Mutex: a per-pull RMW is
    /// linearizable, which is exactly the Mutex's interleaving guarantee
    /// for an independent per-step cursor (stop/step are immutable after
    /// construction). Non-Range iterators keep the Mutex path.
    pub range_cursor: std::sync::atomic::AtomicI64,
    /// gh #403: the Range bounds ride the same lock-free protocol —
    /// write-once at construction (the exact values the state was built
    /// with), read-only after. `next()`/`next_range_raw()` used to take the
    /// state Mutex on EVERY pull just to READ stop/step (the cont-check's
    /// operands): one lock/unlock round-trip per loop step per worker on
    /// the T121 shape, ~750k pulls x 4 workers on the sized leg. stop/step
    /// have NO writers anywhere (verified: the only IterState::Range
    /// constructors pass immutable bounds; next_slow mutates `cur` only,
    /// and the `big` bigint escape hatch has zero producers per the #176
    /// domain note), so a Relaxed load returns exactly the bytes the Mutex
    /// read returned. Non-Range iterators leave these at 0 (unreachable
    /// behind `range_active` = false).
    pub range_stop: std::sync::atomic::AtomicI64,
    pub range_step: std::sync::atomic::AtomicI64,
    /// T121-perf: true when `range_cursor` is a live Range cursor.
    pub range_active: std::sync::atomic::AtomicBool,
    /// G1/F5 (oom-bughunt 2026-11-06): the registered table id this
    /// iterator was inserted under (None for unregistered/anon handles).
    /// On Drop, the id lands in DEAD_ITER_IDS for the next registry prune —
    /// so an iterator nobody pulls to exhaustion (break-path escapes beyond
    /// Stmt::For, abandoned next() chains) releases its table slot AND the
    /// values its state pins (the old full-container Seq snapshot) instead
    /// of pinning them for process life.
    pub table_id: std::cell::Cell<Option<u64>>,
    /// D1: parked dict-cursor rejection (see IterState::DictCursor).
    /// Some = the LAST pull was rejected (CPython's RuntimeError
    /// boundary). The pull sites take() it and raise; it is NOT
    /// refreshed by later pulls (the cursor is sticky-poisoned inside
    /// DictCursor, so the pull answer itself carries the state).
    pub dict_error: std::cell::Cell<bool>,
    /// gh #658 it22: a PARKED iterator-level raise (batched strict=True's
    /// `ValueError: batched(): incomplete batch`). next() is Option-shaped,
    /// so the state latches the condition and mirrors it here; the pull
    /// sites take() it and raise at the None boundary (the D1 dict_error
    /// contract with a message payload).
    pub pending_err: std::cell::RefCell<Option<(String, String)>>,
}

thread_local! {
    /// Ids of dropped PyIterators whose registry entries must go. Drained
    /// by `take_dead_iter_ids` (called from the interp pull paths).
    static DEAD_ITER_IDS: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// Issue #66: true when THIS thread has dead iterator ids awaiting the F5
/// prune. The cached pull fast path checks this per step (a pending prune
/// forces one full-path pull, which drains + prunes — the same cadence the
/// pre-cache code ran at). Exact thread-local length check (the list is
/// per-thread by construction; a shared flag could be cleared by another
/// thread and silently defer this thread's prune).
pub fn dead_iter_ids_pending() -> bool {
    DEAD_ITER_IDS
        .try_with(|d| !d.borrow().is_empty())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// gh #268 wall 4: the non-dict raw pull fns. Protocol (the next_key_raw
// template): the cursor lives in the SHARED iterator state and every pull
// runs IN PLACE under the caller's state guard — parked-on-refusal (no
// advance), clean exhaustion answers Exhausted. There is NO Mutated path
// for list/tuple/range: they are STABLE VIEWS (list/tuple share the live
// container — mutation is visible through the same reads the boxed arm
// makes, never an error; range bounds are immutable after construction).
// The set snapshot rides the SHARED Option<Vec<Value>> slot — taken at the
// FIRST raw pull exactly like the boxed arm's first pull (same
// elements_snapshot source, same order/content; issue #169's
// lazy-snapshot window is shared by construction).
//
// OQ-1 per-pull refusal (the encoding rule): an element that cannot ride
// the raw return channel — non-Smi, an i64::MIN Smi (== GUARD_FAIL_
// SENTINEL), or any negative/non-positive smi (the emitter's sign-bit
// slow-classification channel) — answers NonSmiElement with the cursor
// parked ON that element; the caller clears the cache and boxes; the
// boxed pull takes exactly that element and the loop continues.
// ---------------------------------------------------------------------------

/// The one pull answer for all four non-dict families.
pub enum RawNondictPull {
    /// The family's positive-smi payload (matches the RawSmiStep variant
    /// the jit_hook hit path maps it to).
    Yield(RawYield),
    /// Clean exhaustion (the loop's exit edge).
    Exhausted,
    /// Per-pull refusal: the cursor is parked ON the element; the boxed
    /// pull must take exactly it (NonSmiKey precedent).
    NonSmiElement,
}

/// The per-family yield payload (family = which RawSmiStep variant +
/// selection counter the consumer advances).
pub enum RawYield {
    List(i64),
    Tuple(i64),
    Range(i64),
    Set(i64),
}

/// Classify one element for the raw channel: Some(v) iff the element is
/// a positive smi (the wall-4 claim gate — see the module comment).
fn raw_encodable(v: &Value) -> Option<i64> {
    match v {
        Value::Int(Int::Smi(s)) if *s > 0 => Some(*s),
        _ => None,
    }
}

/// The list raw pull (Fix-C semantics: reads the CURRENT contents via
/// `PyList::get` — append extends, shrink truncates, exactly like the
/// boxed SharedList arm; `get` is O(1) on both storage arms).
pub fn next_list_raw(l: &Gc<PyList>, cur: &mut usize) -> RawNondictPull {
    let v = l.get(*cur);
    match v {
        None => RawNondictPull::Exhausted,
        Some(elem) => match raw_encodable(&elem) {
            Some(n) => {
                *cur += 1;
                RawNondictPull::Yield(RawYield::List(n))
            }
            None => RawNondictPull::NonSmiElement, // parked ON *cur
        },
    }
}

/// The tuple raw pull (immutable container).
pub fn next_tuple_raw(t: &Gc<Tuple>, cur: &mut usize) -> RawNondictPull {
    if *cur >= t.0.len() {
        return RawNondictPull::Exhausted;
    }
    match raw_encodable(&t.0[*cur]) {
        Some(n) => {
            *cur += 1;
            RawNondictPull::Yield(RawYield::Tuple(n))
        }
        None => RawNondictPull::NonSmiElement, // parked ON *cur
    }
}

/// The set raw pull: snapshot at the first pull through the SHARED slot
/// (the boxed arm's exact snapshot source + order), then classify.
pub fn next_set_raw(
    s: &Gc<ap_obj::dict::PySet>,
    elems: &mut Option<Vec<Value>>,
    cur: &mut usize,
) -> RawNondictPull {
    if elems.is_none() {
        *elems = Some(s.iter().collect());
    }
    // Just-populated (or pre-existing) snapshot: the is_none() arm above
    // guarantees Some here (clippy::unwrap_used is crate-allowed; the
    // let-else form keeps the invariant local).
    let Some(items) = elems.as_ref() else {
        return RawNondictPull::Exhausted;
    };
    if *cur >= items.len() {
        return RawNondictPull::Exhausted;
    }
    match raw_encodable(&items[*cur]) {
        Some(n) => {
            *cur += 1;
            RawNondictPull::Yield(RawYield::Set(n))
        }
        None => RawNondictPull::NonSmiElement, // parked ON *cur
    }
}

impl PyIterator {
    /// The range raw pull — the T121 LOCK-FREE cursor is the live range
    /// cursor (boxed next() answers from this atomic), so the raw pull
    /// rides the same RMW: interleaved boxed/raw pulls share one cursor
    /// and the advance semantics (cont-check, checked-add overflow
    /// termination) are byte-identical to the boxed fast path. The claim
    /// gate guarantees the in-band window, so the value never collides
    /// with the return-channel status bits.
    pub fn next_range_raw(&self) -> RawNondictPull {
        if !self.range_active.load(std::sync::atomic::Ordering::Relaxed) {
            return RawNondictPull::Exhausted;
        }
        let cur = self.range_cursor.load(std::sync::atomic::Ordering::Relaxed);
        // gh #403: the bounds mirror replaces the per-pull state-Mutex read
        // (write-once construction values; no writers — see next()).
        let (stop, step) = (
            self.range_stop.load(std::sync::atomic::Ordering::Relaxed),
            self.range_step.load(std::sync::atomic::Ordering::Relaxed),
        );
        let cont = if step >= 0 { cur < stop } else { cur > stop };
        if !cont {
            return RawNondictPull::Exhausted;
        }
        // Same checked-advance contract as the boxed pull (iter.rs
        // next_range / next_slow Range arm): on overflow the final
        // element is delivered and the cursor parks at the extreme.
        let next = match cur.checked_add(step) {
            Some(next) => next,
            None => {
                if step >= 0 {
                    i64::MAX
                } else {
                    i64::MIN
                }
            }
        };
        self.range_cursor
            .store(next, std::sync::atomic::Ordering::Relaxed);
        RawNondictPull::Yield(RawYield::Range(cur))
    }
}

impl Drop for PyIterator {
    fn drop(&mut self) {
        if let Some(id) = self.table_id.get() {
            // try_with: iterators living in the interpreter's own teardown
            // (registry maps dropping at process exit) fire this hook AFTER
            // TLS destruction began — a plain .with panics AccessError and
            // aborts (observed: classes_differential iter_in_for, rc=133
            // AFTER correct stdout). A dead TLS means the registry prune
            // list is going away too — the entry dies with the process.
            let _ = DEAD_ITER_IDS.try_with(|d| d.borrow_mut().push(id));
        }
    }
}

/// F5: take the ids of PyIterators dropped since the last call. The caller
/// (interp pull paths) removes their registry entries; an abandoned iterator
/// then releases its pinned state even when nothing iterates it to
/// exhaustion. Note: the id recorded at Drop is only VALID if the table
/// entry still points at THAT object — the interp prune double-checks
/// pointer equality via this method's pairing (id, was-table_id), so a
/// recycled id never kills a live entry.
pub fn take_dead_iter_ids() -> Vec<u64> {
    DEAD_ITER_IDS.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

/// Fence-perf fix 2026-11-06: queue an exhausted iterator's table id for the
/// next prune without touching the registry inline (next() can run while the
/// caller holds an interp.iterators borrow — inline removal panics).
pub fn queue_dead_iter_id(id: u64) {
    DEAD_ITER_IDS.with(|d| d.borrow_mut().push(id));
}

impl PyIterator {
    pub fn new(state: IterState) -> Gc<PyIterator> {
        // T121-perf: seed the lock-free Range mirror (i64::MIN = not-a-range).
        let cur = match &state {
            IterState::Range { cur, .. } => *cur,
            _ => 0,
        };
        // gh #403: seed the bounds mirror at the same write-once point (the
        // exact values the state carries; zero for non-Range, unreachable
        // behind range_active).
        let (stop, step) = match &state {
            IterState::Range { stop, step, .. } => (*stop, *step),
            _ => (0, 0),
        };
        let active = matches!(&state, IterState::Range { .. });
        Gc::new(PyIterator {
            state: Mutex::new(state),
            range_cursor: std::sync::atomic::AtomicI64::new(cur),
            range_stop: std::sync::atomic::AtomicI64::new(stop),
            range_step: std::sync::atomic::AtomicI64::new(step),
            range_active: std::sync::atomic::AtomicBool::new(active),
            table_id: std::cell::Cell::new(None),
            dict_error: std::cell::Cell::new(false),
            pending_err: std::cell::RefCell::new(None),
        })
    }

    /// D1: take the parked dict-cursor rejection, if any. The PULL
    /// SITES call this when a pull answered None: Some means the pull
    /// was CPython's `dictionary changed size during iteration`
    /// boundary (raise instead of exhaustion). Cell take keeps the
    /// sticky behavior inside DictCursor (its poisoned flag makes every
    /// later pull park again), so re-reading this is only needed once
    /// per rejected pull.
    pub fn take_dict_error(&self) -> bool {
        self.dict_error.replace(false)
    }

    /// gh #658 it22: take the parked iterator-level raise, if any (the
    /// pull sites raise `(class, message)` at the None boundary).
    pub fn take_pending_err(&self) -> Option<(String, String)> {
        self.pending_err.borrow_mut().take()
    }

    /// Build an iterator over any iterable Value. Returns Err for
    /// non-iterables with the exact TypeError text.
    pub fn of(v: &Value) -> Result<Gc<PyIterator>, ExceptionValue> {
        match v {
            // G1: share the container's backing store instead of cloning it
            // (a for-loop over a 100MB list was a 100MB copy per iter()).
            Value::List(l) => Ok(PyIterator::new(IterState::SharedList(l.clone(), 0))),
            Value::Tuple(t) => Ok(PyIterator::new(IterState::SharedTuple(t.clone(), 0))),
            Value::Str(s) => Ok(PyIterator::new(IterState::StrChars(s.clone(), 0))),
            Value::Bytes(b) => Ok(PyIterator::new(IterState::BytesCursor(b.clone(), 0))),
            Value::Dict(d) => {
                // D1 (P09): LIVE cursor — the old arm snapshotted
                // d.keys() (full Vec of Value clones) here. The cursor
                // stamps (epoch, used) under the state guard and pulls
                // entries in place; a size change mid-iteration parks
                // the sticky rejection the pull sites convert to
                // CPython's exact RuntimeError.
                Ok(PyIterator::new(IterState::DictCursor(
                    d.clone(),
                    d.dict_cursor(),
                )))
            }
            Value::Set(s) | Value::Frozen(s) => {
                Ok(PyIterator::new(IterState::SetCursor(s.clone(), None, 0)))
            }
            Value::Obj(o) => match o.kind {
                ap_obj::ObjKind::Range => {
                    let ints = o.ints.lock().unwrap_or_else(|p| p.into_inner());
                    let (start, stop, step) = (ints[0], ints[1], ints[2]);
                    Ok(PyIterator::new(IterState::Range {
                        cur: start,
                        stop,
                        step,
                        big: None,
                    }))
                }
                ap_obj::ObjKind::Iterator => {
                    // Iterating an iterator returns itself. 02.08f (s020):
                    // reconstruct from the registered gen_id (tokenize's
                    // itertools.chain(consumed, iter(readline, b"")) re-iters
                    // nothing, but Signature's internal iter(obj) probes do).
                    // 02.08f (s020): the iterators TABLE holds the strong
                    // Arc<PyIterator> under this id — clone it out so
                    // iter(it) is `it` (CPython identity).
                    let id_opt = *o.gen_id.lock().unwrap_or_else(|p| p.into_inner());
                    match id_opt {
                        Some(id) if id % 2 != 0 => {
                            // gh #222: an ODD id is a def-generator. The table
                            // may hold the LAZY EMPTY ANCHOR iterable_of
                            // installed at iter() time — cloning it here made
                            // list(iter(gen)) drain an empty Seq. Route pulls
                            // through gen_pull instead.
                            Ok(PyIterator::new(IterState::Generator(id)))
                        }
                        Some(id) => {
                            let interp = crate::interp::current_interp_for_bindings_pub();
                            let its = interp.iterators.lock().unwrap_or_else(|p| p.into_inner());
                            match its.get(&id) {
                                Some(existing) => Ok(existing.clone()),
                                None => {
                                    // 02.08f (s020): the entry was pruned at
                                    // exhaustion — re-register a fresh
                                    // EXHAUSTED iterator under the same id so
                                    // iter(it) re-entry (zip(args, defaults)
                                    // re-iterating the same chain) answers
                                    // empty instead of raising.
                                    drop(its);
                                    let fresh =
                                        crate::iter::PyIterator::new(IterState::Seq(Vec::new(), 0));
                                    fresh.table_id.set(Some(id));
                                    let interp2 = crate::interp::current_interp_for_bindings_pub();
                                    interp2
                                        .iterators
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .insert(id, fresh.clone());
                                    Ok(fresh)
                                }
                            }
                        }
                        None => Err(ExceptionValue::msg(
                            "TypeError",
                            "iter() re-entry on iterators is not supported in v0",
                        )),
                    }
                }
                _ => Err(ExceptionValue::msg(
                    "TypeError",
                    format!("'{}' object is not iterable", v.type_name()),
                )),
            },
            _ => Err(ExceptionValue::msg(
                "TypeError",
                format!("'{}' object is not iterable", v.type_name()),
            )),
        }
    }

    /// Build a range iterator (all three bounds as i64; v0 corpus never
    /// overflows i64 range bounds).
    pub fn of_range(start: i64, stop: i64, step: i64) -> Gc<PyIterator> {
        PyIterator::new(IterState::Range {
            cur: start,
            stop,
            step,
            big: None,
        })
    }

    /// Pull the next value: None = exhausted.
    pub fn next(&self) -> Option<Value> {
        // T121-perf: Range fast path — one Relaxed RMW, no Mutex.
        if !self.range_active.load(std::sync::atomic::Ordering::Relaxed) {
            return self.next_slow();
        }
        let cur = self.range_cursor.load(std::sync::atomic::Ordering::Relaxed);
        // gh #403: stop/step come from the write-once bounds mirror (same
        // values the state Mutex held; no writers exist) — the per-pull
        // lock/unlock round-trip that only READ them is gone.
        let (stop, step) = (
            self.range_stop.load(std::sync::atomic::Ordering::Relaxed),
            self.range_step.load(std::sync::atomic::Ordering::Relaxed),
        );
        let cont = if step >= 0 { cur < stop } else { cur > stop };
        if !cont {
            return None;
        }
        // gh #261 (issue176 regression, fix-189 lineage): the T121 lock-free
        // pull restored the UNCHECKED `wrapping_add` advance that the #176
        // fix had already removed from the Mutex path and both bytecode
        // arms — `range(0, 2**63-1, 2**62)` wrapped past i64::MAX, the
        // cont-check re-passed on the negative cursor, and the loop cycled
        // {0, 2**62, -2**63, -2**62} forever (probe: unbounded RSS growth,
        // killed by the 6GB fence). Same checked-advance contract as
        // next_slow's Range arm (CPython-exact per the domain argument
        // there): on overflow the final element is delivered and the cursor
        // parks at the extreme so every later pull fails the cont-check.
        let next = match cur.checked_add(step) {
            Some(next) => next,
            None => {
                if step >= 0 {
                    i64::MAX
                } else {
                    i64::MIN
                }
            }
        };
        self.range_cursor
            .store(next, std::sync::atomic::Ordering::Relaxed);
        Some(Value::Int(Int::Smi(cur)))
    }

    fn next_slow(&self) -> Option<Value> {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let out = match &mut *st {
            IterState::Seq(items, cur) => {
                if *cur < items.len() {
                    let v = items[*cur].clone();
                    *cur += 1;
                    Some(v)
                } else {
                    None
                }
            }
            // G1: borrow the shared container per step (never clone it).
            // The borrow is dropped before returning — a re-entrant
            // mutation from a generator/worker step cannot double-borrow.
            IterState::SharedList(l, cur) => {
                // Fix-C perf: the old body called `l.items()` here — for an
                // unboxed (Smi-storage) list that MATERIALIZES a full boxed
                // snapshot of the whole container on EVERY pull, making any
                // for/listcomp over an N-element int list O(n²) (measured:
                // 32k int list 1.79s vs range 6ms; knee ~20k, matching the
                // sort/dict/json audit datasets). `PyList::get` is a bounded
                // O(1) read on both storage arms (box: slice index; Smi:
                // inline re-box of one element). Semantics are identical:
                // an index >= len yields None (exhaustion), and every read
                // sees the container's current contents — mutation during
                // iteration behaves exactly as the per-step items() view
                // did (append extends, shrink truncates the cursor space).
                let v = l.get(*cur);
                if v.is_some() {
                    *cur += 1;
                }
                v
            }
            IterState::SharedTuple(t, cur) => {
                if *cur < t.0.len() {
                    let v = t.0[*cur].clone();
                    *cur += 1;
                    Some(v)
                } else {
                    None
                }
            }
            IterState::Range {
                cur, stop, step, ..
            } => {
                let cont = if *step >= 0 {
                    *cur < *stop
                } else {
                    *cur > *stop
                };
                if cont {
                    let v = *cur;
                    // #176: the advance was unchecked (`*cur += *step`) — in
                    // release i64 wrapping made a past-stop cursor negative,
                    // the next cont-check passed, and the loop cycled through
                    // wrong values forever (`range(0, 2**63-1, 2**62)` yielded
                    // 0, 2**62, -2**62, 0, ...). Terminate on overflow instead,
                    // which is CPython-EXACT for this cursor design:
                    //   * step > 0 (forward cont-check `cur < stop` passed):
                    //     cur + step > i64::MAX, and every reachable stop is
                    //     an i64 (builtin_range clamps bigint bounds), so the
                    //     true next value > i64::MAX >= stop — CPython's
                    //     bigint-indexed range would fail its own `v < stop`
                    //     check on the very next element. Stop = correct.
                    //   * step < 0 is symmetric: cur + step < i64::MIN <= stop
                    //     (i64-domain stop), CPython also terminates.
                    //   * step == 0 is impossible here (range() rejects it).
                    // The overflow only fires on the FINAL advance (the value
                    // already yielded as `v` passed the cont-check, and the
                    // proof above shows no in-bounds value follows), so no
                    // legitimate element is ever dropped.
                    match cur.checked_add(*step) {
                        Some(next) => {
                            *cur = next;
                            Some(Value::Int(Int::Smi(v)))
                        }
                        None => {
                            // Final element delivered: park the cursor at the
                            // extreme so every future pull fails the
                            // cont-check (stop is an i64, so `i64::MAX < stop`
                            // / `i64::MIN > stop` are both false) and the
                            // iterator reports exhaustion from here on.
                            *cur = if *step >= 0 { i64::MAX } else { i64::MIN };
                            Some(Value::Int(Int::Smi(v)))
                        }
                    }
                } else {
                    None
                }
            }
            IterState::DictCursor(d, cur) => {
                // D1: epoch-validated in-place pull. A size-change
                // rejection parks the sticky marker on the iterator
                // (Cell — the state Mutex guard must not be held across
                // the caller's error handling) and answers None HERE so
                // the plain Option pull sites see exhaustion-shaped
                // silence; the pull sites (pull_iter_inner / ForNext /
                // next_registered) consult take_dict_error() and raise.
                let pulled = match d.next_key(cur) {
                    Ok(v) => v,
                    Err(_) => {
                        self.dict_error.set(true);
                        None
                    }
                };
                // T5-R53 — THE SCALAR-FAMILY REGISTRY SEED (the ns-dict
                // ITERATION face): numerictypes.py:606 fills its module ns
                // with `for key in allTypes: globals()[key] = ...` — the
                // key crosses HERE as the loop variable, one pull per
                // family spelling. The loop body then stores the token
                // under this spelling; the STORE arm (frame.rs
                // store_global / classes.rs module-ns set) owns the seed.
                // NOTHING to do at the pull itself (the token Value is not
                // visible here).
                pulled
            }
            IterState::DictValuesCursor(d, cur) => {
                // gh #196: same protocol as the DictCursor arm, over the
                // entry VALUE column (next_value — the byte-identical
                // validation block twin). Sticky rejection parks through
                // the same dict_error Cell; exhaustion disarms.
                match d.next_value(cur) {
                    Ok(v) => v,
                    Err(_) => {
                        self.dict_error.set(true);
                        None
                    }
                }
            }
            IterState::DictItemsCursor(d, cur, reused) => {
                // gh #359 FI1: the PAIR column (next_pair — same
                // byte-identical validation block). The yielded element is
                // a Value::Tuple([k, v]); the iterator parks the handle and
                // REUSES it in place on the next pull whenever the consumer
                // dropped it (Arc uniquely owned — CPython's di_pair-slot
                // posture), else mints a fresh tuple (consumer still holds
                // it — list(d.items()) keeps every old tuple, so each
                // element must be a distinct object). Sticky rejection and
                // disarm ride the same dict_error Cell.
                match d.next_pair(cur) {
                    Ok(Some((k, v))) => {
                        // Reuse attempt in an inner scope so the &mut
                        // borrow of `reused` ends before the return.
                        let reused_out = {
                            match reused.as_mut() {
                                Some(Value::Tuple(t)) => {
                                    match std::sync::Arc::get_mut(t) {
                                        Some(slots) if slots.0.len() == 2 => {
                                            slots.0[0] = k.clone();
                                            slots.0[1] = v.clone();
                                            // CPython INCREFs di_pair and
                                            // hands the SAME object out —
                                            // park-and-clone; the slot
                                            // stays ours for next pull.
                                            Some(reused.clone())
                                        }
                                        _ => None,
                                    }
                                }
                                _ => None,
                            }
                        };
                        if let Some(v) = reused_out {
                            return v;
                        }
                        let t = Value::Tuple(std::sync::Arc::new(ap_obj::value::Tuple(vec![k, v])));
                        *reused = Some(t.clone());
                        Some(t)
                    }
                    Ok(None) => None,
                    Err(_) => {
                        self.dict_error.set(true);
                        None
                    }
                }
            }
            // M05: lazy str char iteration — decode exactly one char per pull
            // (byte-offset cursor; the WTF-8/surrogate domain is the raw str,
            // and Rust's char_indices-style decode matches the old
            // `s.as_str().chars()` snapshot exactly in order and content).
            IterState::StrChars(s, cur) => {
                // B2/F1 step 11: decode one CODE POINT per pull over the
                // WTF-8 bytes (a lone surrogate sequence is 3 bytes and
                // yields one D800..DFFF element, never U+FFFD).
                let b = s.as_bytes();
                if *cur >= b.len() {
                    None
                } else {
                    let (cp, n) =
                        ap_obj::wtf8::decode_at(b, *cur).unwrap_or((0xFFFD, b.len() - *cur));
                    *cur += n;
                    Some(Value::Str(match char::from_u32(cp) {
                        // Ordinary code point: the pre-B2/F1 construction
                        // (byte-identical repr for every non-surrogate str).
                        Some(c) => PyString::new(c.to_string()),
                        // Lone surrogate: store it back as WTF-8.
                        None => PyString::from_code_points([cp]),
                    }))
                }
            }
            // M05: lazy bytes iteration — one Smi per byte per pull.
            IterState::BytesCursor(b, cur) => {
                if *cur < b.len() {
                    let v = Value::Int(Int::Smi(b[*cur] as i64));
                    *cur += 1;
                    Some(v)
                } else {
                    None
                }
            }
            // M05: set cursor — snapshot the elements ONCE at the first pull
            // (not at iter() time; an immediately-abandoned iterator never
            // pays the snapshot). Order matches the old eager
            // `s.iter().collect()` exactly (same elements_snapshot source).
            //
            // issue #169 (RT-10) DOCUMENTED snapshot point: because the
            // snapshot is lazy, `it = iter(s); s.add(x); list(it)` INCLUDES
            // x — CPython instead raises `RuntimeError: Set changed size
            // during iteration` at the pull that observes the mutation.
            // Both the pre-M05 eager shape and this lazy one diverge (the
            // eager one silently EXCLUDED post-iter() adds; this one
            // silently includes them) — only the divergence window moved.
            // Raising the RuntimeError needs the pull to carry an error,
            // which `next() -> Option<Value>` cannot; the error-capable
            // pull path is pull_iter_inner (interp.rs) and the duplicated
            // fast arms live in bytecode_interp.rs — both outside the
            // #169 fix lane. Follow-up: thread an Err through the table-pull
            // path and compare `s.len()` vs `elems.len()` per pull (both
            // O(1)) there AND in the two bytecode_interp.rs SetCursor arms.
            IterState::SetCursor(s, elems, cur) => {
                if elems.is_none() {
                    *elems = Some(s.iter().collect());
                }
                let items = elems.as_ref().unwrap();
                if *cur < items.len() {
                    let v = items[*cur].clone();
                    *cur += 1;
                    Some(v)
                } else {
                    None
                }
            }
            IterState::Generator(id) => {
                // T2 root fix: resume through the interpreter. Collectors
                // (list.extend, tuple, set, sorted, dict.update, snapshot)
                // all pull via this method; returning None silently dropped
                // every generator-driven drain (pytest collected 0 items).
                match crate::builtins_modules::current_interp() {
                    Some(ic) => match crate::interp::gen_pull_public(&ic, *id) {
                        Ok(Some(v)) => Some(v),
                        Ok(None) => None,
                        Err(f) => {
                            // W112: do NOT swallow body errors as
                            // exhaustion - log the class so the failing
                            // attr read is visible; the error surfaces
                            // via pending staging on the next explicit
                            // pull of this generator.
                            if let crate::Flow::Raise(e) = &f {
                                if ap_obj::debug_flags::debug_flag(
                                    ap_obj::debug_flags::ApxFlag::GenDebug,
                                ) {
                                    let msg = e
                                        .args
                                        .first()
                                        .map(|v| {
                                            crate::builtins::py_str_of(v)
                                                .map(|s| s.as_str().to_string())
                                                .unwrap_or_default()
                                        })
                                        .unwrap_or_default();
                                    eprintln!(
                                        "[ITER-GEN-ERR] id={} class={} msg={}",
                                        id, e.class, msg
                                    );
                                }
                            }
                            crate::interp::set_pending_generator_error_for(*id, f);
                            None
                        }
                    },
                    None => None,
                }
            }
            IterState::Enumerate { .. } | IterState::Zip(_) => {
                // These resume through the interpreter (they need frame
                // access); handled in interp.rs, never via this method.
                None
            }
            IterState::Native(n) => {
                let pulled = n.next();
                // gh #658 it22: a Batched strict state that detected an
                // incomplete tail latched strict_err — mirror the parked
                // raise onto this handle (the pull sites convert it at the
                // None boundary). Sticky: every later pull answers None and
                // the flag stays until taken.
                if pulled.is_none() {
                    if let crate::builtins_modules::NativeIterState::Batched {
                        strict_err, ..
                    } = &**n
                    {
                        if *strict_err && self.pending_err.borrow().is_none() {
                            *self.pending_err.borrow_mut() = Some((
                                "ValueError".to_string(),
                                "batched(): incomplete batch".to_string(),
                            ));
                            self.dict_error.set(false);
                        }
                    }
                }
                pulled
            }
            // 02.08f (s020): CallFn needs interp access — pull_iter's
            // special-case handles it before this method is consulted.
            IterState::CallFn { .. } => None,
            // gh #222: same interp-access rule as CallFn — the pull goes
            // through pull_iter's UserNext special-case (obj.__next__ per
            // step). Answering None here would read as premature exhaustion
            // if any list()/drain path skips pull_iter.
            IterState::UserNext { .. } => None,
        };
        if out.is_none() && !self.dict_error.get() {
            // Fence-perf fix 2026-11-06: exhausted iterator — detach own
            // table entry NOW. The table holds a STRONG handle, so the F5
            // Drop hook can never fire for table-inserted iterators; a
            // native drain (list()/collect()/extend — no pull_iter on the
            // path) left the entry pinned forever (~400B/call on the
            // ast.walk eager-sink path: 1.6GB at the fence's 1000
            // iterations). Removing at exhaustion is safe: a later pull on
            // an exhausted iterator is None either way; pulls for def-gens
            // route through gen_pull (generator registry), not this table.
            //
            // D1: NOT on a dict-cursor rejection — the poisoned iterator
            // is still live in CPython (di_used = -1; later next()s keep
            // raising), so its table entry must survive.
            //
            // gh #255: ALSO record the id in interp's EXHAUSTED set so the
            // missing-id guard in pull_iter_inner can tell this
            // exhausted-and-pruned id (later pull = CPython StopIteration,
            // delivered via a fresh empty Seq) from an alias-class
            // pruned-while-live id (loud SystemError). Same exhaustion
            // fence as interp.rs's 02.04 arm — one marker per id, ids
            // monotonic.
            if let Some(id) = self.table_id.get() {
                // Defer via DEAD_ITER_IDS (inline removal here can race the
                // caller's interp.iterators borrow). The next iterable_of /
                // pull_iter prune removes the entry.
                crate::interp::note_exhausted_iter_id(id);
                crate::iter::queue_dead_iter_id(id);
            }
        }
        out
    }
}

/// Create a list from any iterable (list(iterable) builtin path).
pub fn to_list(it: &Gc<PyIterator>) -> Result<Gc<PyList>, Flow> {
    let mut out = Vec::new();
    while let Some(v) = it.next() {
        out.push(v);
    }
    Ok(PyList::from_vec(out))
}

/// Length of a sized iterable for len(range(n)) etc.
///
/// CPython semantics (Objects/rangeobject.c `range_length`): when the
/// (stop - start) span does not fit in a C ssize_t the length saturates —
/// `len(range(...))` raises `OverflowError: Python int too large to convert
/// to C ssize_t` rather than wrapping. The caller (builtins len) turns the
/// `None` into that OverflowError.
///
/// Returns `None` for the two CPython overflow shapes:
///   * the span `|stop - start|` exceeds `i64` (e.g. `range(0, 2**63, 2**62)`
///     — the naive `(stop - start)` add overflows in release / panics in
///     debug, which was defect A1), and
///   * the computed length itself exceeds `i64` (e.g.
///     `range(2**63, 0, -1)`).
pub fn range_len(start: i64, stop: i64, step: i64) -> Option<i64> {
    if step == 0 {
        return Some(0);
    }
    let step_abs = match step.checked_abs() {
        Some(v) => v,
        // step == i64::MIN: |step| does not fit; the count is astronomically
        // large (or zero) either way -> CPython reports OverflowError.
        None => return None,
    };
    let span = if step > 0 {
        (stop as i128) - (start as i128)
    } else {
        (start as i128) - (stop as i128)
    };
    let span = span.max(0);
    // ceil(span / |step|) computed in i128 so the intermediate +|step|-1 and
    // the division cannot overflow.
    let len = (span + step_abs as i128 - 1) / step_abs as i128;
    if len > i64::MAX as i128 {
        None
    } else {
        Some(len as i64)
    }
}

/// tuple(...) / sorted(...) collectors.
///
/// issue #141 (RT-05) NOTE: this infallible signature is the defect's root
/// shape — ~30 eager callers (builtins.rs list/tuple/sorted/sum,
/// methods.rs, gcsupport.rs, interp.rs, builtins_modules.rs) live in files
/// this fix-wave lane does not own and cannot propagate a Flow today. The
/// corrected, fallible drain is `collect_result` below; `collect` keeps the
/// old partial-result behavior for those callers so no existing gate shifts,
/// but no LONGER swallows silently: the dropped producer error is reported
/// (APX_GEN_DEBUG gated, same discipline as the W112 generator-arm logging in
/// `next()`). Migration of eager builtin callers to `collect_result` is the
/// #141 follow-up.
pub fn collect(it: &Gc<PyIterator>) -> Vec<Value> {
    match drain(it) {
        DrainOutcome::Done(items) => items,
        DrainOutcome::Failed(partial, f) => {
            // Producer raised mid-drain. Legacy callers cannot propagate;
            // surface it loudly under the debug flag instead of dropping it
            // without a trace, then hand back the pre-raise partial exactly
            // as the pre-fix code did (no behavior shift for passing pins).
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GenDebug) {
                let cls = match &f {
                    Flow::Raise(e) => e.class.clone(),
                    _ => "Flow".to_string(),
                };
                eprintln!("[ITER-COLLECT-ERR] dropped producer error class={cls}");
            }
            partial
        }
    }
}

/// outcome of an internal drain: exhausted (with the full Vec) or raised
/// (with the pre-raise partial + the Flow).
enum DrainOutcome {
    Done(Vec<Value>),
    Failed(Vec<Value>, Flow),
}

fn drain(it: &Gc<PyIterator>) -> DrainOutcome {
    let mut out = Vec::new();
    // 02.08f (s020): CallFn needs interp access (pull_iter special-case);
    // pull eagerly here so zip()/list() over an iter(callable, sent) works.
    // gh #311: UserNext (user __iter__-returns-self objects — shlex.shlex,
    // email.feedparser.BufferedSubFile) is the same interp-access class:
    // the inline iterator carries NO table id, so list(lex) answered [] via
    // the premature-exhaustion arm. Pull obj.__next__ per step here.
    let (state_kind, gen_fiber) = {
        let s = it.state.lock().unwrap_or_else(|p| p.into_inner());
        if matches!(&*s, IterState::CallFn { .. }) {
            (1, None)
        } else if matches!(&*s, IterState::UserNext { .. }) {
            (2, None)
        } else if let IterState::Generator(id) = &*s {
            (0, Some(*id))
        } else {
            (0, None)
        }
    };
    if state_kind == 1 {
        let interp = crate::interp::current_interp_for_bindings_pub();
        let id = it.table_id.get();
        if let Some(id) = id {
            loop {
                match crate::interp::pull_iter_pub(&interp, id) {
                    Ok(Some(v)) => out.push(v),
                    // Sentinel/StopIteration exhaustion — clean end.
                    Ok(None) => break,
                    // #141: the callable raised a non-StopIteration error.
                    // Report it upward instead of silently truncating. Do
                    // NOT mark the CallFn state done: CPython's two-arg
                    // iterator re-invokes the callable on a later next().
                    Err(f) => return DrainOutcome::Failed(out, f),
                }
            }
            return DrainOutcome::Done(out);
        }
    } else if state_kind == 2 {
        let obj = {
            let s = it.state.lock().unwrap_or_else(|p| p.into_inner());
            match &*s {
                IterState::UserNext { obj } => obj.clone(),
                _ => unreachable!("state_kind == 2"),
            }
        };
        let interp = crate::interp::current_interp_for_bindings_pub();
        let next_fn = match crate::classes::special_lookup(&interp, &obj, "__next__") {
            Some((f, _)) => f,
            // Object lost __next__: CPython treats iterator-without-__next__
            // as exhausted-at-first-pull (same posture as pull_iter_inner).
            None => return DrainOutcome::Done(out),
        };
        loop {
            match crate::interp::call_value_pub(&interp, &next_fn, std::slice::from_ref(&obj), &[])
            {
                Ok(v) => out.push(v),
                Err(Flow::Raise(e)) if e.class == "StopIteration" => break,
                Err(f) => return DrainOutcome::Failed(out, f),
            }
        }
        return DrainOutcome::Done(out);
    }
    while let Some(v) = it.next() {
        out.push(v);
    }
    // gh #658 it22: a parked iterator-level raise (batched strict=True's
    // `ValueError: batched(): incomplete batch`) is NOT clean exhaustion —
    // convert at the same boundary the pull sites do.
    if let Some((cls, msg)) = it.take_pending_err() {
        return DrainOutcome::Failed(
            out,
            Flow::Raise(crate::exc_hier::ExceptionValue::msg(&cls, &msg)),
        );
    }
    // gh #459 (root cause 2): a generator-body raise stages a pending Flow
    // (next_slow's Generator arm returns None and parks it, W112). For
    // collectors this is NOT clean exhaustion — CPython propagates the body
    // exception out of tuple(gen)/set(gen)/... The old silent truncation is
    // what turned pydantic's _resolve_forward_ref AttributeError into the
    // bogus "Expected two type arguments ... got 1" (len-1 collapsed tuple).
    if let Some(id) = gen_fiber {
        if let Some(f) = crate::interp::take_pending_generator_error_for_pub(id) {
            return DrainOutcome::Failed(out, f);
        }
    }
    DrainOutcome::Done(out)
}

/// issue #141 (RT-05): fallible drain — a producer's `Err(Flow)` (e.g. a
/// callable raised inside `iter(callable, sentinel)`) PROPAGATES instead of
/// silently truncating. Exhaustion (Ok(None) — sentinel seen or a
/// StopIteration from the callable) ends the drain as `Ok`. CPython parity:
/// `list(iter(f, 0))` with a raising f surfaces the exception and discards
/// the partial list.
pub fn collect_result(it: &Gc<PyIterator>) -> Result<Vec<Value>, Flow> {
    match drain(it) {
        DrainOutcome::Done(items) => Ok(items),
        DrainOutcome::Failed(_partial, f) => Err(f),
    }
}

/// StopIteration singleton error (bare, no args).
pub fn stop_iteration() -> Flow {
    Flow::Raise(ExceptionValue::new("StopIteration", vec![]))
}

/// Unused-warning shield for Tuple import in future extensions.
#[allow(dead_code)]
fn _t(_: Gc<Tuple>) {}
