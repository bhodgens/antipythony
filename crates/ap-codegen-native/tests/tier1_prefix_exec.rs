//! Execution-level pins for the boxed-prefix fast-path entry lever
//! (plans/primitive-perf/NEXT-TIER1-LOOPBODY.md, "THE FILED NEXT LEVER").
//!
//! The structural pins (tier1_loopbody_region.rs) prove the bench shapes
//! are REGION-ELIGIBLE; this suite proves the prefixed fast path actually
//! EXECUTES and produces the twin-exact result:
//!
//! 1. exec-run pin: a bench-shaped For-dict loop compiled with
//!    compile_tier1 + run through tierup::call_fast returns the SAME
//!    result as the twin, with TIER1_FAST_EXECS advancing (the fast path
//!    really executed — the attribution counter the bench pins rely on).
//! 2. str-key side-exit: a dict[str, int] loop (non-smi yields) must
//!    complete with the twin-exact count — the typed IterNext sentinel
//!    path hands the body to the twin per-iteration, never mis-counting.
//! 3. consumed-iterator pin (the CONTINUATION tail): a loop over a
//!    generator whose mid-loop guard fails (a str key after >1 smi keys)
//!    must yield each element EXACTLY ONCE — a restart would duplicate.
//! 4. exhaustion pin: the loop must terminate via the ITER_EXH edge with
//!    the exact iteration count.
//!
//! The host seams (ITER_NEXT_FN, DICT_GET_*, SUBSCRIPT_GET_FN) are wired
//! minimally in-process: this suite owns its host bodies (no ap-run
//! dependency — ap-codegen-native cannot depend on ap-run), mirroring the
//! osr_entry_tests.rs / tierup_tests.rs convention.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::set_region_snapshots;
use ap_codegen_native::runtime as rt;
use ap_codegen_native::tierup::call_fast;
use ap_ir::expr::{Arg, BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::value::Value;
use ap_obj::PyException;

// ---------------------------------------------------------------------------
// Host seam wiring (in-process, per-test — the ap-run-free mirror)
// ---------------------------------------------------------------------------

type StepFn = fn(&Value) -> Result<Option<Value>, String>;

fn set_iter_next(f: Option<StepFn>) {
    ap_codegen_native::runtime::set_iter_next_fn(f);
}

static mut PENDING_EXC_SINK: Option<PyException> = None;

/// The host seams are PROCESS-GLOBAL fn pointers — parallel test threads
/// would race install/teardown. Serialize every seam-using test.
static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn take_pending() -> Option<PyException> {
    // The ExecCtx owns pending_exc; the call_fast contract surfaces it as
    // Err. Nothing process-global to read here — this helper exists only
    // to keep the older sink pattern off the hot path.
    None
}

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

/// A list iterator over a fixed Value payload (mirrors ap-run's host
/// iterator surface minimally: Vec<Value> + index stored via closure).
struct ListIterState {
    items: Vec<Value>,
    idx: usize,
    log: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
}

thread_local! {
    static ITER_STATES: std::cell::RefCell<Vec<std::rc::Rc<std::cell::RefCell<ListIterState>>>> =
        std::cell::RefCell::new(Vec::new());
}

/// Install a stepper that walks `items`, logging every yield to `log`.
fn install_list_stepper(items: Vec<Value>, log: std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
    let state = std::rc::Rc::new(std::cell::RefCell::new(ListIterState {
        items,
        idx: 0,
        log: log.clone(),
    }));
    ITER_STATES.with(|s| s.borrow_mut().push(state.clone()));
    // iter(obj): mint a fresh handle (the host iterator table analogue —
    // one mint per IterNew, each walking the shared state list).
    let new_fn: fn(&Value) -> Result<Value, String> = |_o: &Value| {
        Ok(Value::None) // opaque handle; the stepper ignores it (single-iterator tests)
    };
    ap_codegen_native::runtime::set_iter_new_fn(Some(new_fn));
    let stepper: StepFn = move |h: &Value| {
        // The handle is opaque (a host-registered shape); ap-run's real
        // table dispatches on it. For this suite we ignore the handle and
        // use the most recently installed state (single-iterator tests).
        let st = ITER_STATES.with(|s| {
            let v = s.borrow();
            v.last().unwrap().clone()
        });
        let mut st = st.borrow_mut();
        let _ = h;
        if st.idx >= st.items.len() {
            return Ok(None);
        }
        let item = st.items[st.idx].clone();
        st.idx += 1;
        st.log.lock().unwrap().push(item.clone());
        Ok(Some(item))
    };
    set_iter_next(Some(stepper));
}

// ---------------------------------------------------------------------------
// Body builders (the EXACT bench shapes: module-global reads, hit counter)
// ---------------------------------------------------------------------------

fn fn_def(body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "workload".to_string(),
        params: vec![],
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

fn bench_getitem_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            Expr::Name("_KEYS".into()),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(
                            Box::new(Expr::Name("_DICT".into())),
                            Box::new(Expr::Name("k".into())),
                            0,
                        ),
                        Expr::LitNone,
                    ],
                    0,
                ),
                vec![Stmt::AugAssign(
                    Target::Name("hit".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("hit".into()))),
    ]
}

fn bench_iter_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("n".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            Expr::Name("_DICT".into()),
            vec![Stmt::AugAssign(
                Target::Name("n".into()),
                BinOp::Add,
                Expr::LitInt(1),
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("n".into()))),
    ]
}

/// Hot snapshot set matching the bench shapes: LoadGlobal sites mono
/// (the dict receiver records Dict; the keys global records Other),
/// Subscript sites mono (Dict, IntI64).
fn hot_snaps(func: &ap_codegen_native::cfg::Func, dict_globals: bool) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            Some(SiteKind::Subscript) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Dict, TypeTag::IntI64)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: if dict_globals {
                    Some((TypeTag::Dict, TypeTag::Other))
                } else {
                    Some((TypeTag::Other, TypeTag::Other))
                },
            },
        })
        .collect()
}

fn num_slots_of(func: &ap_codegen_native::cfg::Func) -> usize {
    func.num_locals as usize + ap_codegen_native::infer::max_temp(func) as usize + 1
}

fn no_host() -> ap_codegen_native::runtime::HostCallbacks {
    ap_codegen_native::runtime::HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |_c, _s, _n, _d| Err(PyException::new("SystemError", "no host")),
        call: |_c, _s, _cs, _a, _ac, _d| Err(PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(PyException::new("SystemError", "no host")),
    }
}

/// Wire the GENERIC subscript seam (the twin's h_subscript fallback arm
/// — a twin re-run of a Subscript after a fast-path side-exit needs it)
/// over the same dict semantics the typed seam uses.
fn wire_generic_subscript() {
    let f: ap_codegen_native::runtime::HostSubscriptGet = |o: &Value, k: &Value| {
        let Value::Dict(d) = o else {
            return Err("TypeError: not a dict".to_string());
        };
        match d.get(k) {
            Some(v) => Ok(v),
            None => Err("KeyError: key".to_string()),
        }
    };
    ap_codegen_native::runtime::set_host_subscript_get(f);
}

/// Park the module-global values the bench bodies load (via the SAME seam
/// the runtime's h_load_global host callback uses — here a tiny fake that
/// reads a fixed table keyed by name).
thread_local! {
    static GLOBALS: std::cell::RefCell<std::collections::HashMap<String, Value>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn install_globals(g: &[(&str, Value)]) {
    GLOBALS.with(|m| {
        *m.borrow_mut() = g.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    });
}

fn host_with_globals() -> ap_codegen_native::runtime::HostCallbacks {
    ap_codegen_native::runtime::HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            let v = GLOBALS.with(|m| m.borrow().get(&name).cloned());
            match v {
                Some(v) => {
                    ctx.slots[dst as usize] = v;
                    Ok(())
                }
                None => Err(PyException::new(
                    "NameError",
                    &format!("name '{name}' is not defined"),
                )),
            }
        },
        call: |_c, _s, _cs, _a, _ac, _d| Err(PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(PyException::new("SystemError", "no host")),
    }
}

// ---------------------------------------------------------------------------
// Pins
// ---------------------------------------------------------------------------

/// THE bench getitem shape executes the prefixed fast path end-to-end:
/// the result equals the twin's, and the exec counter advanced (the
/// attribution proof the bench verdicts rely on).
#[test]
fn bench_getitem_shape_executes_fastpath() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, true);
    let t1 = compile_tier1(&func, &snaps, 101)
        .expect("tier-1 compile")
        .expect("bench getitem shape must install");
    // The keys: 4 int keys, all present with int values. The dict rides a
    // REAL PyDict (the typed seams match Value::Dict).
    let keys = vec![smi(10), smi(20), smi(30), smi(40)];
    let d = ap_obj::PyDict::new();
    for (i, k) in keys.iter().enumerate() {
        d.set(k.clone(), smi((i as i64 + 1) * 5)).expect("dict set");
    }
    // gh #675 (PERF-R1 ghoist interplay): the hoisted _DICT global rides
    // the epoch probe — wire an epoch fn that always answers a FIXED
    // epoch and pre-arm the ctx's ghoist site to it (the entry chain's
    // probe re-validation then passes, matching a twin execution that
    // resolved _DICT on its first boxed pass).
    static FIXED_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(7);
    fn fixed_epoch(_ctx: &mut rt::ExecCtx) -> Option<u64> {
        Some(FIXED_EPOCH.load(std::sync::atomic::Ordering::SeqCst))
    }
    rt::set_globals_epoch_fn(Some(fixed_epoch));
    install_globals(&[
        ("_KEYS", smi(0)), // placeholder; the stepper owns the items
        ("_DICT", Value::Dict(d)),
    ]);
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    install_list_stepper(keys.clone(), log.clone());
    // Typed Subscript seam: smi-key dict probe (mirrors ap-run's body) +
    // the generic seam (the twin's fallback arm after a side-exit).
    wire_generic_subscript();
    ap_codegen_native::runtime::set_host_dict_get_i64(Some(|v: &Value, key: i64| {
        let Value::Dict(d) = v else {
            return Err("TypeError: not a dict".to_string());
        };
        let k = smi(key);
        match d.get(&k) {
            Some(val) => Ok(val),
            None => Err("KeyError: key".to_string()),
        }
    }));
    ap_codegen_native::runtime::set_host_smirow_probe(Some(std::sync::Arc::new(rt::SmiRowProbe {
        probe: |d, key| ap_obj::dict::smi_row_probe_pub(d, key),
    })));

    let before = rt::tier1_stats_with_execs().3;
    let mut ctx =
        ap_codegen_native::runtime::ExecCtx::new(num_slots_of(&func), host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // gh #675 (PERF-R1 ghoist interplay): warm the ctx exactly like
    // production — ghoist_epochs start EMPTY (the un-armed sentinel), so
    // the twin's first probe fails, the resolve runs the EXACT host chain
    // (writing the hoist slot) and arms the epoch. Pre-arming here would
    // skip the resolve and leave the hoist slot unwritten (the twin's own
    // subscript would then read None — the harness bug this pin
    // documents). After the warm pass the epoch fn still answers the
    // FIXED epoch, so the fast path's entry re-validation passes.
    unsafe { t1.twin.call(&mut ctx) }.expect("twin warm pass must complete");
    // The twin warm pass consumed the list stepper; reset it (the fast
    // pass walks a fresh iterator — the two-loops-one-iterable harness
    // shape tier1_iternext_fused's leaf-03-b fix documents).
    install_list_stepper(keys.clone(), log.clone());
    // SAFETY: t1's fast blob is alive (owned by t1, dropped at scope end
    // after the call) and ctx is exclusively borrowed for the call.
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    r.expect("fast path must complete");
    let after = rt::tier1_stats_with_execs().3;
    assert!(
        after > before,
        "the exec counter must advance — the prefixed fast path did not execute"
    );
    // The result: hit == 4 (every key present with a non-None value).
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(4)) => {}
        other => panic!("bench getitem fast-path result must be 4, got {other:?}"),
    }
    // gh #675 (PERF-R1 ghoist interplay): the fast pass walked its OWN
    // fresh stepper (installed above) — total yields = warm pass (4) +
    // fast pass (4). Each loop consumed its own iterator exactly once
    // (the consumed-iterator invariant — no restart duplicates WITHIN a
    // pass).
    let yielded = log.lock().unwrap().clone();
    assert_eq!(
        yielded.len(),
        8,
        "warm(4) + fast(4) — the fast pass re-started the iterator: {yielded:?}"
    );
    let _ = take_pending;
    set_iter_next(None);
    ap_codegen_native::runtime::set_host_dict_get_i64(None);
}

/// The iter workload shape: pure smi-keyed iteration — the typed IterNext
/// fast path runs every element natively and terminates on exhaustion.
#[test]
fn bench_iter_shape_exhausts_exactly() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_iter_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, true);
    let t1 = compile_tier1(&func, &snaps, 102)
        .expect("tier-1 compile")
        .expect("bench iter shape must install");
    let keys = vec![smi(1), smi(2), smi(3), smi(4), smi(5)];
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    install_list_stepper(keys.clone(), log.clone());
    install_globals(&[("_DICT", smi(0))]);

    let mut ctx =
        ap_codegen_native::runtime::ExecCtx::new(num_slots_of(&func), host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // SAFETY: same contract as above.
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    r.expect("fast path must complete");
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(5)) => {}
        other => panic!("iter fast-path count must be 5, got {other:?}"),
    }
    let yielded = log.lock().unwrap().clone();
    assert_eq!(yielded.len(), 5, "exhaustion must consume exactly 5");
    set_iter_next(None);
}

/// The CONTINUATION pin: a loop whose mid-loop guard fails after >1
/// iterations must NOT re-iterate — each element yielded exactly once,
/// and the final count identical to a pure-twin run.
#[test]
fn midloop_guard_failure_continues_not_restarts() {
    let _guard = SEAM_LOCK.lock().unwrap();
    // Mixed keys: two ints then a str (guard failure shape) then more.
    let keys: Vec<Value> = vec![
        smi(1),
        smi(2),
        Value::Str(ap_obj::PyString::new("str-k")),
        smi(4),
        smi(5),
    ];
    // The dict: int keys -> int values (a str key is a KeyError shape —
    // but the guard side-exits BEFORE the probe: the body block re-runs
    // in the twin, which does the exact boxed subscript).
    let f = fn_def(bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, true);
    let t1 = compile_tier1(&func, &snaps, 103)
        .expect("tier-1 compile")
        .expect("shape must install");

    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    install_list_stepper(keys.clone(), log.clone());
    let mut table: std::collections::HashMap<i64, Value> = std::collections::HashMap::new();
    table.insert(1, smi(10));
    table.insert(2, smi(20));
    table.insert(4, smi(40));
    table.insert(5, smi(50));
    // The dict the body reads mirrors the differential probe: the str key
    // IS PRESENT (the probe's guard side-exit is a VALUE-shape exit, not
    // a miss). The twin's exact boxed probe handles it.
    let d = ap_obj::PyDict::new();
    for (k, v) in &table {
        d.set(smi(*k), v.clone()).expect("dict set");
    }
    d.set(Value::Str(ap_obj::PyString::new("str-k")), smi(50))
        .expect("dict set str key");
    ap_codegen_native::runtime::set_host_dict_get_i64(Some(|v: &Value, key: i64| {
        let Value::Dict(d) = v else {
            return Err("TypeError: not a dict".to_string());
        };
        let k = smi(key);
        match d.get(&k) {
            Some(val) => Ok(val),
            None => Err("KeyError: key".to_string()),
        }
    }));
    wire_generic_subscript();
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d))]);

    let mut ctx =
        ap_codegen_native::runtime::ExecCtx::new(num_slots_of(&func), host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // SAFETY: same contract as above.
    let outcome = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    // THE PIN: 5 yields total, each element once. Iterations 1-2 run the
    // typed fast path; the str key sentinels the per-load smi guard →
    // twin CONTINUATION at the body block (never a restart — a restart
    // would duplicate the smi yields); the twin finishes the loop boxed.
    let yielded = log.lock().unwrap().clone();
    outcome.expect("the loop must complete (str key present in the dict)");
    assert_eq!(
        yielded.len(),
        5,
        "guard failure mid-loop MUST continue, not restart — yields: {yielded:?}"
    );
    // hit counts every key (all present, all non-None).
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(5)) => {}
        other => panic!("hit must be 5 with all keys present, got {other:?}"),
    }
    set_iter_next(None);
    ap_codegen_native::runtime::set_host_dict_get_i64(None);
}

/// Str-key dict (ALL yields non-smi): every iteration continues in the
/// twin at the body block; the final count must equal the twin's.
#[test]
fn str_key_loop_counts_exactly_via_twin_continuation() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_iter_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, true);
    let t1 = compile_tier1(&func, &snaps, 104)
        .expect("tier-1 compile")
        .expect("shape must install");
    let keys: Vec<Value> = vec![
        Value::Str(ap_obj::PyString::new("a")),
        Value::Str(ap_obj::PyString::new("b")),
        Value::Str(ap_obj::PyString::new("c")),
    ];
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    install_list_stepper(keys.clone(), log.clone());
    install_globals(&[("_DICT", smi(0))]);

    let mut ctx =
        ap_codegen_native::runtime::ExecCtx::new(num_slots_of(&func), host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // SAFETY: same contract as above.
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    r.expect("str-key loop must complete");
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(3)) => {}
        other => panic!("str-key loop count must be 3, got {other:?}"),
    }
    let yielded = log.lock().unwrap().clone();
    assert_eq!(yielded.len(), 3, "each str key consumed exactly once");
    set_iter_next(None);
}
