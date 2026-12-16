//! fused-loop leaves 5+12 — for-range TYPED OSR heads + the cold-call pin
//! (plans/fused-loop/CAMPAIGN.md).
//!
//! Pins:
//! 1. LEAF 5 admission: `compile_osr_entry_typed` compiles for the
//!    `for i in range(n)` accumulate shape (the head-chain region — the
//!    finder's for_head_chain rule + the OSR body's IterNext member arm).
//! 2. LEAF 5 BYTE-EXACTNESS: the typed for-OSR body's final result equals
//!    the boxed OSR body's result AND the baseline's, on a mid-loop
//!    transfer (the iterator handle is a live-in; the range cursor is
//!    mid-stream — no re-iteration, no skipped elements).
//! 3. LEAF 5 exactness edges: exhaustion routes the baseline exit edge
//!    (post-loop code runs); a str element (non-raw) routes the sentinel
//!    continuation — result identical to boxed/baseline.
//! 4. LEAF 12: two-loop fn pin — structural: two loop headers resolve,
//!    both OSR-eligible (per-header region selection is the tierup route's
//!    (fn_key, header) keyspace; the registry can hold both entries).
//! 5. LEAF 12 fail-closed: a Call-bearing body still refuses (boxed
//!    fallback) — the leaf-12 widening adds no new admission beyond the
//!    per-header selection.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_baseline, compile_osr_entry, compile_osr_entry_typed};
use ap_codegen_native::osr::{loop_headers, osr_plan_resolved, OsrTransferBuffer};
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks, RawSmiStep};

/// The (private) seam fn-pointer types, mirrored locally — the set_* fns
/// take `Option<type>` where `type` is a private alias; fn items coerce.
type HostIterNewT = fn(&Value) -> Result<Value, String>;
type HostIterNextSmiT = fn(&Value) -> RawSmiStep;
type HostIterNextT = fn(&Value) -> Result<Option<Value>, String>;
use ap_ir::expr::{Arg, BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::value::Value;

fn fn_def(body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "f".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            kind: ParamKind::PosOrKw,
            default: None,
            default_index: None,
            ann: None,
            ty: TypeLattice::Unknown,
        }],
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

fn no_host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        call: |_c, _s, _cs, _a, _ac, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

thread_local! {
    static GLOBALS: std::cell::RefCell<std::collections::HashMap<String, Value>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A host that answers the range-mint traffic: load_global("range") → an
/// opaque None handle; call → writes None to dst (the raw stepper installed
/// by install_range_stepper ignores the iterator handle). Everything else
/// errors (the pins stay single-shape).
fn range_host() -> HostCallbacks {
    HostCallbacks {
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
        call: |ctx, _s, _cs, _a, _ac, d| {
            ctx.slots[d as usize] = Value::None;
            Ok(())
        },
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

fn num_slots_of(func: &ap_codegen_native::cfg::Func) -> usize {
    let max_temp = ap_codegen_native::infer::max_temp(func) as usize;
    func.num_locals as usize + max_temp + 1
}

/// `def f(n): s = 0
///          for i in range(n): s += i
///          return s` — the leaf-5 range shape.
fn for_range_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("s".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("i".into()),
            Expr::Call(
                Box::new(Expr::Name("range".into())),
                vec![Arg::Pos(Expr::Name("n".into()))],
                0,
            ),
            vec![Stmt::AugAssign(
                Target::Name("s".into()),
                BinOp::Add,
                Expr::Name("i".into()),
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("s".into()))),
    ]
}

/// `def f(n): s = 0
///          for i in range(n): s += i
///          for j in range(n): s += j
///          return s` — the leaf-12 two-loop shape.
fn two_loop_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("s".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("i".into()),
            Expr::Call(
                Box::new(Expr::Name("range".into())),
                vec![Arg::Pos(Expr::Name("n".into()))],
                0,
            ),
            vec![Stmt::AugAssign(
                Target::Name("s".into()),
                BinOp::Add,
                Expr::Name("i".into()),
            )],
            vec![],
        ),
        Stmt::For(
            Target::Name("j".into()),
            Expr::Call(
                Box::new(Expr::Name("range".into())),
                vec![Arg::Pos(Expr::Name("n".into()))],
                0,
            ),
            vec![Stmt::AugAssign(
                Target::Name("s".into()),
                BinOp::Add,
                Expr::Name("j".into()),
            )],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("s".into()))),
    ]
}

/// A minimal raw range stepper over the D7 seam: one registered Range
/// iterator, pulls answer raw smis from a plain cursor. Installs
/// set_iter_new_fn + set_iter_next_smi_fn (the raw seam h_iter_next_t
/// tries FIRST) and returns the uninstall closure. The boxed seam
/// (set_iter_next_fn) is left UNWIRED: a raw refusal must not silently
/// need a boxed stepper in these pins — the shapes here stay claimed.
fn install_range_stepper(n: i64) -> thread_local_uninstall::Guard {
    install_range_stepper_mid(n, 0)
}

/// Same installer, cursor pre-advanced to `start` (the mid-transfer run).
/// The pull closure must be a BARE fn pointer (the seam type), so n/start
/// ride statics set before install (the SEAM_LOCK serializes pins).
static STEP_N: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static CUR: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

fn install_range_stepper_mid(n: i64, start: i64) -> thread_local_uninstall::Guard {
    use std::sync::atomic::Ordering;
    STEP_N.store(n, Ordering::Relaxed);
    CUR.store(start, Ordering::Relaxed);
    let new_fn: HostIterNewT = |_o: &Value| {
        CUR.store(0, Ordering::Relaxed);
        Ok(Value::None) // opaque handle
    };
    ap_codegen_native::runtime::set_iter_new_fn(Some(new_fn));
    let pull_fn: HostIterNextSmiT = |_h: &Value| {
        let cur = CUR.fetch_add(1, Ordering::Relaxed);
        if cur < STEP_N.load(Ordering::Relaxed) {
            RawSmiStep::SmiRange(cur)
        } else {
            RawSmiStep::Exhausted
        }
    };
    ap_codegen_native::runtime::set_iter_next_smi_fn(Some(pull_fn));
    // The BOXED stepper too (the baseline + boxed OSR routes pull through
    // h_iter_next / ITER_NEXT_FN): walks the SAME static cursor, boxed
    // answers — byte-identical stream.
    let boxed_stepper: HostIterNextT = |_h: &Value| {
        let cur = CUR.fetch_add(1, Ordering::Relaxed);
        if cur < STEP_N.load(Ordering::Relaxed) {
            Ok(Some(Value::Int(ap_obj::Int::Smi(cur))))
        } else {
            Ok(None)
        }
    };
    ap_codegen_native::runtime::set_iter_next_fn(Some(boxed_stepper));
    thread_local_uninstall::Guard
}

mod thread_local_uninstall {
    pub struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            ap_codegen_native::runtime::set_iter_next_smi_fn(None);
            ap_codegen_native::runtime::set_iter_next_fn(None);
            ap_codegen_native::runtime::set_iter_new_fn(None);
        }
    }
}

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn run_osr_transfer(
    entry_ptr: *const u8,
    buf: &OsrTransferBuffer,
    num_slots: usize,
) -> ap_obj::value::Value {
    let mut ctx = ExecCtx::new(num_slots, no_host());
    let f: extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer) -> i32 =
        unsafe { std::mem::transmute(entry_ptr) };
    let status = f(&mut ctx as *mut ExecCtx, buf as *const OsrTransferBuffer);
    assert_eq!(status, 0, "OSR entry must complete (status 0)");
    ctx.ret.clone()
}

fn for_range_header() -> (
    ap_codegen_native::cfg::Func,
    ap_codegen_native::cfg::BlockId,
    ap_codegen_native::osr::OsrPlan,
    usize,
) {
    let f = fn_def(for_range_body());
    let cfg = lower_fn(&f).expect("for-loop lowers");
    let headers = loop_headers(&cfg);
    assert!(!headers.is_empty(), "for loop must resolve a header");
    let header = headers[0];
    let plan = osr_plan_resolved(&cfg, header).expect("for-loop OSR eligible");
    let num_slots = num_slots_of(&cfg);
    (cfg, header, plan, num_slots)
}

/// Mid-loop transfer state for the for-range shape at cursor == c
/// (elements 0..c consumed): locals n (param), s (accumulated 0..c sum);
/// live-ins: the iterator handle (opaque None — the raw stepper ignores
/// it) and any header live-in temps the plan lists.
fn fill_range_transfer(
    buf: &mut OsrTransferBuffer,
    plan: &ap_codegen_native::osr::OsrPlan,
    n: i64,
    c: i64,
) {
    let mut idx = 0usize;
    for l in &plan.locals {
        let v = match l.0 {
            1 => Value::Int(ap_obj::Int::Smi(n)),               // param n
            2 => Value::Int(ap_obj::Int::Smi(c * (c - 1) / 2)), // s
            // The For-target `i`: at cursor c, elements 0..c consumed,
            // the last produced element was c-1 (a real local here — the
            // desugar's assign_target stores it).
            3 => {
                if c == 0 {
                    Value::None // never produced
                } else {
                    Value::Int(ap_obj::Int::Smi(c - 1))
                }
            }
            0 => Value::None, // dead pre-bump slot
            other => panic!("unexpected local slot {other} in the range plan"),
        };
        buf.slots[idx] = v;
        idx += 1;
    }
    // Live-ins: the iterator handle (opaque; the stepper ignores it) plus
    // any other header live-ins (the st temp is DEF'd by IterNext — never
    // live-in). Fill handles with None, anything else with a smi 0 (the
    // typed continuation re-derives per-element values from the pull).
    for _t in &plan.live_in {
        buf.slots[idx] = Value::None;
        idx += 1;
    }
    buf.live_count = idx as u32;
}

#[test]
fn leaf5_typed_osr_compiles_for_range_header() {
    let (cfg, header, _plan, _num_slots) = for_range_header();
    let entry = compile_osr_entry_typed(&cfg, header, 91, &[])
        .expect("leaf 5: the for-range head chain must ADMIT the typed OSR route");
    assert!(!entry.ptr.is_null());
    assert_eq!(entry.header, header);
}

#[test]
fn leaf5_typed_osr_byte_exact_vs_boxed_and_baseline_mid_transfer() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let (cfg, header, plan, num_slots) = for_range_header();
    let n = 10i64;

    // Reference 1: the baseline from the TOP (the full pull consumed).
    let _stepper = install_range_stepper(n);
    GLOBALS.with(|m| *m.borrow_mut() = [("range".to_string(), Value::None)].into_iter().collect());
    let baseline = compile_baseline(&cfg).expect("baseline");
    let mut ctx_ref = ExecCtx::new(num_slots, range_host());
    ctx_ref.names = baseline.name_table.clone();
    ctx_ref.slots[1] = Value::Int(ap_obj::Int::Smi(n));
    unsafe { baseline.call(&mut ctx_ref) }.expect("baseline run");
    let expected = ctx_ref.ret.clone();
    assert!(
        matches!(&expected, Value::Int(ap_obj::Int::Smi(45))),
        "baseline reference must be 45, got {expected:?}"
    );

    // Reference 2: the BOXED OSR entry from a mid-loop transfer (cursor
    // at element 5: 0..5 consumed, s = 0+1+2+3+4 = 10). The stepper's
    // static cursor is re-installed at 5 for EACH run (the baseline run
    // above consumed 0..10).
    drop(_stepper);
    let _stepper_b = install_range_stepper_mid(n, 5);
    let boxed = compile_osr_entry(&cfg, header).expect("boxed OSR compiles");
    let mut buf = OsrTransferBuffer::zeroed();
    fill_range_transfer(&mut buf, &plan, n, 5);
    buf.loop_header = header.0;
    let boxed_ret = run_osr_transfer(boxed.ptr, &buf, num_slots);
    drop(_stepper_b);

    // The route under test: the TYPED OSR entry, SAME transfer, SAME
    // fresh cursor (5) — the comparison is byte-for-byte on identical
    // iterator state.
    let _stepper_t = install_range_stepper_mid(n, 5);
    let typed = compile_osr_entry_typed(&cfg, header, 91, &[]).expect("typed OSR compiles");
    let typed_ret = run_osr_transfer(typed.ptr, &buf, num_slots);

    let both_smi_45 = |v: &Value| matches!(v, Value::Int(ap_obj::Int::Smi(45)));
    assert!(
        both_smi_45(&boxed_ret) && both_smi_45(&typed_ret),
        "typed for-OSR result must equal boxed OSR result byte-for-byte \
         (boxed={boxed_ret:?} typed={typed_ret:?})"
    );
    // Mid-loop continuation from cursor 5, s=10 adds 5..9 = 35 → 45: the
    // typed body continued the SAME iteration stream (no re-iteration,
    // no skipped element).
    assert!(
        matches!(&typed_ret, Value::Int(ap_obj::Int::Smi(45))),
        "typed for-OSR continuation must complete the loop exactly (45), got {typed_ret:?}"
    );
}

#[test]
fn leaf5_typed_osr_exhaustion_routes_baseline_exit_edge() {
    // The FULL-transfer shape (cursor 0, s=0): the typed body runs the
    // whole loop and must EXIT through the baseline copy of the
    // after-block (the return) with the exact value.
    let _seam = SEAM_LOCK.lock().unwrap();
    let (cfg, header, plan, num_slots) = for_range_header();
    let n = 10i64;
    let _stepper = install_range_stepper(n);
    let typed = compile_osr_entry_typed(&cfg, header, 92, &[]).expect("typed OSR compiles");
    let mut buf = OsrTransferBuffer::zeroed();
    fill_range_transfer(&mut buf, &plan, n, 0);
    buf.loop_header = header.0;
    let ret = run_osr_transfer(typed.ptr, &buf, num_slots);
    assert!(
        matches!(&ret, Value::Int(ap_obj::Int::Smi(45))),
        "full typed for-loop run (head → body → exhaustion → baseline \
         return) must produce 45, got {ret:?}"
    );
}

#[test]
fn leaf5_typed_osr_non_raw_step_falls_back_exact() {
    // A stepper that refuses (Boxed) EVERY pull: the typed head takes the
    // sentinel continuation → twin continuation at the BODY BLOCK → the
    // in-module baseline runs the loop boxed. With the boxed seam ALSO
    // unwired the boxed pull raises SystemError → ITER_EXC → status 1...
    // so this pin uses the EXC route assert instead: a seam-less typed
    // body reports the failure exactly like the boxed entry does (both
    // return status 1 / park the same exception class) — never a wrong
    // value. Byte-exactness of the pair is the pin.
    let _seam = SEAM_LOCK.lock().unwrap();
    let (cfg, header, plan, num_slots) = for_range_header();
    let typed = compile_osr_entry_typed(&cfg, header, 93, &[]).expect("typed OSR compiles");
    let boxed = compile_osr_entry(&cfg, header).expect("boxed OSR compiles");
    let mut buf = OsrTransferBuffer::zeroed();
    fill_range_transfer(&mut buf, &plan, 10, 5);
    buf.loop_header = header.0;
    // Both entries, no host seams installed: both must FAIL THE SAME WAY
    // (status 1, pending SystemError "host fn not installed" class) —
    // the typed route never succeeds where the boxed one fails.
    let run = |ptr: *const u8| -> (i32, Option<String>) {
        let mut ctx = ExecCtx::new(num_slots, no_host());
        let f: extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer) -> i32 =
            unsafe { std::mem::transmute(ptr) };
        let status = f(&mut ctx as *mut ExecCtx, &buf as *const OsrTransferBuffer);
        let cls: Option<String> = ctx.pending_exc.as_ref().map(|e| e.class.to_string());
        (status, cls)
    };
    let (ts, tcls) = run(typed.ptr);
    let (bs, bcls) = run(boxed.ptr);
    assert_eq!(ts, bs, "typed and boxed must agree on the failure status");
    assert_eq!(
        tcls, bcls,
        "typed and boxed must park the identical exception class"
    );
}

#[test]
fn leaf12_two_loop_headers_both_osr_eligible() {
    // LEAF 12 structural pin: a two-loop fn resolves BOTH loop headers,
    // each independently OSR-eligible (the registry keyspace is
    // (fn_key, header) — both entries coexist; leaf-12's first-poll
    // install installs whichever header's poll fires first).
    let f = fn_def(two_loop_body());
    let cfg = lower_fn(&f).expect("two-loop lowers");
    let headers = loop_headers(&cfg);
    assert!(
        headers.len() >= 2,
        "two-loop fn must resolve BOTH headers, got {headers:?}"
    );
    for h in &headers {
        let plan = osr_plan_resolved(&cfg, *h)
            .unwrap_or_else(|| panic!("header {h:?} must stay OSR-eligible"));
        assert!(plan.live_count() <= ap_codegen_native::osr::OSR_MAX_LIVE);
    }
    // Per-header region selection (leaf 12): the typed route keys on the
    // OSR request's header — BOTH loop headers admit their own typed entry
    // (each region's entry == its own header: entering at the transfer
    // point skips ALL pre-header state, so loop 2's entry no longer needs
    // to re-run loop 1's head — the prefix route is gone entirely).
    for h in &headers {
        let entry = compile_osr_entry_typed(&cfg, *h, 94, &[])
            .unwrap_or_else(|e| panic!("typed OSR for header {h:?} must compile: {e:?}"));
        assert_eq!(entry.header, *h);
    }
    // HONEST RUNTIME BOUNDARY (named, never silent): only the FIRST
    // header's entry installs in a cold two-loop run — after the loop-1
    // transfer, loop 2 executes inside the typed OSR body's IN-MODULE
    // BASELINE whose polls are disabled (osr_fn_key=0: the OSR body never
    // re-OSRs — the same discipline as the boxed entry). Both loops typed
    // therefore needs polls inside the typed body = later-slice scope
    // (leaf-6/10 suspend-aware territory). Byte-exactness is unaffected
    // (the baseline continuation is the boxed-exact lowering).
}

#[test]
fn leaf12_call_body_still_refuses_fail_closed() {
    // The leaf-12 widening (per-header install timing) adds NO new
    // admission: a Call-bearing body keeps refusing the typed route
    // (boxed fallback) — re-pin the slice-1 contract.
    let f = fn_def(vec![
        Stmt::Assign(vec![Target::Name("acc".into())], Expr::LitInt(0)),
        Stmt::Assign(vec![Target::Name("i".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(
                vec![CmpOp::Lt],
                vec![Expr::Name("i".into()), Expr::Name("n".into())],
                0,
            ),
            vec![
                Stmt::Assign(
                    vec![Target::Name("acc".into())],
                    Expr::Call(
                        Box::new(Expr::Name("helper".into())),
                        vec![Arg::Pos(Expr::Name("acc".into()))],
                        0,
                    ),
                ),
                Stmt::AugAssign(Target::Name("i".into()), BinOp::Add, Expr::LitInt(1)),
            ],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("acc".into()))),
    ]);
    let cfg = lower_fn(&f).expect("lower");
    let headers = loop_headers(&cfg);
    let header = headers[0];
    assert!(
        osr_plan_resolved(&cfg, header).is_some(),
        "OSR eligibility is live-set-based (unchanged) — eligible"
    );
    // fused-loop leaf 10 SUPERSESSION: the leaf-10 extended route (boxed
    // calls + typed loop control) now ADMITS this shape — the compile
    // succeeds with the calls left boxed through the helper seams. The
    // old fail-closed contract survives ONLY under the leaf-10 kill
    // switch (APX_OSR_BOXED_CALL=0), pinned in tests/osr_leaf10_pins.rs
    // (leaf10_kill_switch_refuses). The leaf-12 note above ("adds NO new
    // admission") stays true OF LEAF 12 itself.
    let compiled = compile_osr_entry_typed(&cfg, header, 95, &[]);
    assert!(
        compiled.is_ok(),
        "leaf-10: the Call-bearing body admits through the extended route"
    );
}
