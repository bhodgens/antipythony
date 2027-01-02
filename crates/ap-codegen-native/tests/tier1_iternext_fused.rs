//! PC stage-3 gate tests (plans/pc-stage3-region-loop/00T-gate-tests.md),
//! F2: the IterNext typed seam inside a FUSED body.
//!
//! RED state (pre-implementation): the smi-only iterator admission in
//! the fused body does not exist — `block_eligible`'s IterNext arm
//! (region.rs :565-581) only admits the fixed For-head desugar shape via
//! `block_is_for_head`, and the tier-1 install over an ITERATOR-VALUE
//! loop (the seam's dst feeding a dict access) is not wired. These
//! tests COMPILE (existing surfaces only) and fail on the region /
//! execution assertions the implementation leaves will satisfy.
//!
//! Harness shape copied from tests/tier1_loopbody_region.rs and
//! tests/tier1_smirow_probe.rs (self-contained helpers; the e2e suite's
//! helpers are file-private).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind, Tier1Func};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_codegen_native::runtime as rt;
use ap_codegen_native::tierup::call_fast;
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::dict::PyDict;
use ap_obj::value::Value;

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// gh #675 CI follow-up: on the linux CI run the FIRST failing test's
/// panic poisoned SEAM_LOCK and the other four tests died with bare
/// `PoisonError` unwraps — four masked failures, zero diagnostic signal
/// for the one real failure. Every test acquires the lock through this
/// helper: a poisoned lock still yields the guard (the seams themselves
/// are reset per-test by install/unwire pairs, so a predecessor's panic
/// leaves no state a successor reads), and each test's own failure then
/// surfaces on its own terms.
fn lock_seams() -> std::sync::MutexGuard<'static, ()> {
    match SEAM_LOCK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

/// The install-pin reporting helper: drains compile_tier1's decline
/// reason (record_tier1_decline in clif.rs) into the expect message so a
/// linux-only Ok(None) names WHY the plan had no typed regions (every
/// boxed block's disqualifier) instead of panicking with a bare string.
///
/// gh #675 thread-geometry note: on the linux decline run (CI
/// 53291117319) the panic message carried `blocks=11` for a function
/// whose deterministic lowering is NINE blocks, and two tests that call
/// ONLY plan_regions (the finder pin + T2) PASSED in the same 4-way
/// parallel run. The decline evidence therefore reflects a plan built on
/// a DIFFERENT thread than the test body's — the tierup compiler-thread
/// shape — and the thread-local region-snapshot carriage (SUBSCRIPT_
/// SNAPSHOTS, region.rs) is fragile exactly there: compile_tier1
/// publishes + clears it per call on the CALLING thread, and this suite
/// has no dedicated compiler thread. If this suite goes red on linux
/// again with blocks=N != the direct-walk count, suspect cross-test-
/// thread snapshot carriage interference FIRST (the harness has no
/// other platform-dependent input), not the finder logic.
fn expect_install(
    r: Result<Option<ap_codegen_native::clif::Tier1Func>, ap_codegen_native::CodegenError>,
    what: &str,
) -> ap_codegen_native::clif::Tier1Func {
    match r {
        Ok(Some(t1)) => t1,
        Ok(None) => {
            let decline = ap_codegen_native::clif::take_last_tier1_decline()
                .unwrap_or_else(|| "no decline recorded".to_string());
            panic!("{what}: compile_tier1 declined — {decline}");
        }
        Err(e) => panic!("{what}: compile_tier1 error: {e}"),
    }
}

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

thread_local! {
    static ITER_ITEMS: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Leaf 03-b: the pristine stream the refreshing stepper re-seeds
    /// from (the consumer cell is drained per loop; IterNew copies the
    /// base back in — two loops over one list, each with a fresh
    /// iterator, the exact `for k in _KEYS` x2 semantics).
    static ITER_BASE: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn install_list_stepper(items: Vec<Value>) {
    ITER_ITEMS.with(|c| *c.borrow_mut() = items);
    let new_fn: fn(&Value) -> Result<Value, String> = |_o: &Value| Ok(Value::None);
    rt::set_iter_new_fn(Some(new_fn));
    let stepper: fn(&Value) -> Result<Option<Value>, String> = |_h: &Value| {
        ITER_ITEMS.with(|c| {
            let mut items = c.borrow_mut();
            if items.is_empty() {
                return Ok(None);
            }
            Ok(Some(items.remove(0)))
        })
    };
    rt::set_iter_next_fn(Some(stepper));
}

/// Leaf 03-b harness fix: a NON-consuming stepper for the T3 mixed
/// program — two loops in one fn iterate the same stream, so the stepper
/// must reset per IterNew (a real list iterator is per-iter; the OLD
/// one-shot global stepper was the falsified premise: the twin's loop 1
/// exhausted the stream and loop 2 saw nothing, hit==0 for ANY
/// implementation). Resetting per IterNew models `for k in _KEYS` twice
/// over one list exactly (each For mints a fresh iterator).
fn install_refreshing_stepper(items: Vec<Value>) {
    ITER_ITEMS.with(|c| *c.borrow_mut() = items.clone());
    ITER_BASE.with(|c| *c.borrow_mut() = items);
    let new_fn: fn(&Value) -> Result<Value, String> = |_o: &Value| {
        ITER_BASE.with(|base| {
            let snapshot = base.borrow().clone();
            ITER_ITEMS.with(|c| *c.borrow_mut() = snapshot);
        });
        Ok(Value::None)
    };
    rt::set_iter_new_fn(Some(new_fn));
    let stepper: fn(&Value) -> Result<Option<Value>, String> = |_h: &Value| {
        ITER_ITEMS.with(|c| {
            let mut items = c.borrow_mut();
            if items.is_empty() {
                return Ok(None);
            }
            Ok(Some(items.remove(0)))
        })
    };
    rt::set_iter_next_fn(Some(stepper));
}

fn unwire_list_stepper() {
    rt::set_iter_next_fn(None);
    rt::set_iter_new_fn(None);
    ITER_BASE.with(|c| c.borrow_mut().clear());
}

thread_local! {
    static GLOBALS: std::cell::RefCell<std::collections::HashMap<String, Value>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn host_with_globals() -> rt::HostCallbacks {
    rt::HostCallbacks {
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
                None => Err(ap_obj::PyException::new(
                    "NameError",
                    &format!("name '{name}' is not defined"),
                )),
            }
        },
        call: |_c, _s, _cs, _a, _ac, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

fn install_globals(g: &[(&str, Value)]) {
    GLOBALS.with(|m| {
        *m.borrow_mut() = g.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    });
}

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

fn name(n: &str) -> Expr {
    Expr::Name(n.to_string())
}

/// The smi-iterator fused shape: `for k in _KEYS: if _DICT[k] is not
/// None: hit += 1` — the IterNext yields smi keys the body feeds
/// straight into a mono_dict smi-site subscript. The seam target: the
/// iteration stays IN-REGION (typed h_iter_next_t), no per-iter host
/// call, and the whole loop is one typed region.
fn smi_iter_getitem_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("_KEYS"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(Box::new(name("_DICT")), Box::new(name("k")), 0),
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
        Stmt::Return(Some(name("hit"))),
    ]
}

fn hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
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
                tags: Some((TypeTag::Dict, TypeTag::Other)),
            },
        })
        .collect()
}

fn install_getitem_seam() {
    rt::set_host_dict_get_i64(Some(|v: &Value, key: i64| {
        let Value::Dict(d) = v else {
            return Err("TypeError: not a dict".to_string());
        };
        let h = if key > -(0x1fff_ffff_ffff_ffff) && key < 0x1fff_ffff_ffff_ffff {
            (if key == -1 { -2 } else { key }) as u64
        } else {
            match ap_obj::ops::hash(&Value::Int(ap_obj::Int::from_i64(key))) {
                Ok(v) => v as u64,
                Err(_) => return Err("TypeError: unhashable".to_string()),
            }
        };
        let kv = Value::Int(ap_obj::Int::from_i64(key));
        match d.probe_cache_get_hashed(&kv, h) {
            Some(v) => Ok(v),
            None => Err("KeyError: (miss)".to_string()),
        }
    }));
    rt::set_host_smirow_probe(Some(std::sync::Arc::new(rt::SmiRowProbe {
        probe: |d, key| ap_obj::dict::smi_row_probe_pub(d, key),
    })));
    let dict_body: fn(&Value, &Value) -> Result<Value, String> = |o: &Value, k: &Value| {
        let Value::Dict(d) = o else {
            return Err("TypeError: not a dict".to_string());
        };
        let h = match ap_obj::ops::hash(k) {
            Ok(h) => h as u64,
            Err(_) => return Err("TypeError: unhashable".to_string()),
        };
        match d.get_hashed(k, h) {
            Some(v) => Ok(v),
            None => Err("KeyError: key".to_string()),
        }
    };
    rt::set_host_subscript_dict(Some(dict_body));
    let generic: rt::HostSubscriptGet = |o: &Value, k: &Value| {
        let Value::Dict(d) = o else {
            return Err("TypeError: not a dict".to_string());
        };
        match d.get(k) {
            Some(v) => Ok(v),
            None => Err("KeyError: key".to_string()),
        }
    };
    rt::set_host_subscript_get(generic);
}

fn unwire() {
    rt::set_host_dict_get_i64(None);
    rt::set_host_smirow_probe(None);
    rt::set_host_subscript_dict(None);
}

fn run_compiled(t1: &Tier1Func, func: &ap_codegen_native::cfg::Func, keys: &[Value]) -> Value {
    run_compiled_mode(t1, func, keys, false)
}

fn run_compiled_mode(
    t1: &Tier1Func,
    func: &ap_codegen_native::cfg::Func,
    keys: &[Value],
    refreshing: bool,
) -> Value {
    let d = PyDict::new();
    for (i, k) in keys.iter().enumerate() {
        if let Value::Int(ap_obj::Int::Smi(n)) = k {
            d.set(k.clone(), smi(*n + 1)).expect("set");
        }
    }
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d.clone()))]);
    if refreshing {
        install_refreshing_stepper(keys.to_vec());
    } else {
        install_list_stepper(keys.to_vec());
    }
    let num_slots =
        func.num_locals as usize + ap_codegen_native::infer::max_temp(func) as usize + 1;
    let mut ctx = rt::ExecCtx::new(num_slots, host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    if let Err(e) = &r {
        panic!("fast path failed: {}: {}", e.class, e.message);
    }
    let ret = ctx.ret.clone();
    install_globals(&[]);
    unwire_list_stepper();
    ret
}

/// F2 pin one: the smi-iterator getitem loop's IterNext head + body
/// blocks are REGION MEMBERS — the iteration seam stays in-region (the
/// per-iter host-call boundary is gone). RED pre-impl: the plan leaves
/// the iter/head chain out (no fused-iterator admission).
#[test]
fn iternext_stays_in_region_for_smi_iterator_loop() {
    let _guard = lock_seams();
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps);
    let plan = plan_regions(&func, &info);
    let head_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::IterNext(..)))
        })
        .expect("for-head block");
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::Subscript(..)))
        })
        .expect("subscript body block");
    let head_in = plan
        .regions
        .iter()
        .any(|r| r.blocks.contains(&(head_idx as u32)));
    let body_in = plan
        .regions
        .iter()
        .any(|r| r.blocks.contains(&(body_idx as u32)));
    assert!(
        head_in && body_in,
        "F2: IterNext head + subscript body must BOTH be region members \
         (head_in={head_in} body_in={body_in} regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
}

/// F2 pin two: the compiled loop serves smi iteration through the typed
/// seam — values exact, hit == len(keys).
#[test]
fn compiled_smi_iter_loop_serves_exactly() {
    let _guard = lock_seams();
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    // gh #675 cross-platform pin: the finder plan MUST classify the body
    // typed (plan non-empty) BEFORE the install — on the linux decline
    // run the compile path observed a different plan than any direct
    // plan_regions walk could produce (blocks=11 vs the deterministic 9,
    // boxed=[b0:non-smi constant] on a block holding only a smi const).
    // Asserting the plan here names WHICH half of the pipeline diverged
    // (finder vs compile/publish) on any future platform split.
    {
        let info = infer(&func, &snaps);
        set_region_snapshots(snaps.clone());
        let plan = plan_regions(&func, &info);
        assert!(
            !plan.regions.is_empty(),
            "gh675 pin: smi-iter getitem body must classify typed on EVERY \
             platform (regions={:?} boxed={:?})",
            plan.regions,
            plan.boxed_blocks
        );
    }
    let t1 = expect_install(
        compile_tier1(&func, &snaps, 0x5c31),
        "smi-iter getitem loop must install tier-1 (F2 seam admits the body)",
    );
    install_getitem_seam();
    let keys: Vec<Value> = vec![smi(10), smi(20), smi(30), smi(40)];
    let ret = run_compiled(&t1, &func, &keys);
    match ret {
        Value::Int(ap_obj::Int::Smi(4)) => {}
        other => panic!("hit must be 4, got {other:?}"),
    }
    unwire();
}

/// F2 pin three: a NON-smi (foreign) iterator value must abstain to the
/// twin byte-exactly — never a fast-path wrong answer. The exact twin
/// semantics for `d[k]` with k missing: CPython RAISES KeyError (the
/// subscript protocol; `.get` would skip). The mixed stream [str, 10,
/// str] over a smi-keys-only dict therefore raises KeyError on the FIRST
/// str pull in the twin — and the fast path must produce the IDENTICAL
/// outcome: the typed IterNext's sentinel continuation hands the pull to
/// the twin (the step is consumed, slots write-through), and the twin's
/// h_subscript raises the same KeyError. Pin: the fast path parks the
/// same exception the pure twin parks (byte-exact abstain).
#[test]
fn foreign_iterator_value_side_exits_to_exact_twin() {
    let _guard = lock_seams();
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let t1 = expect_install(
        compile_tier1(&func, &snaps, 0x5c32),
        "foreign-iterator twin pin must install tier-1 (F2 seam admits the body)",
    );
    install_getitem_seam();
    // A str key is the foreign shape: the dict holds smi keys only.
    // Missing-key subscript raises KeyError (CPython-exact); the pin is
    // the ROUTE AGREEMENT — the compiled path parks the same KeyError
    // the pure twin parks, never a divergent answer.
    let keys: Vec<Value> = vec![
        Value::Str(ap_obj::PyString::new("foreign")),
        smi(10),
        Value::Str(ap_obj::PyString::new("other")),
    ];
    // Twin reference: the KeyError expectation (class + first pull).
    let d = PyDict::new();
    for k in [10i64, 20, 30, 40] {
        d.set(smi(k), smi(k + 1)).expect("set");
    }
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d.clone()))]);
    install_list_stepper(keys.to_vec());
    let num_slots =
        func.num_locals as usize + ap_codegen_native::infer::max_temp(&func) as usize + 1;
    let mut tctx = rt::ExecCtx::new(num_slots, host_with_globals());
    tctx.names = t1.twin.name_table.clone();
    tctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    tctx.ic_len = t1.twin.feedback_cells.len() as u32;
    let twin_r = unsafe { t1.twin.call(&mut tctx) };
    install_globals(&[]);
    unwire_list_stepper();
    let twin_err = twin_r.err().map(|e| (e.class.clone(), e.message.clone()));
    assert!(
        twin_err.is_some(),
        "twin reference must raise KeyError on the missing str key (CPython-exact), got {:?}",
        tctx.ret
    );
    // Compiled run: same workload, same expectation (KeyError, identical
    // class/message) — the abstain contract.
    let d2 = PyDict::new();
    for k in [10i64, 20, 30, 40] {
        d2.set(smi(k), smi(k + 1)).expect("set");
    }
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d2.clone()))]);
    install_list_stepper(keys.clone());
    let mut ctx = rt::ExecCtx::new(num_slots, host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    let fast_r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    install_globals(&[]);
    unwire_list_stepper();
    let fast_err = fast_r.err().map(|e| (e.class.clone(), e.message.clone()));
    assert_eq!(
        fast_err, twin_err,
        "the compiled path must park the IDENTICAL KeyError the twin parks \
         (byte-exact abstain on the foreign pull)"
    );
    unwire();
}

// ---------------------------------------------------------------------------
// Leaf 02 (plans/pc-stage3-region-loop/02-iternext-seam.md) additions:
// emission-routing invariant pin (T2) + the mixed-shape twin-exactness pin
// (T3). The gate's three tests above are UNTOUCHED.
// ---------------------------------------------------------------------------

/// Dump the lowered block/inst structure (diagnostic for the routing pin).
#[allow(dead_code)]
fn dump_blocks(func: &ap_codegen_native::cfg::Func) -> String {
    let mut s = String::new();
    for (bi, b) in func.blocks.iter().enumerate() {
        s.push_str(&format!("block {bi}:\n"));
        for i in &b.insts {
            s.push_str(&format!("  {i:?}\n"));
        }
        s.push_str(&format!("  term: {:?}\n", b.term));
    }
    s
}

/// T2 emission-routing invariant: the smi-iter loop lowers so that the
/// typed IterNext split arm can serve it — ONE IterNext per REGION
/// (the clif.rs emitter's per-head one-split invariant), with the st
/// Branch as the head block's terminator. The body block's `_DICT`
/// LoadGlobal is the ALREADY-ADMITTED dict-operand lever (mono_dict_
/// global_site + global_feeds_dict_operands): the emitter's LoadGlobal
/// arm runs the real boxed h_load_global helper — no second split. The
/// invariant the emitter needs: no OTHER boxed traffic (None/Bool/Str
/// constants — the region poison) inside the body block.
#[test]
fn t2_emission_routing_invariant_single_iternext_per_region() {
    let _guard = lock_seams();
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    // The desugar shape the typed seam serves: exactly ONE IterNext in
    // the whole function (the For-head), first-inst OsrPoll, st Branch
    // terminator.
    let iternext_blocks: Vec<usize> = func
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::IterNext(..)))
        })
        .map(|(bi, _)| bi)
        .collect();
    assert_eq!(
        iternext_blocks.len(),
        1,
        "T2 routing invariant: exactly one IterNext block expected (the for-head); got {iternext_blocks:?}\n{}",
        dump_blocks(&func)
    );
    let hb = iternext_blocks[0];
    assert!(
        matches!(
            func.blocks[hb].insts.first(),
            Some(ap_codegen_native::cfg::Inst::OsrPoll)
        ),
        "T2: the IterNext block must open with OsrPoll (the for-head signature)\n{}",
        dump_blocks(&func)
    );
    assert!(
        matches!(
            func.blocks[hb].term,
            Some(ap_codegen_native::cfg::Terminator::Branch(..))
        ),
        "T2: the head must terminate in the st Branch (the split arm reads its targets)\n{}",
        dump_blocks(&func)
    );
    // The body block (the Subscript consumer) is a straight-line member:
    // its only boxed traffic is the `_DICT` receiver — nothing else may
    // force a second split.
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::Subscript(..)))
        })
        .expect("subscript body block");
    for i in &func.blocks[body_idx].insts {
        match i {
            ap_codegen_native::cfg::Inst::Const(
                ap_codegen_native::cfg::ConstValue::None
                | ap_codegen_native::cfg::ConstValue::Bool(_)
                | ap_codegen_native::cfg::ConstValue::Str(_),
                _,
            ) => panic!(
                "T2: boxed traffic {i:?} inside the body block would force a second split\n{}",
                dump_blocks(&func)
            ),
            _ => {}
        }
    }
}

/// T3 twin-fallback exactness pin: a MIXED program — the smi fused loop
/// AND a foreign (str-stepping) loop — in ONE function. The compiled run
/// must be byte-identical to the tree-walker run of the same workload.
///
/// DISCLOSED-PARTIAL (leaf 02 close-out): the pin is RED with a fully
/// traced root cause — the emitter serves ONLY plan.regions[0], and the
/// region FINDER admits the foreign loop as regions[0] (entry=1,
/// blocks=[1,2]; infer.rs:168 types EVERY IterNext dst SmiLocal
/// unconditionally, so the foreign loop's StoreLocal of a str-typed temp
/// passes block_eligible's StoreLocal arm and the maximal-stretch
/// [1,2] region forms ahead of the fused smi region [5..11]). The fast
/// path then serves the foreign loop typed, exhausts it, hands off
/// (status 2, twin_start=4), and the twin re-runs the smi loop over the
/// ALREADY-EXHAUSTED shared iterator: hit = 0 instead of 4 (fast ==
/// twin == 0 — agreement, but the wrong value; a WRONG-ANSWER class for
/// any multi-loop fn sharing one iterable).
///
/// Repro: `n = 0; for s in _KEYS: n = 1; hit = 0; for k in _KEYS: if
/// _DICT[k] is not None: hit += 1; return hit` with the mixed str+smi
/// key stream. Evidence trail: plan regions [1,2],[4],[5..11];
/// plan_function retains [1,2] as region 0; probe traces show 4
/// typed-IterNext pulls on the fast call and twin_start=4 after it.
///
/// Fix direction (leaf 03 / follow-up): the IterNext admission arm
/// (region.rs:565-581) must require the ITERATOR SLOT (the IterNext
/// `it` temp's defining IterNew iterable) to be the smi-only shape —
/// i.e. gate the beyond-head admission on the per-site feedback the
/// same way mono_dict_global_site gates LoadGlobal — or the emitter
/// must serve regions[1..] when regions[0] carries no fused payload.
#[test]
fn t3_mixed_shape_program_byte_exact_vs_twin() {
    let _guard = lock_seams();
    let f = fn_def(mixed_shape_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let t1 = compile_tier1(&func, &snaps, 0x5c33).expect("compile_tier1");
    let Some(t1) = t1 else {
        let decline = ap_codegen_native::clif::take_last_tier1_decline()
            .unwrap_or_else(|| "no decline recorded".to_string());
        panic!("T3 DISCLOSED-PARTIAL: mixed program returned no tier-1 — {decline}");
    };
    install_getitem_seam();
    // Leaf 03-b harness fix (the leaf-03 falsified-premise follow-up):
    // the ORIGINAL harness installed ONE shared one-shot list stepper
    // for BOTH loops and ran the twin FIRST — the twin consumed the
    // stepper in the foreign loop, so hit==4 was unreachable for ANY
    // implementation (and with a str key in the stream, the twin's exact
    // KeyError aborts the whole fn before the smi loop ever runs). The
    // harness now (a) gives EACH run its own fresh stepper (liveness:
    // two loops over the same READ-ONLY dict; the stepper is the only
    // one-shot resource) and (b) uses an ALL-SMI stream — the mixed
    // str+smi stream's exact semantics (KeyError) are already pinned by
    // foreign_iterator_value_side_exits_to_exact_twin above; T3 pins the
    // REGION-SELECTION question (does the multi-loop program stay
    // byte-exact), which needs a stream where the answer is reachable.
    let keys: Vec<Value> = vec![smi(10), smi(20), smi(30), smi(40)];
    let twin_ret = run_twin_mode(&t1, &func, &keys, true);
    let fast_ret = run_compiled_mode(&t1, &func, &keys, true);
    // T3's FULL contract (byte-exact AND correct):
    match (fast_ret, twin_ret) {
        (Value::Int(ap_obj::Int::Smi(a)), Value::Int(ap_obj::Int::Smi(b))) => {
            assert_eq!(a, b, "T3: fast vs twin diverged on the mixed stream");
            assert_eq!(
                a, 4,
                "T3: hit must be 4 (both loops served over fresh steppers; \
                 a miss here means a region served a stale/exhausted iterator)"
            );
        }
        (a, b) => panic!("T3: shape divergence fast={a:?} twin={b:?}"),
    }
    unwire();
}

/// T3 body: the mixed program — the foreign loop FIRST (it becomes
/// plan.regions[0], the DISCLOSED-PARTIAL root cause documented on the
/// pin below), then the smi fused shape.
fn mixed_shape_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("n".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("s".into()),
            name("_KEYS"),
            vec![Stmt::Assign(
                vec![Target::Name("n".into())],
                Expr::LitInt(1),
            )],
            vec![],
        ),
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("_KEYS"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(Box::new(name("_DICT")), Box::new(name("k")), 0),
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
        Stmt::Return(Some(name("hit"))),
    ]
}

/// Twin-run helper: execute the cold twin of the SAME lowered fn directly
/// (`JitFunc::call` — a FULL baseline compilation, the tree-walker-
/// equivalent reference the T3 contract pins against; same seams, same
/// feedback cells). The fast path is never entered.
fn run_twin(t1: &Tier1Func, func: &ap_codegen_native::cfg::Func, keys: &[Value]) -> Value {
    run_twin_mode(t1, func, keys, false)
}

fn run_twin_mode(
    t1: &Tier1Func,
    func: &ap_codegen_native::cfg::Func,
    keys: &[Value],
    refreshing: bool,
) -> Value {
    let d = PyDict::new();
    for (i, k) in keys.iter().enumerate() {
        if let Value::Int(ap_obj::Int::Smi(n)) = k {
            d.set(k.clone(), smi(*n + 1)).expect("set");
        }
    }
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d.clone()))]);
    if refreshing {
        install_refreshing_stepper(keys.to_vec());
    } else {
        install_list_stepper(keys.to_vec());
    }
    let num_slots =
        func.num_locals as usize + ap_codegen_native::infer::max_temp(func) as usize + 1;
    let mut ctx = rt::ExecCtx::new(num_slots, host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    let r = unsafe { t1.twin.call(&mut ctx) };
    if let Err(e) = &r {
        panic!("twin run failed: {}: {}", e.class, e.message);
    }
    let ret = ctx.ret.clone();
    install_globals(&[]);
    unwire_list_stepper();
    ret
}
