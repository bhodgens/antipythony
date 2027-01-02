//! 02.05c metadata/infer pass: feedback snapshots + annotations → per-temp
//! inferred types over the internal [`cfg::Func`].
//!
//! pon analogue: pon-codegen/src/infer.rs seeds `Inst::inferred_type` from
//! annotations + feedback before the region finder runs. Adapted from pon
//! (github.com/can1357/pon). Copyright Can Bölük, MIT/Apache-2.0; adapted
//! for antipythony under the granted dual license with attribution.
//!
//! Typing rules (repr decision — PROGRESS-0205c): an unboxed temp is an
//! i64 in the ap-obj smi domain ([`crate::infer::is_smi`], the
//! [-2^59, 2^59) `Int::Smi` arm). Three admission sources, weakest first:
//! - [`Inferred::SmiConst`] — an in-domain integer literal (static fact).
//! - [`Inferred::SmiLocal`] — a LoadLocal result: DYNAMICALLY checked by
//!   the runtime guard (`h_slot_smi_v`, sentinel compare) on every region
//!   entry-to-use path; a Bool/bigint/str local side-exits to the cold
//!   twin. Sound by guard, admission costs nothing statically.
//! - [`Inferred::SmiBin`] — a BinOp result whose operands are unboxable:
//!   exactness (smi-range) is runtime-checked per op, type follows from
//!   the operand guards.
//! - [`Inferred::Bool`] — Compare/Truthy results over unboxable operands
//!   (a 0/1 i64 that boxes back as `Value::Bool`).
//!
//! The FEEDBACK snapshot's role (deliberate divergence from pon, recorded
//! in PROGRESS-0205c): the snapshot does not type temps — the value-level
//! guards do — it gates WHEN tier-1 compiles (jit_hook tiers up a function
//! only once a binop cell reached MONO(IntI64, IntI64); see
//! [`has_int_hotness`]). pon types from feedback because its guards are
//! version-based; our guards are value-based, so feedback is a hotness
//! signal here. The snapshot still rides the enqueueing thread only
//! (never read concurrently with live cells).
//!
//! Discipline (leaf Risk-5 / study problem #5): the site walk here uses
//! the SAME shared predicate ([`crate::clif::specializable`]) and the same
//! deterministic (block, inst) order as `SlotPlan::assign`; the site count
//! is cross-checked against the actual plan at compile time
//! (assert-density analogue of pon's `debug_assert_suspend_numbering`).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::cfg::{ConstValue, Func, Inst, TempId};
use crate::clif::specializable;
use crate::feedback::{CellSnapshot, FeedbackState, TypeTag};

/// What tier-1 may assume about a temp's runtime representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inferred {
    /// No usable information: always boxed, never unboxed.
    Unknown,
    /// In-domain integer literal (statically exact).
    SmiConst,
    /// LoadLocal result: unboxed ONLY through the runtime smi guard.
    SmiLocal,
    /// Typed-arithmetic result (operands unboxable; exactness guarded).
    SmiBin,
    /// Compare/Truthy result over unboxable operands: a 0/1 i64 that
    /// boxes back as `Value::Bool`.
    Bool,
}

impl Inferred {
    /// Whether the temp may hold an unboxed i64 register.
    pub fn unboxable(self) -> bool {
        matches!(
            self,
            Inferred::SmiConst | Inferred::SmiLocal | Inferred::SmiBin
        )
    }

    /// Whether the temp is a 0/1 bit that boxes as Bool.
    pub fn is_bool(self) -> bool {
        self == Inferred::Bool
    }
}

/// The inference result: per-temp types plus the site count the caller
/// cross-checks against the actual SlotPlan.
#[derive(Debug, Clone, Default)]
pub struct InferInfo {
    /// TempId → inferred type (index == TempId.0).
    pub temps: Vec<Inferred>,
    /// Number of feedback slots the deterministic walk counted (must
    /// equal `SlotPlan::len` — checked by the caller).
    pub site_count: usize,
}

/// Run the inference pass.
///
/// `snapshots` is indexed by feedback-slot id (SlotPlan order). Temps are
/// BLOCK-LOCAL in this cfg (statement-tree lowering: every temp is defined
/// and consumed inside one block; locals are the cross-block vehicles), so
/// a single in-order walk per block types everything reachable.
pub fn infer(func: &Func, snapshots: &[CellSnapshot]) -> InferInfo {
    let num_temps = max_temp(func) as usize + 1;
    let mut info = InferInfo {
        temps: vec![Inferred::Unknown; num_temps],
        site_count: 0,
    };
    // P09 Stage B: the running SlotPlan slot id for the Subscript-site
    // feedback probe (mirrors info.site_count's deterministic walk).
    let mut snap_idx = 0usize;
    for block in &func.blocks {
        for inst in &block.insts {
            // Risk-5 lockstep: the site count uses the SAME shared
            // predicate the SlotPlan assign walk uses (one definition).
            // Boxed-prefix lever fix: snap_idx must advance for EVERY
            // specializable inst, not just Subscript — the deterministic
            // site walk counts ALL specializable sites (LoadGlobal /
            // LoadAttr / BinOp / Call / Subscript), so a Subscript that
            // follows a LoadGlobal site in walk order must read the
            // snapshot at ITS index. The old per-arm increment misaligned
            // the snapshot read for any body whose Subscript had sites
            // before it (the bench get/getitem shapes: LoadGlobal sites
            // in the prefix/head) and silently typed the dst boxed.
            if specializable(inst).is_some() {
                info.site_count += 1;
                // Non-subscript sites consume a snapshot index too — the
                // walk is shared with SlotPlan::assign. (No `continue`:
                // the per-arm typing below must still run for
                // BinOp/LoadGlobal/etc.) D4: StoreSubscript rides the same
                // no-pre-advance rule as Subscript — its match arm reads
                // the snapshot at THIS index and advances. Leaf 03-b:
                // DictGet rides the same no-pre-advance rule (its match
                // arm reads the snapshot at THIS index and advances —
                // with the pre-advance the arm read the NEXT site's cell
                // (or out of bounds) and the dst stayed boxed, killing
                // the body block's StoreLocal admission).
                if !matches!(
                    inst,
                    Inst::Subscript(..) | Inst::StoreSubscript(..) | Inst::DictGet(..)
                ) {
                    snap_idx += 1;
                }
            }
            match inst {
                Inst::Const(ConstValue::Int(v), d) if is_smi(*v) => {
                    info.temps[d.0 as usize] = Inferred::SmiConst;
                }
                Inst::LoadLocal(_, d) => {
                    info.temps[d.0 as usize] = Inferred::SmiLocal;
                }
                // P09 Stage B: AugOp types EXACTLY like BinOp — the typed
                // fast path lowers it as plain smi arithmetic, so the
                // result's admission (unboxable iff both operands are)
                // must match what the emitter will do with it.
                Inst::BinOp(_, a, b, d) | Inst::AugOp(_, a, b, d) => {
                    if operand_ok(&info, *a) && operand_ok(&info, *b) {
                        info.temps[d.0 as usize] = Inferred::SmiBin;
                    }
                    // Feedback bookkeeping: the snapshot at this slot is
                    // the hotness signal (see [`has_int_hotness`]); the
                    // walk order here IS the SlotPlan order, so slot ==
                    // the site id assigned by the final lowering.
                    let _ = snapshots;
                }
                // P09 Stage B: a MONO(Dict,IntI64) Subscript site's result
                // is a GUARD-CHECKED unboxed i64 int — the typed seam
                // returns the raw i64 (h_subscript_dict_t) and deopts on
                // any value outside the IntI64 tag domain (None included),
                // so the dst temp is unboxable exactly like a SmiBin
                // result (Stage B': the VALUE domain is the full i64
                // int range — keys up to 2^62 serve natively; the dst
                // register holds any i64 the dict value carried). A site
                // without the hot snapshot stays Unknown (boxed) — the
                // region finder then rejects any block consuming its
                // result. The slot numbering is the same deterministic
                // walk (snap_idx mirrors the site count incremented
                // above).
                //
                // D4 (dict.build typed region): a STORE site's KEY temp
                // rides the same contract mirrored — h_set_subscript_dict_t
                // takes the unboxed smi key and deopts on any non-smi
                // (the store VALUE stays boxed: the seam reads it from
                // its ctx slot verbatim, write-through boxing per Stage
                // B). The key temp types as SmiLocal-equivalent: the
                // emitter's LoadLocal guard re-checks it per load.
                Inst::Subscript(..) | Inst::StoreSubscript(..) => {
                    // snap_idx is positioned by the site bookkeeping above
                    // (every specializable inst consumed its index).
                    let hot = snapshots.get(snap_idx).is_some_and(|s| {
                        s.state == FeedbackState::Mono
                            && matches!(s.tags, Some((TypeTag::Dict, TypeTag::IntI64)))
                    });
                    // D4: the store site's KEY temp is admitted through the
                    // same guard chain as the read — the emitter's per-load
                    // smi guard re-checks it every iteration; a non-smi key
                    // deopts to the twin (exact). The store VALUE stays
                    // boxed (the seam reads it from its ctx slot verbatim,
                    // write-through boxing per Stage B), so nothing widens
                    // here — the match documents the fail-closed shape: a
                    // key temp that is not already region-loadable stays
                    // Unknown and the finder rejects the block.
                    if hot {
                        if let Inst::Subscript(_, _, d) = inst {
                            info.temps[d.0 as usize] = Inferred::SmiBin;
                        }
                    }
                    snap_idx += 1;
                }
                // Tier-1 loop-body leaf: the iterated VALUE temp. IterNext's
                // dst rides a ctx slot into the loop body; typing it
                // SmiLocal admits the body block into a typed region with
                // the STANDARD guard contract — h_slot_smi_v re-checks the
                // slot on every region load and side-exits to the cold
                // twin on any non-smi value (str-key loops run boxed,
                // byte-exact through the baseline seam). NOT a static
                // claim: SmiLocal is exactly the LoadLocal admission
                // (dynamically checked, sound by guard).
                Inst::IterNext(_, d, _) => {
                    info.temps[d.0 as usize] = Inferred::SmiLocal;
                }
                // PC stage 3 leaf 03-b: the BARE dict-get VALUE site. A
                // MONO(Dict, IntI64) DictGet site's result is a
                // GUARD-CHECKED unboxed i64 int — the bare-get typed seam
                // (h_dict_get_val_t) returns the raw i64 value on an
                // i64-magnitude hit. Get semantics make None (miss or
                // stored-None) a LEGAL answer the unboxed register cannot
                // carry, so the seam side-exits to the twin on exactly
                // those (the twin recomputes the block boxed-exact and
                // lets the None flow) — value-exact by the side-exit
                // contract. The dst temp is unboxable exactly like a
                // Subscript result (SmiBin); a site without the hot
                // snapshot stays Unknown (boxed) — the region finder then
                // rejects any block consuming its result. The slot
                // numbering is the deterministic walk (snap_idx mirrors
                // the site count; DictGet consumes its own index like
                // every specializable inst).
                Inst::DictGet(..) => {
                    let hot = snapshots.get(snap_idx).is_some_and(|s| {
                        s.state == FeedbackState::Mono
                            && matches!(s.tags, Some((TypeTag::Dict, TypeTag::IntI64)))
                    });
                    if hot {
                        if let Inst::DictGet(_, _, _, d) = inst {
                            info.temps[d.0 as usize] = Inferred::SmiBin;
                        }
                    }
                    snap_idx += 1;
                }
                Inst::Compare(op, a, b, d) => {
                    if relational(*op) && operand_ok(&info, *a) && operand_ok(&info, *b) {
                        info.temps[d.0 as usize] = Inferred::Bool;
                    }
                }
                Inst::Truthy(a, d) => {
                    if operand_ok(&info, *a) {
                        info.temps[d.0 as usize] = Inferred::Bool;
                    }
                }
                // Tier-1 loop-body leaf: `x is [not] None` over an unboxable
                // operand types EXACTLY like Truthy — a 0/1 bit (the typed
                // emitter folds it to a register compare; see cfg.rs
                // Inst::IsNone). A boxed operand stays Unknown.
                Inst::IsNone(a, d, _) => {
                    if operand_ok(&info, *a) {
                        info.temps[d.0 as usize] = Inferred::Bool;
                    }
                }
                _ => {}
            }
        }
    }
    info
}

/// Whether `t` may flow into a typed op (its guard/definition makes the
/// unboxed read sound).
fn operand_ok(info: &InferInfo, t: TempId) -> bool {
    info.temps
        .get(t.0 as usize)
        .copied()
        .unwrap_or(Inferred::Unknown)
        .unboxable()
}

/// The six relational comparisons with native i64 semantics. Is/IsNot/In/
/// NotIn are identity/membership (boxed protocol ops) — never typed.
pub fn relational(op: ap_ir::expr::CmpOp) -> bool {
    use ap_ir::expr::CmpOp::*;
    matches!(op, Eq | NotEq | Lt | LtE | Gt | GtE)
}

/// Hotness gate: at least one binop site's snapshot says MONO int-int
/// (the steady-state arithmetic loop shape tier-1 exists for), OR one
/// subscript site says MONO dict-int (P09 tier-1 Stage B: the guarded
/// dict-get loop — `total += d[i]` has NO BinOp site in the lowered cfg,
/// the AugOp value op carries no slot, so the dict site IS the hotness
/// signal for the bench's getitem/get rows). Called on the enqueueing
/// thread with fresh snapshots (pon snapshot discipline).
///
/// Boxed-prefix lever addition: a MONO Dict SINGLE-tag cell (a global
/// name load that resolved to a dict — the fused `d.get(k)` / iter
/// rows' only sites) is ALSO a hotness signal. The bench's get/iter
/// rows carry NO (obj, key) subscript site — the receiver is a module
/// global loaded through a single-tag LoadGlobal cell — and without
/// this arm the rows never enqueue a tier-1 compile at all.
pub fn has_int_hotness(snapshots: &[CellSnapshot]) -> bool {
    snapshots.iter().any(|s| match s.tags {
        Some((TypeTag::IntI64, TypeTag::IntI64)) => s.state == FeedbackState::Mono,
        Some((TypeTag::Dict, TypeTag::IntI64)) => s.state == FeedbackState::Mono,
        Some((TypeTag::Dict, TypeTag::Other)) => s.state == FeedbackState::Mono,
        // D5: the loop-step hotness site — (val_tag, IterVal) Mono means
        // an IterNext here produced smi values (the dedicated `for k in d:
        // n += 1` bench shape has NO other specializable site). Only
        // h_iter_next writes the IterVal marker, so no other site shape
        // can collide with this arm. gh #268 wall 2 (blocked): the tag is
        // the VALUE's tag, so an i64-Big-yielding loop ALSO records
        // (IntI64, IterVal) Mono — and the finder then admits a region the
        // yield seam cannot serve raw (see the soundness comment at
        // h_iter_next_t's boxed arm). No probe change lands with this
        // leaf; the finder's admission gate for i64-band yields is the
        // wall-4-adjacent follow-up.
        Some((TypeTag::IntI64, TypeTag::IterVal)) => s.state == FeedbackState::Mono,
        _ => false,
    })
}

/// Highest TempId the CFG references (slot-space bound; the clif emitter's
/// `temp_slot` offsets temps above locals).
pub fn max_temp(func: &Func) -> u32 {
    let mut hi = 0u32;
    let bump = |t: TempId, hi: &mut u32| {
        if t.0 > *hi {
            *hi = t.0;
        }
    };
    for b in &func.blocks {
        for i in &b.insts {
            for t in temps_of(i) {
                bump(t, &mut hi);
            }
        }
        match &b.term {
            Some(crate::cfg::Terminator::Branch(c, _, _)) => bump(*c, &mut hi),
            Some(crate::cfg::Terminator::Return(v) | crate::cfg::Terminator::Raise(v, _)) => {
                bump(*v, &mut hi)
            }
            Some(crate::cfg::Terminator::Suspend(v, _, _)) => bump(*v, &mut hi),
            _ => {}
        }
    }
    hi
}

/// The temp a specializable inst WRITES (its result), if any.
#[allow(dead_code)] // diagnostic surface (first_disqualifier reporting)
fn writes_of(inst: &Inst) -> Option<TempId> {
    match inst {
        Inst::BinOp(_, _, _, d)
        | Inst::AugOp(_, _, _, d)
        | Inst::DictGet(_, _, _, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::LoadGlobal(_, d)
        | Inst::Call(_, _, d)
        | Inst::Const(_, d) => Some(*d),
        _ => None,
    }
}

/// All temps an inst references.
fn temps_of(inst: &Inst) -> Vec<TempId> {
    match inst {
        Inst::LoadLocal(_, d)
        | Inst::Const(_, d)
        | Inst::LoadGlobal(_, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::Subscript(_, _, d)
        // Tier-1 loop-body leaf: IsNone reads the operand, writes the bit.
        | Inst::IsNone(_, d, _)
        | Inst::Truthy(_, d) => vec![*d],
        Inst::StoreLocal(s, _) => vec![*s],
        Inst::UnaryOp(_, a, d) => vec![*a, *d],
        Inst::BinOp(_, a, b, d) | Inst::AugOp(_, a, b, d) | Inst::Compare(_, a, b, d) => {
            vec![*a, *b, *d]
        }
        // P09 Stage B: DictGet reads obj+key[+default], writes dst.
        Inst::DictGet(o, k, dv, d) => {
            let mut r = vec![*o, *k, *d];
            if let Some(dv) = dv {
                r.push(*dv);
            }
            r
        }
        Inst::Call(f, args, d) => {
            let mut r = vec![*f, *d];
            r.extend(args.iter().copied());
            r
        }
        Inst::StoreAttr(o, _, v) => vec![*o, *v],
        // gh #359: StoreGlobal reads its value temp only (writes the dict).
        Inst::StoreGlobal(_, v) => vec![*v],
        Inst::StoreSubscript(o, k, v) => vec![*o, *k, *v],
        Inst::MatchExc(_, _, d) => vec![*d],
        Inst::StageExc(d) => vec![*d],
        Inst::Print(v) => vec![*v],
        // hp-forloop: iterator handles are boxed protocol values — the
        // iterable/handle temps ride the temps universe (slot space) but
        // never infer as unboxable.
        Inst::IterNew(src, d) => vec![*src, *d],
        Inst::IterNext(it, d, st) => vec![*it, *d, *st],
        // PERF-R1 ghoist: the resolve rewrites the hoist temp (boxed,
        // never unboxable); the probe writes a boxed Bool bit.
        Inst::GhoistResolve(_, _, t) => vec![*t],
        Inst::GhoistProbe(_, d) => vec![*d],
        Inst::PushExcInfo(_)
        | Inst::PopExcInfo(_)
        | Inst::ClearExc
        | Inst::Reraise
        | Inst::SuspendMarker
        | Inst::OsrPoll => vec![],
    }
}

/// Whether an i64 literal lies in the smi fast-path domain.
pub fn is_smi(v: i64) -> bool {
    (ap_obj::int::SMI_MIN..=ap_obj::int::SMI_MAX).contains(&v)
}
