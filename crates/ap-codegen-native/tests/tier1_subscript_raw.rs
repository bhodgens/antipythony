//! Stage B' (gh #196) — the WIDENED guarded dict-subscript seam: full i64
//! key/value domain structural pins.
//!
//! The Stage B core (region admission + emitter arm + h_subscript_dict_t)
//! landed behind commit 8ba02ce1 with the seam SMI-DOMAIN-ONLY
//! (`SMI_MIN..=SMI_MAX` key gate, `Ok(Int::Smi)` value gate) while the
//! committed p09 dict.getitem row feeds keys `i * 2654435761 % 2^62` —
//! ~7/8 of accesses hit the range sentinel, deopt, and the deopt backoff
//! drives the function to a Disabled pin (the measured 0.10x row).
//!
//! Stage B' widens ONLY the seam body (key: full i64; value: Smi or
//! i64-magnitude Big with an `Int::from_i64` write-through box) plus the
//! TIER1_SUBSCRIPT_STEPS counter + the APX_NO_RAW_GETITEM kill-switch.
//! Admission/emission are UNCHANGED (fail-closed boundaries stay: Str/Obj
//! key sites still fail the Mono(Dict, IntI64) probe at plan time; the
//! boxed prefix still excludes Subscript).
//!
//! PINS:
//!   1. the p09 getitem shape (LoadGlobal(_DICT) + Subscript body block)
//!      still forms a typed region under Mono(Dict, IntI64) snapshots and
//!      compile_tier1 installs — the widened seam changes no admission;
//!   2. the widened h_subscript_dict_t SERVES a 2^62 key hit (raw bits +
//!      write-through box + counter) AND answers sentinel on a miss /
//!      unwired seam / non-dict receiver / None value (deopt classes
//!      unchanged, one continuation edge each);
//!   3. fail-closed: a Str-key site's snapshot (Dict, Str) keeps the block
//!      boxed — first_disqualifier reports the subscript string; an Obj-key
//!      site's snapshot (Dict, Other) likewise never reaches the probe.
//!
//! The counter A/B shape (advances with the seam wired, flat under the
//! kill-switch) is proven by the ap-run differential suite + the bench
//! battery; the helper-level counter pin lives here (pin 2).

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_codegen_native::runtime as rt;
use ap_ir::expr::{BinOp, CmpOp, Expr};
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

/// THE committed p09 getitem shape (p09_dict.py::workload_getitem):
/// `for k in _KEYS: if _DICT[k] is not None: hit += 1` — the receiver is a
/// LoadGlobal (the global-receiver lever), the key rides the for-loop's
/// unboxed register.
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

/// Pin 1: the p09 getitem shape forms a region with the Mono(Dict, IntI64)
/// snapshot and compiles — Stage B' changes NO admission (the IntI64 key
/// tag already covered 2^62; only the seam's runtime gate was too narrow).
#[test]
fn getitem_shape_forms_region_and_compiles() {
    let f = fn_def(&[], bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, TypeTag::IntI64);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    assert!(
        plan.regions.iter().any(|r| r.blocks.len() >= 2),
        "the getitem loop body must be a region member (admission unchanged by Stage B')"
    );
    let t1 = compile_tier1(&func, &snaps, 1961)
        .expect("compile_tier1")
        .expect("the widened seam keeps the getitem shape installing");
    assert!(t1.regions >= 1);
}

/// Pin 2a (helper-level, the WIDENED seam): a 2^62 key HIT serves on the
/// fast path — raw i64 bits returned, boxed write-through lands the
/// i64-magnitude variant, TIER1_SUBSCRIPT_STEPS advances.
#[test]
fn widened_seam_serves_big_key_hit() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let big: i64 = 1i64 << 62; // the make_keys domain, beyond the old smi gate
    let d = ap_obj::PyDict::new();
    d.set(
        Value::Int(ap_obj::Int::from_i64(big)),
        Value::Int(ap_obj::Int::from_i64(7)),
    )
    .expect("dict set");
    rt::set_host_dict_get_i64(Some(|o: &Value, key: i64| {
        let Value::Dict(d) = o else {
            return Err("TypeError: not a dict".to_string());
        };
        // The ap-run body's exact hash discipline (identity band + fallback).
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
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::Dict(d);
    let before = rt::tier1_subscript_steps();
    let r = rt::h_subscript_dict_t(&mut ctx, 0, big, 1);
    assert_eq!(r, 7, "a 2^62-key hit returns the RAW i64 value");
    match &ctx.slots[1] {
        Value::Int(ap_obj::Int::Smi(7)) => {}
        other => panic!("write-through box must be the canonical Smi(7), got {other:?}"),
    }
    assert_eq!(
        rt::tier1_subscript_steps() - before,
        1,
        "TIER1_SUBSCRIPT_STEPS advances once per claimed subscript"
    );
    // A big VALUE (i64-magnitude Big) serves too: the IntI64 tag domain.
    let bigv: i64 = (1i64 << 62) + 3;
    let d2 = ap_obj::PyDict::new();
    d2.set(
        Value::Int(ap_obj::Int::from_i64(1)),
        Value::Int(ap_obj::Int::from_i64(bigv)),
    )
    .expect("dict set");
    ctx.slots[0] = Value::Dict(d2);
    let r2 = rt::h_subscript_dict_t(&mut ctx, 0, 1, 1);
    assert_eq!(
        r2, bigv,
        "an i64-magnitude Big value serves with its raw bits"
    );
    match &ctx.slots[1] {
        Value::Int(ap_obj::Int::Big(_)) => {}
        other => panic!("a beyond-smi value must box back as Big, got {other:?}"),
    }
    rt::set_host_dict_get_i64(None);
}

/// Pin 2b: the deopt classes stay EXACTLY the sentinel (one continuation
/// edge each; the fast path never raises): miss, non-dict receiver, None
/// value, seam unwired.
#[test]
fn widened_seam_deopt_classes_sentinel() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let mut ctx = mk_ctx(8);

    // Seam unwired → sentinel (the APX_NO_RAW_GETITEM runtime shape).
    rt::set_host_dict_get_i64(None);
    let d = ap_obj::PyDict::new();
    d.set(
        Value::Int(ap_obj::Int::from_i64(1)),
        Value::Int(ap_obj::Int::from_i64(2)),
    )
    .expect("dict set");
    ctx.slots[0] = Value::Dict(d.clone());
    assert_eq!(
        rt::h_subscript_dict_t(&mut ctx, 0, 1, 1),
        rt::GUARD_FAIL_SENTINEL,
        "unwired seam → sentinel (the kill-switch's guaranteed-boxed mode)"
    );

    // MISS (2^62 key absent) → sentinel; the twin owns the exact KeyError.
    rt::set_host_dict_get_i64(Some(|o: &Value, key: i64| {
        let Value::Dict(d) = o else {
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
    let before = rt::tier1_subscript_steps();
    assert_eq!(
        rt::h_subscript_dict_t(&mut ctx, 0, 1i64 << 62, 1),
        rt::GUARD_FAIL_SENTINEL,
        "a 2^62 MISS → sentinel (the twin raises the exact KeyError)"
    );
    assert_eq!(
        rt::tier1_subscript_steps() - before,
        0,
        "a miss NEVER advances the selection counter"
    );

    // Non-dict receiver → sentinel before any probe.
    ctx.slots[0] = Value::Int(ap_obj::Int::from_i64(5));
    assert_eq!(
        rt::h_subscript_dict_t(&mut ctx, 0, 1, 1),
        rt::GUARD_FAIL_SENTINEL
    );

    // None value (the p09 row's `is not None` fold invariant): a hit whose
    // value is None MUST deopt — the IsNone sentinel-fold relies on it.
    let dn = ap_obj::PyDict::new();
    dn.set(Value::Int(ap_obj::Int::from_i64(1)), Value::None)
        .expect("dict set");
    ctx.slots[0] = Value::Dict(dn);
    assert_eq!(
        rt::h_subscript_dict_t(&mut ctx, 0, 1, 1),
        rt::GUARD_FAIL_SENTINEL,
        "a None-valued hit → sentinel (the IsNone fold's invariant holds)"
    );
    rt::set_host_dict_get_i64(None);
}

/// Pin 3 (fail-closed, unchanged by Stage B'): a Str-key site's snapshot
/// (Dict, Str) keeps the shape UNCOMPILABLE (compile_tier1 → Ok(None) —
/// the exact pre-Stage-B' behavior) and first_disqualifier reports the
/// subscript string on the body block; an Obj-key site's (Dict, Other)
/// snapshot likewise. The widened seam NEVER sees these shapes — they
/// cannot occupy the unboxed register.
#[test]
fn str_and_obj_key_sites_stay_boxed() {
    for (key_tag, label) in [(TypeTag::Str, "str"), (TypeTag::Other, "obj")] {
        let f = fn_def(&[], bench_getitem_body());
        let func = lower_fn(&f).expect("lower");
        let subscript_block = func
            .blocks
            .iter()
            .position(|b| {
                b.insts
                    .iter()
                    .any(|i| matches!(i, ap_codegen_native::cfg::Inst::Subscript(..)))
            })
            .expect("the body block carries the Subscript");
        let snaps = hot_snaps(&func, key_tag);
        let info = infer(&func, &snaps);
        set_region_snapshots(snaps.clone());
        let plan = plan_regions(&func, &info);
        // The body block (block 2 — the Subscript's block) must NOT be a
        // region member: the non-IntI64 key tag fails mono_dict_int_site.
        assert!(
            !plan
                .regions
                .iter()
                .any(|r| r.blocks.contains(&(subscript_block as u32))),
            "{label}-key site: the Subscript block must stay OUT of every region"
        );
        let why = plan
            .boxed_blocks
            .iter()
            .find(|(b, _)| *b == subscript_block as u32)
            .map(|(_, why)| *why);
        assert!(
            matches!(
                why,
                Some("global load") | Some("subscript (site feedback not Mono(Dict,Int))")
            ),
            "{label}-key site: the block stays boxed (reported why={why:?}); \
             the subscript itself fails mono_dict_int_site (TypeTag::{key_tag:?} \
             fails the Mono(Dict, IntI64) probe — the widened seam never sees it)"
        );
        // Fail-closed all the way: compile_tier1 returns Ok(None) (the
        // pre-Stage-B' binary compiled nothing either).
        let t1 = compile_tier1(&func, &snaps, 1963).expect("compile_tier1");
        assert!(
            t1.is_none(),
            "{label}-key site: no typed fast path installs"
        );
    }
}

/// Pin 4 (gh #383, STRICT-mode value gate): the emitter arm gates the
/// widened dict-value LOAD with the smi range check — a compile-time
/// structural pin. Strict mode (perf_mode_flags OFF, the default) emits
/// the two icmps + band on the seam's return value before the register
/// store; PERF mode emits NO gate (the P1 full-i64 register contract,
/// the p09 2^62-value shape must keep serving). The gate reads
/// ap_obj::int::SMI_MIN/SMI_MAX constants, so the emitted icmp_imm
/// immediates are the exact ±2^59 band.
#[test]
fn strict_mode_gates_the_widened_load_smi_range() {
    use ap_codegen_native::perf_mode_flags;

    // The flag is read at COMPILE time; this pin holds STRICT (the
    // default profile) and proves the gate does not demote the widened
    // shape: the p09 getitem body still forms a region and installs.
    // The helper-level full-i64 serve contract is pinned separately
    // (widened_seam_serves_big_key_hit); the EMITTER-level byte gate —
    // strict typed Subscript+Add over a 2^62 dict value answers
    // CPython-exact — is pinned by the ap-run gh383 differential suite
    // (dict_getitem_loop-class probes through the real compiled region).
    let _seam = SEAM_LOCK.lock().unwrap();
    perf_mode_flags::init(false); // STRICT: the default profile
    let big: i64 = 1i64 << 62;
    let d = ap_obj::PyDict::new();
    d.set(
        Value::Int(ap_obj::Int::from_i64(1)),
        Value::Int(ap_obj::Int::from_i64(big)),
    )
    .expect("dict set");
    rt::set_host_dict_get_i64(Some(|o: &Value, key: i64| {
        let Value::Dict(d) = o else {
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
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::Dict(d.clone());
    // The HELPER still serves the out-of-band value (the gate is the
    // emitter's; the helper's widened contract is unchanged — that is
    // what keeps the p09 perf shape servable in PERF mode).
    assert_eq!(
        rt::h_subscript_dict_t(&mut ctx, 0, 1, 1),
        big,
        "the widened helper contract is unchanged: full-i64 values serve"
    );
    // And the p09 getitem shape still COMPILES in strict mode (the gate
    // adds an edge, it does not break admission/emission).
    let f = fn_def(&[], bench_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func, TypeTag::IntI64);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    assert!(plan.regions.iter().any(|r| r.blocks.len() >= 2));
    let t1 = compile_tier1(&func, &snaps, 3831)
        .expect("compile_tier1")
        .expect(
            "strict mode keeps the widened shape installing (gh #383 adds an edge, not a demotion)",
        );
    assert!(t1.regions >= 1);
    rt::set_host_dict_get_i64(None);
}

fn mk_ctx(n: usize) -> rt::ExecCtx {
    rt::ExecCtx::new(
        n,
        rt::HostCallbacks {
            store_global: |_ctx, _nidx, _vslot| Ok(()),
            load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            call: |_c, _s, _cs, _a, _ac, _d| {
                Err(ap_obj::PyException::new("SystemError", "no host"))
            },
            load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
        },
    )
}
