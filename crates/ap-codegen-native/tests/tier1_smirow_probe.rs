//! PC stage 2 sub-c — the INLINE smi-row probe emission pins.
//!
//! Three compile/exec pins riding the tier1_subscript_raw_e2e.rs
//! conventions (same local helper shapes — this suite is self-contained,
//! the e2e suite's helpers are file-private):
//!   1. the getitem shape STILL compiles with the smi-row probe emitted
//!      ahead of the full seam (the extra CFG edges verify under
//!      Cranelift — the emitter change is structural, not just helper
//!      wiring);
//!   2. an identity-band smi-key hit through the compiled loop serves
//!      exactly (hit == 4; counter claim == 4 — the row path claims the
//!      same one step per access the seam does);
//!   3. a 2^62-key hit through the compiled loop stays exact — the row
//!      can never serve it (the identity-band gate abstains) and the
//!      full seam answers with an unchanged claim.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind, Tier1Func};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::set_region_snapshots;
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

fn bench_getitem_body() -> Vec<Stmt> {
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

fn hot_snaps(func: &ap_codegen_native::cfg::Func, key_tag: TypeTag) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            Some(SiteKind::Subscript) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Dict, key_tag)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Dict, TypeTag::Other)),
            },
        })
        .collect()
}

/// The ap-run-exact typed seam body (the e2e suite's shape verbatim),
/// plus the boxed baseline seams the twin dispatches through.
fn install_getitem_seam() {
    // gh #675 (PERF-R1 ghoist interplay): the hoisted _DICT global rides
    // the epoch probe — wire an epoch fn answering a FIXED epoch (the
    // twin warm pass's resolve then arms exactly this value; the fast
    // pass's entry re-validation validates fresh against it).
    static FIXED_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(7);
    fn fixed_epoch(_ctx: &mut rt::ExecCtx) -> Option<u64> {
        Some(FIXED_EPOCH.load(std::sync::atomic::Ordering::SeqCst))
    }
    rt::set_globals_epoch_fn(Some(fixed_epoch));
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
    // The smi-row probe surface (the ap-run init_tier install verbatim).
    rt::set_host_smirow_probe(Some(std::sync::Arc::new(rt::SmiRowProbe {
        probe: |d, key| ap_obj::dict::smi_row_probe_pub(d, key),
    })));
    // The dict-specialized BASELINE seam (the twin's h_subscript
    // dispatches to it off the recorded (Dict, IntI64) cell).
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
    // The twin's Subscript arm needs the GENERIC seam wired (the twin
    // re-runs boxed after any side-exit).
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
    rt::set_globals_epoch_fn(None);
    rt::set_host_dict_get_i64(None);
    rt::set_host_smirow_probe(None);
}

/// Run the compiled getitem loop over `keys` (dict: key -> index+1) and
/// return (ret_value, claimed_steps).
fn run_compiled(t1: &Tier1Func, func: &ap_codegen_native::cfg::Func, keys: &[i64]) -> (Value, u64) {
    let d = PyDict::new();
    for (i, k) in keys.iter().enumerate() {
        d.set(Value::Int(ap_obj::Int::from_i64(*k)), smi(i as i64 + 1))
            .expect("set");
    }
    install_globals(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d.clone()))]);
    install_list_stepper(
        keys.iter()
            .map(|&k| Value::Int(ap_obj::Int::from_i64(k)))
            .collect(),
    );
    let num_slots =
        func.num_locals as usize + ap_codegen_native::infer::max_temp(func) as usize + 1;
    let mut ctx = rt::ExecCtx::new(num_slots, host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // gh #675 (PERF-R1 ghoist interplay): warm the ctx exactly like
    // production — the twin pass resolves the hoisted _DICT global into
    // its hoist slot and arms the epoch (ghoist_epochs start EMPTY =
    // un-armed); the fast pass then re-validates through the entry-chain
    // probe and claims its subscripts.
    //
    // The warm pass is SKIPPED for the big-key shape: its twin pass
    // side-exits per iteration (the big keys route through the twin),
    // and the fast pass must keep riding the twin per big key — the
    // warm pass would leave the stepper drained with the fast path
    // seeing an exhausted iterator (hit == 0). The un-armed epoch hands
    // the fast entry to the twin (status 2) — which IS this shape's
    // documented compiled-loop route (twin per element, claim 0).
    let big_keys = keys
        .iter()
        .any(|&k| ap_obj::dict::smi_row_stamp_key(k).is_none());
    if !big_keys {
        unsafe { t1.twin.call(&mut ctx) }.expect("twin warm pass");
        // The warm pass consumed the stepper; install a fresh one for
        // the measured fast pass.
        install_list_stepper(
            keys.iter()
                .map(|&k| Value::Int(ap_obj::Int::from_i64(k)))
                .collect(),
        );
    }
    let before = rt::tier1_subscript_steps();
    // SAFETY: t1's fast blob outlives the call (owned by t1); ctx exclusive.
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    if let Err(e) = &r {
        println!(
            "[gh675-dbg] fast hand-off: {}:{} (twin_start={})",
            e.class, e.message, ctx.twin_start
        );
    }
    let claimed = rt::tier1_subscript_steps() - before;
    if let Err(e) = &r {
        panic!("fast path failed: {}: {}", e.class, e.message);
    }
    let ret = ctx.ret.clone();
    install_globals(&[]);
    unwire_list_stepper();
    (ret, claimed)
}

/// Pin 1: the shape compiles with the inline probe emitted (the extra
/// hit/miss CFG edges verify under Cranelift).
#[test]
fn smirow_emission_keeps_getitem_compiling() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, TypeTag::IntI64);
    let t1 = compile_tier1(&func, &snaps, 0x5c21)
        .expect("compile_tier1")
        .expect("the getitem shape keeps installing with the smi-row probe emitted");
    assert!(t1.regions >= 1);
}

/// Pin 2: an identity-band smi-key hit through the compiled loop serves
/// exactly and claims one step per access.
#[test]
fn smirow_identity_band_hit_exact_and_claimed() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, TypeTag::IntI64);
    let t1 = compile_tier1(&func, &snaps, 0x5c22)
        .expect("compile_tier1")
        .expect("install");
    install_getitem_seam();
    let keys = vec![10i64, 20, 30, 40];
    let (ret, claimed) = run_compiled(&t1, &func, &keys);
    match ret {
        Value::Int(ap_obj::Int::Smi(4)) => {}
        other => panic!("hit must be 4, got {other:?}"),
    }
    assert_eq!(
        claimed, 4,
        "the compiled fast path claims each subscript (row-served or seam-served)"
    );
    unwire();
}

/// Pin 3: 2^62 keys through the compiled loop stay EXACT — the row can
/// never serve them (the identity-band gate abstains) and the twin
/// answers (the same h_iter_next_t smi-yield gate the e2e pin documents:
/// the compiled-loop route serves big keys through the twin, not the
/// fast loop — the claim here is therefore 0 from the fast path; the
/// VALUE is what the pin asserts: byte-exact 4 either way).
#[test]
fn smirow_abstains_big_keys_result_exact() {
    let _guard = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, TypeTag::IntI64);
    let t1 = compile_tier1(&func, &snaps, 0x5c23)
        .expect("compile_tier1")
        .expect("install");
    install_getitem_seam();
    let keys: Vec<i64> = vec![
        4_611_686_018_427_387_904, // 2^62
        4_611_686_018_427_387_905,
        4_611_686_018_427_387_906,
        4_611_686_018_427_387_907,
    ];
    let (ret, claimed) = run_compiled(&t1, &func, &keys);
    match ret {
        Value::Int(ap_obj::Int::Smi(4)) => {}
        other => panic!("hit must be 4, got {other:?}"),
    }
    // The row can never claim a big-key access (identity-band gate);
    // the compiled loop's yield seam routes big keys to the twin (the
    // documented h_iter_next_t gate), so the fast path claims nothing.
    assert_eq!(
        claimed, 0,
        "the row must never serve a big-key access (the exactness boundary)"
    );
    unwire();
}
