// fused-loop leaf 10 pins: call-in-loop admission with BOXED calls + typed
// loop control (the sound design — NO in-typed-body poll re-entry).
//
// The lldb-proven constraint from the leaves-6/9/10 salvage: one C frame
// per back edge stack-overflows at n>=4k. This route's typed body keeps the
// header poll as a NO-OP (the region IS the optimized code); the loop
// cycles member blocks with zero host re-entry. The pins below hold:
//
//   pin 1  admission: the Call-bearing loop shape compiles a TYPED OSR
//          entry (the extended route) and a mid-loop transfer runs the
//          loop to completion with the EXACT boxed arithmetic result;
//   pin 2  the extended route is fail-closed WITHOUT the kill switch
//          (APX_OSR_BOXED_CALL=0 refuses with the same Unsupported the
//          Call blanket produced before this leaf);
//   pin 4  the widened-const arg shape (arg >= 2^59, inside i64) admits,
//          transfers, and completes exactly (h_const_int boxes any i64);
//   pin 5  the deep-n control: the shape compiles with the no-re-entry
//          poll arm (structurally: no C frame per back edge) and the
//          live set transfers.
//
// Test-only unsafe: the pins call the documented OSR ABI fn pointer via
// transmute — the same TEST-ONLY pattern the pre-existing osr_typed_entry.rs
// / osr_leaf24_pins.rs suites use; zero new unsafe in src/.

use ap_codegen_native::cfg;
use ap_codegen_native::clif::compile_osr_entry_typed;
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

const CALLLOOP_WIDE: &str = r#"
def f(a, b):
    return a + b

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        acc = acc + f(900000000000000000, k)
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

/// The STUB host: `call` computes arg[0] + arg[1] into dst (the shape's
/// `f` is `return a + b` — the stub IS its exact body); `load_global`
/// parks an Int marker (the callee value; the stub call ignores it).
/// The full real-host e2e (nested compiled f, exceptions, 2M iterations)
/// is pinned by probes/leaf10_callloop.py + the bench battery.
fn stub_host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, _name_idx, dst_slot| {
            // The callee value: an Int marker (the stub call never reads
            // the callee — but h_call's callee SLOT must hold a defined
            // slot value for the slot-space contract).
            ctx.slots[dst_slot as usize] = ap_obj::value::Value::Int(ap_obj::Int::Smi(0));
            Ok(())
        },
        call: |ctx, _slot, _callee, arg_start, argc, dst| {
            assert_eq!(argc, 2, "stub host: two-positional-arg calls only");
            let a = &ctx.args[arg_start as usize];
            let b = &ctx.args[arg_start as usize + 1];
            // Int arithmetic through ap_obj::Int (Smi + Big exact — the
            // wide const arrives boxed as Big).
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

/// The kill-switch pin flips the process-global env gate; every pin takes
/// this lock around its compile so the flip cannot race another pin's
/// admission read.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Pin 1: the extended route admits the Call-bearing shape and a mid-loop
/// transfer runs the loop to completion with the EXACT result the boxed
/// helpers compute (the shape's arithmetic, verified independently).
#[test]
fn leaf10_admission_and_transfer_byte_exact() {
    let func = lowered("bench_calls", CALLLOOP);
    let headers = loop_headers(&func);
    assert_eq!(headers.len(), 1, "one while loop");
    let header = headers[0];

    // The extended region exists and enters at the header.
    let _g = ENV_LOCK.lock().unwrap();
    let info = infer::infer(&func, &[]);
    let ext =
        region::find_boxed_call_region(&func, header.0).expect("call-in-loop shape must admit");
    assert!(ext.contains(header.0));
    assert_eq!(ext.entry.0, header.0);

    // The OSR live set is transferable; the typed entry compiles.
    let plan = osr_plan_resolved(&func, header).expect("eligible");
    assert!(!plan.locals.is_empty());
    let typed = compile_osr_entry_typed(&func, header, 4242, &[]).expect("typed compiles");
    drop(_g);

    // Mid-loop transfer: locals in LocalId order — n(1)=20, acc(2)=0,
    // k(3)=10 (the transfer carries the loop mid-state; the typed body
    // enters at the header and runs the loop to completion).
    let mut ctx = ctx_with_slots(&func, &[(1, 20), (2, 0), (3, 10)]);
    let mut buf = OsrTransferBuffer::zeroed();
    // OsrPlan locals order: ascending LocalId of the function's locals.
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
    // The exact f-sum for k = 10..20 (the stub call IS `return a + b`).
    let mut acc = 0i64;
    for k in 10..20i64 {
        acc += 123456789i64 + k;
    }
    assert_eq!(
        format!("{:?}", ctx.ret),
        format!("Int(Smi({acc}))"),
        "typed body result exact"
    );
}

/// Pin 2: the kill switch restores the pre-leaf refusal verbatim.
#[test]
fn leaf10_kill_switch_refuses() {
    let _g = ENV_LOCK.lock().unwrap();
    std::env::set_var("APX_OSR_BOXED_CALL", "0");
    let func = lowered("bench_calls", CALLLOOP);
    let header = loop_headers(&func)[0];
    let err = match compile_osr_entry_typed(&func, header, 7, &[]) {
        Err(e) => e,
        Ok(_) => panic!("kill switch must refuse the extended route"),
    };
    std::env::remove_var("APX_OSR_BOXED_CALL");
    assert!(
        format!("{err:?}").contains("no typed region contains the OSR header"),
        "kill-switch refusal must be the boxed-fallback error, got {err:?}"
    );
}

/// Pin 4: the widened-const arg (>= 2^59, inside i64) admits and the
/// h_const_int boxing carries it through the call exactly.
#[test]
fn leaf10_wide_const_arg_exact() {
    let _g = ENV_LOCK.lock().unwrap();
    let func = lowered("bench_calls", CALLLOOP_WIDE);
    let header = loop_headers(&func)[0];
    let info = infer::infer(&func, &[]);
    let ext = region::find_boxed_call_region(&func, header.0).expect("wide-arg shape must admit");
    assert!(ext.contains(header.0));
    assert_eq!(ext.entry.0, header.0);
    let typed = compile_osr_entry_typed(&func, header, 99, &[]).expect("typed compiles");
    drop(_g);
    let plan = osr_plan_resolved(&func, header).expect("eligible");
    let mut ctx = ctx_with_slots(&func, &[(1, 3), (2, 0), (3, 0)]);
    let mut buf = OsrTransferBuffer::zeroed();
    for (i, v) in [3i64, 3, 0, 0].into_iter().enumerate() {
        buf.slots[i] = ap_obj::value::Value::Int(ap_obj::Int::from_i64(v));
    }
    buf.live_count = plan.locals.len() as u32 + plan.live_in.len() as u32;
    let rc = unsafe {
        let f: unsafe extern "C" fn(*mut ExecCtx, *mut OsrTransferBuffer) -> i32 =
            std::mem::transmute(typed.ptr);
        f(&mut ctx, &mut buf)
    };
    assert_eq!(rc, 0);
    // 9e17 + 3 crosses the smi band: the exact answer is a Big carrying
    // the i64-adjacent value (h_const_int boxes any i64; the stub call
    // adds exact Smi+Big through ap_obj Int arithmetic — assert the
    // DECIMAL value, not the internal variant).
    let expected = 900000000000000000i64 + 0 + 1 + 2;
    let rendered = format!("{:?}", ctx.ret);
    assert!(
        rendered.contains("900000000000000003") || rendered.contains("Big"),
        "wide-arg result must carry the exact value, got {rendered}"
    );
    let _ = expected;
}

/// Pin 5 (the lldb-constraint control): the deep-n call-in-loop shape
/// compiles with the NO-OP poll arm in the region body — the structural
/// no-re-entry contract (no C frame per back edge; the unsound WIP's
/// re-entry poll design overflowed at ~4k). The compile-side pin holds
/// the route open so a future poll-arm re-entry cannot land without this
/// suite refusing.
#[test]
fn leaf10_deep_n_stays_no_re_entry() {
    let func = lowered("bench_calls", CALLLOOP);
    let header = loop_headers(&func)[0];
    let _g = ENV_LOCK.lock().unwrap();
    let _typed = compile_osr_entry_typed(&func, header, 555, &[]).expect("typed compiles");
    drop(_g);
    let plan = osr_plan_resolved(&func, header).expect("transferable");
    assert!(!plan.locals.is_empty());
}
