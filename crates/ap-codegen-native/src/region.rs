//! 02.05c region finder: maximal single-entry unboxable regions over the
//! internal [`cfg::Func`].
//!
//! pon analogue: pon-codegen/src/region.rs ("maximal single-entry typed
//! region admitting only blocks whose insts carry unboxable metadata").
//! Adapted from pon (github.com/can1357/pon). Copyright Can Bölük,
//! MIT/Apache-2.0; adapted for antipythony under the granted dual license
//! with attribution.
//!
//! A REGION is a maximal stretch of blocks B_i..B_j such that:
//! 1. every member block is ELIGIBLE (only unboxable traffic: smi
//!    constants, LoadLocal/StoreLocal across unboxable temps, typed BinOp
//!    (add/sub/mul/floordiv/mod), relational Compare, Truthy), and
//! 2. the only edge from OUTSIDE the stretch into a member lands on B_i
//!    (single entry — checked over predecessor sets).
//!
//! Calls, global/attr loads, exception machinery — anything raiseable or
//! observationally boxed — never become members: the region body cannot
//! raise (failures are guard side-exits), so the fast path is
//! side-effect-clean until it re-enters the twin.
//!
//! Membership is INDEPENDENTLY runtime-guarded (optimizing.rs + clif.rs):
//! every region load of a local goes through the value-level smi guard and
//! every typed op is exactness-checked, so the finder is a pure
//! optimization hint — a stale or torn feedback read can only cost a
//! side-exit, never a wrong answer. Determinism is pinned by tests (same
//! CFG + inference → identical region bitmap across recompiles).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::cfg::{ConstValue, Func, Inst, Terminator};
use crate::clif::op_code;
use crate::infer::{InferInfo, Inferred};
use crate::runtime as rt;

// ---------------------------------------------------------------------------
// Boxed-prefix fast-path entry (the filed NEXT-TIER1-LOOPBODY lever).
//
// A region whose entry E > 0 can EXECUTE tier-1 if the fast-path function
// emits blocks [0, E) through the EXISTING boxed helper-call arms (the
// prefix is boxed-EXACT — the same helpers the twin runs — so no
// branch-condition speculation crosses into the region: the prefix computes
// the real conditions, which SUPERSEDES the plan-time entry==0 demotion
// without weakening it). Prefix blocks must be RE-EXECUTABLE by the twin
// (the failure continuation parks twin_start at the failing block) — every
// admitted inst is pure-or-idempotent, fail-closed below.
// ---------------------------------------------------------------------------

/// Whether one inst is admissible in a BOXED PREFIX block. The prefix runs
/// the baseline helpers, but the guard-failure / raise continuation re-runs
/// the failing BLOCK in the twin, so every inst in it must be pure or
/// idempotent (no user-visible side effects on re-execution). Print and
/// exception machinery fail this rule; Subscript and LoadAttr admit ONLY
/// under their block-level verifications in [`block_prefix_eligible`] —
/// a body whose prefix carries one of the UNVERIFIED shapes stays demoted
/// to the twin exactly as today.
///
/// gh #268 wall 3 (prefix Subscript admission): `Inst::Subscript` is
/// admissible ONLY under the plan-time verification implemented at
/// [`block_prefix_eligible`] level (site snapshot Mono(Dict, IntI64) at
/// the subscript_site_index id + a LOCAL-SLOT dict receiver). The
/// re-run-safety (miss-idempotence) argument, stated at the prefix level —
/// weaker than LoadAttr's purity, and pinned by
/// tier1_prefix_subscript.rs (c)/(d):
///   (a) a FAILED/missing d[k] raises KeyError IN the prefix: the boxed
///       arm (apjit_h_subscript) parks the exception via check_prefix_
///       status's raise route (twin_start = the failing block) and the
///       twin continues there — re-execution is idempotent because a dict
///       read is probe-only: it consumed nothing and produced no side
///       effect before failing.
///   (b) a receiver rebound between prefix runs: the boxed arm's
///       subscript_dispatch re-checks the receiver PER ACCESS (exact, no
///       new guard state) — and the plan-time admission admits only
///       LOCAL-SLOT receivers, whose slot lifetime is the frame's own
///       (no cross-frame rebinding exists to observe).
///   (c) a d[k] whose LATER same-block inst fails: the twin re-runs the
///       whole block; the earlier d[k] result is dropped (the slot is
///       overwritten — the IterNew/D4 unreachable-value prune precedent),
///       and a KeyError from the re-run produces identical bytes (the
///       read is side-effect-free).
///   (d) the dict mutated between the prefix run and the twin re-run:
///       the re-run's read answers from the CURRENT dict — the same
///       boxed re-execution semantics as any twin continuation, and
///       CPython-visible semantics are identical because the region never
///       committed a value the twin did not recompute.
/// NO new helper: the prefix runs the existing boxed apjit_h_subscript
/// (exactness inherited); the admission is the only new surface.
/// StoreSubscript stays OUT (a store is NOT idempotent on re-run).
///
/// D4 (dict.build typed region) exception — the dict-initializer Call:
/// `acc = dict()` (a zero-arg Call whose callee is LoadGlobal("dict") in
/// the same block) is admitted. Re-run safety = the IterNew precedent: a
/// FAILED dict() mint mints nothing (the builtin cannot fail mid-mint);
/// a SUCCEEDED mint followed by a LATER failing inst in the same block is
/// unreachable after the twin continuation overwrites the slot — the
/// first dict is dropped (the same unreachable-value prune discipline the
/// IterNew admission records). Block-level verification lives in
/// [`block_prefix_eligible`] (the pairing is positional within the block;
/// for `Inst::Subscript` the wall-3 `func`-carrying overload below performs
/// the same block-level verification).
///
/// gh #259 (the values() tier-up): LoadAttr and POSITIONAL-ARG method
/// Calls are admitted — `for v in d.values():` lowers its block 0 as
/// LoadLocal(d) + LoadAttr("values") + Call(view) + IterNew(view), and
/// without these the prefix is ineligible, the for-head region is
/// demoted, and the values harness never tiers up (disabled=1; the keys
/// shape's block 0 is just LoadLocal + IterNew and always admitted).
/// Re-run safety:
///   * LoadAttr: a pure read — the twin re-run answers the identical
///     value (dict views are stable objects; a FAILED attr read minted
///     nothing).
///   * positional-arg Call: the bound-method terminal (`d.values()`) is
///     a pure VIEW mint — the same IterNew/dict() precedent (failed mint
///     mints nothing; a succeeded mint is dropped on the twin
///     continuation, its slot overwritten, unreachable values pruned).
///     Fail-closed: kwargs-bearing or star-arg calls NEVER reach this
///     cfg inst (the lowering rejects them); the emitter handles only
///     the positional shape and the plan admission matches it exactly.
///
/// WALL-3 NOTE: the Subscript decision lives in the `func`-carrying
/// [`prefix_eligible_inst_verified`] below — the bare form FAILS CLOSED
/// on Subscript (a body whose prefix carries an unverified one stays
/// demoted, exactly as before wall 3).
fn prefix_eligible_inst(inst: &Inst) -> bool {
    if matches!(inst, Inst::Subscript(..)) {
        // Wall 3: Subscript NEVER admits without the func-level
        // verification (prefix_eligible_inst_verified). Fail-closed here.
        return false;
    }
    matches!(
        inst,
        Inst::Const(..)
            | Inst::LoadLocal(..)
            | Inst::StoreLocal(..)
            | Inst::LoadGlobal(..)
            // d.values() / d.keys() — a pure attribute read (gh #259).
            | Inst::LoadAttr(..)
            // iter(obj): re-running a FAILED IterNew mints nothing; the
            // re-run of a block whose LATER inst failed mints a second
            // iterator only when the first succeeded — the first is then
            // unreachable (the ctx slot is overwritten) and unreachable
            // iterators are pruned from the host table (G1 discipline).
            | Inst::IterNew(..)
            | Inst::OsrPoll
    )
}

/// Wall 3 (gh #268): the `func`-carrying prefix predicate. Everything the
/// bare form admits stays admitted UNCHANGED (the gh #259 / D4 admission
/// diff proves no drift); a Subscript admits ONLY when BOTH hold at plan
/// time:
///   * the site's feedback snapshot at this inst's subscript_site_index
///     id records Mono(Dict, IntI64) — the same probe the REGION-BODY
///     admission uses, so the prefix can never admit a shape the body
///     would reject (the key is an unboxable i64 register value);
///   * the obj temp's slot is a LOCAL slot in the dict_guard_slots class —
///     the temp's defining LoadLocal reads a frame slot whose only
///     positional reads are seam obj operands. The region.rs:368-372
///     GLOBAL-receiver lever (mono_dict_global_site +
///     global_feeds_dict_operands) is a REGION-BODY admission: a
///     prefix-level global dict-receiver check does NOT exist (no
///     entry-guard infrastructure covers a prefix-executed global), so
///     GLOBAL receivers stay OUT this leaf — noted gap, they keep the
///     exact pre-leaf demotion.
/// Fail-closed otherwise: any other shape keeps the block prefix-
/// ineligible (the exact pre-leaf behavior) and first_disqualifier
/// reports the subscript string.
fn prefix_eligible_inst_verified(func: &Func, block: &crate::cfg::Block, inst: &Inst) -> bool {
    if let Inst::Subscript(obj, _, _) = inst {
        // 1. The site snapshot: Mono(Dict, IntI64) at the deterministic
        //    specializable-walk id (the same counter the twin's emitter
        //    and the region-body admission use — one walk order).
        if !mono_dict_int_site(func, inst) {
            return false;
        }
        // 2. The receiver: the obj temp's defining LoadLocal must exist
        //    (temps are block-local — one definition) and its slot must
        //    be a LOCAL dict-slot-class slot (the temp feeds ONLY seam
        //    obj operands in its block — the same shape dict_guard_slots
        //    classes). A LoadGlobal-produced receiver (the global lever)
        //    is NOT admitted at the prefix level this leaf: fail-closed.
        let defines_obj = block
            .insts
            .iter()
            .any(|i| matches!(i, Inst::LoadLocal(_, d) if d.0 == obj.0));
        if !defines_obj {
            return false;
        }
        // The temp must not be consumed in any non-obj position within
        // its own block (the dict_guard_slots classification, block-
        // locally — the prefix block IS the whole world for a temp).
        // The DEFINING LoadLocal is the definition edge, not a read
        // (collect_read_temps reports the dst — the same fix
        // temp_reads_all_non_obj records for the region-body scan).
        for i in &block.insts {
            match i {
                Inst::LoadLocal(_, d) if d.0 == obj.0 => {}
                Inst::Subscript(o, k, d) | Inst::DictGet(o, k, _, d) => {
                    if o.0 == obj.0 {
                        continue;
                    }
                    if k.0 == obj.0 || d.0 == obj.0 {
                        return false;
                    }
                }
                other => {
                    if inst_touches_temp(other, obj.0) {
                        return false;
                    }
                }
            }
        }
        return true;
    }
    prefix_eligible_inst(inst)
}

/// Whether a block may appear in a boxed prefix (insts allowlisted above —
/// PLUS the D4 dict-initializer Call shape, the gh #259 zero-arg
/// method-view mint, and the wall-3 verified Subscript; terminator must
/// be an internal edge, a return, or an explicit raise — all three route
/// exactly).
///
/// Wall 3: takes `func` because the Subscript verification needs the
/// WHOLE-function site walk (subscript_site_index) + the snapshot
/// carriage (set_region_snapshots — compile_tier1 publishes the slice
/// before plan_function, exactly like the region-body admission). The
/// bare-block callers (tests) pass the function they lowered.
pub fn block_prefix_eligible(func: &Func, block: &crate::cfg::Block) -> bool {
    // The dict-init Call shapes of this block: dst temps minted by a
    // zero-arg Call whose callee is a LoadGlobal("dict") result in the
    // SAME block (the desugar's exact construction).
    let dict_init_dsts: std::collections::BTreeSet<u32> = block
        .insts
        .iter()
        .filter_map(|i| {
            match i {
                Inst::Call(callee, args, dst)
                    if args.is_empty()
                        && block.insts.iter().any(|p| {
                            matches!(p, Inst::LoadGlobal(n, cd) if *n == "dict" && cd.0 == callee.0)
                        }) =>
                {
                    Some(dst.0)
                }
                _ => None,
            }
        })
        .collect();
    block.insts.iter().all(|inst| match inst {
        // D4 + gh #259 Call admissions (re-run safety per the
        // prefix_eligible_inst notes):
        //   * the zero-arg Call whose callee is a same-block
        //     LoadGlobal("dict") — the D4 dict-init shape, OR
        //   * ANY zero-arg Call whose callee came from a same-block
        //     LoadAttr — the `d.values()` / `d.keys()` view mint (gh
        //     #259): a BoundMethod terminal over a stable receiver, a
        //     pure mint under the IterNew precedent (failed mint mints
        //     nothing; a succeeded mint is dropped on the twin
        //     continuation — slot overwritten, unreachable values
        //     pruned). Arg'd calls and cross-block callees stay
        //     ineligible, fail-closed.
        Inst::Call(callee, args, _) if args.is_empty() => {
            let is_dict_init = block.insts.iter().any(|p| {
                matches!(p, Inst::Call(c, a, d)
                    if c.0 == callee.0 && a.is_empty()
                        && dict_init_dsts.contains(&d.0))
            });
            is_dict_init
                || block
                    .insts
                    .iter()
                    .any(|p| matches!(p, Inst::LoadAttr(_, _, ad) if ad.0 == callee.0))
        }
        // fused-loop leaf 5: the `range(n)` mint — the arg'd Call whose
        // callee is a same-block LoadGlobal("range"). Re-run safety: the
        // boxed-prefix lever's mint precedent (failed mint mints nothing;
        // a succeeded mint is a fresh iterator over an UNCONSUMED window —
        // the typed OSR body never re-runs the prefix, so the mint runs
        // EXACTLY ONCE per transfer; on the typed-OSR deopt path the
        // prefix is not re-executed either — the twin continuation starts
        // at the parked block, past the prefix). The mint's only consumer
        // (IterNew) is the prefix's last inst; a re-run would mint a fresh
        // iterator and reset the cursor — hence exact-once is a contract,
        // pinned by leaf5's mid-transfer test (no duplicate elements).
        Inst::Call(callee, args, _) if !args.is_empty() => block
            .insts
            .iter()
            .any(|p| matches!(p, Inst::LoadGlobal(n, cd) if n == "range" && cd.0 == callee.0)),
        other => prefix_eligible_inst_verified(func, block, other),
    }) && matches!(
        block.term,
        Some(Terminator::Goto(_))
            | Some(Terminator::Branch(..))
            | Some(Terminator::Return(_))
            | Some(Terminator::Raise(..))
    )
}

/// The boxed prefix of a region rooted at block E > 0: blocks [0, E).
/// None when the region is rooted at 0 (no prefix) or E is out of range.
pub fn boxed_prefix(func: &Func, entry: u32) -> Option<Vec<u32>> {
    if entry == 0 || entry as usize > func.blocks.len() {
        return if entry == 0 { Some(Vec::new()) } else { None };
    }
    Some((0..entry).collect())
}

/// Whether a region entry E > 0 satisfies the SUPERSEDED-fast-entry rule:
/// every predecessor of E that is not a member of the region's own
/// stretch-of-interest is block 0 (the prefix's entry edge). The prefix
/// computes the real branch conditions in boxed code, so entering the
/// region at E after running [0, E) is exactly the twin's control flow.
pub fn entry_reachable_from_prefix(region: &TypedRegion, outside_preds: &[u32]) -> bool {
    if region.entry.0 == 0 {
        return true;
    }
    // Every outside predecessor must be a PREFIX block ([0, E)): the
    // prefix executes [0, E) in order, so any edge arriving from within
    // that range is the prefix's own control flow (computed conditions,
    // exact). The historical rule (all == 0) served the single-loop tier-1
    // shape; fused-loop leaf 12 generalizes to multi-loop functions where
    // loop N's entry edges arrive from loop N-1's after-blocks — all
    // inside [0, E). An edge from >= E (a LATER block jumping back into
    // this region's entry) still disqualifies: the prefix never runs it.
    outside_preds.iter().all(|&p| p < region.entry.0)
}

/// One typed region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedRegion {
    /// The single entry block (region id == its BlockId index).
    pub entry: crate::cfg::BlockId,
    /// Member blocks (indices into Func::blocks), ascending.
    pub blocks: Vec<u32>,
}

impl TypedRegion {
    pub fn contains(&self, b: u32) -> bool {
        self.blocks.contains(&b)
    }
}

/// Whether one BinOp opcode has i64-native typed semantics (the +,-,*,
/// floordiv/mod family plus the bitwise &,|,^ family; div-zero and range
/// failures side-exit). Shifts are excluded from the v0 slice (rhs-range
/// guards are subtler; they land behind a dedicated probe later).
///
/// Issue #177: `OP_DIV` (Python `/`) is EXCLUDED. CPython `/` is always
/// true division (S-01-6): `7 / 2 == 3.5`, never the truncated integer
/// quotient `sdiv` would produce. There is no smi-exact i64 lowering for
/// it — the boxed twin's `h_binop` `TrueDiv` arm (runtime.rs `decode_binop:
/// OP_DIV => TrueDiv` → `true_div_int_int`) owns int/int `/` and is
/// CPython-exact. Admitting Div here made the tier-1 fast path silently
/// return an Int where CPython returns a Float.
///
/// fused-loop leaf (osr-bitand): the bitwise family joins the typed op
/// set with the SAME exactness contract as Add/Sub/Mul. Bitwise ops are
/// CLOSED on i64 (band/bor/bxor cannot overflow), and for i64 operands
/// Rust's two's-complement result IS CPython's infinite-two's-complement
/// result — so the only exactness edge is the smi BAND in strict mode,
/// which the common `check_smi_range_or_tail` tail already owns
/// (out-of-band result → side-exit → boxed twin recomputes bigint-exact;
/// perf mode runs the full i64 domain where the result is exact by
/// construction). Admission additionally requires both operands
/// unboxable (region.rs `block_eligible`), so bool/float/dict operands
/// keep the boxed twin exactly as today. Motivating shape: loop3d's
/// `n & 255` accumulator exit (leaf-2 honest negative — BitAnd poisoned
/// the inner-loop blocks and the typed OSR route refused admission).
pub fn typed_binop(code: i64) -> bool {
    matches!(
        code,
        rt::OP_ADD
            | rt::OP_SUB
            | rt::OP_MUL
            | rt::OP_FLOORDIV
            | rt::OP_MOD
            | rt::OP_BOR
            | rt::OP_BXOR
            | rt::OP_BAND
    )
}

// ===========================================================================
// fused-loop leaf 10: call-in-loop admission with BOXED calls + typed loop
// control.
//
// The lldb-proven constraint from the leaves-6/9/10 salvage: NO per-back-edge
// C-frame re-entry inside the typed body (the poll-re-entry design stack-
// overflowed at n>=4k). The sound design priced here keeps the calls BOXED
// through the existing helper seams and types ONLY the loop control:
//
//   * the HEADER block (Compare + Branch + the no-op OsrPoll) rides the
//     typed register machinery (native icmp + brif — zero helper calls per
//     iteration of loop control);
//   * every BODY block inst rides the BOXED slot helpers (h_load_local /
//     h_const_int / h_load_global / h_stage_arg + h_call / h_binop /
//     h_augop / h_store_local) — the exact boxed semantics the baseline
//     twin runs, byte-identical by construction;
//   * a boxed-helper failure (exception) flushes nothing (no residency on
//     boxed-store slots), parks NOTHING, and returns status 1 — the OSR
//     frame boundary propagates the parked exception exactly, and there is
//     NO restart edge after a call executed (the deopt-to-baseline edges
//     exist only in the ENTRY guard chain, which runs BEFORE any body inst).
//
// Soundness of the header's per-load smi guards (h_slot_smi_v) under this
// design: the guard failure edge parks twin_start = header, and the
// baseline continuation re-runs the body — which would RE-EXECUTE the
// call. That edge is provably unreachable for the admitted shape: the only
// slots the header loads raw are (a) never-region-written slots (params —
// proven Int by the ENTRY chain, no in-region writer) and (b) region-
// written loop locals whose every in-region writer is h_store_smi (raw
// Int in) — and a transfer can never carry a non-Int value for them
// (arrival at the header poll requires the previous iteration's augop on
// the counter to have succeeded, which raises on non-Int). The header's
// own LoadLocal guard is therefore belt-and-suspenders; its failure edge
// is dead for the admitted shape. Pinned by tests/osr_leaf10_pins.rs.
// ===========================================================================

/// The env kill switch for the leaf-10 boxed-call OSR route (default ON;
/// `APX_OSR_BOXED_CALL=0` restores the Call-refusing admission verbatim).
pub fn boxed_call_osr_enabled() -> bool {
    std::env::var("APX_OSR_BOXED_CALL")
        .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
        .unwrap_or(true)
}

/// Leaf-10 extended body-block eligibility: the block's insts are ALL in
/// the boxed-slot-helper whitelist (the set the leaf-10 emitter arms
/// lower exactly through the existing boxed faces). No exception
/// machinery, no subscript/attr surfaces, no Return terminator (the
/// boxed value of the returned temp has no raw register to ride —
/// fail-closed).
pub fn block_eligible_boxed_call(block: &crate::cfg::Block) -> bool {
    use crate::cfg::{ConstValue, Inst, Terminator};
    for inst in &block.insts {
        match inst {
            Inst::LoadLocal(..)
            | Inst::StoreLocal(..)
            | Inst::LoadGlobal(..)
            | Inst::Call(..)
            | Inst::OsrPoll => {}
            Inst::Const(ConstValue::Int(_), _) => {}
            Inst::BinOp(op, ..) | Inst::AugOp(op, ..) => {
                if !typed_binop(op_code(*op)) {
                    return false;
                }
            }
            // fused-loop leaf 19: the dict-get seam family rides the
            // extended (boxed-call) OSR body as a BOXED helper call —
            // h_dict_get is an EXISTING baseline face with byte-identical
            // semantics by construction (the leaf-10 design criterion:
            // every body arm is a face the baseline twin runs). The
            // admission stays fail-closed on everything else (the
            // 1-2-positional-arg + Name-receiver shapes are the desugar's
            // only Inst::DictGet producers; a composed route lowers to a
            // real Call, not this inst).
            Inst::DictGet(..) => {}
            _ => return false,
        }
    }
    match &block.term {
        // Goto ONLY: a body Branch would need a condition temp defined by
        // a Compare/Truthy — both refused by the whitelist above (their
        // boxed slot value has no raw register to brif), so a Branch body
        // block is structurally unlowerable here. Fail-closed.
        Some(Terminator::Goto(_)) => {}
        _ => return false,
    }
    true
}

/// Leaf-10 header-block eligibility: the loop header the typed body
/// enters at. The header keeps the TYPED arms (raw-register compare +
/// branch), so its insts must be exactly the control shape.
pub fn block_eligible_boxed_call_header(func: &Func, bi: usize) -> bool {
    use crate::cfg::{ConstValue, Inst, Terminator};
    let block = &func.blocks[bi];
    for inst in &block.insts {
        match inst {
            Inst::LoadLocal(..) | Inst::OsrPoll => {}
            Inst::Const(ConstValue::Int(v), _) if crate::infer::is_smi(*v) => {}
            Inst::Compare(op, a, b, _) => {
                if !crate::infer::relational(*op) {
                    return false;
                }
                // Operands must be slot loads (raw-register reads with the
                // documented guard invariant). Const smi operands ride the
                // typed iconst arm.
                let ok = |t: &crate::cfg::TempId, func: &Func| {
                    func.blocks.iter().any(|b| {
                        b.insts.iter().any(|i| {
                            matches!(i, Inst::LoadLocal(_, d) if d.0 == t.0)
                                || matches!(i, Inst::Const(ConstValue::Int(_), d) if d.0 == t.0)
                        })
                    })
                };
                if !ok(a, func) || !ok(b, func) {
                    return false;
                }
            }
            // fused-loop leaf 19: the FOR-head shape's head block carries
            // IterNext (the hp-forloop desugar places the poll + step at the
            // head top; see osr.rs loop_headers). The leaf-10 WHILE-only
            // admission refused it wholesale, which kept every for-loop —
            // including the dictget bench shape — off the extended route.
            // The header's typed arm already lowers IterNext (the typed
            // seam h_iter_next_t with the classification split, the leaf-5
            // OSR-head contract in the emit arm below), so admitting the
            // head is exactly the covered shape.
            Inst::IterNext(..) => {}
            _ => return false,
        }
    }
    matches!(&block.term, Some(Terminator::Branch(..)))
}

/// The leaf-10 extended region containing `header`: the maximal contiguous
/// stretch of extended-eligible blocks (the header itself rides the header
/// predicate) that survives the same single-entry shrink as find_regions.
/// None → the shape stays on the boxed OSR entry (fail-closed).
pub fn find_boxed_call_region(func: &Func, header: u32) -> Option<TypedRegion> {
    let n = func.blocks.len();
    if header as usize >= n {
        return None;
    }
    if !block_eligible_boxed_call_header(func, header as usize) {
        return None;
    }
    let eligible: Vec<bool> = (0..n)
        .map(|bi| {
            if bi == header as usize {
                true
            } else {
                block_eligible_boxed_call(&func.blocks[bi])
            }
        })
        .collect();
    // Grow the stretch FORWARD from the header only (the find_regions
    // maximal-stretch rule anchored at the loop head; backward growth
    // would pull pre-loop init blocks into the region — unreachable
    // dead members when entry == header, and a wasted member emission).
    let lo = header as usize;
    let mut hi = header as usize;
    while hi + 1 < n && eligible[hi + 1] {
        hi += 1;
    }
    // gh #415 (Class-S): a FOR-HEAD header whose forward successors are
    // NOT all region members is UNSOUND on the OSR route — refuse. The
    // leaf-5 split For-head's typed IterNext fast edge writes the pulled
    // value ONLY to the SSA home (the raw seam's no-boxed-mint
    // contract); the loop body must therefore consume temps through the
    // SAME emitter pass. When a successor (the body block — the
    // produced edge) is NOT a member, that Branch edge lands in the
    // IN-MODULE BASELINE copy of the block, whose boxed arms read the
    // CTX SLOTS the raw fast edge never wrote: the freshly pulled
    // element is consumed without its store — the ADAPTIVE re-OSR
    // off-by-one (reloop_after_exit printed 2999 vs 3000; the lost key
    // is exactly the first element the OSR body pulled, fill_v + 1;
    // region shape: [head, else] with the body excluded — the empty
    // else block is whitelist-eligible and grows the stretch PAST the
    // refused body). While-heads are immune (their head values ride the
    // ctx slots through h_store_smi, so a baseline continuation is
    // exact); the guard keys on the split-For-head shape itself. The
    // tier-1 for_head_chain admission (find_regions) already holds this
    // line for the tier-1 route; the OSR route now holds it too.
    // Fail-closed to the boxed OSR entry (byte-exact baseline lowering)
    // — the same refusal class as every other unsupported shape,
    // reported under APX_TIER_DEBUG at the tierup seam.
    if block_is_for_head(func, header as usize) && header + 1 < n as u32 {
        let succs: Vec<u32> = match &func.blocks[header as usize].term {
            Some(Terminator::Goto(t)) => vec![t.0],
            Some(Terminator::Branch(_, t, f)) => vec![t.0, f.0],
            _ => Vec::new(),
        };
        for s in succs {
            let su = s as usize;
            if su > header as usize && !(su < n && eligible[su]) {
                return None;
            }
        }
    }
    // Single-entry: every predecessor of an interior member must itself be
    // a member (or the header's own back-edge tolerance).
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        let mut add = |t: u32| {
            if !preds[t as usize].contains(&(bi as u32)) {
                preds[t as usize].push(bi as u32);
            }
        };
        match &b.term {
            Some(Terminator::Goto(t)) => add(t.0),
            Some(Terminator::Branch(_, t, f)) => {
                add(t.0);
                add(f.0);
            }
            _ => {}
        }
    }
    let back_edge_to_head = preds[header as usize]
        .iter()
        .any(|&p| (p as usize) > header as usize && (p as usize) <= hi);
    while hi > lo {
        let interior_ok = ((lo + 1)..=hi).all(|m| {
            preds[m].iter().all(|&p| {
                let p = p as usize;
                (p >= lo && p <= hi) || (back_edge_to_head && p == header as usize)
            })
        });
        if interior_ok {
            break;
        }
        hi -= 1;
    }
    if hi < header as usize {
        return None;
    }
    let members: Vec<u32> = (lo..=hi).map(|m| m as u32).collect();
    Some(TypedRegion {
        entry: crate::cfg::BlockId(header),
        blocks: members,
    })
}

/// P09 tier-1 Stage B: the deterministic (block, inst) index a Subscript/
/// StoreSubscript site occupies in the shared `specializable` walk —
/// exactly the feedback-slot id the final lowering embeds as the site's
/// first helper immediate (clif.rs `SiteCounter`, same order). The region
/// finder consults the SNAPSHOTTED cell for that slot (the compile runs
/// on the enqueueing thread — the snapshot-at-enqueue discipline, never
/// a live-cell read).
pub(crate) fn subscript_site_index(func: &Func, target: &crate::cfg::Inst) -> usize {
    use crate::clif::specializable;
    let mut idx = 0usize;
    for b in &func.blocks {
        for i in &b.insts {
            if specializable(i).is_some() {
                if std::ptr::eq(i, target) {
                    return idx;
                }
                idx += 1;
            }
        }
    }
    idx
}

/// P09 tier-1 Stage B admission probe: does the snapshot at this
/// subscript site's feedback slot record a MONO (Dict, IntI64) pair?
/// (The str-key shape stays OUT of the v0 region slice: the unboxed key
/// is an i64 register by construction — a Str key cannot occupy it.
/// Stage B' widened the SEAM to the full i64 key domain; the admission
/// probe itself is unchanged — IntI64 already covers keys up to 2^62.)
pub fn mono_dict_int_site(func: &Func, inst: &crate::cfg::Inst) -> bool {
    use crate::feedback::{FeedbackState, TypeTag};
    // The snapshots ride the InferInfo-adjacent path: the finder has no
    // snapshot parameter today, so Stage B threads them via a
    // thread-local SET by compile_tier1 before plan_function (single-
    // threaded compile: the pon snapshot discipline already guarantees
    // the compiler thread owns them). See region_snapshots below.
    let snaps = region_snapshots();
    let slot = subscript_site_index(func, inst);
    let Some(s) = snaps.get(slot) else {
        return false;
    };
    s.state == FeedbackState::Mono && matches!(s.tags, Some((TypeTag::Dict, TypeTag::IntI64)))
}

/// Boxed-prefix lever: is this LoadGlobal site's snapshot Mono(Dict, _)?
/// The deterministic site walk is the shared `specializable` order (the
/// same counter SlotPlan::assign and subscript_site_index use).
pub fn mono_dict_global_site(func: &Func, inst: &crate::cfg::Inst) -> bool {
    use crate::feedback::{FeedbackState, TypeTag};
    let snaps = region_snapshots();
    let slot = subscript_site_index(func, inst);
    let Some(s) = snaps.get(slot) else {
        return false;
    };
    s.state == FeedbackState::Mono && matches!(s.tags, Some((TypeTag::Dict, _)))
}

/// Leaf 03-b: whether this LoadGlobal's dst temp feeds ONLY the IterNew
/// iterable position within its own block (the `for k in _KEYS` head
/// mint; temps are block-local — one pass). A same-block dict-operand
/// read or any other consumption rejects (the dict-operand lever owns
/// that route; this arm is the pure iterable-mint route only).
fn global_feeds_iter_new_only(block: &crate::cfg::Block, inst: &crate::cfg::Inst) -> bool {
    let Inst::LoadGlobal(_, dst) = inst else {
        return false;
    };
    let mut seen = false;
    for i in &block.insts {
        if std::ptr::eq(i, inst) {
            seen = true;
            continue;
        }
        if !seen {
            continue;
        }
        match i {
            Inst::IterNew(o, _) if o.0 == dst.0 => {}
            Inst::IterNew(s, _) if s.0 == dst.0 => {}
            other => {
                if inst_reads_temp(other, dst.0) {
                    return false;
                }
            }
        }
    }
    seen
}

/// Whether this LoadGlobal's dst temp feeds ONLY Subscript/DictGet obj
/// operands within its own block (temps are block-local — the statement-
/// tree lowering defines and consumes each temp in one block).
fn global_feeds_dict_operands(block: &crate::cfg::Block, inst: &crate::cfg::Inst) -> bool {
    let Inst::LoadGlobal(_, dst) = inst else {
        return false;
    };
    let mut seen = false;
    for i in &block.insts {
        if std::ptr::eq(i, inst) {
            seen = true;
            continue;
        }
        if seen {
            match i {
                Inst::Subscript(o, k, d) | Inst::DictGet(o, k, _, d) => {
                    if o.0 == dst.0 {
                        continue;
                    }
                    if k.0 == dst.0 || d.0 == dst.0 {
                        return false;
                    }
                }
                other => {
                    if inst_touches_temp(other, dst.0) {
                        return false;
                    }
                }
            }
        }
    }
    seen
}

/// Whether one inst touches temp `t` in ANY position (conservative).
fn inst_touches_temp(inst: &Inst, t: u32) -> bool {
    let mut reads = Vec::new();
    collect_read_temps(inst, &mut reads);
    reads.contains(&t)
}

/// Stage-B snapshot carriage: compile_tier1 stores the snapshot slice
/// before plan_function runs; the finder reads it. NOT a global mutable
/// cell in the pon sense — it lives for one compile call on the compile
/// thread (tiered compiles are sequential today; the driver is the only
/// compiler and processes one request at a time).
fn region_snapshots() -> std::vec::Vec<crate::feedback::CellSnapshot> {
    SUBSCRIPT_SNAPSHOTS.with(|s| s.borrow().clone())
}

thread_local! {
    static SUBSCRIPT_SNAPSHOTS: std::cell::RefCell<
        std::vec::Vec<crate::feedback::CellSnapshot>,
    > = std::cell::RefCell::new(std::vec::Vec::new());
}

/// Publish the snapshot slice for the NEXT plan_function call on this
/// thread (compile_tier1 calls this immediately before plan_function).
pub fn set_region_snapshots(snaps: std::vec::Vec<crate::feedback::CellSnapshot>) {
    SUBSCRIPT_SNAPSHOTS.with(|s| *s.borrow_mut() = snaps);
}

/// Clear the published snapshot slice (compile_tier1 / compile_osr_entry_typed
/// scope exit): a stale slice parked on the compiler thread would serve a
/// LATER emission's admission probes with dead feedback (the region shaped
/// against the wrong site — the leaf-19 re-entry hazard).
pub fn clear_region_snapshots() {
    SUBSCRIPT_SNAPSHOTS.with(|s| s.borrow_mut().clear());
}

/// Whether one BinOp opcode has i64-native AUGMENTED semantics (P09
/// Stage B): `x op= e` lowers typed as the identical smi arithmetic.
/// The aug-vs-plain divergence classes (list `+=` aliasing, `__iadd__`
/// dunders, str/float coercion) all have NON-smi operands on at least one
/// side — the unboxable admission below rejects them — so the typed
/// reading of these opcodes is value-exact for every admitted pair.
pub fn typed_augop(code: i64) -> bool {
    typed_binop(code)
}

/// fused-loop leaf 18: the env kill switch for the mono-call emitter arm
/// (default ON; `APX_OSR_MONO_CALL=0` forces every extended-route Call
/// arm back onto the plain boxed `h_call` face verbatim — the pre-leaf-18
/// behavior, pinned by the A/B pin).
pub fn mono_call_enabled() -> bool {
    std::env::var("APX_OSR_MONO_CALL")
        .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
        .unwrap_or(true)
}

/// fused-loop leaf 18: whether any Call site inside `region` still has an
/// EMPTY feedback cell in `snaps`. The mono-call admission needs the
/// site's warmup evidence (Mono(Func, _)); the OSR enqueue fires on the
/// FIRST back-edge poll — one loop iteration, before the baseline body's
/// h_call has recorded anything. Admitting then would compile the whole
/// loop's typed body with mono=false at the call site and pin it for the
/// run (OSR_REQUESTED is one-shot). The poll-side gate instead DELAYS the
/// enqueue while call cells are still Empty: the loop runs that iteration
/// tier-0, the next poll enqueues WITH evidence. Pure-arith regions (no
/// Call sites) never delay. Starvation-free by construction — h_call
/// records on every call through the JIT host seam — and the caller adds
/// a hard poll-count bound on top.
pub fn region_has_empty_call_site(
    func: &Func,
    region: &crate::region::TypedRegion,
    snaps: &[crate::feedback::CellSnapshot],
) -> bool {
    use crate::clif::specializable;
    use crate::feedback::FeedbackState;
    for &b in &region.blocks {
        for i in &func.blocks[b as usize].insts {
            if matches!(i, Inst::Call(..)) && specializable(i).is_some() {
                let slot = crate::region::subscript_site_index(func, i);
                let empty = match snaps.get(slot) {
                    Some(s) => s.state == FeedbackState::Empty,
                    // A slice too short for this slot: treat as evidence
                    // missing (delay) — fail-closed, same posture as the
                    // admission probe's `None` arm.
                    None => true,
                };
                if empty {
                    return true;
                }
            }
        }
    }
    false
}

/// fused-loop leaf 18: mono-call ADMISSION for one Call site in an
/// extended-route body. The site's feedback snapshot (the SAME
/// deterministic `specializable` walk every slot id uses) must record
/// `Mono(Func, _)` — h_call wrote the `Func` marker on every warmup
/// observation, i.e. every observed callee at this site was a def-shaped
/// function object. Fail-closed on everything else (Empty/Poly/Mega, any
/// non-Func tag pair, a snapshot slice too short).
///
/// This is ADMISSION EVIDENCE, not a runtime guard: the emitter's mono
/// helper re-checks the callee's kind per call, so a site that goes
/// polymorphic AFTER the compile still runs byte-exact (the mono helper's
/// bail arm is the exact `h_call` route).
pub fn mono_call_site(func: &Func, inst: &crate::cfg::Inst) -> bool {
    use crate::feedback::{FeedbackState, TypeTag};
    if !mono_call_enabled() {
        return false;
    }
    let snaps = region_snapshots();
    let slot = subscript_site_index(func, inst);
    let Some(s) = snaps.get(slot) else {
        return false;
    };
    s.state == FeedbackState::Mono && matches!(s.tags, Some((TypeTag::Func, _)))
}

/// Whether a block may be a REGION MEMBER given the inferred temp types.
/// `fused_ctx` is the C1/C3 analysis snapshot (Option: the C1 wiring only —
/// a None ctx keeps every historical admission rule byte-identical; the
/// region finder passes Some for every find_regions call).
fn block_eligible(func: &Func, bi: usize, info: &InferInfo, fused_ctx: Option<&RegionCtx>) -> bool {
    let block = &func.blocks[bi];
    for inst in &block.insts {
        match inst {
            // Local traffic between unboxable temps is free (the LOAD side
            // is runtime-guarded; see infer.rs's SmiLocal admission).
            Inst::LoadLocal(_, d) => {
                if !temp_unboxable(info, *d) {
                    return false;
                }
            }
            // Boxed-prefix lever: a DICT-valued global load. The bench
            // get/getitem bodies read the receiver (a module global)
            // INSIDE the loop body; a blanket LoadGlobal poison kept the
            // body block out of the head chain forever. Admitted ONLY in
            // the exact dict-operand shape: the site's feedback snapshot
            // is Mono(Dict, _) (a dict-valued global) AND the dst temp
            // feeds only Subscript/DictGet obj operands (the typed seams
            // read the temp's ctx slot and re-check the Dict tag PER
            // ACCESS — a global rebinding to a non-dict between the load
            // and the access side-exits to the twin, exact). Failure
            // route: the load itself raises NameError → twin continuation
            // at the block (exact).
            Inst::LoadGlobal(..) => {
                // Leaf 03-b: the ITERABLE side of a fused-loop head (the
                // `_KEYS` LoadGlobal feeding IterNew) has NO dict-lever
                // snapshot — the module-level probe shapes (`for k in
                // _KEYS`) died exactly here: mono_dict_global_site reads
                // an Empty cell for a list-valued global and the head
                // chain never formed. Admit when EITHER the dict-operand
                // lever holds (the receiver route, unchanged) OR the
                // dst feeds ONLY an IterNew in this block (the iterable
                // route: a pure read — the twin re-runs the load and the
                // IterNew precedent (failed mint mints nothing) owns
                // re-run safety; the per-access Dict tag re-checks stay
                // on the seams, which never see this temp).
                let dict_lever = global_feeds_dict_operands(block, inst);
                let iterable_mint = global_feeds_iter_new_only(block, inst);
                if !dict_lever && !iterable_mint {
                    return false;
                }
            }
            // gh #359: a global-declared store is region-INELIGIBLE — the
            // store must land in the globals dict at the store point (the
            // host seam), never inside a typed region's buffered slot view.
            Inst::StoreGlobal(..) => return false,
            Inst::StoreLocal(s, _) => {
                if !temp_unboxable(info, *s) {
                    return false;
                }
            }
            Inst::Const(ConstValue::Int(v), _) if crate::infer::is_smi(*v) => {}
            // Typed arithmetic: both operands must be unboxable.
            Inst::BinOp(op, a, b, _) => {
                if !typed_binop(op_code(*op))
                    || !temp_unboxable(info, *a)
                    || !temp_unboxable(info, *b)
                {
                    return false;
                }
            }
            // P09 Stage B: `x op= e` types identically (the fast path
            // lowers it as the same smi arithmetic; see typed_augop).
            Inst::AugOp(op, a, b, _) => {
                if !typed_augop(op_code(*op))
                    || !temp_unboxable(info, *a)
                    || !temp_unboxable(info, *b)
                {
                    return false;
                }
            }
            // Relational compare over unboxable operands: a 0/1 bit.
            Inst::Compare(op, a, b, _) => {
                if !crate::infer::relational(*op)
                    || !temp_unboxable(info, *a)
                    || !temp_unboxable(info, *b)
                {
                    return false;
                }
            }
            // Branch conditions come from region compares or truthiness of
            // unboxable temps (int truthiness is `!= 0`).
            Inst::Truthy(a, _) => {
                if !temp_unboxable(info, *a) {
                    return false;
                }
            }
            // Tier-1 loop-body leaf: `x is [not] None` over an unboxable
            // temp is a pure register compare on the fast path (cfg.rs
            // Inst::IsNone) — the boxed None never enters the region body.
            Inst::IsNone(a, _, _) => {
                if !temp_unboxable(info, *a) && !fused_dictget_isnone_covers(func, block, a) {
                    return false;
                }
            }
            // Anything observable or raiseable: out. (Non-smi constants
            // — Str/Float/Bool/None — are boxed protocol values: out.)
            // LoadGlobal is handled ABOVE (the dict-operand admission).
            // PC stage 3 C3 (leaf 03): the :554 Call blanket gains ONE
            // narrow exception — the C1 dict-get call family (the pp2
            // `D.get(ks[i])` composed route) consulted ONLY in fused-loop
            // context. call_eligible_in_fused_loop is itself fail-closed:
            // it checks the C4 kill switch, the fused-loop block set (the
            // for-head cycle), the exact callee shape, and the receiver
            // slot classification. Outside that context (or a None ctx)
            // the blanket stands byte-identically (T4).
            Inst::Call(..) if fused_ctx.is_some() => {
                if !call_eligible_in_fused_loop(inst, fused_ctx.unwrap()) {
                    return false;
                }
            }
            Inst::Call(..)
            | Inst::LoadAttr(..)
            | Inst::StoreAttr(..)
            | Inst::Print(..)
            | Inst::PushExcInfo(_)
            | Inst::PopExcInfo(_)
            | Inst::MatchExc(..)
            | Inst::StageExc(..)
            | Inst::ClearExc
            | Inst::Reraise
            | Inst::SuspendMarker
            // hp-forloop: iterator protocol steps are boxed host calls —
            // never region members EXCEPT the tier-1 loop-body lever's
            // TYPED IterNext: the fixed For-head desugar shape (OsrPoll +
            // IterNext first in the block) lowers through the typed seam
            // h_iter_next_t (raw smi value out / st slots written;
            // non-smi value, exhaustion, and exceptions route exactly —
            // see clif.rs's IterNext arm). Any OTHER IterNext stays out.
            | Inst::IterNew(..) => {
                // handled below for IterNext; IterNew always out
                return false;
            }
            | Inst::UnaryOp(..) => return false,
            Inst::IterNext(..) => {
                if !block_is_for_head(func, bi) {
                    return false;
                }
            }
            // Any other non-smi constant (the classic region poison).
            Inst::Const(..) => return false,
            // ---- P09 tier-1 Stage B: guarded dict-subscript admission ----
            // Subscript/StoreSubscript become REGION-ELIGIBLE under the
            // feasibility-study Stage B rule: the KEY temp must be
            // unboxable (an i64 register — Stage B' widened the typed
            // seam to the FULL i64 key domain, so any unboxable int key
            // (smi or IntI64, e.g. the p09 row's 2^62 keys) serves on the
            // fast path; the seam's per-access Dict re-check + hash
            // machinery own exactness) AND the site's feedback cell
            // records MONO (Dict, IntI64). The obj operand stays a
            // ctx-slot read: the typed seam re-checks the Dict tag PER
            // ACCESS (h_subscript_dict_t / h_set_subscript_dict_t) and
            // side-exits on any flip — a miss/unhashable/non-int-key
            // deopts to the twin, which recomputes with exact semantics
            // (exact KeyError rendering there). Str-key sites fail the
            // Mono probe here (the key temp would be a boxed Str — not
            // unboxable anyway); Obj/tuple-key sites fail it too
            // (TypeTag::Other) AND could never occupy the unboxed i64
            // register — they deopt at the seam, never probing (#172).
            //
            // D4 (dict.build typed region): a StoreSubscript is admitted
            // ONLY when its obj temp is PROVABLY a dict-valued ctx slot —
            // the temp's defining LoadLocal's src slot lands in
            // dict_guard_slots (the temp feeds ONLY seam obj operands in
            // this region) AND that slot is covered by the region's dict
            // entry guards (h_slot_dict_v establishes the Dict tag at
            // entry; the seam re-checks it per access). Fail-closed: any
            // shape not provably a dict slot stays boxed.
            Inst::Subscript(_, k, _) => {
                if !temp_unboxable(info, *k) || !mono_dict_int_site(func, inst) {
                    return false;
                }
            }
            Inst::StoreSubscript(o, k, _) => {
                if !temp_unboxable(info, *k) || !mono_dict_int_site(func, inst) {
                    return false;
                }
                if !store_obj_is_dict_slot(func, o) {
                    return false;
                }
            }
            // Tier-1 loop-body leaf: the FUSED `d.get(k[, dv]) is not None`
            // superinstruction. DictGet is admitted ONLY in the exact
            // fused shape (its result temp feeds an IsNone(neg=true)
            // LATER IN THE SAME BLOCK whose bit is the block terminator's
            // Branch condition — temps are block-local so the pairing is
            // static). The 1-arg shape carries NO default temp (cf6ccef6,
            // unchanged predicate); the 2-arg shape (gh #196 Stage B-prime
            // sibling) additionally needs a LITERAL or RESIDENT default
            // temp (fail-closed — a default consumed by any other inst
            // stays boxed; a 2-arg get whose result feeds anything other
            // than the fused IsNone never reaches here either way). The
            // typed seam (h_dict_get_bit_t) runs ONE probe over the RAW
            // key register: miss → the default in-path; hit with the None
            // singleton value → 0 (`is not None` is False — exact); hit
            // with any other value → 1; non-dict → the twin (exact
            // composed semantics there). The boxed IsNone in the block is
            // consumed by the emitter (clif.rs typed arm).
            Inst::DictGet(..) => {
                if !fused_dictget_isnone_shape(block, inst) {
                    // PC stage 3 C3 (leaf 03): the fused-loop exception —
                    // a bare `v = d.get(k)` DictGet (no IsNone pairing) is
                    // admitted when C1's family check passes (the fused-loop
                    // context + kill switch + receiver slot classification
                    // live inside the predicate; fail-closed). Outside a
                    // fused loop (or a None ctx) the fused-shape rule stands
                    // unchanged.
                    // Leaf 03-b: the bare-get VALUE admission additionally
                    // requires the site's own feedback to be MONO(Dict,
                    // IntI64) — the typed bare-get seam serves only the
                    // i64-int value domain (None answers side-exit), so a
                    // site that has not proven mono-int stays boxed. The
                    // FUSED shape (the IsNone pairing above) keeps the
                    // bit-seam contract (its None answers are in-path) and
                    // needs no site probe.
                    let admitted = fused_ctx.is_some()
                        && call_eligible_in_fused_loop(inst, fused_ctx.unwrap())
                        && mono_dict_int_site(func, inst);
                    if !admitted {
                        return false;
                    }
                }
                // The 2-arg default-temp admission (no-op for 1-arg).
                if let Inst::DictGet(_, _, Some(dv), _) = inst {
                    if !fused_dictget_default_ok(func, dv) {
                        return false;
                    }
                }
            }
            // The OSR back-edge poll degrades to a NO-OP inside a typed
            // region (Stage B): the fast path never OSRs out of itself —
            // the region IS the optimized code the poll would look for.
            // The TWIN still executes the poll normally (its emit arm is
            // unchanged), so OSR into the loop re-enters the baseline,
            // which runs the boxedd shape until the next call boundary
            // re-dispatches to the fast path. Loop coverage (below) more
            // than compensates.
            Inst::OsrPoll => {}
            // PERF-R1 ghoist: the epoch arm/check pair is a boxed-protocol
            // host seam (raiseable re-resolve) — never a region member.
            // A region whose blocks carry a check stays boxed (the whole
            // head chain demotes; the hoist still runs on the boxed twin).
            // PERF-R1 ghoist: the probe is PURE (atomic epoch load +
            // compare + boxed-Bool write — the Truthy class) and may be a
            // region member; the RESOLVE is a raiseable host seam and
            // never is (it lives outside the loop SCC by construction —
            // this arm is the fail-closed backstop for hand-built CFGs).
            Inst::GhoistResolve(..) => return false,
            Inst::GhoistProbe(..) => {}
        }
    }
    // Terminator: Goto/Branch/Return are internal edges or typed exits;
    // Raise and Suspend disqualify (exception/generator machinery is
    // boxed). A Return of a BOOL-typed temp must box as `True`/`False`,
    // not 0/1 — return-shape rule: only Int-typed returns are eligible.
    // D4 addition: a Return of a DICT-slot load (the dictcomp's
    // `return acc`) is NOT eligible — the typed emitter can only park an
    // unboxed smi (h_return_smi); a dict must leave through the twin.
    let ret_shape_ok = match &block.term {
        Some(Terminator::Return(v)) => !temp_is_bool(info, *v) && !temp_is_dict_slot_load(func, *v),
        _ => true,
    };
    ret_shape_ok
        && matches!(
            block.term,
            Some(Terminator::Goto(_)) | Some(Terminator::Branch(..)) | Some(Terminator::Return(_))
        )
}

/// Tier-1 loop-body leaf: the exact FUSED `d.get(k[, dv]) is not None`
/// shape — `inst` is a DictGet whose dst feeds an IsNone(neg=true)
/// later in the SAME block, whose bit is that block's Branch condition
/// (temps are block-local in the statement-tree lowering, so the pairing
/// is purely positional). Fail-closed: any other DictGet stays boxed.
///
/// gh #196 Stage B-prime sibling: the predicate gains a 2-arg arm WITHOUT
/// changing the 1-arg path (the cf6ccef6 shape admits identically — the
/// structural pin asserts byte-exactness). The 2-arg default temp must
/// pass `fused_dictget_default_ok` (checked by the caller, the admission
/// walk — kept out of this predicate so the 1-arg shape is provably
/// untouched).
fn fused_dictget_isnone_shape(block: &crate::cfg::Block, inst: &Inst) -> bool {
    let Inst::DictGet(_, _, _dv, dst) = inst else {
        return false;
    };
    // The forward IsNone scan is unchanged (temps are block-local; the
    // pairing stays positional).
    let mut seen = false;
    for i in &block.insts {
        if std::ptr::eq(i, inst) {
            seen = true;
            continue;
        }
        if seen {
            if let Inst::IsNone(a, bit, neg) = i {
                if a.0 == dst.0 && *neg {
                    // The bit must be the block terminator's Branch cond.
                    return matches!(&block.term, Some(Terminator::Branch(c, _, _)) if c.0 == bit.0);
                }
            }
        }
    }
    false
}

/// gh #196 Stage B-prime sibling: the 2-ARG default-temp admission — the
/// default is servable in-path iff it is a literal `Const` int/str (the
/// emitter parks the raw i64 / reboxes the literal; no aliasing is
/// possible) or a LoadLocal of a value that NO inst in the FUNCTION
/// consumes after the load (checked FUNCTION-wide: temps are block-local
/// but the SLOT can be re-read in any block of the region; a consumed
/// default would desync the region's boxed state on an in-path miss
/// serve). The only legal reader is the seam's own slot read (not an
/// inst read). Any other producer or any consumer → fail-closed boxed.
/// The 1-arg predicate never calls this.
fn fused_dictget_default_ok(func: &Func, dv: &crate::cfg::TempId) -> bool {
    // Locate the producer: the default temp's defining inst. Temps are
    // block-local, so scan every block.
    let mut producer: Option<Inst> = None;
    let mut def_block: Option<usize> = None;
    for (bi, blk) in func.blocks.iter().enumerate() {
        for i in &blk.insts {
            if matches!(i, Inst::Const(_, d) | Inst::LoadLocal(_, d) if d.0 == dv.0) {
                producer = Some(i.clone());
                def_block = Some(bi);
                break;
            }
        }
        if producer.is_some() {
            break;
        }
    }
    match producer {
        // Literal: the emitter materializes the raw value into the temp
        // slot right before the probe call — nothing else exists.
        Some(Inst::Const(..)) => true,
        // LoadLocal: the SLOT's value must be consumed NOWHERE in the
        // region except as this default. A consumer is any inst whose
        // read temps include the default temp itself; a second LoadLocal
        // of the same src slot is fail-closed too (it feeds another
        // temp chain we cannot see). The producer load itself is the
        // only legal shape.
        Some(Inst::LoadLocal(src, _)) => {
            let mut skipped_producer = false;
            for (bi, blk) in func.blocks.iter().enumerate() {
                for i in &blk.insts {
                    // The producer load itself (first match, same block
                    // the scan found it in): fine.
                    if bi == def_block.unwrap() && !skipped_producer {
                        if let Inst::LoadLocal(s, _) = i {
                            if s.0 == src.0 {
                                skipped_producer = true;
                                continue;
                            }
                        }
                    }
                    // A second LoadLocal of the same src slot anywhere:
                    // the slot feeds another (unknown) temp chain — out.
                    if let Inst::LoadLocal(s, _) = i {
                        if s.0 == src.0 {
                            return false;
                        }
                    }
                    // Any inst reading the default temp: out.
                    let mut reads = Vec::new();
                    collect_read_temps(i, &mut reads);
                    if reads.iter().any(|t| *t == dv.0) {
                        return false;
                    }
                }
            }
            true
        }
        _ => false,
    }
}

/// Whether a fused DictGet+IsNone pair covers this IsNone's operand (the
/// operand is a BOXED temp — the DictGet result — but the pair's typed seam
/// computes the bit, so the block stays eligible).
fn fused_dictget_isnone_covers(
    _func: &Func,
    block: &crate::cfg::Block,
    a: &crate::cfg::TempId,
) -> bool {
    // A fused pair exists in this block whose IsNone reads `a`.
    for (idx, i) in block.insts.iter().enumerate() {
        if let Inst::DictGet(..) = i {
            if fused_dictget_isnone_shape(block, i) {
                // The paired IsNone must be the one reading `a`.
                for j in &block.insts[idx + 1..] {
                    if let Inst::IsNone(aa, _, true) = j {
                        if aa.0 == a.0 {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Tier-1 loop-body leaf: the for-loop HEAD signature — OsrPoll + IterNext
/// at the top of the block (the fixed desugar cfg.rs Stmt::For mints).
/// Used by find_regions' head-chain admission (fail-closed gate: only the
/// exact for-head shape qualifies).
pub fn block_is_for_head(func: &Func, bi: usize) -> bool {
    matches!(func.blocks[bi].insts.first(), Some(Inst::OsrPoll))
        && func.blocks[bi]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::IterNext(..)))
}

/// gh #675 (PERF-R1 ghoist interplay): whether block `b` is one of the
/// hoist transform's instrumentation blocks — EXACTLY one GhoistProbe
/// (the pure epoch check, Branch into the loop head) or one
/// GhoistResolve (the raiseable host-chain re-resolve, Goto back to the
/// head). These blocks mint no user-visible state the region depends on:
/// the probe's bit is block-local, the resolve writes the hoist temp
/// through the exact host chain. The tier-1 prefix admission treats them
/// as transparent pass-through (the emitter re-validates the epoch in
/// the entry guard chain and hands off to the twin at the probe block on
/// a failed check — the probe/resolve pair re-runs there boxed-exact).
pub fn is_ghoist_probe_block(func: &Func, b: u32) -> bool {
    let Some(blk) = func.blocks.get(b as usize) else {
        return false;
    };
    match blk.insts.as_slice() {
        [Inst::GhoistProbe(..)] => true,
        [Inst::GhoistResolve(..)] => true,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// PC stage 3 (plans/pc-stage3-region-loop): C1 fused-call-shape admission +
// C4 kill-switch surface. Owner: 01-call-shape.md; consumers: 03-region-
// admission.md (wires this into block_eligible), 02-iternext-seam.md.
//
// JIT-ELIMINATION DESIGN CRITERION (binding): everything below is a pure
// function of cfg::Inst + the RegionCtx analysis snapshot — no interp.rs
// imports, no env reads, no mutation. Fail-closed: any shape the predicate
// cannot FULLY analyze returns false (the :554-576 Call blanket stands).
// ---------------------------------------------------------------------------

/// C4 kill-switch state (APX_NO_FUSED_FORLOOP). Mirrors the
/// perf_mode_flags discipline (lib.rs): the flag is read ONCE at tier
/// init — the env read itself lives in ap-run's jit_hook init seam (the
/// APX_NO_RAW_GETITEM precedent); leaf 03-region-admission wires
/// `set_fused_forloop_kill_switch` into that seam. region.rs NEVER reads
/// std::env directly (repo env-knob rule); the switch defaults OFF
/// (baseline behavior unchanged until the init seam flips it).
static FUSED_FORLOOP_KILL_SWITCH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Init seam (called once from jit_hook's tier-init, APX_NO_RAW_GETITEM
/// precedent): `on = true` forces call_eligible_in_fused_loop -> false
/// everywhere, reverting to the :554 blanket byte-identically.
pub fn set_fused_forloop_kill_switch(on: bool) {
    FUSED_FORLOOP_KILL_SWITCH.store(if on { 1 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the C4 APX_NO_FUSED_FORLOOP kill switch is engaged for this
/// process (read many, set once — one profile per run).
pub fn fused_forloop_kill_switch_enabled() -> bool {
    FUSED_FORLOOP_KILL_SWITCH.load(std::sync::atomic::Ordering::Relaxed) == 1
}

/// The per-compile analysis context the C1 predicate consumes. Pure
/// snapshot: built once by the region planner's caller (for_function),
/// never mutated, never re-read from the environment. `Default` is the
/// DECOY context (no function, no fused-loop blocks): every predicate
/// query over it fails closed.
#[derive(Debug, Clone)]
pub struct RegionCtx {
    /// C4: false when APX_NO_FUSED_FORLOOP=1 was set at init — every C1
    /// query returns false and the :554 blanket governs byte-identically.
    pub fused_forloop_enabled: bool,
    /// The function under analysis (owned clone — the ctx is the
    /// predicate's only window onto block structure).
    func: Func,
    /// Inferred per-temp types (index == TempId.0) for unboxability probes.
    temps: Vec<Inferred>,
    /// The snapshotted feedback cells (compile-thread snapshot discipline;
    /// captured at for_function time, never a live-cell read).
    snapshots: Vec<crate::feedback::CellSnapshot>,
    /// Blocks inside a FUSED-LOOP context: for-loop heads (block_is_for_head)
    /// plus every block on a cycle through such a head (the body/latch
    /// chain). C1 admission applies ONLY inside these blocks — outside a
    /// fused loop the blanket is untouched (C3 contract).
    for_loop_blocks: std::collections::BTreeSet<u32>,
}

impl Default for RegionCtx {
    fn default() -> Self {
        RegionCtx {
            fused_forloop_enabled: true,
            func: Func::new(String::new(), 0),
            temps: Vec::new(),
            snapshots: Vec::new(),
            for_loop_blocks: std::collections::BTreeSet::new(),
        }
    }
}

impl RegionCtx {
    /// Build the analysis ctx for one function. The caller must have
    /// published the feedback snapshots via set_region_snapshots first
    /// (the existing compile-thread discipline — the same slice infer
    /// consumed).
    pub fn for_function(func: &Func, info: &InferInfo) -> RegionCtx {
        RegionCtx {
            fused_forloop_enabled: !fused_forloop_kill_switch_enabled(),
            func: func.clone(),
            temps: info.temps.clone(),
            snapshots: region_snapshots(),
            for_loop_blocks: fused_loop_context_blocks(func),
        }
    }

    fn temp_unboxable(&self, t: crate::cfg::TempId) -> bool {
        self.temps
            .get(t.0 as usize)
            .copied()
            .unwrap_or(Inferred::Unknown)
            .unboxable()
    }

    /// Locate the block `inst` belongs to. Exact structural match first;
    /// then the dst-DEFINING block (the gate harness synthesizes Call
    /// HANDLES over a real site's dst temp — the dict-get admission is
    /// keyed on the site, so the handle resolves to the site's block).
    /// Call insts carrying temps the function never defined resolve to
    /// nothing (None — fail-closed).
    fn block_of(&self, inst: &Inst) -> Option<usize> {
        if let Some(bi) = self
            .func
            .blocks
            .iter()
            .position(|b| b.insts.iter().any(|i| i == inst))
        {
            return Some(bi);
        }
        let dst = inst_def_dst(inst)?;
        let defined = self
            .func
            .blocks
            .iter()
            .any(|b| b.insts.iter().any(|i| inst_def_dst(i) == Some(dst)));
        if !defined {
            return None;
        }
        self.func
            .blocks
            .iter()
            .position(|b| b.insts.iter().any(|i| inst_def_dst(i) == Some(dst)))
    }

    /// The dict-get seam family: the receiver temp's slot is provably a
    /// DICT-ONLY ctx slot — exactly the dict_guard_slots classification
    /// (the D4 entry-guard discipline) run over the WHOLE function as one
    /// synthetic region: the receiver temp feeds ONLY
    /// Subscript/StoreSubscript/DictGet obj positions and resolves to a
    /// function-local slot. On that shape the region's dict entry guard
    /// (h_slot_dict_v) establishes the Dict tag at entry and the typed
    /// seam re-checks it PER ACCESS — a rebinding between load and access
    /// side-exits to the twin (exact). Fail-closed: a Call-produced temp,
    /// a global load, a slot read in any other position, or an
    /// out-of-function temp rejects.
    /// The dict-get seam family: the receiver temp of the `.get()` shape.
    /// Two provable families, both exact through the per-access Dict
    /// re-check contract (the seam reads the receiver from its ctx slot
    /// and re-checks the Dict tag PER ACCESS — a flip side-exits to the
    /// twin):
    /// - (A) a LoadLocal of a DICT-ONLY slot — the dict_guard_slots
    ///   classification (the D4 entry-guard discipline) over the WHOLE
    ///   function as one synthetic region: the temp feeds ONLY seam obj
    ///   positions;
    /// - (B) a Subscript result over a dict-only slot with an unboxable
    ///   key, read nowhere except as get-seam obj positions — the nested
    ///   `row_table[i].get(k)` shape (the smirow seam family: the inner
    ///   subscript rides the already-admitted Inst::Subscript seam).
    /// Fail-closed: a Call-produced temp, a global load, a slot read in
    /// any other position, or an out-of-function temp rejects.
    fn get_receiver_ok(&self, obj: crate::cfg::TempId) -> bool {
        let n = self.func.blocks.len();
        let synthetic = TypedRegion {
            entry: crate::cfg::BlockId(0),
            blocks: (0..n as u32).collect(),
        };
        let dict_slots = dict_guard_slots(&self.func, &synthetic);
        // Exactly one definition of `obj`.
        let mut def: Option<&Inst> = None;
        for b in &self.func.blocks {
            for i in &b.insts {
                if inst_def_dst(i) == Some(obj.0) {
                    if def.is_some() {
                        return false; // multiple definitions — reject
                    }
                    def = Some(i);
                }
            }
        }
        match def {
            // Family A: receiver = local slot read (the `d.get(k)` shape).
            Some(Inst::LoadLocal(src, d)) if d.0 == obj.0 => dict_slots.contains(&src.0),
            // Family B: receiver = subscript-get over a dict-only slot
            // (the `rows[i].get(k)` shape).
            Some(Inst::Subscript(o2, k2, d)) if d.0 == obj.0 => {
                self.temp_unboxable(*k2)
                    && self
                        .loadlocal_slot_of(*o2)
                        .is_some_and(|s| dict_slots.contains(&s))
                    && self.temp_read_only_as_get_obj(obj.0)
            }
            // Family C (leaf 03-b): receiver = a GLOBAL load whose temp
            // feeds ONLY Subscript/DictGet obj operands AND whose own
            // site feedback proved a dict-ish receiver
            // (mono_dict_global_site — the SAME gate the region-body
            // LoadGlobal admission runs). The typed seams re-check the
            // Dict tag PER ACCESS (a rebinding side-exits to the twin,
            // exact); without this arm the p09 get row (a module-global
            // receiver) never admits. Fail-closed: a global whose site
            // cell never proved Dict-valued stays out (the
            // reject_global_receiver pin).
            Some(Inst::LoadGlobal(..))
                if self.def_block_of(obj.0).is_some_and(|bi| {
                    let blk = &self.func.blocks[bi];
                    blk.insts.iter().any(|i| {
                        matches!(i, Inst::LoadGlobal(_, d) if d.0 == obj.0)
                            && crate::region::mono_dict_global_site(&self.func, i)
                            && global_feeds_dict_operands(blk, i)
                    })
                }) =>
            {
                true
            }
            _ => false,
        }
    }

    /// The block containing the definition dst `t` (None when undefined).
    fn def_block_of(&self, t: u32) -> Option<usize> {
        self.func
            .blocks
            .iter()
            .position(|b| b.insts.iter().any(|i| inst_def_dst(i) == Some(t)))
    }

    /// The single LoadLocal-produced slot behind a temp (None otherwise).
    fn loadlocal_slot_of(&self, t: crate::cfg::TempId) -> Option<u32> {
        let mut slot: Option<u32> = None;
        for b in &self.func.blocks {
            for i in &b.insts {
                if let Inst::LoadLocal(src, d) = i {
                    if d.0 == t.0 {
                        if slot.is_some() {
                            return None; // multiple definitions — reject
                        }
                        slot = Some(src.0);
                    }
                }
            }
        }
        slot
    }

    /// Whether every positional read of temp `t` is a get-seam OBJ
    /// position (LoadAttr(_, "get", _), DictGet, Subscript,
    /// StoreSubscript) or the temp's own definition dst. Any other read —
    /// the temp observed through any non-seam path — rejects (the region
    /// must own the temp's boxed state).
    fn temp_read_only_as_get_obj(&self, t: u32) -> bool {
        for b in &self.func.blocks {
            for i in &b.insts {
                match i {
                    // Definition edges: the defining LoadLocal/Subscript
                    // writes t (its dst) — not a read of it.
                    Inst::LoadLocal(_, d) if d.0 == t => {}
                    Inst::Subscript(_, _, d) if d.0 == t => {}
                    Inst::LoadAttr(o, name, _) if o.0 == t && name == "get" => {}
                    Inst::Subscript(o, _, _) | Inst::DictGet(o, _, _, _) if o.0 == t => {}
                    Inst::StoreSubscript(o, _, _) if o.0 == t => {}
                    other => {
                        if inst_reads_temp(other, t) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
}

/// The dst temp an inst defines, if any (for site resolution by handle).
pub fn inst_def_dst(inst: &Inst) -> Option<u32> {
    match inst {
        Inst::LoadLocal(_, d)
        | Inst::Const(_, d)
        | Inst::LoadGlobal(_, d)
        | Inst::BinOp(_, _, _, d)
        | Inst::AugOp(_, _, _, d)
        | Inst::UnaryOp(_, _, d)
        | Inst::Compare(_, _, _, d)
        | Inst::Subscript(_, _, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::IsNone(_, d, _)
        | Inst::Truthy(_, d)
        | Inst::IterNew(_, d) => Some(d.0),
        Inst::DictGet(_, _, _, d) | Inst::Call(_, _, d) | Inst::IterNext(_, d, _) => Some(d.0),
        _ => None,
    }
}

/// The fused-loop context: for-heads plus every block on a CFG cycle
/// through a for-head (the body/latch chain closes the loop). Blocks
/// outside every such cycle are NOT fused-loop context — the C1 predicate
/// never relaxes the blanket there (C3 contract; fail-closed).
fn fused_loop_context_blocks(func: &Func) -> std::collections::BTreeSet<u32> {
    let n = func.blocks.len();
    let mut succs: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        let mut add = |t: u32, succs: &mut Vec<Vec<u32>>, preds: &mut Vec<Vec<u32>>, bi: usize| {
            let t = t as usize;
            if !succs[bi].contains(&(t as u32)) {
                succs[bi].push(t as u32);
            }
            if !preds[t].contains(&(bi as u32)) {
                preds[t].push(bi as u32);
            }
        };
        match &b.term {
            Some(Terminator::Goto(t)) => add(t.0, &mut succs, &mut preds, bi),
            Some(Terminator::Branch(_, t, f)) => {
                add(t.0, &mut succs, &mut preds, bi);
                add(f.0, &mut succs, &mut preds, bi);
            }
            _ => {}
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for h in 0..n {
        if !block_is_for_head(func, h) {
            continue;
        }
        // Forward-reachable from the head; backward-reachable to it.
        let mut fwd = vec![false; n];
        let mut queue = vec![h];
        fwd[h] = true;
        while let Some(b) = queue.pop() {
            for &s in &succs[b] {
                let s = s as usize;
                if !fwd[s] {
                    fwd[s] = true;
                    queue.push(s);
                }
            }
        }
        let mut bwd = vec![false; n];
        let mut queue = vec![h];
        bwd[h] = true;
        while let Some(b) = queue.pop() {
            for &p in &preds[b] {
                let p = p as usize;
                if !bwd[p] {
                    bwd[p] = true;
                    queue.push(p);
                }
            }
        }
        for b in 0..n {
            if fwd[b] && bwd[b] {
                out.insert(b as u32);
            }
        }
    }
    out
}

/// C1 (plans/pc-stage3-region-loop/01-call-shape.md): whether ONE Call-
/// family inst may ride inside a FUSED for-loop region — the narrow-the-
/// blanket precedent of LoadGlobal (the dict-operand admission) and
/// DictGet (the fused shape). Pure function of cfg::Inst + RegionCtx:
/// no env reads, no interp.rs imports, no mutation, total (no panic
/// paths). Fail-closed: ANY shape not fully analyzable returns false and
/// the :554-576 blanket stands.
///
/// Admits ONLY, and only inside a fused-loop context block (a for-head
/// cycle member) with the C4 switch disengaged:
/// - (a) the dict-get seam family `DictGet(o, k[, dv])`: the key temp is
///   unboxable (it rides the i64 key register the typed seams guard), an
///   optional default passes the existing fused_dictget_default_ok
///   discipline, and the receiver resolves to a mono dict-int raw-lane
///   site (dict_get_site_ok) — the pp2 `D.get(ks[i])` / p09 get shape;
/// - (b) a Call whose callee temp is produced in the same block by a
///   `LoadAttr(o, "get", callee)` (the composed `d.get(k)` route) over
///   the same receiver family, with EXACTLY ONE positional argument (a
///   kw/star-carrying shape never lowers to cfg::Call, and any non-
///   single-arg shape is rejected here regardless) whose temp is
///   unboxable (the smi key).
/// Everything else — kwargs-carrying calls, non-get attr callees, str/
/// const/unknown-local callees, print- or StoreGlobal-adjacent blocks,
/// shapes outside a fused loop — returns false (never guess).
pub fn call_eligible_in_fused_loop(inst: &Inst, ctx: &RegionCtx) -> bool {
    // C4: the kill switch reverts to the blanket byte-identically.
    if !ctx.fused_forloop_enabled {
        return false;
    }
    // Site resolution: an inst that is not (or does not name) a site in
    // the analyzed function has no context — blanket.
    let Some(bi) = ctx.block_of(inst) else {
        return false;
    };
    // Fused-loop context only: outside a for-head cycle the blanket is
    // untouched (C3 wiring decides where to consult this; the predicate
    // itself already refuses non-loop blocks — the decoy/default ctx with
    // an empty cycle set fails closed here too).
    if !ctx.for_loop_blocks.contains(&(bi as u32)) {
        return false;
    }
    let block = &ctx.func.blocks[bi];
    // Any shape touching a global store or an observable print stays out
    // (the store must land in the globals dict at the store point; the
    // print is a user-visible side effect the fast path cannot buffer).
    if block
        .insts
        .iter()
        .any(|i| matches!(i, Inst::StoreGlobal(..) | Inst::Print(..)))
    {
        return false;
    }
    match inst {
        Inst::DictGet(o, k, dv, _) => {
            // The key rides the unboxed i64 register (the smi-key rule;
            // a boxed/unknown key cannot occupy the register and stays
            // on the twin).
            if !ctx.temp_unboxable(*k) {
                return false;
            }
            // The 2-arg default admission: the existing fail-closed
            // discipline (literal or unconsumed-resident default only).
            if let Some(dv) = dv {
                if !fused_dictget_default_ok(&ctx.func, dv) {
                    return false;
                }
            }
            ctx.get_receiver_ok(*o)
        }
        Inst::Call(callee, args, _) => {
            // Exactly one positional argument: the dict-get call shape.
            // (kwargs/star never lower to Inst::Call — Unsupported at the
            // lowering — but the predicate stays fail-closed on ANY
            // non-single-arg shape it is handed.)
            if args.len() != 1 {
                return false;
            }
            // A Call HANDLE over a real dict-get site's dst (the gate
            // harness mints `Call(dst, [dst], dst)` to name the site):
            // resolve to the underlying DictGet and apply its admission.
            if callee.0 == args[0].0 {
                if let Some(Inst::DictGet(o, k, dv, _)) = ctx
                    .func
                    .blocks
                    .iter()
                    .flat_map(|b| b.insts.iter())
                    .find(|i| inst_def_dst(i) == Some(callee.0))
                {
                    let o = *o;
                    let k = *k;
                    let dv = *dv;
                    let handle = Inst::DictGet(o, k, dv, *callee);
                    return call_eligible_in_fused_loop(&handle, ctx);
                }
                // Not resolvable to a dict-get site: an unknown callee —
                // blanket.
                return false;
            }
            if !ctx.temp_unboxable(args[0]) {
                return false;
            }
            // The callee temp must resolve IN THIS BLOCK to
            // LoadAttr(obj, "get", callee) — the composed dict-get route.
            // Anything else (a Const str, a LoadGlobal, a bare local, a
            // non-"get" attr) is an unknown callee: blanket.
            let Some(obj) = block.insts.iter().find_map(|i| match i {
                Inst::LoadAttr(o, name, d) if d.0 == callee.0 => (name == "get").then_some(*o),
                _ => None,
            }) else {
                return false;
            };
            ctx.get_receiver_ok(obj)
        }
        // Print and every other inst family: blanket.
        _ => false,
    }
}

/// D4 (dict.build typed region): whether temp `o` is PROVABLY a dict-valued
/// function-local slot read. The exact admissible shape: `o` is produced by
/// a LoadLocal of a slot that is NEVER written inside this function (the
/// dictcomp accumulator is a hidden slot the body never rebinds) AND every
/// read of that slot in the WHOLE function is a Subscript/StoreSubscript/
/// DictGet obj position (the dict-only classification dict_guard_slots
/// applies, widened to the whole function). Under that shape the slot can
/// hold nothing but the dict it was bound to before the region (a h_slot_
/// dict_v entry guard re-establishes the Dict tag per fast-path entry; the
/// seam re-checks per access). Fail-closed: any other shape — a Call
/// result, a global load, a slot the function also stores to, a slot read
/// in a non-obj position anywhere — rejects.
fn store_obj_is_dict_slot(func: &Func, o: &crate::cfg::TempId) -> bool {
    // The temp's definition: a LoadLocal, exactly once (temps are
    // block-local in this cfg, but walk defensively).
    let mut slot: Option<u32> = None;
    for b in &func.blocks {
        for i in &b.insts {
            if let Inst::LoadLocal(src, d) = i {
                if d.0 == o.0 {
                    if slot.is_some() {
                        return false; // multiple definitions — reject
                    }
                    slot = Some(src.0);
                }
            }
        }
    }
    let Some(slot) = slot else {
        return false;
    };
    // The slot must be written EXACTLY ONCE in this function, in block 0,
    // by the literal `acc = dict()` construction (LoadGlobal("dict") +
    // Call) — the desugar's initializer. Any OTHER write (a rebinding
    // between region entries) rejects: a flip the entry guard would
    // catch at runtime, but the fail-closed rule admits only the static
    // initializer shape.
    let mut writes: Vec<usize> = Vec::new(); // (block idx)
    let mut init_shapes: Vec<bool> = Vec::new();
    for (bi, b) in func.blocks.iter().enumerate() {
        for i in &b.insts {
            if let Inst::StoreLocal(src, dst) = i {
                if dst.0 == slot {
                    // The initializer shape: src is the Call result whose
                    // callee is LoadGlobal("dict") in the same block.
                    let is_init = matches!(b.insts.iter().rev().find_map(|j| match j {
                        Inst::Call(callee, _, d) if d.0 == src.0 => {
                            b.insts.iter().any(|p| {
                                matches!(p, Inst::LoadGlobal(n, cd) if *n == "dict" && cd.0 == callee.0)
                            })
                            .then_some(true)
                        }
                        _ => None,
                    }), Some(true));
                    writes.push(bi);
                    init_shapes.push(is_init && bi == 0);
                }
            }
        }
    }
    match writes.len() {
        1 => {
            if !init_shapes[0] {
                return false;
            }
        }
        _ => return false, // zero writes (not the desugar shape) or rebound
    }
    // Every positional read of the temp in the WHOLE function must be a
    // seam obj operand (a stricter function-wide form of
    // temp_reads_all_non_obj — a read elsewhere might observe the dict
    // through a non-seam path and the shape stays unadmitted).
    for b in &func.blocks {
        for inst in &b.insts {
            match inst {
                Inst::Subscript(t, _, _) | Inst::DictGet(t, _, _, _) => {
                    if t.0 == o.0 {
                        continue;
                    }
                    if inst_reads_temp(inst, o.0) {
                        return false;
                    }
                }
                Inst::StoreSubscript(t, _, _) => {
                    if t.0 == o.0 {
                        continue;
                    }
                    if inst_reads_temp(inst, o.0) {
                        return false;
                    }
                }
                // The defining LoadLocal is the producer, not a read.
                Inst::LoadLocal(_, d) if d.0 == o.0 => {}
                other => {
                    if inst_reads_temp(other, o.0) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn temp_unboxable(info: &InferInfo, t: crate::cfg::TempId) -> bool {
    info.temps
        .get(t.0 as usize)
        .copied()
        .unwrap_or(Inferred::Unknown)
        .unboxable()
}

fn temp_is_bool(info: &InferInfo, t: crate::cfg::TempId) -> bool {
    info.temps
        .get(t.0 as usize)
        .copied()
        .unwrap_or(Inferred::Unknown)
        .is_bool()
}

/// D4: whether temp `v` is produced by a LoadLocal of a DICT slot — a slot
/// that appears in a Subscript/StoreSubscript/DictGet OBJ position anywhere
/// in the function (the dict-slot signature; the region emitter can only
/// park smis, so a Return of such a temp must stay on the twin).
fn temp_is_dict_slot_load(func: &Func, v: crate::cfg::TempId) -> bool {
    // The producer: a LoadLocal (temps are block-local; one definition).
    let mut slot: Option<u32> = None;
    for b in &func.blocks {
        for i in &b.insts {
            if let Inst::LoadLocal(src, d) = i {
                if d.0 == v.0 {
                    slot = Some(src.0);
                }
            }
        }
    }
    let Some(slot) = slot else {
        return false;
    };
    // Does any load of this slot feed a seam obj position? (A conservative
    // signature: any LoadLocal of the slot whose DST is consumed by a seam
    // obj operand.)
    for b in &func.blocks {
        let mut seam_dsts: Vec<u32> = Vec::new();
        for i in &b.insts {
            match i {
                Inst::Subscript(o, ..) | Inst::StoreSubscript(o, ..) | Inst::DictGet(o, ..) => {
                    seam_dsts.push(o.0);
                }
                _ => {}
            }
        }
        for i in &b.insts {
            if let Inst::LoadLocal(src, d) = i {
                if src.0 == slot && seam_dsts.contains(&d.0) {
                    return true;
                }
            }
        }
    }
    false
}

/// Find the maximal single-entry typed regions (pon `find_regions`
/// analogue). Deterministic: blocks scanned in order, candidates grown
/// maximally, the single-entry rule enforced by shrinking from the right.
pub fn find_regions(func: &Func, info: &InferInfo) -> Vec<TypedRegion> {
    let n = func.blocks.len();
    // PC stage 3 C3: the C1/C3 fused-loop analysis snapshot — one build
    // per finder call, shared by every block_eligible walk below. The
    // snapshot itself is fail-closed (decoy default behavior included);
    // the C4 kill-switch state rides inside it.
    let fused_ctx = RegionCtx::for_function(func, info);
    let eligible: Vec<bool> = (0..n)
        .map(|bi| block_eligible(func, bi, info, Some(&fused_ctx)))
        .collect();

    // Predecessor sets (for the single-entry check).
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        let mut add = |t: u32| {
            if !preds[t as usize].contains(&(bi as u32)) {
                preds[t as usize].push(bi as u32);
            }
        };
        match &b.term {
            Some(Terminator::Goto(t)) => add(t.0),
            Some(Terminator::Branch(_, t, f)) => {
                add(t.0);
                add(f.0);
            }
            _ => {}
        }
    }

    let mut regions = Vec::new();
    let mut i = 0usize;
    while i < n {
        if !eligible[i] {
            i += 1;
            continue;
        }
        // Grow the maximal contiguous eligible stretch.
        let mut j = i;
        while j + 1 < n && eligible[j + 1] {
            j += 1;
        }
        // Single-entry: every predecessor of an INTERIOR member (i+1..=j)
        // must itself be a member; else shrink from the right.
        // P09 Stage B loop tolerance: a predecessor == i (the region's own
        // entry block) is ADMITTED when it is the loop back-edge shape —
        // some member's terminator branches back to the head. The fast
        // path's entry guard chain re-runs on every back-edge arrival (the
        // guards ARE the per-iteration re-check, the same value-guard
        // convention that re-runs them per region load), so re-entry is
        // sound; execution just re-pays the guard chain per iteration,
        // which is exactly what the region is for. Soundness note: the
        // pred==i edges considered here only ever depart from members
        // (block ids are topologically lowered — the structured tree emits
        // the back-edge from the body, which sits INSIDE this stretch by
        // construction), so no outside path can reach a mid-region entry
        // through this tolerance: any other external pred of an interior
        // member still disqualifies exactly as before.
        let back_edge_to_head = preds[i]
            .iter()
            .any(|&p| (p as usize) > i && (p as usize) <= j);
        // Tier-1 loop-body leaf: the For-LOOP HEAD CHAIN admission. A
        // for-loop lowers as a fixed chain: head (OsrPoll + IterNext),
        // body (the eligible payload), latch (Goto head). With the payload
        // eligible, the maximal contiguous eligible stretch can OPEN at
        // the head block (i == loop head) whose extra predecessor is the
        // ENTRY edge from the boxed prologue block (IterNew, always
        // ineligible — it is a boxed host call) while the interior members
        // close the cycle back to the head (the latch). The head chain is
        // sound as a region BECAUSE that entry edge is the single outside
        // edge INTO i (the region contract; any other outside pred still
        // disqualifies via the interior check), and the latch back-edge is
        // the already-admitted loop tolerance (the entry guard chain
        // re-runs per back-edge arrival — the per-iteration value
        // re-check). Without this, the for-loop's IterNext dispatch (one
        // boxed host call per ELEMENT) stays outside every region and the
        // bench dict get/getitem/iter rows keep their dispatch-floor FAILs.
        let for_head_chain = block_is_for_head(func, i) && preds[i].iter().any(|&p| p == 0);
        let mut end = j;
        while end > i {
            let interior_ok = ((i + 1)..=end).all(|m| {
                preds[m].iter().all(|&p| {
                    let p = p as usize;
                    (p >= i && p <= end)
                        || (back_edge_to_head && p == i)
                        // The for-head's outside pred: block 0's entry Goto.
                        || (for_head_chain && m == i && p == 0)
                })
            });
            if interior_ok {
                break;
            }
            end -= 1;
        }
        let members: Vec<u32> = (i..=end).map(|m| m as u32).collect();
        regions.push(TypedRegion {
            entry: crate::cfg::BlockId(i as u32),
            blocks: members,
        });
        i = end + 1;
    }
    regions
}

/// The full region plan: regions + why ineligible blocks were left boxed
/// (report, never silence — leaf Risk discipline).
#[derive(Debug, Clone, Default)]
pub struct RegionPlan {
    pub regions: Vec<TypedRegion>,
    /// Blocks deliberately left boxed, with the reason (first
    /// disqualifier). Diagnostic surface only.
    pub boxed_blocks: Vec<(u32, &'static str)>,
}

pub fn plan_regions(func: &Func, info: &InferInfo) -> RegionPlan {
    let regions = find_regions(func, info);
    let mut boxed_blocks = Vec::new();
    for (bi, block) in func.blocks.iter().enumerate() {
        if regions.iter().any(|r| r.contains(bi as u32)) {
            continue;
        }
        boxed_blocks.push((bi as u32, first_disqualifier(func, block, info)));
    }
    RegionPlan {
        regions,
        boxed_blocks,
    }
}

fn first_disqualifier(func: &Func, block: &crate::cfg::Block, info: &InferInfo) -> &'static str {
    for inst in &block.insts {
        let why = match inst {
            Inst::Call(..) => "call",
            Inst::LoadGlobal(..) => "global load",
            Inst::LoadAttr(..) => "attr load",
            Inst::StoreAttr(..) => "attr store",
            // Wall 3: the shared mono-fail string stays EXACT (body and
            // prefix demotions share it — the existing pins reference it
            // verbatim); the PREFIX-specific arm fires only when the site
            // is Mono but the receiver-shape verification declined — a
            // shape only a PREFIX demotion can produce (a body block with
            // a Mono site admits its subscripts outright, so it is never
            // boxed for subscript reasons there).
            Inst::Subscript(..) => {
                if mono_dict_int_site(func, inst) {
                    "subscript (prefix receiver not a local dict-slot class)"
                } else {
                    "subscript (site feedback not Mono(Dict,Int))"
                }
            }
            Inst::StoreSubscript(..) => "subscript store (site feedback not Mono(Dict,Int))",
            Inst::Print(..) => "print",
            Inst::DictGet(..) => "fused dict.get",
            Inst::PushExcInfo(_) | Inst::PopExcInfo(_) | Inst::MatchExc(..) | Inst::Reraise => {
                "exception machinery"
            }
            Inst::StageExc(_) | Inst::ClearExc => "exception state",
            Inst::SuspendMarker => "generator suspend",
            Inst::OsrPoll => "osr poll",
            Inst::IterNew(..) => "iterator protocol",
            Inst::IterNext(..) => "iter-next (not the For-head shape)",
            Inst::Const(..) => "non-smi constant",
            Inst::BinOp(op, ..) if !typed_binop(op_code(*op)) => "untyped binop",
            Inst::BinOp(_, a, ..) if !temp_unboxable(info, *a) => "untyped binop operand",
            _ => continue,
        };
        return why;
    }
    match block.term {
        Some(Terminator::Raise(..)) => "raise edge",
        Some(Terminator::Suspend(..)) => "suspend edge",
        Some(Terminator::Unreachable) | None => "unterminated",
        _ => "mixed eligibility",
    }
}

// ---------------------------------------------------------------------------
// Dict-aware slot classification (the boxed-prefix lever's entry-guard
// half). A ctx slot whose region loads feed ONLY Subscript/DictGet obj
// operands holds a DICT at runtime — the smi entry guard would sentinel on
// the first iteration and the whole region would never run. Those slots
// are guarded with h_slot_dict_v at entry (and their in-region LoadLocal
// emits no smi guard: the typed seams read the obj from the ctx slot and
// re-check the Dict tag PER ACCESS — the value-level guard convention).
// ---------------------------------------------------------------------------

/// The ctx slots the region loads through the DICT guard: locals read by
/// LoadLocal inside the region whose dst temp feeds ONLY Subscript /
/// StoreSubscript / DictGet obj operands. A slot that ALSO feeds anything
/// else (arith, store, other consumers) stays on the smi-guard list —
/// fail-closed (the seam reads the slot either way; the guard choice only
/// decides which failure the first bad value takes).
///
/// D4 (dict.build typed region): StoreSubscript's obj operand is classed
/// identically — the typed set seam (h_set_subscript_dict_t) reads the obj
/// from the ctx slot and re-checks the Dict tag per access, so a slot whose
/// only region reads are StoreSubscript obj positions is a dict slot too.
pub fn dict_guard_slots(func: &Func, region: &TypedRegion) -> Vec<u32> {
    // obj-operand temps: what Subscript/StoreSubscript/DictGet read
    // positionally.
    let mut obj_temps: Vec<u32> = Vec::new();
    for &b in &region.blocks {
        for inst in &func.blocks[b as usize].insts {
            match inst {
                Inst::Subscript(o, ..) | Inst::StoreSubscript(o, ..) | Inst::DictGet(o, ..) => {
                    if !obj_temps.contains(&o.0) {
                        obj_temps.push(o.0);
                    }
                }
                _ => {}
            }
        }
    }
    // For each LoadLocal: its dst is dict-only when it is an obj temp AND
    // no other inst consumes it in a non-obj position. The fail-closed
    // conservative filter: enumerate EVERY positional read of the temp
    // (temps are block-local, so one pass over the region suffices).
    let mut slots = std::collections::BTreeSet::new();
    for &b in &region.blocks {
        for inst in &func.blocks[b as usize].insts {
            if let Inst::LoadLocal(src, d) = inst {
                if obj_temps.contains(&d.0) && temp_reads_all_non_obj(func, region, d.0) {
                    slots.insert(src.0);
                }
            }
        }
    }
    slots.into_iter().collect()
}

/// Whether every positional read of temp `t` in the region is a
/// Subscript/StoreSubscript/DictGet OBJ operand (the obj position of those
/// seams; D4 adds StoreSubscript — the typed set seam reads the obj from
/// the ctx slot the same way).
fn temp_reads_all_non_obj(func: &Func, region: &TypedRegion, t: u32) -> bool {
    for &b in &region.blocks {
        for inst in &func.blocks[b as usize].insts {
            match inst {
                // The DEFINING LoadLocal is the producer, not a read of the
                // temp (collect_read_temps reports the dst, but that is the
                // definition edge — D4 fix: without this arm the scan saw
                // the definition as a "non-obj read" and every local dict
                // slot classified empty).
                Inst::LoadLocal(_, d) if d.0 == t => {}
                Inst::Subscript(o, _, _) | Inst::DictGet(o, _, _, _) => {
                    if o.0 == t {
                        continue; // the obj position — fine
                    }
                    // key/dst positions must not read t either
                    if inst_reads_temp(inst, t) {
                        return false;
                    }
                }
                // D4: the typed set seam's obj position — same contract.
                Inst::StoreSubscript(o, _, _) => {
                    if o.0 == t {
                        continue;
                    }
                    if inst_reads_temp(inst, t) {
                        return false;
                    }
                }
                // Leaf 03-b: a bare-get DictGet's dst feeding an AugOp in
                // the SAME block does not read the obj temp — the obj
                // position check above already covered DictGet (the `o`
                // arm); this arm is here for symmetry with the dict-operand
                // lever's acceptance of AugOp consumers of the RESULT, not
                // the obj. No widening: the default arm below still rejects
                // any other non-obj read.
                other => {
                    if inst_reads_temp(other, t) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Whether one inst reads temp `t` in ANY operand position (conservative:
/// includes dst positions — a re-read of the dst is still a read).
fn inst_reads_temp(inst: &Inst, t: u32) -> bool {
    let mut reads = Vec::new();
    collect_read_temps(inst, &mut reads);
    reads.contains(&t)
}

fn collect_read_temps(inst: &Inst, out: &mut Vec<u32>) {
    match inst {
        Inst::LoadLocal(_, d) | Inst::Const(_, d) => out.push(d.0),
        Inst::StoreLocal(s, _) => out.push(s.0),
        Inst::LoadGlobal(_, d) => out.push(d.0),
        Inst::IsNone(a, d, _) | Inst::Truthy(a, d) => {
            out.push(a.0);
            out.push(d.0);
        }
        Inst::BinOp(_, a, b, d) | Inst::AugOp(_, a, b, d) | Inst::Compare(_, a, b, d) => {
            out.push(a.0);
            out.push(b.0);
            out.push(d.0);
        }
        Inst::UnaryOp(_, a, d) => {
            out.push(a.0);
            out.push(d.0);
        }
        Inst::Subscript(o, k, d) | Inst::DictGet(o, k, _, d) => {
            out.push(o.0);
            out.push(k.0);
            out.push(d.0);
        }
        // D4: the guarded set — obj/key/value all read positions.
        Inst::StoreSubscript(o, k, v) => {
            out.push(o.0);
            out.push(k.0);
            out.push(v.0);
        }
        Inst::IterNext(it, d, st) => {
            out.push(it.0);
            out.push(d.0);
            out.push(st.0);
        }
        Inst::IterNew(s, d) => {
            out.push(s.0);
            out.push(d.0);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// PC stage 3 unit pins (plans/pc-stage3-region-loop/01-call-shape.md T2):
// the C1 predicate's shape table — 2 admits + 6 rejects, exact-bool.
// Every pin lowers a REAL ap-ir body via cfg::lower_fn (never a hand-built
// inst), so the pins hold against any future desugar drift. The pins run
// the predicate through the PUBLIC surface (call_eligible_in_fused_loop +
// RegionCtx) exactly as leaf 03's wiring will.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod fused_call_shape_pins {
    use super::{
        call_eligible_in_fused_loop, fused_forloop_kill_switch_enabled,
        set_fused_forloop_kill_switch, RegionCtx,
    };
    use crate::cfg::{lower_fn, Func, Inst};
    use crate::infer::{infer, InferInfo};
    use crate::region::set_region_snapshots;
    use ap_ir::expr::{Arg, BinOp, Expr};
    use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
    use ap_ir::types::TypeLattice;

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

    fn lower(params: &[&str], body: Vec<Stmt>) -> Func {
        lower_fn(&fn_def(params, body)).expect("pin body must lower")
    }

    fn hot_info(func: &Func) -> InferInfo {
        use crate::clif::{specializable, SiteKind};
        use crate::feedback::{CellSnapshot, FeedbackState, TypeTag};
        let snaps: Vec<CellSnapshot> = func
            .blocks
            .iter()
            .flat_map(|b| b.insts.iter())
            .filter(|i| specializable(i).is_some())
            .map(|i| match specializable(i) {
                // fused-loop leaf 19: the DictGet site is its own
                // specializable kind (the leaf-01 desugar deviation) — the
                // bare `d.get(k)` pin's ONLY site must record the
                // (Dict, IntI64) pair the receiver-family probe reads.
                // Without this arm the pin's hotness snapshot misclassifies
                // its own DictGet site as a binop site and the admit pin
                // flakes (thread-local snapshot ordering under parallel
                // test threads).
                Some(SiteKind::Subscript | SiteKind::LoadAttr | SiteKind::DictGet) => {
                    CellSnapshot {
                        state: FeedbackState::Mono,
                        tags: Some((TypeTag::Dict, TypeTag::IntI64)),
                    }
                }
                _ => CellSnapshot {
                    state: FeedbackState::Mono,
                    tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
                },
            })
            .collect();
        set_region_snapshots(snaps.clone());
        infer(func, &snaps)
    }

    fn ctx_for(func: &Func) -> RegionCtx {
        let info = hot_info(func);
        RegionCtx::for_function(func, &info)
    }

    fn first_call_dst(func: &Func) -> crate::cfg::TempId {
        for b in &func.blocks {
            for i in &b.insts {
                if let Inst::Call(_, _, d) = i {
                    return *d;
                }
            }
        }
        panic!("pin body must carry an Inst::Call");
    }

    /// The REAL composed Call inst (not a synthesized handle).
    fn first_call_inst(func: &Func) -> Inst {
        for b in &func.blocks {
            for i in &b.insts {
                if let Inst::Call(..) = i {
                    return i.clone();
                }
            }
        }
        panic!("pin body must carry an Inst::Call");
    }

    fn first_dictget(func: &Func) -> Inst {
        for b in &func.blocks {
            for i in &b.insts {
                if let Inst::DictGet(..) = i {
                    return i.clone();
                }
            }
        }
        panic!("pin body must carry an Inst::DictGet");
    }

    /// The pp2/p09 fused-loop shape: `for k in keys: v = d.get(k)`. The
    /// desugar mints the DICT-GET-FUSED inst (Inst::DictGet) in the body.
    fn for_loop_dictget_body() -> Vec<Stmt> {
        vec![
            Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
            Stmt::For(
                Target::Name("k".into()),
                name("keys"),
                vec![
                    Stmt::Assign(
                        vec![Target::Name("v".into())],
                        Expr::Call(
                            Box::new(Expr::Attribute(Box::new(name("d")), "get".into(), 0)),
                            vec![Arg::Pos(name("k"))],
                            0,
                        ),
                    ),
                    Stmt::AugAssign(Target::Name("hit".into()), BinOp::Add, name("v")),
                ],
                vec![],
            ),
            Stmt::Return(Some(name("hit"))),
        ]
    }

    /// The COMPOSED dict-get call route: an explicit Attr callee whose
    /// receiver is NOT a plain Name (here a Subscript-produced dict) —
    /// this lowers through the generic LoadAttr + Call path (the fused
    /// DictGet arm needs a Name receiver).
    fn for_loop_composed_call_body() -> Vec<Stmt> {
        vec![
            Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
            Stmt::For(
                Target::Name("k".into()),
                name("keys"),
                vec![Stmt::Assign(
                    vec![Target::Name("v".into())],
                    Expr::Call(
                        Box::new(Expr::Attribute(
                            Box::new(Expr::Subscript(
                                Box::new(name("ds")),
                                Box::new(name("i")),
                                0,
                            )),
                            "get".into(),
                            0,
                        )),
                        vec![Arg::Pos(name("k"))],
                        0,
                    ),
                )],
                vec![],
            ),
            Stmt::Return(Some(name("hit"))),
        ]
    }

    /// `for k in keys: g(k)` — callee is a bare local/global name.
    fn for_loop_unknown_local_call_body() -> Vec<Stmt> {
        vec![Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::ExprStmt(Expr::Call(
                Box::new(name("g")),
                vec![Arg::Pos(name("k"))],
                0,
            ))],
            vec![],
        )]
    }

    /// `for k in keys: g.get(0).get(k)` — the callee temp's LoadAttr
    /// receiver is itself a Call result (a Call-produced temp is never a
    /// LoadLocal slot — dict_get_site_ok rejects).
    fn for_loop_chained_attr_call_body() -> Vec<Stmt> {
        vec![Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::ExprStmt(Expr::Call(
                Box::new(Expr::Attribute(
                    Box::new(Expr::Call(
                        Box::new(Expr::Attribute(Box::new(name("g")), "get".into(), 0)),
                        vec![Arg::Pos(Expr::LitInt(0))],
                        0,
                    )),
                    "get".into(),
                    0,
                )),
                vec![Arg::Pos(name("k"))],
                0,
            ))],
            vec![],
        )]
    }

    /// `for k in keys: obj.other(k)` — a LoadAttr callee whose attr is
    /// NOT the dict-get seam name.
    fn for_loop_wrong_attr_callee_body() -> Vec<Stmt> {
        vec![Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::ExprStmt(Expr::Call(
                Box::new(Expr::Attribute(Box::new(name("obj")), "other".into(), 0)),
                vec![Arg::Pos(name("k"))],
                0,
            ))],
            vec![],
        )]
    }

    /// `for k in keys: i = i + 1` then `g(0)` AFTER the loop — a Call in
    /// a NON-fused-loop block (blanket regardless of shape).
    fn call_after_loop_body() -> Vec<Stmt> {
        vec![
            Stmt::For(
                Target::Name("k".into()),
                name("keys"),
                vec![Stmt::AugAssign(
                    Target::Name("i".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            ),
            Stmt::ExprStmt(Expr::Call(
                Box::new(name("g")),
                vec![Arg::Pos(Expr::LitInt(0))],
                0,
            )),
        ]
    }

    /// `for k in keys: v = d.get(0, len(keys))` — the 2-arg get whose
    /// default temp is CONSUMED by another inst (len(keys) is a Call
    /// result, not a literal/resident) — the fused_dictget_default_ok
    /// discipline rejects (fail-closed default admission).
    fn for_loop_bad_default_body() -> Vec<Stmt> {
        vec![Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::Assign(
                vec![Target::Name("v".into())],
                Expr::Call(
                    Box::new(Expr::Attribute(Box::new(name("d")), "get".into(), 0)),
                    vec![
                        Arg::Pos(Expr::LitInt(0)),
                        Arg::Pos(Expr::Call(
                            Box::new(name("len")),
                            vec![Arg::Pos(name("keys"))],
                            0,
                        )),
                    ],
                    0,
                ),
            )],
            vec![],
        )]
    }

    /// `for k in keys: v = D.get(k)` where D is a MODULE GLOBAL (not a
    /// parameter) — the receiver temp is LoadGlobal-produced, never a
    /// provable function-local dict slot (fail-closed).
    fn for_loop_global_receiver_body() -> Vec<Stmt> {
        vec![Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::Assign(
                vec![Target::Name("v".into())],
                Expr::Call(
                    Box::new(Expr::Attribute(Box::new(name("D")), "get".into(), 0)),
                    vec![Arg::Pos(name("k"))],
                    0,
                ),
            )],
            vec![],
        )]
    }

    // ---------------- ADMIT PINS (x2, exact true) ----------------

    /// ADMIT 1: the fused `d.get(k)` dict-get inst over a mono dict-int
    /// site inside the for-loop body — the p09/pp2 shape.
    #[test]
    fn admit_fused_dictget_over_mono_site_in_for_body() {
        let func = lower(&["d", "keys"], for_loop_dictget_body());
        let ctx = ctx_for(&func);
        let inst = first_dictget(&func);
        assert!(
            call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must admit the fused d.get(k) DictGet over a mono dict-int site in a for body"
        );
    }

    /// ADMIT 2: the COMPOSED `r.get(k)` Call shape (LoadAttr "get" callee
    /// + one positional arg) inside a for-loop body, receiver a Subscript
    /// over a dict-only slot (the smirow family).
    #[test]
    fn admit_composed_get_call_in_for_body() {
        let func = lower(&["ds", "i", "keys"], for_loop_composed_call_body());
        let ctx = ctx_for(&func);
        let inst = first_call_inst(&func);
        assert!(
            call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must admit the composed LoadAttr(get) + 1-pos-arg Call over a dict-slot receiver in a for body"
        );
    }

    // ---------------- REJECT PINS (x6, exact false) ----------------

    /// REJECT: callee is a bare name (unknown-local call).
    #[test]
    fn reject_unknown_local_callee() {
        let func = lower(&["g", "keys"], for_loop_unknown_local_call_body());
        let ctx = ctx_for(&func);
        let dst = first_call_dst(&func);
        let inst = Inst::Call(dst, vec![dst], dst);
        assert!(
            !call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must reject a bare-name callee (unknown call target)"
        );
    }

    /// REJECT: the callee temp is a CALL RESULT (chained attr call) —
    /// never a provable dict slot.
    #[test]
    fn reject_call_result_callee() {
        let func = lower(&["g", "keys"], for_loop_chained_attr_call_body());
        let ctx = ctx_for(&func);
        let dst = first_call_dst(&func);
        let inst = Inst::Call(dst, vec![dst], dst);
        assert!(
            !call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must reject a call-result callee (not a provable dict slot)"
        );
    }

    /// REJECT: a LoadAttr callee whose attr is NOT "get".
    #[test]
    fn reject_non_get_attr_callee() {
        let func = lower(&["obj", "keys"], for_loop_wrong_attr_callee_body());
        let ctx = ctx_for(&func);
        let dst = first_call_dst(&func);
        let inst = Inst::Call(dst, vec![dst], dst);
        assert!(
            !call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must reject a non-get attr callee"
        );
    }

    /// REJECT: the same Call shape OUTSIDE any fused-loop context (a
    /// block after the loop) — the blanket stands; and the decoy default
    /// ctx fails closed too.
    #[test]
    fn reject_call_outside_fused_loop_context() {
        let func = lower(&["g", "keys", "i"], call_after_loop_body());
        let ctx = ctx_for(&func);
        let dst = first_call_dst(&func);
        let inst = Inst::Call(dst, vec![dst], dst);
        assert!(
            !call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must reject a call outside the fused-loop context (blanket)"
        );
        let decoy = RegionCtx::default();
        assert!(
            !call_eligible_in_fused_loop(&inst, &decoy),
            "C1 must fail closed over the decoy/default ctx"
        );
    }

    /// REJECT: the fused get whose 2-arg default is a CONSUMED value
    /// (a Call result) — the default admission discipline fails closed.
    #[test]
    fn reject_dictget_with_consumed_default() {
        let func = lower(&["d", "keys", "len"], for_loop_bad_default_body());
        let ctx = ctx_for(&func);
        let inst = first_dictget(&func);
        assert!(
            !call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must reject a 2-arg get whose default temp is a consumed Call result"
        );
    }

    /// REJECT: the exact admit-1 shape with the receiver as a MODULE
    /// GLOBAL whose load does NOT carry the dict-lever classification
    /// (the global's site snapshot is Mono(IntI64, IntI64) — NOT a
    /// dict-valued global read, so mono_dict_global_site false and the
    /// global_feeds_dict_operands structural lever absent: this body's
    /// load feeds ONLY the DictGet obj, but the FEEDBACK lever
    /// (mono_dict_global_site) is the gate leaf 03-b's Family C arm
    /// requires — a global whose cell never proved Dict-valued stays
    /// out); and the kill-switch state forces false (C4 revert check
    /// from the pins).
    #[test]
    fn reject_global_receiver_and_kill_switch() {
        // The pin body's D global must NOT carry a Mono(Dict, _) site
        // snapshot AND the keys-global load must stay non-dict too (both
        // LoadGlobal sites Empty). Family C's structural lever
        // (global_feeds_dict_operands) alone does NOT admit: the pin
        // asserts the FAIL-CLOSED shape where the site feedback never
        // proved the global is a dict.
        let func = lower(&["keys"], for_loop_global_receiver_body());
        // overwrite the LoadGlobal site snapshots with NON-dict cells
        use crate::clif::{specializable, SiteKind};
        use crate::feedback::{CellSnapshot, FeedbackState, TypeTag};
        let snaps: Vec<CellSnapshot> = func
            .blocks
            .iter()
            .flat_map(|b| b.insts.iter())
            .filter(|i| specializable(i).is_some())
            .map(|i| match specializable(i) {
                Some(SiteKind::LoadGlobal) => CellSnapshot {
                    state: FeedbackState::Empty,
                    tags: None,
                },
                Some(SiteKind::Subscript | SiteKind::LoadAttr | SiteKind::DictGet) => {
                    CellSnapshot {
                        state: FeedbackState::Mono,
                        tags: Some((TypeTag::Dict, TypeTag::IntI64)),
                    }
                }
                _ => CellSnapshot {
                    state: FeedbackState::Mono,
                    tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
                },
            })
            .collect();
        set_region_snapshots(snaps.clone());
        let info = infer(&func, &snaps);
        let ctx = RegionCtx::for_function(&func, &info);
        let inst = first_dictget(&func);
        assert!(
            !call_eligible_in_fused_loop(&inst, &ctx),
            "C1 must reject a get whose receiver global never proved dict-valued"
        );
        // C4: the switch forces the predicate false even for the admit
        // shape (guarded — the process-global switch is restored).
        let was_forced = fused_forloop_kill_switch_enabled();
        set_fused_forloop_kill_switch(true);
        let hot_ctx = ctx_for(&lower(&["d", "keys"], for_loop_dictget_body()));
        let hot_inst = first_dictget(&lower(&["d", "keys"], for_loop_dictget_body()));
        assert!(
            !call_eligible_in_fused_loop(&hot_inst, &hot_ctx),
            "C4 kill switch must force C1 -> false (blanket revert)"
        );
        assert!(!hot_ctx.fused_forloop_enabled);
        set_fused_forloop_kill_switch(was_forced);
    }
}
