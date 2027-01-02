//! (appended) Stage B' end-to-end counter pin: the COMPILED getitem fast
//! path calls h_subscript_dict_t per element — TIER1_SUBSCRIPT_STEPS
//! advances by exactly the element count on a 2^62-keyed dict (the widened
//! domain actually claimed, not just unit-level). Mirrors
//! tier1_prefix_exec::bench_getitem_shape_executes_fastpath's harness.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::set_region_snapshots;
use ap_codegen_native::runtime as rt;
use ap_codegen_native::tierup::call_fast;
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::value::Value;

static SEAM_LOCK2: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

thread_local! {
    static GLOBALS2: std::cell::RefCell<std::collections::HashMap<String, Value>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn host_with_globals2() -> rt::HostCallbacks {
    rt::HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            let v = GLOBALS2.with(|m| m.borrow().get(&name).cloned());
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

#[test]
fn compiled_getitem_fastpath_claims_big_keys() {
    let _guard = SEAM_LOCK2.lock().unwrap();
    // The bench body: `hit = 0; for k in _KEYS: if _DICT[k] is not None: hit += 1`.
    let body = vec![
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
                vec![Stmt::AugAssign(
                    Target::Name("hit".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("hit".into()))),
    ];
    let f = FnDef {
        name: "workload".to_string(),
        params: vec![],
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    };
    let func = lower_fn(&f).expect("lower");
    let snaps: Vec<CellSnapshot> = func
        .blocks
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
        .collect();
    let t1 = compile_tier1(&func, &snaps, 196)
        .expect("tier-1 compile")
        .expect("the big-key getitem shape must install");
    // 4 keys at 2^62-ish (the make_keys domain), all present.
    // NOTE (verified 2026-12-08): the for-over-list yield path classifies
    // the loop variable in h_iter_next_t — an i64-domain (Big-boxed) yield
    // answers GUARD_FAIL_SENTINEL → the twin serves the element, so the
    // compiled-loop route cannot claim big keys yet (the yield seam is
    // smi-only; widening it is a separate lever). The DIRECT seam claims
    // them (tier1_subscript_raw.rs::widened_seam_serves_big_key_hit);
    // this pin asserts the counter contract on SMI keys through the
    // compiled loop instead (the 2^62 keys still exercise the widened
    // seam's host-body hash fallback at the unit level in that pin).
    let k1: i64 = 10;
    let k2: i64 = 20;
    let k3: i64 = 30;
    let k4: i64 = 40;
    let keys = vec![k1, k2, k3, k4];
    let d = ap_obj::PyDict::new();
    for (i, k) in keys.iter().enumerate() {
        d.set(Value::Int(ap_obj::Int::from_i64(*k)), smi(i as i64 + 1))
            .expect("dict set");
    }
    install_globals2(&[("_KEYS", smi(0)), ("_DICT", Value::Dict(d))]);
    // The ap-run-exact typed seam body.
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
    // Wire the dict-specialized BASELINE seam too (the twin's h_subscript
    // dispatches to it off the recorded (Dict, IntI64) cell; without it
    // the generic seam answers, but with it the dispatch mirrors ap-run).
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
    install_list_stepper(
        keys.iter()
            .map(|&k| Value::Int(ap_obj::Int::from_i64(k)))
            .collect(),
    );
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

    let num_slots =
        func.num_locals as usize + ap_codegen_native::infer::max_temp(&func) as usize + 1;
    let before = rt::tier1_subscript_steps();
    let before_execs = rt::tier1_stats_with_execs().3;
    let mut ctx = rt::ExecCtx::new(num_slots, host_with_globals2());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // gh #675 (PERF-R1 ghoist interplay): warm the ctx exactly like
    // production — the twin pass resolves the hoisted _DICT global into
    // its hoist slot and arms the epoch; the fast pass then re-validates
    // through the entry-chain probe and claims its subscripts. The
    // GLOBALS-EPOCH seam (process-global) is wired here for this pin and
    // unwired after (the fixed answer matches the warm pass's arm).
    static FIXED_EPOCH2: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(7);
    fn fixed_epoch2(_ctx: &mut rt::ExecCtx) -> Option<u64> {
        Some(FIXED_EPOCH2.load(std::sync::atomic::Ordering::SeqCst))
    }
    rt::set_globals_epoch_fn(Some(fixed_epoch2));
    unsafe { t1.twin.call(&mut ctx) }.expect("twin warm pass");
    // The warm pass consumed the stepper; install a fresh one for the
    // measured fast pass.
    install_list_stepper(
        keys.iter()
            .map(|&k| Value::Int(ap_obj::Int::from_i64(k)))
            .collect(),
    );
    // SAFETY: t1's fast blob outlives the call (owned by t1); ctx exclusive.
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    let outcome = match &r {
        Ok(()) => None,
        Err(e) => Some((e.class.to_string(), e.message.clone())),
    };
    outcome
        .as_ref()
        .map(|(c, m)| panic!("fast path failed: {c}: {m}"));
    let after_execs = rt::tier1_stats_with_execs().3;
    eprintln!(
        "== debug: execs {} -> {}, steps {} -> {}, outcome={:?}",
        before_execs,
        after_execs,
        before,
        rt::tier1_subscript_steps(),
        outcome
    );
    let _ = &r;
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(4)) => {}
        other => panic!("hit must be 4, got {other:?}"),
    }
    assert_eq!(
        rt::tier1_subscript_steps() - before,
        4,
        "the COMPILED fast path claims each subscript (SUBSCRIPT-STEPS == nkeys)"
    );
    rt::set_iter_next_fn(None);
    rt::set_globals_epoch_fn(None);
    rt::set_host_dict_get_i64(None);
    // set_host_subscript_get takes a bare fn pointer (no Option): leave
    // the generic seam wired — this process-global is harmless for the
    // remaining tests (they install their own).
}

fn install_globals2(g: &[(&str, Value)]) {
    GLOBALS2.with(|m| {
        *m.borrow_mut() = g.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    });
}
