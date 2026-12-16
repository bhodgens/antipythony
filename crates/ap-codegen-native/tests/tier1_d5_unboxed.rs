//! D5 (unboxed-slot region body): structural + behavioral pins.
//!
//! The leaf's minimum bar is COUNTER-PROVEN: the typed dict.iter region
//! executes per element (TIER1_ELEM_STEPS advances by exactly the element
//! count) with the helper-call count dropping to 1/element. These pins
//! exercise the COMPILED fast path directly (the same harness
//! tier1_prefix_exec.rs uses), so they prove the emitter's residency
//! contract without needing the background tier-up driver:
//!
//! 1. `d5_iter_region_elem_steps` — the dedicated `for k in d: n += 1`
//!    shape: the fast path returns the exact count and TIER1_ELEM_STEPS
//!    advances by exactly the key count (one increment per typed step),
//!    with the iterator consumed exactly once (no restart).
//! 2. `d5_residency_plan_classification` — the residency analysis
//!    classifies the For-target slot entry-undefined (same-block store
//!    precedes every load) while the loop counter is resident +
//!    entry-established; the entry guard chain reflects exactly that.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_baseline, compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::optimizing::plan_function;
use ap_codegen_native::runtime as rt;
use ap_codegen_native::tierup::call_fast;
use ap_ir::expr::{BinOp, Expr};
use ap_ir::item::{FnBody, FnDef, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::value::Value;

type StepFn = fn(&Value) -> Result<Option<Value>, String>;

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

fn num_slots_of(func: &ap_codegen_native::cfg::Func) -> usize {
    func.num_locals as usize + ap_codegen_native::infer::max_temp(func) as usize + 1
}

/// A list iterator over a fixed Value payload (mirrors tier1_prefix_exec's
/// minimal host stepper).
struct ListIterState {
    items: Vec<Value>,
    idx: usize,
    log: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
}

thread_local! {
    static ITER_STATES: std::cell::RefCell<Vec<std::rc::Rc<std::cell::RefCell<ListIterState>>>> =
        std::cell::RefCell::new(Vec::new());
}

fn install_list_stepper(items: Vec<Value>, log: std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
    let state = std::rc::Rc::new(std::cell::RefCell::new(ListIterState {
        items,
        idx: 0,
        log: log.clone(),
    }));
    ITER_STATES.with(|s| s.borrow_mut().push(state.clone()));
    let new_fn: fn(&Value) -> Result<Value, String> = |_o: &Value| {
        Ok(Value::None) // opaque handle; the stepper ignores it
    };
    ap_codegen_native::runtime::set_iter_new_fn(Some(new_fn));
    let stepper: StepFn = move |_h: &Value| {
        let st = ITER_STATES.with(|s| {
            let v = s.borrow();
            v.last().unwrap().clone()
        });
        let mut st = st.borrow_mut();
        if st.idx >= st.items.len() {
            return Ok(None);
        }
        let item = st.items[st.idx].clone();
        st.idx += 1;
        st.log.lock().unwrap().push(item.clone());
        Ok(Some(item))
    };
    rt::set_iter_next_fn(Some(stepper));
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

/// The exact dedicated dict.iter bench body: `n = 0; for k in _DICT:
/// n += 1; return n`.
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

/// Hot snapshot set: the IterNext site records (IntI64, IterVal) Mono —
/// the D5 loop-step hotness signal (every other site: generic int pair).
fn iter_hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .map(|i| match specializable(i) {
            Some(SiteKind::IterNext) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IterVal)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
            },
        })
        .collect()
}

/// THE counter pin: the compiled dedicated-shape fast path consumes every
/// element through the typed IterNext exactly once — TIER1_ELEM_STEPS
/// advances by exactly `nkeys`, the yield log has `nkeys` entries, and
/// the returned count is exact.
#[test]
fn d5_iter_region_elem_steps() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let f = fn_def(bench_iter_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = iter_hot_snaps(&func);
    let t1 = compile_tier1(&func, &snaps, 202)
        .expect("tier-1 compile")
        .expect("dedicated iter shape must install a region");
    let nkeys = 50usize;
    let keys: Vec<Value> = (1..=nkeys as i64).map(smi).collect();
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    install_list_stepper(keys, log.clone());
    install_globals(&[("_DICT", smi(0))]);

    let before = rt::tier1_elem_steps();
    let mut ctx =
        ap_codegen_native::runtime::ExecCtx::new(num_slots_of(&func), host_with_globals());
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // SAFETY: t1 owns the fast blob for this scope; ctx exclusively borrowed.
    let r = unsafe { call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    r.expect("fast path must complete");
    let after = rt::tier1_elem_steps();
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(v)) if *v == nkeys as i64 => {}
        other => panic!("count must be {nkeys}, got {other:?}"),
    }
    assert_eq!(
        after - before,
        nkeys as u64,
        "TIER1_ELEM_STEPS must advance by exactly one per element \
         (typed IterNext executed every element, no restart)"
    );
    assert_eq!(
        log.lock().unwrap().len(),
        nkeys,
        "the iterator must be consumed exactly once (no re-iteration)"
    );
    rt::set_iter_next_fn(None);
}

/// Plan-level residency pin: the dedicated shape's guard plan has
/// (a) the loop counter `n` entry-established (resident + guarded: bound
/// before the loop) and (b) the For-target `k` entry-undefined (resident,
/// NOT guarded — its register is born at the first in-region store).
#[test]
fn d5_residency_plan_classification() {
    let f = fn_def(bench_iter_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = iter_hot_snaps(&func);
    let info = infer(&func, &snaps);
    let plan = plan_function(
        &func,
        info,
        compile_baseline(&func).expect("baseline"),
        false,
    );
    assert!(
        !plan.regions.is_empty(),
        "the dedicated iter shape must admit a typed region"
    );
    let guards = plan
        .fast_path
        .guards
        .first()
        .expect("the region has a guard plan");
    // The For-target `k`'s LOCAL slot is resident and entry-undefined;
    // the counter `n` is resident + entry-established (guarded at entry).
    assert_eq!(
        guards.entry_undefined_slots.len(),
        1,
        "exactly the For-target slot is entry-undefined"
    );
    assert!(
        guards.resident_slots.len() >= 2,
        "n and k are both register-resident"
    );
    // The entry-undefined slot must NOT be in the entry guard chain.
    for s in &guards.entry_undefined_slots {
        assert!(
            !guards.guarded_slots.contains(s),
            "entry-undefined slots stay out of the guard chain"
        );
    }
    // The counter's slot IS guarded (entry-established).
    assert!(
        guards
            .resident_slots
            .iter()
            .any(|s| guards.guarded_slots.contains(s)),
        "the entry-bound resident slot is entry-guarded"
    );
}
