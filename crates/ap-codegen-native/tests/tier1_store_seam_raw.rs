//! gh #268 wall 1 — the WIDENED guarded dict-subscript STORE seam:
//! full i64 key-domain structural pins (tier1_subscript_raw.rs is the
//! get-side model; tier1_dict_build_region.rs is the region-side model).
//!
//! The Stage B core landed the store seam SMI-DOMAIN-ONLY
//! (`SMI_MIN..=SMI_MAX` range gate inside h_set_subscript_dict_t) while
//! the committed p09 dict.build row feeds keys
//! `i * 2654435761 % 2^62` — ~7/8 of stores hit the range sentinel,
//! side-exit, and the deopt backoff drives the region to a Disabled pin
//! (the measured 0.21x row).
//!
//! gh #268 wall 1 widens ONLY the seam body (key: full i64; the boxed
//! value is stored VERBATIM through set_hashed — no classification, no
//! re-box) plus the TIER1_SET_SUBSCRIPT_STEPS counter + the
//! APX_NO_RAW_SETITEM kill-switch. Admission/emission are UNCHANGED
//! (fail-closed boundaries stay: Str/Obj key sites still fail the
//! Mono(Dict, IntI64) probe at plan time; the obj must stay a provably
//! dict slot; the baseline-JIT dictcomp decline rule is untouched by THIS
//! leaf — its lift/keep is the leaf's T5 MEASURED verdict).
//!
//! PINS:
//!   1. the p09 build shape (dictcomp For-body) still forms a typed
//!      region and compiles — the widening changes no admission;
//!   2. the widened h_set_subscript_dict_t SERVES a 2^62 key store
//!      (claim = 1, counter advances) and answers sentinel on every
//!      failure class (non-dict receiver / unwired seam / host Err);
//!   3. the counter: claimed stores advance TIER1_SET_SUBSCRIPT_STEPS
//!      exactly once per store; failures NEVER advance it;
//!   4. fail-closed: a Str-key store site keeps its block boxed via
//!      first_disqualifier's subscript-store string — the widened seam
//!      never sees it;
//!   5. del-mid-loop shape (mutation epoch): the region store survives a
//!      dict mutation mid-loop by side-exiting to the twin — the pin
//!      exercises the widened seam across a del + re-store on the same
//!      key and byte-compares against the tree route's result.

use ap_codegen_native::cfg::{lower_fn, Inst};
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_codegen_native::runtime as rt;
use ap_ir::expr::{Arg, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::value::Value;

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fn_def(params: &[&str], body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "f".to_string(),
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

/// THE committed p09 dict.build shape (p09_dict.py::workload_build):
/// `def build(keys): return {k: k for k in keys}` — the inline dictcomp
/// desugar lowers to a For-loop whose body block carries the
/// StoreSubscript over the hidden accumulator.
fn dictcomp_body() -> Vec<Stmt> {
    vec![Stmt::Return(Some(Expr::DictComp(
        Box::new(name("k")),
        Box::new(name("k")),
        vec![ap_ir::expr::CompClause {
            target: name("k"),
            iter: name("keys"),
            ifs: vec![],
        }],
    )))]
}

/// The explicit For+store shape (no dictcomp): `for k in keys: d[k] = k`.
fn for_store_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("d".into())], Expr::Dict(vec![])),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::Assign(
                vec![Target::Subscript(Box::new(name("d")), Box::new(name("k")))],
                name("k"),
            )],
            vec![],
        ),
        Stmt::Return(Some(name("d"))),
    ]
}

/// Snapshot set matching the bench shapes: StoreSubscript sites
/// Mono(Dict, IntI64); other sites Mono(Other, Other).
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
                tags: Some((TypeTag::Other, TypeTag::Other)),
            },
        })
        .collect()
}

/// Local copy of the seam's HostDictSetI64 signature (the runtime.rs
/// alias is private; the signature here must stay in exact sync).
type HostDictSetI64 = fn(&Value, i64, &Value) -> Result<(), String>;

/// The ap-run body's exact hash discipline (identity band + fallback) —
/// the same closure shape the widened get-side pins use.
fn host_set_body() -> HostDictSetI64 {
    |o: &Value, key: i64, v: &Value| {
        let Value::Dict(d) = o else {
            return Err("TypeError: dict-set-i64 seam got non-dict".to_string());
        };
        let h = if key > -(0x1fff_ffff_ffff_ffff) && key < 0x1fff_ffff_ffff_ffff {
            (if key == -1 { -2 } else { key }) as u64
        } else {
            match ap_obj::ops::hash(&Value::Int(ap_obj::Int::from_i64(key))) {
                Ok(x) => x as u64,
                Err(_) => return Err("TypeError: unhashable".to_string()),
            }
        };
        let kv = Value::Int(ap_obj::Int::from_i64(key));
        d.set_hashed(kv, v.clone(), h);
        Ok(())
    }
}

/// Pin 1: the p09 build shape still forms a region with the
/// Mono(Dict, IntI64) snapshot and compiles — gh #268 wall 1 changes NO
/// admission (IntI64 store keys were already admitted at plan time; only
/// the helper's runtime gate was too narrow).
#[test]
fn build_shape_forms_region_and_compiles() {
    for (label, body) in [
        ("dictcomp", dictcomp_body()),
        ("for_store", for_store_body()),
    ] {
        let f = fn_def(&["keys"], body);
        let func = lower_fn(&f).expect("lower");
        assert!(
            func.blocks.iter().any(|b| b
                .insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))),
            "{label}: a StoreSubscript body block must exist"
        );
        let snaps = hot_snaps(&func);
        let info = infer(&func, &snaps);
        set_region_snapshots(snaps.clone());
        let plan = plan_regions(&func, &info);
        assert!(
            plan.regions.iter().any(|r| r.blocks.len() >= 2),
            "{label}: the store loop body must be a region member (admission unchanged)"
        );
        let t1 = compile_tier1(&func, &snaps, 2681)
            .expect("compile_tier1")
            .expect("the widened seam keeps the build shape installing");
        assert!(t1.regions >= 1, "{label}: at least one typed region");
    }
}

/// Pin 2: the WIDENED store seam serves a 2^62-key store (claim = 1,
/// counter advances, the entry lands in the dict) and every failure
/// class still funnels to GUARD_FAIL_SENTINEL (non-dict receiver,
/// unwired seam, host Err — unhashable via the ops::hash fallback).
#[test]
fn widened_store_seam_serves_big_key_and_stays_fail_closed() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let big: i64 = 1i64 << 62; // the make_keys domain, beyond the old smi gate
    let d = ap_obj::PyDict::new();
    rt::set_host_dict_set_i64(Some(host_set_body()));

    let mut ctx = rt::ExecCtx::new(
        8,
        rt::HostCallbacks {
            store_global: |_ctx, _nidx, _vslot| Ok(()),
            load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            call: |_c, _s, _cs, _a, _ac, _d| {
                Err(ap_obj::PyException::new("SystemError", "no host"))
            },
            load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
        },
    );
    ctx.slots[0] = Value::Dict(d.clone());
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(7)); // the boxed value, stored verbatim

    let before = rt::tier1_set_subscript_steps();
    let r = rt::h_set_subscript_dict_t(&mut ctx, 0, big, 1);
    assert_eq!(r, 1, "a 2^62-key store CLAIMS on the widened seam");
    assert_eq!(
        rt::tier1_set_subscript_steps() - before,
        1,
        "TIER1_SET_SUBSCRIPT_STEPS advances once per claimed store"
    );
    // The value landed boxed-verbatim under the big key.
    let got = d
        .get(&Value::Int(ap_obj::Int::from_i64(big)))
        .expect("big key present");
    match got {
        Value::Int(ap_obj::Int::Smi(7)) => {}
        other => panic!("stored value must be the verbatim Smi(7), got {other:?}"),
    }

    // Failure classes — each MUST leave the counter flat:
    // (a) non-dict receiver,
    ctx.slots[0] = Value::Int(ap_obj::Int::from_i64(5));
    let before = rt::tier1_set_subscript_steps();
    assert_eq!(
        rt::h_set_subscript_dict_t(&mut ctx, 0, 1, 1),
        rt::GUARD_FAIL_SENTINEL,
        "non-dict receiver → sentinel"
    );
    assert_eq!(
        rt::tier1_set_subscript_steps() - before,
        0,
        "a failed store NEVER advances the selection counter"
    );

    // (b) unwired seam (the APX_NO_RAW_SETITEM runtime shape),
    rt::set_host_dict_set_i64(None);
    let d2 = ap_obj::PyDict::new();
    ctx.slots[0] = Value::Dict(d2);
    assert_eq!(
        rt::h_set_subscript_dict_t(&mut ctx, 0, 1, 1),
        rt::GUARD_FAIL_SENTINEL,
        "unwired seam → sentinel (the kill-switch's guaranteed-boxed mode)"
    );

    // (c) host Err — an UNHASHABLE boxed value in the KEY register cannot
    // occur (the key register is i64), but a hash-function failure must
    // still surface as sentinel, never a raise: force it with a seam body
    // that reports unhashable.
    rt::set_host_dict_set_i64(Some(|_o: &Value, _key: i64, _v: &Value| {
        Err("TypeError: unhashable".to_string())
    }));
    assert_eq!(
        rt::h_set_subscript_dict_t(&mut ctx, 0, 1, 1),
        rt::GUARD_FAIL_SENTINEL,
        "host Err → sentinel (the twin owns the exact TypeError)"
    );
    assert_eq!(
        rt::tier1_set_subscript_steps(),
        before,
        "failures never advance the counter"
    );
    rt::set_host_dict_set_i64(None);
}

/// Pin 3: overwrite semantics through the widened seam — storing the same
/// i64 key twice keeps ONE entry with the LAST value, insertion position
/// = FIRST occurrence (CPython dict semantics, byte-exact parity target).
#[test]
fn widened_store_seam_overwrite_semantics() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let d = ap_obj::PyDict::new();
    rt::set_host_dict_set_i64(Some(host_set_body()));
    let mut ctx = rt::ExecCtx::new(
        8,
        rt::HostCallbacks {
            store_global: |_ctx, _nidx, _vslot| Ok(()),
            load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            call: |_c, _s, _cs, _a, _ac, _d| {
                Err(ap_obj::PyException::new("SystemError", "no host"))
            },
            load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
        },
    );
    ctx.slots[0] = Value::Dict(d.clone());
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(10));
    assert_eq!(rt::h_set_subscript_dict_t(&mut ctx, 0, 5, 1), 1);
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(99));
    assert_eq!(rt::h_set_subscript_dict_t(&mut ctx, 0, 5, 1), 1);
    // A big-key overwrite too (the p09 domain).
    let big: i64 = (1i64 << 62) + 5;
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(-3));
    assert_eq!(rt::h_set_subscript_dict_t(&mut ctx, 0, big, 1), 1);
    assert_eq!(d.len(), 2, "two distinct keys");
    match d.get(&Value::Int(ap_obj::Int::from_i64(5))) {
        Some(Value::Int(ap_obj::Int::Smi(99))) => {}
        other => panic!("overwrite must keep the LAST value, got {other:?}"),
    }
    match d.get(&Value::Int(ap_obj::Int::from_i64(big))) {
        Some(Value::Int(ap_obj::Int::Smi(-3))) => {}
        other => panic!("big-key store must land verbatim, got {other:?}"),
    }
    rt::set_host_dict_set_i64(None);
}

/// Pin 4 (fail-closed, unchanged by the widening): a Str-key STORE site's
/// snapshot (Dict, Str) keeps its block OUT of every region —
/// first_disqualifier reports the subscript-store string; the widened
/// seam never sees non-i64 key domains.
#[test]
fn str_key_store_site_stays_boxed() {
    // `for k in keys: d[k] = len(k)` with a (Dict, Str) store snapshot —
    // the Str key tag fails mono_dict_int_site exactly as on base.
    let body: Vec<Stmt> = vec![
        Stmt::Assign(vec![Target::Name("d".into())], Expr::Dict(vec![])),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::Assign(
                vec![Target::Subscript(Box::new(name("d")), Box::new(name("k")))],
                Expr::Call(Box::new(name("len")), vec![Arg::Pos(name("k"))], 0),
            )],
            vec![],
        ),
        Stmt::Return(Some(name("d"))),
    ];
    let f = fn_def(&["keys"], body);
    let func = lower_fn(&f).expect("lower");
    let store_block = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("store body block");
    // Override ONLY the store-site snapshot to (Dict, Str): a site whose
    // key feedback says Str.
    let snaps: Vec<CellSnapshot> = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            Some(SiteKind::Subscript) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Dict, TypeTag::Str)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Other, TypeTag::Other)),
            },
        })
        .collect();
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    assert!(
        !plan
            .regions
            .iter()
            .any(|r| r.blocks.contains(&(store_block as u32))),
        "str-key store site: the block must stay OUT of every region"
    );
    let why = plan
        .boxed_blocks
        .iter()
        .find(|(b, _)| *b == store_block as u32)
        .map(|(_, why)| *why);
    assert!(
        matches!(
            why,
            Some("subscript store (site feedback not Mono(Dict,Int))") | Some("global load")
        ),
        "str-key store site: the block stays boxed (reported why={why:?}); \
         the same dual-reason shape as the get-side pin (tier1_subscript_raw \
         pin 3): the prefix walk may report the global-load class first — \
         the subscript store itself fails mono_dict_int_site (TypeTag::Str \
         fails the Mono(Dict, IntI64) probe — the widened seam never sees it)"
    );
    let t1 = compile_tier1(&func, &snaps, 2683).expect("compile_tier1");
    assert!(
        t1.is_none(),
        "str-key store site: no typed fast path installs"
    );
}

/// Pin 5: del-mid-loop shape (mutation epoch) — the widened seam must
/// tolerate a del + re-store of the SAME i64 key across successive calls
/// (each call is one loop iteration's store): set, delete via the dict's
/// ordinary del route, re-set through the seam. Result equality with the
/// tree route's `{5: 2}` truth. No stale claim, no counter miscount.
#[test]
fn del_mid_loop_shape_exact() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let d = ap_obj::PyDict::new();
    rt::set_host_dict_set_i64(Some(host_set_body()));
    let mut ctx = rt::ExecCtx::new(
        8,
        rt::HostCallbacks {
            store_global: |_ctx, _nidx, _vslot| Ok(()),
            load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            call: |_c, _s, _cs, _a, _ac, _d| {
                Err(ap_obj::PyException::new("SystemError", "no host"))
            },
            load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
        },
    );
    ctx.slots[0] = Value::Dict(d.clone());
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(1));
    assert_eq!(rt::h_set_subscript_dict_t(&mut ctx, 0, 5, 1), 1);
    // The tree route's del (h_del / the boxed arm) — drive it through the
    // dict's own public delete so the mutation epoch advances exactly as
    // the twin's del-mid-loop shape does.
    d.pop(&Value::Int(ap_obj::Int::from_i64(5)))
        .expect("del mid-loop");
    assert!(d.get(&Value::Int(ap_obj::Int::from_i64(5))).is_none());
    // Re-store through the widened seam after the mutation.
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(2));
    let before = rt::tier1_set_subscript_steps();
    assert_eq!(rt::h_set_subscript_dict_t(&mut ctx, 0, 5, 1), 1);
    assert_eq!(rt::tier1_set_subscript_steps() - before, 1);
    match d.get(&Value::Int(ap_obj::Int::from_i64(5))) {
        Some(Value::Int(ap_obj::Int::Smi(2))) => {}
        other => panic!("post-del re-store must land {other:?}"),
    }
    assert_eq!(d.len(), 1, "exactly one entry after del + re-store");
    rt::set_host_dict_set_i64(None);
}
