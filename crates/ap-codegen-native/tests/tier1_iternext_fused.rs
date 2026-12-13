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

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

thread_local! {
    static ITER_ITEMS: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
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

fn unwire_list_stepper() {
    rt::set_iter_next_fn(None);
    rt::set_iter_new_fn(None);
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
                tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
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
    let d = PyDict::new();
    for (i, k) in keys.iter().enumerate() {
        if let Value::Int(ap_obj::Int::Smi(n)) = k {
            d.set(k.clone(), smi(*n + 1)).expect("set");
        }
    }
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d.clone()))]);
    install_list_stepper(keys.to_vec());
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
    let _guard = SEAM_LOCK.lock().unwrap();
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
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let t1 = compile_tier1(&func, &snaps, 0x5c31)
        .expect("compile_tier1")
        .expect("smi-iter getitem loop must install tier-1 (F2 seam admits the body)");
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
/// twin byte-exactly — the result stays exact (hit counts only real
/// dict hits), never a fast-path wrong answer.
#[test]
fn foreign_iterator_value_side_exits_to_exact_twin() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let t1 = compile_tier1(&func, &snaps, 0x5c32)
        .expect("compile_tier1")
        .expect("install");
    install_getitem_seam();
    // A str key is the foreign shape: the dict holds smi keys only, so
    // the str misses — hit must stay 0 EXACTLY through whichever route
    // serves (the seam must abstain; the twin answers).
    let keys: Vec<Value> = vec![
        Value::Str(ap_obj::PyString::new("foreign")),
        smi(10),
        Value::Str(ap_obj::PyString::new("other")),
    ];
    let ret = run_compiled(&t1, &func, &keys);
    match ret {
        Value::Int(ap_obj::Int::Smi(1)) => {}
        other => panic!("hit must be exactly 1 (only the smi key hits), got {other:?}"),
    }
    unwire();
}
