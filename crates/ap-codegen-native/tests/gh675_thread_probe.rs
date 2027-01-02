//! gh #675 cross-thread stress: compile_tier1 from a spawned worker
//! thread (the tierup compiler-thread shape) while the MAIN thread runs
//! the region-finder probe. On linux CI the tier1_iternext_fused suite
//! runs 4-way parallel and `compile_tier1` declined with
//! "no typed regions (blocks=11 ...)" — a block count the direct
//! `plan_regions` pin (which PASSED on the same run) cannot produce.
//! This probe reproduces the thread-geometry: mono_dict_int_site /
//! mono_dict_global_site read the SUBSCRIPT_SNAPSHOTS thread-local, and
//! compile_tier1 publishes it per call — a concurrent plan_regions on
//! ANOTHER thread never sees the compiler thread's slice. If the
//! region admission (or the decline evidence) is thread-local-fragile,
//! this test goes red exactly like the linux CI run.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Stmt, Target};
use ap_ir::types::TypeLattice;
use std::sync::Barrier;

fn smi_iter_getitem_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            Expr::Name("_KEYS".to_string()),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(
                            Box::new(Expr::Name("_DICT".to_string())),
                            Box::new(Expr::Name("k".to_string())),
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
        Stmt::Return(Some(Expr::Name("hit".to_string()))),
    ]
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

/// compile_tier1 on a WORKER thread while the main thread concurrently
/// calls plan_regions (the 4-way cargo-test geometry). Every worker's
/// install must succeed — the snapshot carriage is per-compile-call
/// scoped and must never observe a foreign thread's clear().
#[test]
fn tier1_compile_on_worker_thread_installs() {
    let f = fn_def(smi_iter_getitem_body());
    let func = std::sync::Arc::new(lower_fn(&f).expect("lower"));
    let snaps = std::sync::Arc::new(hot_snaps(&func));
    let barrier = std::sync::Arc::new(Barrier::new(2));

    let main_regions = {
        let func = func.clone();
        let snaps = snaps.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || -> (usize, Vec<(u32, &'static str)>) {
            // Concurrent finder traffic on a second thread while the
            // worker compiles below (the parallel-suite geometry).
            let info = infer(&func, &snaps);
            let mut last = (0usize, Vec::new());
            for _ in 0..200 {
                set_region_snapshots((*snaps).clone());
                let plan = plan_regions(&func, &info);
                last = (plan.regions.len(), plan.boxed_blocks.clone());
                std::thread::yield_now();
            }
            barrier.wait();
            last
        })
    };

    let worker = {
        let func = func.clone();
        let snaps = snaps.clone();
        std::thread::spawn(move || {
            let mut installs = 0usize;
            let mut declines = Vec::new();
            for i in 0..200u64 {
                match compile_tier1(&func, &snaps, 0x6700 + i) {
                    Ok(Some(t1)) if t1.regions >= 1 => installs += 1,
                    Ok(Some(_)) => declines.push(format!("inst {i}: zero regions")),
                    Ok(None) => declines.push(format!(
                        "inst {i}: declined — {}",
                        ap_codegen_native::clif::take_last_tier1_decline()
                            .unwrap_or_else(|| "none".to_string())
                    )),
                    Err(e) => declines.push(format!("inst {i}: error {e}")),
                }
                std::thread::yield_now();
            }
            (installs, declines)
        })
    };

    barrier.wait();
    let _ = main_regions.join().expect("main-side thread");
    let (installs, declines) = worker.join().expect("worker thread");
    assert_eq!(
        installs, 200,
        "every worker-thread compile must install tier-1; declines: {declines:?}"
    );
}

/// Same shape, single-threaded control: compile_tier1 must also install
/// when the finder was driven on the SAME thread just before (the
/// darwin-green shape).
#[test]
fn tier1_compile_same_thread_control() {
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    assert!(!plan.regions.is_empty(), "control: plan must be non-empty");
    let t1 = compile_tier1(&func, &snaps, 0x6751)
        .expect("compile_tier1")
        .expect("install");
    assert!(t1.regions >= 1);
}
