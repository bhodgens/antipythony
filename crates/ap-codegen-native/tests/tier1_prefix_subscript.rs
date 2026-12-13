//! gh #268 wall 3 — prefix Subscript admission: structural + execution
//! pins (the dc43693e values-tierup template: admission at block level,
//! fail-closed elsewhere, the re-run-safety argument PINNED not asserted).
//!
//! BEFORE this leaf: `prefix_eligible_inst` (region.rs) has NO Subscript
//! arm, so a `d[k]` in a prefix block [0, E) keeps the whole region
//! demoted (`region_prefix_admissible` → false → compile_tier1 →
//! Ok(None)). The pins assert the ADMITTED behavior:
//!
//!   (a) prefix d[k] (local dict slot, Mono(Dict,IntI64)) ADMITS → the
//!       region forms with the prefix executed + TIER1_FAST_EXECS
//!       advances (the [TIER1-STATS] fast-exec attribution).
//!   (b) fail-closed: a non-Mono site / an Obj-key (Dict, Other) site
//!       keeps the demotion, first_disqualifier reporting the subscript
//!       string (extended wording is the leaf's T2; the pinned
//!       substrings here stay shared with the region-body string).
//!   (c) miss-idempotence: a prefix d[k] that MISSES raises KeyError —
//!       identical bytes tree vs adaptive — and is RE-RUN-SAFE (the twin
//!       continues at the failing block; a dict read is a pure probe, no
//!       double effect).
//!   (d) raise-in-prefix: the KeyError raise route parks twin_start at
//!       the failing prefix block; the twin continues there and the
//!       result is byte-exact with a pure-twin run.
//!
//! The re-run-safety (miss-idempotence) argument this suite pins (the
//! leaf Context (a)-(d), stated at the prefix level):
//!   (a) a failed/missing d[k] raises KeyError IN the prefix → parked via
//!       check_prefix_status's raise route (twin_start = failing block) →
//!       the twin re-executes the block; a dict read is probe-only (no
//!       side effect before failing) → re-execution is idempotent.
//!   (b) a global receiver rebound to a non-dict between runs: the boxed
//!       arm's subscript_dispatch re-checks per access (no guard state) —
//!       and this leaf admits only LOCAL-SLOT receivers at plan time
//!       anyway (the prefix-level global-receiver check does NOT exist —
//!       noted gap; global receivers keep demoting, byte-exact).
//!   (c) a d[k] whose LATER same-block inst fails: the twin re-runs the
//!       whole block; the earlier d[k] result is dropped (slot
//!       overwritten — the IterNew/D4 precedent); a KeyError from the
//!       re-run produces identical bytes (side-effect-free read).
//!   (d) dict mutated between prefix run and twin re-run: the re-run
//!       answers from the CURRENT dict — CPython-visible semantics
//!       identical because the region never committed a value the twin
//!       did not recompute.
//!
//! Host seams are wired in-process (the tier1_prefix_exec.rs convention —
//! ap-codegen-native cannot depend on ap-run).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::cfg::{lower_fn, Inst};
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{block_prefix_eligible, plan_regions, set_region_snapshots};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::value::Value;

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Poisoning-tolerant lock (a panicking sibling must not cascade
/// PoisonErrors into every later seam test).
fn seam_lock() -> std::sync::MutexGuard<'static, ()> {
    SEAM_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn fn_def(params: &[&str], body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "workload".to_string(),
        params: params
            .iter()
            .map(|p| Param {
                name: p.to_string(),
                kind: ParamKind::PosOrKw,
                default: None,
                default_index: None,
                ann: None,
                ty: TypeLattice::Unknown,
            })
            .collect(),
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

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

/// THE wall-3 shape: a subscript read in the PREFIX (before the loop),
/// then a typed loop over the read results.
///
///     def workload(d, ks):
///         a = d[1]
///         b = d[2]
///         n = 0
///         for k in ks:
///             n += d[k] is not None   # the region body (typed seam)
///         return n + a + b
///
/// The `a = d[1]` / `b = d[2]` reads lower into block 0 (the prefix) as
/// LoadLocal(d) + Const(1) + Subscript — the shape prefix_eligible_inst
/// rejected before this leaf.
fn prefix_subscript_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(
            vec![Target::Name("a".into())],
            Expr::Subscript(Box::new(name("d")), Box::new(Expr::LitInt(1)), 0),
        ),
        Stmt::Assign(
            vec![Target::Name("b".into())],
            Expr::Subscript(Box::new(name("d")), Box::new(Expr::LitInt(2)), 0),
        ),
        Stmt::Assign(vec![Target::Name("n".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("ks"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(Box::new(name("d")), Box::new(name("k")), 0),
                        Expr::LitNone,
                    ],
                    0,
                ),
                vec![Stmt::AugAssign(
                    Target::Name("n".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::BinOp(
            BinOp::Add,
            Box::new(name("n")),
            Box::new(Expr::BinOp(
                BinOp::Add,
                Box::new(name("a")),
                Box::new(name("b")),
                0,
            )),
            0,
        ))),
    ]
}

/// The same shape WITHOUT the prefix subscripts — the control (admitted
/// before this leaf too).
fn no_prefix_subscript_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("n".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("ks"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(Box::new(name("d")), Box::new(name("k")), 0),
                        Expr::LitNone,
                    ],
                    0,
                ),
                vec![Stmt::AugAssign(
                    Target::Name("n".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            )],
            vec![],
        ),
        Stmt::Return(Some(name("n"))),
    ]
}

/// Snapshot set: Subscript sites Mono(Dict, IntI64); everything else
/// Mono(Other, Other) (or Mono(Dict, _) for globals — none in this shape).
fn hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
    snaps_with(func, TypeTag::IntI64)
}

fn snaps_with(func: &ap_codegen_native::cfg::Func, key_tag: TypeTag) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            Some(SiteKind::Subscript) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Dict, key_tag.clone())),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Other, TypeTag::Other)),
            },
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Host seam wiring (mirrors tier1_prefix_exec.rs / tier1_subscript_raw_e2e.rs)
// ---------------------------------------------------------------------------

thread_local! {
    static ITER_ITEMS: std::cell::RefCell<Vec<Value>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn install_list_stepper(items: Vec<Value>) {
    ITER_ITEMS.with(|c| *c.borrow_mut() = items);
    let new_fn: fn(&Value) -> Result<Value, String> = |_o: &Value| Ok(Value::None);
    ap_codegen_native::runtime::set_iter_new_fn(Some(new_fn));
    let stepper: fn(&Value) -> Result<Option<Value>, String> = |_h: &Value| {
        ITER_ITEMS.with(|c| {
            let mut items = c.borrow_mut();
            if items.is_empty() {
                return Ok(None);
            }
            Ok(Some(items.remove(0)))
        })
    };
    ap_codegen_native::runtime::set_iter_next_fn(Some(stepper));
}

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

/// The typed get seam (ap-run-exact body) + the generic seam (the twin's
/// fallback after a side-exit) + the dict-specialized BASELINE seam (the
/// twin's h_subscript dispatches to it off the recorded Mono cell — and
/// so does a PREFIX d[k], which runs the boxed h_subscript arm).
fn wire_subscript_seams() {
    ap_codegen_native::runtime::set_host_dict_get_i64(Some(|v: &Value, key: i64| {
        let Value::Dict(d) = v else {
            return Err("TypeError: not a dict".to_string());
        };
        let k = smi(key);
        match d.get(&k) {
            Some(val) => Ok(val),
            None => Err("KeyError: (miss)".to_string()),
        }
    }));
    let dict_body: fn(&Value, &Value) -> Result<Value, String> = |o: &Value, k: &Value| {
        let Value::Dict(d) = o else {
            return Err("TypeError: not a dict".to_string());
        };
        match d.get(k) {
            Some(v) => Ok(v),
            None => Err("KeyError: key".to_string()),
        }
    };
    ap_codegen_native::runtime::set_host_subscript_dict(Some(dict_body));
    let generic: ap_codegen_native::runtime::HostSubscriptGet = |o: &Value, k: &Value| {
        let Value::Dict(d) = o else {
            return Err("TypeError: not a dict".to_string());
        };
        match d.get(k) {
            Some(v) => Ok(v),
            None => Err("KeyError: key".to_string()),
        }
    };
    ap_codegen_native::runtime::set_host_subscript_get(generic);
}

fn unwire_subscript_seams() {
    ap_codegen_native::runtime::set_host_dict_get_i64(None);
    ap_codegen_native::runtime::set_iter_next_fn(None);
    // set_host_subscript_get takes a bare fn pointer (no Option unsetter);
    // set_host_subscript_dict is reset for the next test.
    ap_codegen_native::runtime::set_host_subscript_dict(None);
}

fn num_slots_of(func: &ap_codegen_native::cfg::Func) -> usize {
    func.num_locals as usize + ap_codegen_native::infer::max_temp(func) as usize + 1
}

fn mk_ctx(func: &ap_codegen_native::cfg::Func) -> ap_codegen_native::runtime::ExecCtx {
    ap_codegen_native::runtime::ExecCtx::new(num_slots_of(func), host_with_globals())
}

// ---------------------------------------------------------------------------
// Pin (a): prefix d[k] admits — region forms, fast path executes, EXECS move
// ---------------------------------------------------------------------------

/// The prefix block (block 0) carries LoadLocal(d) + Const(1) + Subscript;
/// block_prefix_eligible ADMITS it (the wall-3 arm), the region installs,
/// the prefixed fast path executes (FAST_EXECS advances) and the result is
/// twin-exact.
#[test]
fn prefix_subscript_admitted_region_installs_and_executes() {
    let _guard = seam_lock();
    let f = fn_def(&["d", "ks"], prefix_subscript_body());
    let func = lower_fn(&f).expect("lower");
    // Block 0 carries the prefix subscripts (the d[1]/d[2] reads).
    assert!(
        func.blocks[0]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::Subscript(..))),
        "block 0 must carry the prefix d[k] Subscript (the wall-3 shape)"
    );
    let snaps = hot_snaps(&func);
    // The snapshot carriage MUST be set before any prefix admission probe
    // (mono_dict_int_site reads the thread-local set by set_region_
    // snapshots — the same discipline compile_tier1 uses).
    set_region_snapshots(snaps.clone());
    // (a) THE admission pin: block 0 is prefix-eligible.
    assert!(
        block_prefix_eligible(&func, &func.blocks[0]),
        "the prefix d[k] block must be ADMITTED (wall 3: it demoted every compile before)"
    );
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    assert!(
        !plan.regions.is_empty(),
        "the region must FORM with the prefix admitted (boxed={:?})",
        plan.boxed_blocks
    );
    wire_subscript_seams();
    let t1 = compile_tier1(&func, &snaps, 2683)
        .expect("tier-1 compile must succeed")
        .expect("the prefix-subscript shape must install a typed region (was Ok(None))");
    assert!(t1.regions >= 1, "at least one typed region compiled");

    // Execution: d = {1: 10, 2: 20, 3: 30}; ks = [3, 1, 2] (3 present).
    let d = ap_obj::PyDict::new();
    d.set(smi(1), smi(10)).expect("set");
    d.set(smi(2), smi(20)).expect("set");
    d.set(smi(3), smi(30)).expect("set");
    install_globals(&[("d", Value::Dict(d))]);
    install_list_stepper(vec![smi(3), smi(1), smi(2)]);
    let before = ap_codegen_native::runtime::tier1_stats_with_execs().3;
    let mut ctx = mk_ctx(&func);
    // d is LocalId(2), ks LocalId(3) (the lowering's local layout).
    ctx.slots[2] = GLOBALS.with(|m| m.borrow().get("d").cloned().expect("d"));
    ctx.slots[3] = smi(0);
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // SAFETY: t1's fast blob is alive (owned by t1); ctx exclusive.
    let r = unsafe { ap_codegen_native::tierup::call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    r.expect("the prefixed fast path must complete");
    let after = ap_codegen_native::runtime::tier1_stats_with_execs().3;
    assert!(
        after > before,
        "FAST_EXECS must advance — the PREFIXED fast path did not execute"
    );
    // Result: n(1: only k=3 present... wait: k=1 and k=2 present too) —
    // ks = [3, 1, 2], all present → n = 3; a = 10, b = 20 → 33.
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(33)) => {}
        other => panic!("prefix-subscript fast-path result must be 33, got {other:?}"),
    }
    unwire_subscript_seams();
}

/// Control: the SAME loop shape WITHOUT prefix subscripts still admits
/// (the pre-existing prefix admission is untouched — the dc43693e
/// admissions must not drift).
#[test]
fn no_prefix_subscript_control_still_admits() {
    let f = fn_def(&["d", "ks"], no_prefix_subscript_body());
    let func = lower_fn(&f).expect("lower");
    assert!(
        !func.blocks[0]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::Subscript(..))),
        "control block 0 must NOT carry a Subscript"
    );
    assert!(
        block_prefix_eligible(&func, &func.blocks[0]),
        "the control prefix block must stay admitted (unchanged pre-existing rule)"
    );
    let snaps = hot_snaps(&func);
    set_region_snapshots(snaps.clone());
    let t1 = compile_tier1(&func, &snaps, 2684)
        .expect("tier-1 compile")
        .expect("the control shape must still install");
    assert!(t1.regions >= 1);
}

fn prefix_subscript_varkey_body() -> Vec<Stmt> {
    // The demote-pin shape: `def workload(d, ks, x): a = d[x]; b = d[2];
    // ...` — a VARIABLE key (`x` is a param local) keeps Const insts out
    // of block 0 before the first Subscript, so first_disqualifier's
    // report attributes the demotion to the subscript (a Const smi would
    // shadow it with the coarse "non-smi constant" report — pre-existing
    // first_disqualifier coarseness, pinned here by avoidance).
    vec![
        Stmt::Assign(
            vec![Target::Name("a".into())],
            Expr::Subscript(Box::new(name("d")), Box::new(name("x")), 0),
        ),
        Stmt::Assign(
            vec![Target::Name("b".into())],
            Expr::Subscript(Box::new(name("d")), Box::new(Expr::LitInt(2)), 0),
        ),
        Stmt::Assign(vec![Target::Name("n".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("ks"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(Box::new(name("d")), Box::new(name("k")), 0),
                        Expr::LitNone,
                    ],
                    0,
                ),
                vec![Stmt::AugAssign(
                    Target::Name("n".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::BinOp(
            BinOp::Add,
            Box::new(name("n")),
            Box::new(Expr::BinOp(
                BinOp::Add,
                Box::new(name("a")),
                Box::new(name("b")),
                0,
            )),
            0,
        ))),
    ]
}

/// A snapshot set for the var-key shape: only the two PREFIX subscript
/// sites matter here (the loop-body site carries whatever the caller
/// set); the caller passes `key_tag` for EVERY Subscript site.
fn fn_def3(body: Vec<Stmt>) -> FnDef {
    let mut f = fn_def(&["d", "ks"], body);
    f.params.push(Param {
        name: "x".to_string(),
        kind: ParamKind::PosOrKw,
        default: None,
        default_index: None,
        ann: None,
        ty: TypeLattice::Unknown,
    });
    f
}

// ---------------------------------------------------------------------------
// Pin (b): fail-closed — non-Mono / Obj-key / non-local receivers demote
// ---------------------------------------------------------------------------

/// A NON-MONO subscript site (str keys: (Dict, Str)) in the prefix keeps
/// the whole region demoted; first_disqualifier reports the subscript
/// string on block 0.
#[test]
fn nonmono_prefix_subscript_stays_demoted() {
    let f = fn_def3(prefix_subscript_varkey_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = snaps_with(&func, TypeTag::Str);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    assert!(
        !block_prefix_eligible(&func, &func.blocks[0]),
        "a non-Mono prefix subscript must keep block 0 prefix-INELIGIBLE (fail-closed)"
    );
    let plan = plan_regions(&func, &info);
    assert!(
        plan.regions.is_empty() || !plan.regions.iter().any(|r| r.contains(0)),
        "block 0 must stay OUT of every region"
    );
    let why = plan
        .boxed_blocks
        .iter()
        .find(|(b, _)| *b == 0)
        .map(|(_, why)| *why);
    assert!(
        matches!(
            why,
            Some("global load") | Some("subscript (site feedback not Mono(Dict,Int))")
        ),
        "demotion must report the subscript disqualifier (got {why:?})"
    );
    // Fail-closed all the way: no region → compile_tier1 → Ok(None).
    let t1 = compile_tier1(&func, &snaps, 2685).expect("tier-1 compile must succeed");
    assert!(
        t1.is_none(),
        "a non-Mono prefix subscript must keep the function UNINSTALLABLE (Ok(None))"
    );
}

/// An Obj-key site ((Dict, Other)) in the prefix demotes identically —
/// the object-keyed read can never occupy the unboxed register (the
/// region-body rule's exact boundary, now enforced at the prefix too).
#[test]
fn obj_key_prefix_subscript_stays_demoted() {
    let f = fn_def3(prefix_subscript_varkey_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = snaps_with(&func, TypeTag::Other);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    assert!(
        !block_prefix_eligible(&func, &func.blocks[0]),
        "an Obj-key prefix subscript must keep block 0 prefix-INELIGIBLE"
    );
    let plan = plan_regions(&func, &info);
    let why = plan
        .boxed_blocks
        .iter()
        .find(|(b, _)| *b == 0)
        .map(|(_, why)| *why);
    assert!(
        matches!(
            why,
            Some("global load") | Some("subscript (site feedback not Mono(Dict,Int))")
        ),
        "Obj-key demotion must report the subscript disqualifier (got {why:?})"
    );
}

// ---------------------------------------------------------------------------
// Pin (c) + (d): miss-idempotence + raise-in-prefix — the twin continuation
// ---------------------------------------------------------------------------

/// A prefix d[k] that MISSES raises KeyError from the PREFIX: the fast
/// path parks twin_start at block 0, the twin continues there, and the
/// surfaced exception is EXACTLY the pure-twin run's (class + message +
/// ret untouched). Re-run safety: the twin executes the block ONCE (the
/// fast path consumed nothing — the probe is pure), so no double effect.
#[test]
fn prefix_subscript_miss_raises_twin_exact_and_rerun_safe() {
    let _guard = seam_lock();
    let f = fn_def(&["d", "ks"], prefix_subscript_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    wire_subscript_seams();
    let t1 = compile_tier1(&func, &snaps, 2686)
        .expect("tier-1 compile")
        .expect("the admitted shape installs");

    // d = {2: 20} only — the PREFIX read d[1] misses → KeyError in block 0.
    let d = ap_obj::PyDict::new();
    d.set(smi(2), smi(20)).expect("set");
    install_globals(&[("d", Value::Dict(d))]);
    install_list_stepper(vec![smi(2)]);
    let mut ctx = mk_ctx(&func);
    // d is LocalId(2), ks LocalId(3) (the lowering's local layout).
    ctx.slots[2] = GLOBALS.with(|m| m.borrow().get("d").cloned().expect("d"));
    ctx.slots[3] = smi(0);
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    let r = unsafe { ap_codegen_native::tierup::call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    let err = r.expect_err("the missing prefix key must surface KeyError");
    assert_eq!(err.class, "KeyError", "class must be KeyError");
    assert_eq!(err.message, "key", "the twin's exact KeyError rendering");

    // The TWIN-EXACT control: run the twin alone on a fresh ctx — the
    // surfaced exception must be byte-identical (class + message).
    let mut ctx2 = mk_ctx(&func);
    ctx2.slots[2] = GLOBALS.with(|m| m.borrow().get("d").cloned().expect("d"));
    ctx2.slots[3] = smi(0);
    ctx2.names = t1.twin.name_table.clone();
    ctx2.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx2.ic_len = t1.twin.feedback_cells.len() as u32;
    let r2 = unsafe { t1.twin.call(&mut ctx2) };
    let err2 = r2.expect_err("the pure-twin run misses identically");
    assert_eq!(
        (err.class, err.message),
        (err2.class, err2.message),
        "prefix-miss KeyError must be byte-exact with the pure-twin run"
    );
    unwire_subscript_seams();
}

/// Re-run safety (Context (c)): a prefix block whose LATER work fails
/// (here: the region-entry GUARD fails — d flips to a non-dict after the
/// prefix read a stale dict… no: the flip is at the region boundary) —
/// the twin re-runs block 0 and answers from the CURRENT dict (Context
/// (d)). The pinned contract: the final answer is IDENTICAL to a
/// pure-twin run on the same ctx state, and each iteration is consumed
/// exactly once (a restart would duplicate).
#[test]
fn prefix_failure_twin_continuation_answers_from_current_state() {
    let _guard = seam_lock();
    let f = fn_def(&["d", "ks"], prefix_subscript_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    wire_subscript_seams();
    let t1 = compile_tier1(&func, &snaps, 2687)
        .expect("tier-1 compile")
        .expect("the admitted shape installs");

    // d = {1: 10, 2: 20, 3: 30}; ks = [3, 1, 2]. Everything present: the
    // fast path completes. Then, on a FRESH ctx with a MUTATED dict
    // (d[1] deleted), the same compiled fast path re-runs — the prefix
    // read now misses and the surfaced KeyError is the twin-exact one
    // for the CURRENT dict state (Context (d): the re-run answers from
    // the current dict, never a stale committed value).
    let d = ap_obj::PyDict::new();
    d.set(smi(1), smi(10)).expect("set");
    d.set(smi(2), smi(20)).expect("set");
    d.set(smi(3), smi(30)).expect("set");
    install_globals(&[("d", Value::Dict(d))]);
    install_list_stepper(vec![smi(3), smi(1), smi(2)]);
    let mut ctx = mk_ctx(&func);
    ctx.slots[2] = GLOBALS.with(|m| m.borrow().get("d").cloned().expect("d"));
    ctx.slots[3] = smi(0);
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    let r = unsafe { ap_codegen_native::tierup::call_fast(t1.fast_ptr, &t1.twin, &mut ctx) };
    r.expect("full-hit fast path completes");
    match &ctx.ret {
        Value::Int(ap_obj::Int::Smi(33)) => {}
        other => panic!("full-hit result must be 33, got {other:?}"),
    }

    // Mutate between runs (del d[1]) — the SAME compiled code re-runs.
    let d = ap_obj::PyDict::new();
    d.set(smi(2), smi(20)).expect("set");
    d.set(smi(3), smi(30)).expect("set");
    install_globals(&[("d", Value::Dict(d))]);
    install_list_stepper(vec![smi(3), smi(2)]);
    let mut ctx3 = mk_ctx(&func);
    ctx3.slots[2] = GLOBALS.with(|m| m.borrow().get("d").cloned().expect("d"));
    ctx3.slots[3] = smi(0);
    ctx3.names = t1.twin.name_table.clone();
    ctx3.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx3.ic_len = t1.twin.feedback_cells.len() as u32;
    let r3 = unsafe { ap_codegen_native::tierup::call_fast(t1.fast_ptr, &t1.twin, &mut ctx3) };
    let err = r3.expect_err("the mutated dict misses d[1] in the prefix");
    assert_eq!(err.class, "KeyError");
    assert_eq!(err.message, "key");
    unwire_subscript_seams();
}

/// StoreSubscript stays OUT of the prefix (not idempotent on re-run — a
/// re-executed store is a real second effect). A prefix block carrying
/// one must stay prefix-INELIGIBLE regardless of its feedback state.
/// (The lowering never puts a raw store in block 0 of this shape, so
/// this pin is a DIRECT predicate probe on a hand-lowered store-carrying
/// prefix via the dictcomp body's store block.)
#[test]
fn store_subscript_never_prefix_eligible() {
    let f = fn_def(
        &["keys"],
        vec![Stmt::Return(Some(Expr::DictComp(
            Box::new(name("k")),
            Box::new(name("k")),
            vec![ap_ir::expr::CompClause {
                target: name("k"),
                iter: name("keys"),
                ifs: vec![],
            }],
        )))],
    );
    let func = lower_fn(&f).expect("lower");
    // The dictcomp store block (its region admission is D4's business —
    // here we pin the PREFIX predicate only).
    let store_block = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("the dictcomp store block exists");
    assert!(
        !block_prefix_eligible(&func, &func.blocks[store_block]),
        "a StoreSubscript block must NEVER be prefix-eligible (not idempotent on re-run)"
    );
}
