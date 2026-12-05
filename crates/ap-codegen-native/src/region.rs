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
/// is an i64 register by construction — a Str key cannot occupy it.)
fn mono_dict_int_site(func: &Func, inst: &crate::cfg::Inst) -> bool {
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
            Inst::Call(..)
            | Inst::LoadGlobal(..)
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
            // never region members (the for-loop's TYPED body region still
            // forms in its own blocks).
            | Inst::IterNew(..)
            | Inst::IterNext(..)
            | Inst::UnaryOp(..)
            | Inst::Const(..) => return false,
            // ---- P09 tier-1 Stage B: guarded dict-subscript admission ----
            // Subscript/StoreSubscript become REGION-ELIGIBLE under the
            // feasibility-study Stage B rule: the KEY temp must be
            // unboxable (an i64 register — the smi guard proves it's a
            // dict-int key every access) AND the site's feedback cell
            // records MONO (Dict, IntI64). The obj operand stays a ctx-slot
            // read: the typed seam re-checks the Dict tag PER ACCESS
            // (h_subscript_dict_t / h_set_subscript_dict_t) and side-exits
            // on any flip — a miss/unhashable/tuple-key deopts to the twin,
            // which recomputes with exact semantics (exact KeyError
            // rendering there). Str-key sites fail the Mono probe here
            // (the key temp would be a boxed Str — not unboxable anyway).
            Inst::Subscript(_, k, _) => {
                if !temp_unboxable(info, *k) || !mono_dict_int_site(func, inst) {
                    return false;
                }
            }
            Inst::StoreSubscript(_, k, _) => {
                if !temp_unboxable(info, *k) || !mono_dict_int_site(func, inst) {
                    return false;
                }
            }
            // Tier-1 loop-body leaf: the FUSED `d.get(k) is not None`
            // superinstruction. DictGet is admitted ONLY in the exact
            // fused shape (no default temp; its result temp feeds an
            // IsNone(neg=true) LATER IN THE SAME BLOCK whose bit is the
            // block terminator's Branch condition — temps are block-local
            // so the pairing is static). The typed seam
            // (h_dict_get_isnone_t) runs ONE probe: miss → 0, hit with the
            // None singleton value → 0 (`is not None` is False — exact),
            // hit with any other value → 1; unhashable/non-dict → the twin
            // (exact TypeError/value semantics there). The boxed IsNone in
            // the block is consumed by the emitter (clif.rs typed arm).
            Inst::DictGet(..) => {
                if !fused_dictget_isnone_shape(block, inst) {
                    return false;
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
    let ret_shape_ok = match &block.term {
        Some(Terminator::Return(v)) => !temp_is_bool(info, *v),
        _ => true,
    };
    ret_shape_ok
        && matches!(
            block.term,
            Some(Terminator::Goto(_)) | Some(Terminator::Branch(..)) | Some(Terminator::Return(_))
        )
}

/// Tier-1 loop-body leaf: the exact FUSED `d.get(k) is not None` shape —
/// `inst` is a DictGet with NO default whose dst feeds an IsNone(neg=true)
/// later in the SAME block, whose bit is that block's Branch condition
/// (temps are block-local in the statement-tree lowering, so the pairing
/// is purely positional). Fail-closed: any other DictGet stays boxed.
fn fused_dictget_isnone_shape(block: &crate::cfg::Block, inst: &Inst) -> bool {
    let Inst::DictGet(_, _, dv, dst) = inst else {
        return false;
    };
    if dv.is_some() {
        return false;
    }
    // Scan forward from the DictGet for its consuming IsNone.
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
        boxed_blocks.push((bi as u32, first_disqualifier(block, info)));
    }
    RegionPlan {
        regions,
        boxed_blocks,
    }
}

fn first_disqualifier(block: &crate::cfg::Block, info: &InferInfo) -> &'static str {
    for inst in &block.insts {
        let why = match inst {
            Inst::Call(..) => "call",
            Inst::LoadGlobal(..) => "global load",
            Inst::LoadAttr(..) => "attr load",
            Inst::StoreAttr(..) => "attr store",
            Inst::Subscript(..) => "subscript (site feedback not Mono(Dict,Int))",
            Inst::StoreSubscript(..) => "subscript store (site feedback not Mono(Dict,Int))",
            Inst::Print(..) => "print",
            Inst::DictGet(..) => "fused dict.get",
            Inst::PushExcInfo(_) | Inst::PopExcInfo(_) | Inst::MatchExc(..) | Inst::Reraise => {
                "exception machinery"
            }
            Inst::StageExc(_) | Inst::ClearExc => "exception state",
            Inst::SuspendMarker => "generator suspend",
            Inst::OsrPoll => "osr poll",
            Inst::IterNew(..) | Inst::IterNext(..) => "iterator protocol",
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
