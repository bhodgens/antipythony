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
    outside_preds.iter().all(|&p| p == 0)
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
/// floordiv/mod family; div-zero and range failures side-exit). Shifts and
/// bitops are excluded from the v0 slice (rhs-range guards are subtler;
/// they land behind a dedicated probe later).
///
/// Issue #177: `OP_DIV` (Python `/`) is EXCLUDED. CPython `/` is always
/// true division (S-01-6): `7 / 2 == 3.5`, never the truncated integer
/// quotient `sdiv` would produce. There is no smi-exact i64 lowering for
/// it — the boxed twin's `h_binop` `TrueDiv` arm (runtime.rs `decode_binop:
/// OP_DIV => TrueDiv` → `true_div_int_int`) owns int/int `/` and is
/// CPython-exact. Admitting Div here made the tier-1 fast path silently
/// return an Int where CPython returns a Float.
pub fn typed_binop(code: i64) -> bool {
    matches!(
        code,
        rt::OP_ADD | rt::OP_SUB | rt::OP_MUL | rt::OP_FLOORDIV | rt::OP_MOD
    )
}

/// P09 tier-1 Stage B: the deterministic (block, inst) index a Subscript/
/// StoreSubscript site occupies in the shared `specializable` walk —
/// exactly the feedback-slot id the final lowering embeds as the site's
/// first helper immediate (clif.rs `SiteCounter`, same order). The region
/// finder consults the SNAPSHOTTED cell for that slot (the compile runs
/// on the enqueueing thread — the snapshot-at-enqueue discipline, never
/// a live-cell read).
fn subscript_site_index(func: &Func, target: &crate::cfg::Inst) -> usize {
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

/// Whether one BinOp opcode has i64-native AUGMENTED semantics (P09
/// Stage B): `x op= e` lowers typed as the identical smi arithmetic.
/// The aug-vs-plain divergence classes (list `+=` aliasing, `__iadd__`
/// dunders, str/float coercion) all have NON-smi operands on at least one
/// side — the unboxable admission below rejects them — so the typed
/// reading of these opcodes is value-exact for every admitted pair.
pub fn typed_augop(code: i64) -> bool {
    typed_binop(code)
}

/// Whether a block may be a REGION MEMBER given the inferred temp types.
fn block_eligible(func: &Func, bi: usize, info: &InferInfo) -> bool {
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
                if !mono_dict_global_site(func, inst) || !global_feeds_dict_operands(block, inst) {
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
                    return false;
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
fn block_is_for_head(func: &Func, bi: usize) -> bool {
    matches!(func.blocks[bi].insts.first(), Some(Inst::OsrPoll))
        && func.blocks[bi]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::IterNext(..)))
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
    let eligible: Vec<bool> = (0..n).map(|bi| block_eligible(func, bi, info)).collect();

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
