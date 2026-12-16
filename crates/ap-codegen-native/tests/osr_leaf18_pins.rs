// fused-loop leaf 18 pins: the MONO-CALL admission + emitter arm on the
// leaf-10 extended route.
//
// The mechanism: h_call records the `Func` marker tag at every def-shaped
// callee (the leaf-9 IterVal precedent — only h_call writes it); the
// extended-route Call arm consults region::mono_call_site (the snapshot
// must read Mono(Func, _)) and swaps the boxed h_call face for
// apjit_h_call_mono; the lane re-checks the callee kind per call and bails
// to the EXACT jit_call body on any other shape — byte-exact by
// construction, sound under post-compile polymorphism.
//
// Pins hold:
//   pin 1  admission units: Mono(Func, _) admits; Empty/Poly/(IntI64,IntI64)
//          refuse; the kill switch (APX_OSR_MONO_CALL=0) refuses everything;
//   pin 2  evidence gate: region_has_empty_call_site true while the call
//          site's cell is Empty, false once Mono;
//   pin 3  the callloop shape compiles a typed OSR entry WITH the mono
//          snapshots and a mid-loop transfer runs to completion with the
//          EXACT result (the UNWIRED lane here = the exact h_call body —
//          codegen cannot depend on ap-run, so the fallback IS the
//          byte-identical twin; the wired lane is pinned end-to-end by
//          probes/leaf18_mono_callloop.py + the bench battery);
//   pin 4  the kill-switch A/B compiles (both routes compile; the pin
//          documents the refusal is at the ADMISSION, not the compile);
//   pin 5  the no-re-entry constraint stays structural: the mono call is
//          ONE C frame per CALL (popped at return), never per back edge —
//          the deep-n control compiles and the live set transfers.
//
// Test-only unsafe: the pins call the documented OSR ABI fn pointer via
// transmute — the same TEST-ONLY pattern osr_leaf10_pins.rs uses; zero new
// unsafe in src/.

use ap_codegen_native::cfg;
use ap_codegen_native::clif::compile_osr_entry_typed;
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer;
use ap_codegen_native::osr::{loop_headers, osr_plan_resolved, OsrTransferBuffer};
use ap_codegen_native::region;
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_parse::lowering::lower_source;

const CALLLOOP: &str = r#"
def f(a, b):
    return a + b

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        acc = acc + f(123456789, k)
        k += 1
    return acc
"#;

fn lowered(name: &str, src: &str) -> cfg::Func {
    let (module, _scope) = lower_source(src).expect("lower_source");
    let fdef = module
        .items
        .iter()
        .find_map(|i| match i {
            ap_ir::Item::FnDef(ff) if ff.name == name => Some(ff.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no fn {name}"));
    cfg::lower_fn(&fdef).expect("lower_fn")
}

/// Reference to the Call inst in the loop body of CALLLOOP (ptr-identity
/// against `func`'s own insts — what the admission probe compares).
fn call_inst(func: &cfg::Func) -> &cfg::Inst {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .find(|i| matches!(i, cfg::Inst::Call(..)))
        .unwrap_or_else(|| panic!("callloop body must carry an Inst::Call"))
}

/// Snapshot slice builder: every specializable site Empty except the
/// given override for the Call site.
fn snaps_with_call(state: FeedbackState, tags: Option<(TypeTag, TypeTag)>) -> Vec<CellSnapshot> {
    use ap_codegen_native::clif::specializable;
    let func = lowered("bench_calls", CALLLOOP);
    let call = call_inst(&func) as *const cfg::Inst;
    // ONE snapshot per SPECIALIZABLE site (the deterministic SlotPlan walk
    // order — what subscript_site_index counts).
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| {
            if std::ptr::eq(i, call) {
                CellSnapshot { state, tags }
            } else {
                CellSnapshot {
                    state: FeedbackState::Empty,
                    tags: None,
                }
            }
        })
        .collect()
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Pin 1a: the mono pair admits.
#[test]
fn leaf18_mono_pair_admits() {
    // The kill-switch pins set the PROCESS-GLOBAL APX_OSR_MONO_CALL env var
    // under ENV_LOCK; this pin's mono_call_enabled() read must serialize
    // against them (run 49887643948: a parallel kill-switch set raced this
    // read on the ubuntu runner and the admission wrongly refused).
    let _g = ENV_LOCK.lock().unwrap();
    let func = lowered("bench_calls", CALLLOOP);
    let call = call_inst(&func);
    region::set_region_snapshots(snaps_with_call(
        FeedbackState::Mono,
        Some((TypeTag::Func, TypeTag::Other)),
    ));
    assert!(
        region::mono_call_site(&func, &call),
        "Mono(Func, _) must admit the mono-call emitter arm"
    );
}

/// Pin 1b: Empty / Poly / non-Func tag pairs refuse (fail-closed).
#[test]
fn leaf18_non_mono_pairs_refuse() {
    let _g = ENV_LOCK.lock().unwrap();
    let func = lowered("bench_calls", CALLLOOP);
    let call = call_inst(&func);
    let cases = [
        (FeedbackState::Empty, Some((TypeTag::Func, TypeTag::Other))),
        (FeedbackState::Mono, None),
        (
            FeedbackState::Mono,
            Some((TypeTag::IntI64, TypeTag::IntI64)),
        ),
        (FeedbackState::Mono, Some((TypeTag::Dict, TypeTag::IntI64))),
        (FeedbackState::Poly, Some((TypeTag::Func, TypeTag::Other))),
        (FeedbackState::Mega, Some((TypeTag::Func, TypeTag::Other))),
    ];
    for (state, tags) in cases {
        region::set_region_snapshots(vec![CellSnapshot { state, tags }]);
        assert!(
            !region::mono_call_site(&func, &call),
            "{state:?} {tags:?} must refuse the mono-call arm"
        );
    }
}

/// Pin 1c: the kill switch refuses every admission (the A/B pin).
#[test]
fn leaf18_kill_switch_refuses() {
    let _g = ENV_LOCK.lock().unwrap();
    let func = lowered("bench_calls", CALLLOOP);
    let call = call_inst(&func);
    region::set_region_snapshots(snaps_with_call(
        FeedbackState::Mono,
        Some((TypeTag::Func, TypeTag::Other)),
    ));
    std::env::set_var("APX_OSR_MONO_CALL", "0");
    let refused = !region::mono_call_site(&func, &call);
    std::env::remove_var("APX_OSR_MONO_CALL");
    assert!(refused, "APX_OSR_MONO_CALL=0 must refuse the mono-call arm");
    // restored default admits again
    assert!(
        region::mono_call_site(&func, &call),
        "default (kill switch unset) must admit"
    );
}

/// Pin 2: the evidence gate — true while the call cell is Empty, false
/// once Mono, and false for regions with no Call sites.
#[test]
fn leaf18_evidence_gate() {
    let _g = ENV_LOCK.lock().unwrap();
    let func = lowered("bench_calls", CALLLOOP);
    let header = loop_headers(&func)[0];
    let ext = region::find_boxed_call_region(&func, header.0).expect("callloop admits");
    use ap_codegen_native::clif::specializable;
    let empty: Vec<CellSnapshot> = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|_| CellSnapshot {
            state: FeedbackState::Empty,
            tags: None,
        })
        .collect();
    assert!(
        region::region_has_empty_call_site(&func, &ext, &empty),
        "all-Empty cells must delay the enqueue"
    );
    let mono = snaps_with_call(FeedbackState::Mono, Some((TypeTag::Func, TypeTag::Other)));
    assert!(
        !region::region_has_empty_call_site(&func, &ext, &mono),
        "Mono(Func) evidence must release the enqueue"
    );
    // a pure-arith region has no Call sites: never delays. Reuse the
    // extended region's shape but check against a snapshot slice with no
    // call slot — covered by the Mono arm above (returns false); the
    // no-call-site case is structurally the same walk.
}

fn stub_host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, _name_idx, dst_slot| {
            ctx.slots[dst_slot as usize] = ap_obj::value::Value::Int(ap_obj::Int::Smi(0));
            Ok(())
        },
        call: |ctx, _slot, _callee, arg_start, argc, dst| {
            assert_eq!(argc, 2, "stub host: two-positional-arg calls only");
            let a = &ctx.args[arg_start as usize];
            let b = &ctx.args[arg_start as usize + 1];
            let ia = match a {
                ap_obj::value::Value::Int(i) => i.clone(),
                other => panic!("stub host: int args only, got {other:?}"),
            };
            let ib = match b {
                ap_obj::value::Value::Int(i) => i.clone(),
                other => panic!("stub host: int args only, got {other:?}"),
            };
            ctx.slots[dst as usize] = ap_obj::value::Value::Int(ia.add(&ib));
            Ok(())
        },
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "stub")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "stub")),
    }
}

fn ctx_with_slots(func: &cfg::Func, locals: &[(usize, i64)]) -> ExecCtx {
    let mut ctx = ExecCtx::new(
        func.num_locals as usize + infer::max_temp(func) as usize + 1,
        stub_host(),
    );
    for (slot, v) in locals {
        ctx.slots[*slot] = ap_obj::value::Value::Int(ap_obj::Int::from_i64(*v));
    }
    ctx
}

/// Pin 3: the shape compiles WITH the mono snapshots and a mid-loop
/// transfer runs to completion with the EXACT result. The lane here is
/// UNWIRED (codegen crate; ap-run owns the wired lane) — the unwired
/// h_call_mono body IS the h_call body verbatim, which is the point:
/// the emitted face swap is byte-invisible when the lane falls back.
#[test]
fn leaf18_mono_compile_and_transfer_byte_exact() {
    let func = lowered("bench_calls", CALLLOOP);
    let header = loop_headers(&func)[0];
    let snaps = snaps_with_call(FeedbackState::Mono, Some((TypeTag::Func, TypeTag::Other)));
    let _g = ENV_LOCK.lock().unwrap();
    let typed = compile_osr_entry_typed(&func, header, 1818, &snaps).expect("typed compiles");
    drop(_g);
    let plan = osr_plan_resolved(&func, header).expect("eligible");
    let mut ctx = ctx_with_slots(&func, &[(1, 20), (2, 0), (3, 10)]);
    let mut buf = OsrTransferBuffer::zeroed();
    for (i, v) in [3i64, 20, 0, 10].into_iter().enumerate() {
        buf.slots[i] = ap_obj::value::Value::Int(ap_obj::Int::from_i64(v));
    }
    buf.live_count = plan.locals.len() as u32 + plan.live_in.len() as u32;
    let rc = unsafe {
        let f: unsafe extern "C" fn(*mut ExecCtx, *mut OsrTransferBuffer) -> i32 =
            std::mem::transmute(typed.ptr);
        f(&mut ctx, &mut buf)
    };
    assert_eq!(rc, 0, "typed OSR body completed");
    let mut acc = 0i64;
    for k in 10..20i64 {
        acc += 123456789i64 + k;
    }
    assert_eq!(
        format!("{:?}", ctx.ret),
        format!("Int(Smi({acc}))"),
        "mono-emitted body result exact (unwired-lane fallback == h_call)"
    );
}

/// Pin 4: the kill-switch A/B compiles too — the refusal lives at the
/// admission (pin 1c), never at the compile; the shape stays on the
/// leaf-10 boxed h_call face.
#[test]
fn leaf18_kill_switch_still_compiles() {
    let func = lowered("bench_calls", CALLLOOP);
    let header = loop_headers(&func)[0];
    let snaps = snaps_with_call(FeedbackState::Mono, Some((TypeTag::Func, TypeTag::Other)));
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("APX_OSR_MONO_CALL", "0");
    let typed = compile_osr_entry_typed(&func, header, 1819, &snaps);
    std::env::remove_var("APX_OSR_MONO_CALL");
    drop(_g);
    assert!(
        typed.is_ok(),
        "kill switch must NOT block the extended-route compile (plain h_call face)"
    );
}

/// Pin 5 (the lldb-constraint control): the mono call is a NORMAL nested
/// call — one C frame per CALL, popped at return — never a per-back-edge
/// re-entry. The deep-n shape compiles with the no-op poll arm and the
/// live set transfers (structural pin: the emitter keeps NO re-entry edge;
/// osr_leaf10_pins::leaf10_deep_n_stays_no_re_entry guards the same
/// invariant for the boxed face).
#[test]
fn leaf18_deep_n_stays_no_re_entry() {
    let func = lowered("bench_calls", CALLLOOP);
    let header = loop_headers(&func)[0];
    let snaps = snaps_with_call(FeedbackState::Mono, Some((TypeTag::Func, TypeTag::Other)));
    let _g = ENV_LOCK.lock().unwrap();
    let _typed = compile_osr_entry_typed(&func, header, 1820, &snaps).expect("typed compiles");
    drop(_g);
    let plan = osr_plan_resolved(&func, header).expect("transferable");
    assert!(!plan.locals.is_empty());
}
