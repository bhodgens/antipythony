//! Issue #173: worker-collected GC passes must not permanently drop
//! `__del__` finalizers / weakref callbacks.
//!
//! After the 02.09b no-GIL flip ANY thread can run a collect. The
//! weakbridge (the ap-gc -> ap-run seam for `__del__` dispatch and
//! weakref-callback firing) is thread_local and ONLY the interpreter
//! thread installs it (ap-run gcsupport::install). Before the fix, a
//! worker-thread collect fired the finalizer seams as silent no-ops WHILE
//! still dropping the registry row and marking FINALIZED_ADDRS — the
//! object is then never revisited, so its `__del__`/callback is lost
//! PERMANENTLY. CPython always fires them.
//!
//! Fix shape (b): bridge-less passes DEFER the Python-observable teardown
//! rows — a dying row with an unfired `__del__`, or the target of a live
//! callback-bearing weakref — instead of sweeping them: they stay
//! registered, are excluded from GARBAGE_NOW (no premature dead-flip), and
//! the bridge owner's NEXT pass fires them exactly once in the same pass
//! (the gc001-gc008 / GARBAGE_NOW ordering contract is preserved on the
//! owner thread). Plain garbage still sweeps on any thread.
//!
//! These tests are DETERMINISTIC: they exercise the exact mechanism with
//! direct collector calls — a spawned OS thread has NO bridge installed
//! (asserted via `bridge_installed()`), so its `collect()` is by
//! construction the "worker wins the pass" case. No timing races, no
//! sleep loops. libtest threads each own their thread_local bridge slot,
//! so the main test thread's `set_bridge` never leaks into the worker.
//!
//! RED (pre-fix) mapping:
//! - `worker_pass_defers_del_row_until_bridge_owner_collects`: pre-fix the
//!   worker pass sweeps the `__del__` row (reclaimed == 1) and the owner's
//!   later collect finds nothing to fire (DEL_FIRED stays 0 — the row is
//!   gone and FINALIZED_ADDRS poisoned the address). Both the
//!   `worker_reclaimed == 0` and the final `DEL_FIRED == 1` assertions
//!   fail pre-fix.
//! - `worker_pass_preserves_weakref_callback_contract`: pre-fix the worker
//!   pass flips the ref dead (GARBAGE_NOW) without any fire seam running,
//!   so the "still alive after the worker pass" assertion fails; the
//!   same-pass flip+fire contract is then broken for the owner pass.
//! - `worker_ladder_passes_never_lose_del_markers`: the auto-ladder shape
//!   of the bug (20 instances, then worker-run ladder passes): pre-fix the
//!   first worker pass sweeps + finalize-marks all 20 through the empty
//!   bridge, so the owner's final collect reclaims 0 and fires 0 markers.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ap_gc::{
    bridge_installed, collect, flush_test, gc_register, get_objects, reset_for_test, set_bridge,
    set_threshold, weakref_add, weakref_is_dead, weakref_take_dead, WeakEntry,
};
use ap_obj::classes::{TypeFlags, TypeObject};
use ap_obj::dict::PyDict;
use ap_obj::value::{PyList, PyString, Value};
use ap_obj::{ObjKind, PyObject};

// Bridge seams must be plain `fn` pointers, so the fire counters are
// process static (the worker never sees a bridge installed at all — that
// is the whole point of the bug and of these tests).
static DEL_FIRED: AtomicUsize = AtomicUsize::new(0);
static FIRE_SEAM_CALLS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Keeps TypeObject payloads alive so instance type_ref upgrades
    /// work (gc_invariants' STICKY_TYPES pattern). Instances are built on
    /// the MAIN test thread only — `Arc<TypeObject>` is !Sync (RefCell
    /// interiors, see ap-run send_value.rs's doc), so a cross-thread pin
    /// would need the SendValue mutex discipline; the tests do not need
    /// worker-side finalizer *creation*, only worker-side *collection*,
    /// which touches the process-global registry, not this TLS.
    static STICKY_TYPES: RefCell<Vec<Arc<TypeObject>>> = const { RefCell::new(Vec::new()) };
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn sys_modules() -> Vec<Value> {
    Vec::new()
}
fn frame_values() -> Vec<Value> {
    Vec::new()
}
fn call_del(_v: &Value) {
    DEL_FIRED.fetch_add(1, Ordering::SeqCst);
}
fn call_callback(_cb: &Value, _args: &[Value]) -> Result<Value, String> {
    Ok(Value::None)
}
fn fire_weakrefs() {
    FIRE_SEAM_CALLS.fetch_add(1, Ordering::SeqCst);
}

/// The ap-run interpreter thread installs the bridge at entry
/// (gcsupport::install); the tests model that on the main test thread.
/// Threshold 0 => the registration ladder stays silent unless a test
/// explicitly raises it (the churn test's auto-collect shape).
///
/// 02.09b: the collector state is PROCESS-global, so these tests must run
/// ONE AT A TIME against the shared registry (same serialization contract
/// as gc_invariants.rs — never a weakening).
fn install_main_bridge() -> std::sync::MutexGuard<'static, ()> {
    static TEST_SER: Mutex<()> = Mutex::new(());
    let guard = match TEST_SER.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    ap_obj::gc_gate::set_hook(ap_gc::gc_register);
    set_bridge(
        sys_modules,
        frame_values,
        call_del,
        call_callback,
        fire_weakrefs,
    );
    reset_for_test();
    set_threshold(0, 10, 10);
    DEL_FIRED.store(0, Ordering::SeqCst);
    FIRE_SEAM_CALLS.store(0, Ordering::SeqCst);
    guard
}

fn addr_of(v: &Value) -> usize {
    match v {
        Value::List(l) => Arc::as_ptr(l) as *const u8 as usize,
        // PyDict::new self-registers via the gc_gate hook (Value::Dict
        // row), and make_del_instance builds a cls_dict — get_objects()
        // can hand us that row. gc_invariants.rs carries the same arm.
        Value::Dict(d) => Arc::as_ptr(d) as *const u8 as usize,
        Value::Obj(o) => Arc::as_ptr(o) as *const u8 as usize,
        _ => panic!("not a tracked arm"),
    }
}

fn tracked_contains(addr: usize) -> bool {
    get_objects().iter().any(|v| addr_of(v) == addr)
}

/// A UserInstance whose class carries `__del__` (the has_del() predicate in
/// gcmod.rs: ObjKind::UserInstance + type_ref upgrade + MRO lookup) — the
/// same construction gc_invariants.rs uses.
fn make_del_instance(name: &str) -> Value {
    let cls_dict = PyDict::new();
    let del_fn = PyObject::new(ObjKind::BuiltinFn, "__del__");
    cls_dict
        .set(Value::Str(PyString::new("__del__")), Value::Obj(del_fn))
        .expect("cls dict set");
    let to = TypeObject::create(
        name.to_string(),
        name.to_string(),
        vec![],
        cls_dict,
        TypeFlags::default(),
        None,
    )
    .expect("type create");
    STICKY_TYPES.with(|s| s.borrow_mut().push(to.clone()));
    let inst = PyObject::new(ObjKind::UserInstance, name);
    *inst.type_ref.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::downgrade(&to));
    Value::Obj(inst)
}

// ---------------------------------------------------------------------------
// 1. __del__ row: worker pass defers, bridge-owner pass fires exactly once
// ---------------------------------------------------------------------------

#[test]
fn worker_pass_defers_del_row_until_bridge_owner_collects() {
    let _ser = install_main_bridge();
    assert!(bridge_installed(), "the owner thread has the bridge");

    let inst = make_del_instance("Drop173");
    let addr = addr_of(&inst);
    gc_register(&inst);
    flush_test(); // ledger -> registry (owner-thread flush)
    drop(inst); // registry clone is now the only holder: dying row

    // The worker thread: NO bridge installed — collect here pre-fix would
    // silently no-op the finalizer while sweeping the row (the bug).
    let worker = std::thread::spawn(|| {
        assert!(
            !bridge_installed(),
            "a fresh OS thread must not own the bridge (the #173 precondition)"
        );
        ap_gc::collect()
    });
    let worker_reclaimed = worker.join().unwrap();
    assert_eq!(
        worker_reclaimed, 0,
        "issue #173: the bridge-less pass must NOT sweep the __del__ row"
    );
    assert_eq!(
        DEL_FIRED.load(Ordering::SeqCst),
        0,
        "no fire through the missing bridge (and no silent skip-and-lose either)"
    );
    assert!(
        tracked_contains(addr),
        "the deferred row must STAY registered for the owner's pass"
    );

    // The bridge owner's next pass: fire exactly once, then reclaim.
    let reclaimed = collect();
    assert!(reclaimed >= 1, "the owner pass reclaims the deferred row");
    assert_eq!(
        DEL_FIRED.load(Ordering::SeqCst),
        1,
        "CPython-fires-every-time: the deferred __del__ lands exactly once"
    );
    assert!(!tracked_contains(addr), "and the row is swept that pass");

    // C-21 once-only: a further pass never re-fires.
    collect();
    assert_eq!(DEL_FIRED.load(Ordering::SeqCst), 1);
}

// ---------------------------------------------------------------------------
// 2. Weakref callback: same-pass flip+fire contract survives a worker pass
// ---------------------------------------------------------------------------

#[test]
fn worker_pass_preserves_weakref_callback_contract() {
    let _ser = install_main_bridge();

    // A plain (non-__del__) dying target carrying a LIVE callback ref: the
    // only #173-deferrable weakref surface (the fire/notification seam is
    // thread_local to the bridge owner).
    let target = Value::List(PyList::new());
    let addr = addr_of(&target);
    gc_register(&target);
    flush_test();
    weakref_add(WeakEntry {
        target: addr,
        token: Value::Int(ap_obj::Int::from_i64(0)),
        callback: Some(Value::Str(PyString::new("cb"))),
        dead: false,
        fired: false,
        seq: 0,
    });
    drop(target);

    let before_fire = FIRE_SEAM_CALLS.load(Ordering::SeqCst);
    let worker = std::thread::spawn(|| ap_gc::collect());
    let worker_reclaimed = worker.join().unwrap();
    assert_eq!(
        worker_reclaimed, 0,
        "issue #173: the callback-bearing target is deferred, not swept, \
         on a bridge-less pass"
    );
    assert_eq!(
        FIRE_SEAM_CALLS.load(Ordering::SeqCst),
        before_fire,
        "no fire seam can run on the bridge-less thread"
    );
    assert_eq!(
        weakref_is_dead(addr, 0),
        Some(false),
        "the dead-flip must NOT land without the fire (GARBAGE_NOW \
         same-pass contract; pre-fix the worker pass flipped it dead here)"
    );
    assert!(
        weakref_take_dead().is_empty(),
        "no notification offered by the deferred pass"
    );

    // Owner pass: flip dead AND deliver the notification in the SAME pass.
    let reclaimed = collect();
    assert!(reclaimed >= 1);
    assert_eq!(
        FIRE_SEAM_CALLS.load(Ordering::SeqCst),
        before_fire + 1,
        "the owner pass notifies ap-run's fire seam"
    );
    assert_eq!(weakref_is_dead(addr, 0), Some(true));
    let dead = weakref_take_dead();
    assert_eq!(dead.len(), 1, "callback offered exactly once");
    assert_eq!(dead[0].0, addr);
    assert!(
        weakref_take_dead().is_empty(),
        "take-once semantics (fired flag) preserved across the deferral"
    );
}

// ---------------------------------------------------------------------------
// 3. The auto-ladder shape: worker passes never swallow markers
// ---------------------------------------------------------------------------

#[test]
fn worker_ladder_passes_never_lose_del_markers() {
    // Reproduces the issue title's mechanism end to end WITHOUT timing
    // races: 20 `__del__` instances are registered + dropped (main thread,
    // ladder silent); the WORKER thread then churns allocations with
    // t0=1 so EVERY registration flush runs the auto-collect ladder on the
    // bridge-less thread — by construction a run of "worker wins the pass"
    // young collections over a heap full of unfired finalizer rows.
    // Pre-fix: the first worker gen-0 pass sweeps + finalize-marks all 20
    // rows through the empty bridge; the owner's final collect finds an
    // empty heap (0 markers fire — the permanent loss). Post-fix: every
    // worker pass defers them and the owner's pass fires all 20 exactly
    // once.
    let _ser = install_main_bridge();

    for i in 0..20 {
        let inst = make_del_instance(&format!("Churn{i}"));
        gc_register(&inst);
        flush_test(); // t0 == 0: silent flush, no ladder on the owner thread
        drop(inst);
    }

    // t0=1: every worker flush fires collect_gen(0); the cascade levels
    // (t1/t2) stay far out of reach so only young passes run.
    set_threshold(1, 1000, 1000);
    let worker = std::thread::spawn(|| {
        assert!(!bridge_installed(), "the churning worker has no bridge");
        for _ in 0..5 {
            let l = Value::List(PyList::new());
            gc_register(&l);
            flush_test(); // flush -> ladder -> collect_gen(0) ON THIS THREAD
            drop(l);
        }
    });
    worker.join().unwrap();

    // The worker passes may have fired NOTHING (correct: no bridge) — the
    // markers must all still be pending, not lost.
    assert_eq!(
        DEL_FIRED.load(Ordering::SeqCst),
        0,
        "the bridge-less ladder passes must not claim to have fired"
    );

    // The bridge owner's full pass delivers every marker, exactly once.
    set_threshold(0, 10, 10); // ladder silent during the assertion passes
    let reclaimed = collect();
    assert!(
        reclaimed >= 20,
        "all 20 deferred instances are reclaimed by the owner pass, got {reclaimed}"
    );
    assert_eq!(
        DEL_FIRED.load(Ordering::SeqCst),
        20,
        "CPython-fires-every-time: no __del__ marker survives a worker pass un-fired"
    );
    collect();
    assert_eq!(
        DEL_FIRED.load(Ordering::SeqCst),
        20,
        "once-only (C-21) holds across the deferral + owner-pass fire"
    );
}
