//! 02.05c typed codegen: the OptimizingPlan + tier-1 fast-path metadata.
//!
//! pon analogue: pon-codegen/src/optimizing.rs `plan_function` producing
//! `OptimizingPlan {region, entry_guards, fast_path, cold_twin}`, plus the
//! re-boxing exits (`exits_requiring_boxing` / `ensure_boxed_value`
//! analogues). Adapted from pon (github.com/can1357/pon). Copyright
//! Can Bölük, MIT/Apache-2.0; adapted for antipythony under the granted
//! dual license with attribution.
//!
//! THE COLD TWIN (load-bearing invariant, PROGRESS-0205 Risk-3): every
//! tier-1 compilation carries BOTH paths — the typed fast path AND the
//! boxed baseline of the SAME cfg::Func (clif.rs `compile_baseline`). A
//! guard failure at a region load or a typed-op exactness failure branches
//! to the twin AT THE FAILED BLOCK (the twin_start seam, runtime.rs), which
//! recomputes with exact baseline semantics; execution then flows on
//! unchanged. Tier-1 is only ever a SUPPLEMENT: no output depends on a
//! guard passing. (02.05d adds the thrash backoff on top of the same
//! side-exit edge; true state-materialization deopt stays out of scope —
//! study problem #3.)
//!
//! Unboxed repr (the leaf's one genuinely open design call — DECIDED, see
//! PROGRESS-0205c): an i64 CLIF register admitted only within ap-obj's smi
//! domain (`Int::Smi`, [-2^59, 2^59)); guards are VALUE-level type+range
//! checks re-run on every region load (nothing caches across executions —
//! so unlike pon this pipeline consumes no version counters; the 02.05b
//! counters remain for the future IC-consuming codegen). Float/str reprs
//! are explicitly deferred; the pipeline is repr-agnostic by construction.
//! Consequence: no pointer-typed CLIF value exists even in tier-1 — all
//! boxed state stays in ctx.slots write-through — so the 02.05g
//! gc_value_declarations set stays EMPTY and the conservative GC floor
//! remains the sole root story; the ap-gc registry machinery stays ready
//! for a future pointer repr.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::cfg::{Func, TempId};
use crate::infer::{InferInfo, Inferred};
use crate::region::{plan_regions, RegionPlan, TypedRegion};

/// Entry guards for one typed region (pon `entry_guards` analogue): the
/// ctx slots the region LOADS from boxed storage through the runtime smi
/// guard (`h_slot_smi_v`). The guard order is slot-index ascending
/// (deterministic emission); `constants` pins the in-region smi literals
/// (documented; they need no runtime guard — statically exact).
/// The boxed-prefix lever adds `dict_slots`: slots holding DICTS (the
/// operands of the region's Subscript/DictGet seams) — guarded with
/// h_slot_dict_v, never the smi guard (a dict would sentinel instantly).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EntryGuards {
    /// ctx slot indices loaded through the smi guard, ascending.
    pub guarded_slots: Vec<u32>,
    /// ctx slot indices loaded through the dict guard, ascending (the
    /// boxed-prefix lever: dict-aware entry admission).
    pub dict_slots: Vec<u32>,
    /// In-region smi literals (temp id → literal), ascending by temp.
    pub constants: Vec<(u32, i64)>,
    /// D5 (unboxed-slot region body): ctx slots REGISTER-RESIDENT in this
    /// region — the emitter keeps their values in SSA registers + CLIF
    /// stack homes (the twin's slot reads/writes stay exact because every
    /// side-exit flushes them back into the ctx slots). Ascending.
    pub resident_slots: Vec<u32>,
    /// D5: ctx slots whose region-local def-before-use makes the slot's
    /// VALUE UNDEFINED at region entry (the For-target `k`: written by the
    /// body before the body ever loads it). These are excluded from the
    /// entry guard chain (a guard would read the stale twin value — for a
    /// first iteration `k` is unbound) AND from the residency flush map:
    /// their region entry value is never observable.
    pub entry_undefined_slots: Vec<u32>,
}

/// Fast-path metadata the typed emitter consumes.
#[derive(Debug, Clone, Default)]
pub struct FastPathMeta {
    /// Per-region guard plans (parallel to `regions`).
    pub guards: Vec<EntryGuards>,
    /// Every unboxable temp in the region set (the parallel-unboxed-slot
    /// universe; deterministic ascending order).
    pub typed_temps: Vec<u32>,
}

/// One planned tier-1 compilation: typed regions + guards + the cold twin.
pub struct OptimizingPlan {
    /// The single-entry typed regions (region-finder output).
    pub regions: Vec<TypedRegion>,
    /// Emitter metadata (guards + typed-temp universe).
    pub fast_path: FastPathMeta,
    /// The boxed cold twin (always compiled — the load-bearing invariant).
    pub cold_twin: crate::clif::JitFunc,
    /// Diagnostics: blocks deliberately left boxed, with reasons.
    pub boxed_blocks: Vec<(u32, &'static str)>,
    /// The inference input (retained for tests/verification).
    pub infer_info: InferInfo,
    /// The boxed-prefix lever: for plan.regions[0], the CFG blocks [0, E)
    /// the fast path executes through the EXISTING boxed helper arms
    /// before the region-entry guard chain (empty when E == 0 — the
    /// historical entry==0 shapes keep the old layout). None = the region
    /// was NOT prefix-admissible and was demoted (the old behavior).
    pub prefix_blocks: Option<Vec<u32>>,
}

/// Build the full OptimizingPlan (pon `plan_function` analogue).
/// Infallible: blocks that cannot be typed simply stay on the twin.
pub fn plan_function(
    func: &Func,
    info: InferInfo,
    cold_twin: crate::clif::JitFunc,
    osr_route: bool,
) -> OptimizingPlan {
    let RegionPlan {
        mut regions,
        boxed_blocks,
    } = plan_regions(func, &info);
    // FAST-ENTRY SOUNDNESS (02.05c gate fix) — now SUPERSEDED by the
    // boxed-prefix lever, not weakened. The old rule demoted every region
    // whose entry E != 0 because value guards cannot establish the BRANCH
    // CONDITION guarding a mid-function entry. The prefix emitter closes
    // exactly that hole: for an admissible region the fast path EXECUTES
    // blocks [0, E) through the same boxed helper arms the twin runs
    // (identical branches computed on identical values), so the region is
    // entered only after the real conditions are computed — no speculation
    // crosses into the region. A region that is NOT prefix-admissible
    // (prefix block carries a re-execution-unsafe inst, or an outside
    // predecessor of E other than block 0) is still demoted, exactly as
    // the old rule did.
    if osr_route {
        // The OSR route NEVER RUNS a prefix (the typed body enters at the
        // region entry — entry == the transfer header when E > 0), so the
        // tier-1 prefix-eligibility requirement (block_prefix_eligible over
        // [0, E)) does not apply: a region is retained when its entry is
        // block 0 or when every outside predecessor is inside [0, E) (the
        // entry edge arrives from the function's own earlier blocks, whose
        // state the transfer buffer already carries).
        regions.retain(|r| {
            if r.entry.0 == 0 {
                return true;
            }
            let n = func.blocks.len();
            let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
            for (bi, b) in func.blocks.iter().enumerate() {
                let mut add = |t: u32| {
                    if !preds[t as usize].contains(&(bi as u32)) {
                        preds[t as usize].push(bi as u32);
                    }
                };
                match &b.term {
                    Some(crate::cfg::Terminator::Goto(t)) => add(t.0),
                    Some(crate::cfg::Terminator::Branch(_, t, f)) => {
                        add(t.0);
                        add(f.0);
                    }
                    _ => {}
                }
            }
            preds[r.entry.0 as usize]
                .iter()
                .all(|&p| p < r.entry.0 || r.contains(p))
        });
    } else {
        regions.retain(|r| region_prefix_admissible(func, r));
    }
    let mut guards = Vec::with_capacity(regions.len());
    let mut typed_temps_set = std::collections::BTreeSet::new();
    for region in &regions {
        let smi = guarded_slots(func, region, &info);
        let dict = crate::region::dict_guard_slots(func, region);
        // A slot classified BOTH ways is fail-closed to the smi guard
        // (the conservative arm; the seams re-check the Dict tag per
        // access either way).
        let smi: Vec<u32> = smi.into_iter().filter(|s| !dict.contains(s)).collect();
        let constants = region_constants(func, region, &info);
        for t in region_temps(func, region) {
            if temp_unboxable(&info, t) {
                typed_temps_set.insert(t.0);
            }
        }
        let mut entry_guards = EntryGuards {
            guarded_slots: smi,
            dict_slots: dict,
            constants,
            resident_slots: Vec::new(),
            entry_undefined_slots: Vec::new(),
        };
        // D5 (unboxed-slot region body): classify the region's smi locals
        // REGISTER-RESIDENT. Soundness contract (see `residency_plan`):
        // every side-exit flushes resident slots back into the ctx slots
        // write-through, so the twin's boxed reads stay exact.
        let (res, undef) = residency_plan(func, region, &entry_guards, &info);
        entry_guards.resident_slots = res;
        entry_guards.entry_undefined_slots = undef;
        // D5: a resident slot whose loads can see its ENTRY value (NOT
        // entry-undefined — the loop counter `n` shape: bound before the
        // loop, loaded before the in-region store) must be
        // ENTRY-ESTABLISHED: guard it in the entry chain (h_slot_smi_v)
        // so the raw smi can park in its register home. The historical
        // rule excluded ALL written slots from the chain (they'd be
        // unbound at entry); the residency analysis refines that: only
        // the truly-undefined ones (the For-target `k`) stay excluded —
        // for those the register is born at the first in-region store.
        for s in &entry_guards.resident_slots {
            if !entry_guards.entry_undefined_slots.contains(s)
                && !entry_guards.guarded_slots.contains(s)
                && !entry_guards.dict_slots.contains(s)
            {
                entry_guards.guarded_slots.push(*s);
            }
        }
        entry_guards.guarded_slots.sort_unstable();
        entry_guards.guarded_slots.dedup();
        for s in &entry_guards.resident_slots {
            typed_temps_set.insert(*s);
        }
        guards.push(entry_guards);
    }
    // The prefix blocks of the FIRST region (the emitter executes only
    // plan.regions[0] — unchanged contract).
    let prefix_blocks = regions
        .first()
        .map(|r| crate::region::boxed_prefix(func, r.entry.0).unwrap_or_default());
    OptimizingPlan {
        regions,
        fast_path: FastPathMeta {
            guards,
            typed_temps: typed_temps_set.into_iter().collect(),
        },
        cold_twin,
        boxed_blocks,
        infer_info: info,
        prefix_blocks,
    }
}

/// fused-loop leaf 10: the guard plan for an EXTENDED (boxed-call) OSR
/// region. Same machinery as plan_function's per-region loop, minus the
/// dict snapshot probes (no snapshot input on the OSR route) and with the
/// residency analysis left ENABLED: a loop counter the body augops rides
/// its register home (the D5 contract — its stores carry unboxable SmiBin
/// temps), while slots stored FROM boxed temps (the call result) fail the
/// residency admission (their store-src temps are Unknown) and keep the
/// boxed slot traffic the leaf-10 body arms emit.
pub fn plan_osr_extended_guards(
    func: &Func,
    region: &TypedRegion,
    info: &InferInfo,
) -> EntryGuards {
    let smi = guarded_slots(func, region, info);
    let dict = crate::region::dict_guard_slots(func, region);
    let smi: Vec<u32> = smi.into_iter().filter(|s| !dict.contains(s)).collect();
    let constants = region_constants(func, region, info);
    // D5 residency is DISABLED on the extended route: the body's StoreLocal
    // arms ride h_store_local (boxed slot traffic), so a resident register
    // home would desynchronize from its slot (the residency soundness
    // contract — "every helper the region body calls writes only TEMP
    // slots" — is violated by the boxed LOCAL-store arms). Every local
    // read/write goes through its ctx slot; the entry chain still guards
    // the raw header loads.
    let entry_guards = EntryGuards {
        guarded_slots: smi,
        dict_slots: dict,
        constants,
        resident_slots: Vec::new(),
        entry_undefined_slots: Vec::new(),
    };
    entry_guards
}

/// The boxed-prefix admission rule for one region (SUPERSEDES the
/// entry==0 demotion):
/// 1. entry == 0: admissible with an EMPTY prefix (the historical shape).
/// 2. entry E > 0: every block in [0, E) must be prefix-eligible
///    (pure-or-idempotent insts; re-executable by the twin continuation)
///    AND every non-member predecessor of E must be block 0 (the entry
///    edge comes from the prefix's own fall-through). Anything else stays
///    demoted to the twin — the old rule's conservative arm, unchanged.
fn region_prefix_admissible(func: &Func, region: &TypedRegion) -> bool {
    if region.entry.0 == 0 {
        return true;
    }
    let Some(prefix) = crate::region::boxed_prefix(func, region.entry.0) else {
        return false;
    };
    if prefix.is_empty() {
        return false;
    }
    // Every prefix block must be re-executable boxed code.
    if !prefix
        .iter()
        .all(|&b| crate::region::block_prefix_eligible(func, &func.blocks[b as usize]))
    {
        return false;
    }
    // The region entry's outside predecessors: the for-head-chain shape's
    // only outside pred is block 0 (the finder admits exactly that edge);
    // any other region shape with E > 0 keeps the old demotion.
    // Compute predecessor sets (same walk as find_regions).
    let n = func.blocks.len();
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        let mut add = |t: u32| {
            if !preds[t as usize].contains(&(bi as u32)) {
                preds[t as usize].push(bi as u32);
            }
        };
        match &b.term {
            Some(crate::cfg::Terminator::Goto(t)) => add(t.0),
            Some(crate::cfg::Terminator::Branch(_, t, f)) => {
                add(t.0);
                add(f.0);
            }
            _ => {}
        }
    }
    // gh #675 (PERF-R1 ghoist interplay): the hoist PROBE chain's blocks
    // are instrumentation pass-through, not real control flow. The probe
    // (a pure epoch check) dominates the loop head on every entry and
    // re-routes through its resolve on epoch mismatch — the twin's own
    // rebind validation. An outside pred whose block is exactly a
    // GhoistProbe/GhoistResolve carrying a fast edge INTO the region
    // entry is the probe chain's own control flow: it does not demote
    // the region (the emitter re-validates the epoch in the entry guard
    // chain — see emit_typed_fastpath's ghoist re-validation — and a
    // failed probe hands off to the twin AT THE PROBE BLOCK, which runs
    // the exact resolve). Everything else keeps the old demotion.
    let outside: Vec<u32> = preds[region.entry.0 as usize]
        .iter()
        .copied()
        .filter(|p| !region.contains(*p) && !crate::region::is_ghoist_probe_block(func, *p))
        .collect();
    crate::region::entry_reachable_from_prefix(region, &outside)
}

/// The ctx slot indices the region loads through the guard: locals read by
/// `LoadLocal` inside the region (the SmiLocal admission is guard-backed).
/// Boxed-prefix lever: locals the region ITSELF stores (StoreLocal
/// targets — the For-target `k`, the loop counter) are EXCLUDED — they
/// are UNBOUND at region entry (None) and the body's per-load guard
/// (the LoadLocal arm's h_slot_smi_v) covers them on every iteration;
/// an entry guard on them would sentinel instantly and demote every
/// For-loop shape to the twin.
fn guarded_slots(func: &Func, region: &TypedRegion, _info: &InferInfo) -> Vec<u32> {
    let mut slots = std::collections::BTreeSet::new();
    let mut region_written = std::collections::BTreeSet::new();
    for &b in &region.blocks {
        for inst in &func.blocks[b as usize].insts {
            match inst {
                crate::cfg::Inst::LoadLocal(src, _) => {
                    slots.insert(src.0);
                }
                crate::cfg::Inst::StoreLocal(_, dst) => {
                    region_written.insert(dst.0);
                }
                _ => {}
            }
        }
    }
    // D5 (unboxed-slot region body): written slots whose region-local
    // STORE dominates every LOAD (the For-target `k` shape) are
    // ENTRY-UNDEFINED — the slot holds a stale twin value at entry
    // (first iteration: the name is unbound, i.e. None) and guarding it
    // would sentinel instantly. residency_plan classifies them
    // precisely; the coarse conservative filter here (exclude ALL
    // written slots from the ENTRY GUARD CHAIN) is unchanged — the
    // refinement lives in residency_plan, and a written-but-live slot
    // (`n`) is covered by the region BODY's per-load guard... which D5
    // converts to a register read for resident slots. So written slots
    // stay out of the entry chain either way; residency decides how
    // their loads are served.
    slots
        .into_iter()
        .filter(|s| !region_written.contains(s))
        .collect()
}

/// D5 (unboxed-slot region body): the register-residency analysis.
///
/// For each ctx slot S touched by the region's LoadLocal/StoreLocal
/// traffic, classify:
///
///   * `resident`  — S's value lives in an SSA register + a CLIF stack
///     home for the whole region body; the emitter lowers the region's
///     LoadLocal/StoreLocal traffic on S to register traffic and FLUSHES
///     S back into its ctx slot on every side-exit (guard tail) and at
///     the region exits (write-through, twin-exact).
///   * `entry_undefined` — S is written inside the region before (on
///     every entry path) it is ever loaded; its slot value at region
///     entry is dead. Such slots are excluded from the entry guard chain
///     (the historical rule excluded ALL written slots; this refines it
///     to just the truly-undefined ones, which is what makes the loop
///     counter `n` guardable at entry).
///
/// SOUNDNESS of residency (why dropping the per-load h_slot_smi_v guard
/// is exact): inside the fast path, between the establishment of S's
/// register and its uses, the only writers of S's ctx slot are the
/// emitter's own StoreLocal emissions (now register stores) and helper
/// calls — and every helper the region body calls writes only TEMP
/// slots (num_locals + t); no helper writes a local slot except
/// h_store_smi, which this emitter no longer calls for resident slots.
/// So a register stays coherent with the slot it shadows... and even if
/// it did not, the flush-on-exit contract means the TWIN only ever
/// reads slots the fast path flushed — the flush is the exactness
/// boundary, the register is the perf optimization. A slot is resident
/// only if:
///   1. every LoadLocal of S inside the region has an UNBOXABLE dst
///      temp (a raw i64 register), and
///   2. every StoreLocal into S inside the region has an UNBOXABLE src
///      temp, and
///   3. S is both loaded and stored in the region (live both ways — a
///      load-only slot gains nothing: its single entry-guard load is
///      already one call for the whole region, not per element).
///
/// Entry-undefined classification: S is entry-undefined iff S is stored
/// in the region AND S is NOT loaded at any point that is not dominated
/// by an in-region store. The sound approximation (never claims
/// undefined when a load could see the entry value): block-local check —
/// every in-region LOAD of S lives in a block that also contains an
/// earlier (same-block) STORE to S. For the For-head desugar the body
/// block is `StoreLocal(val→k); ...LoadLocal(k)...`, which satisfies
/// this; a loop counter `n` (loaded in the body, stored in the body
/// AFTER the load) does NOT — correctly so: `n`'s entry value IS live.
///
/// Slots NOT resident keep the existing per-load guard / h_store_smi
/// behavior bit-for-bit.
fn residency_plan(
    func: &Func,
    region: &TypedRegion,
    guards: &EntryGuards,
    info: &InferInfo,
) -> (Vec<u32>, Vec<u32>) {
    use crate::cfg::Inst;
    let mut resident = Vec::new();
    let mut entry_undefined = Vec::new();
    // Per-slot tallies.
    let mut loaded: std::collections::BTreeMap<u32, Vec<(u32, usize)>> =
        std::collections::BTreeMap::new(); // slot -> [(block, inst idx)]
    let mut stored: std::collections::BTreeMap<u32, Vec<(u32, usize)>> =
        std::collections::BTreeMap::new();
    for &b in &region.blocks {
        for (i, inst) in func.blocks[b as usize].insts.iter().enumerate() {
            match inst {
                Inst::LoadLocal(src, dst) => {
                    loaded.entry(src.0).or_default().push((b, i));
                    let _ = dst;
                }
                Inst::StoreLocal(src, dst) => {
                    stored.entry(dst.0).or_default().push((b, i));
                    let _ = src;
                }
                _ => {}
            }
        }
    }
    // Per-slot unboxability (recompute precisely: a slot is resident only
    // if all ITS loads/stores carry unboxable temps).
    let slot_unboxable = |_slot: u32, sites: &[(u32, usize)], is_load: bool| -> bool {
        for &(b, i) in sites {
            let inst = &func.blocks[b as usize].insts[i];
            let t = match (inst, is_load) {
                (Inst::LoadLocal(_, d), true) => *d,
                (Inst::StoreLocal(s, _), false) => *s,
                _ => unreachable!(),
            };
            if !temp_unboxable(info, t) {
                return false;
            }
        }
        true
    };
    // Dict slots are never resident (the region reads them through the
    // per-access tag-rechecking seams, not as smi registers).
    // STORE-ONLY slots (the For-target `k` shape in `for k in d: n += 1`:
    // stored every iteration, never loaded in-region) are resident +
    // entry-undefined: the register is born at the store, the ctx slot is
    // flushed on exit, and no in-region load can ever see staleness.
    for (slot, ssites) in &stored {
        if guards.dict_slots.contains(slot) || loaded.contains_key(slot) {
            continue;
        }
        if !slot_unboxable(*slot, ssites, false) {
            continue;
        }
        resident.push(*slot);
        entry_undefined.push(*slot);
    }
    // LOADED-AND-STORED slots: the classic resident shape.
    for (slot, lsites) in &loaded {
        if guards.dict_slots.contains(slot) {
            continue;
        }
        let Some(ssites) = stored.get(slot) else {
            continue; // load-only: keep the entry guard (condition 3)
        };
        if !slot_unboxable(*slot, lsites, true) || !slot_unboxable(*slot, ssites, false) {
            continue;
        }
        resident.push(*slot);
        // Entry-undefined: every in-region load of the slot is preceded
        // (same block) by a store to it.
        if lsites
            .iter()
            .all(|&(lb, li)| ssites.iter().any(|&(sb, si)| sb == lb && si < li))
        {
            entry_undefined.push(*slot);
        }
    }
    resident.sort_unstable();
    resident.dedup();
    entry_undefined.sort_unstable();
    entry_undefined.dedup();
    (resident, entry_undefined)
}

/// In-region smi literals (temp id → literal), deterministic order.
fn region_constants(func: &Func, region: &TypedRegion, _info: &InferInfo) -> Vec<(u32, i64)> {
    let mut out = Vec::new();
    for &b in &region.blocks {
        for inst in &func.blocks[b as usize].insts {
            if let crate::cfg::Inst::Const(crate::cfg::ConstValue::Int(v), d) = inst {
                if crate::infer::is_smi(*v) {
                    out.push((d.0, *v));
                }
            }
        }
    }
    out.sort_by_key(|(t, _)| *t);
    out
}

/// Every temp referenced by the region's member blocks.
fn region_temps(func: &Func, region: &TypedRegion) -> Vec<TempId> {
    let mut seen = std::collections::BTreeSet::new();
    for &b in &region.blocks {
        for inst in &func.blocks[b as usize].insts {
            for t in temps_of(inst) {
                seen.insert(t);
            }
        }
    }
    seen.into_iter().collect()
}

/// Live-out temps at one region exit: typed temps defined inside the
/// region and referenced by the target block (the twin needs them boxed).
/// The emitter re-boxes this set at the exit landing block.
pub fn live_out_temps(
    func: &Func,
    region: &TypedRegion,
    target: u32,
    info: &InferInfo,
) -> Vec<u32> {
    let defined: std::collections::BTreeSet<u32> = region
        .blocks
        .iter()
        .flat_map(|&b| writes_in_block(&func.blocks[b as usize]))
        .filter(|&t| {
            info.temps
                .get(t as usize)
                .copied()
                .unwrap_or(Inferred::Unknown)
                .unboxable()
        })
        .collect();
    let target_block = &func.blocks[target as usize];
    let mut out = Vec::new();
    for inst in &target_block.insts {
        for t in temps_of(inst) {
            if defined.contains(&t.0) && !out.contains(&t.0) {
                out.push(t.0);
            }
        }
    }
    if let Some(t) = term_temp(target_block) {
        if defined.contains(&t.0) && !out.contains(&t.0) {
            out.push(t.0);
        }
    }
    out.sort_unstable();
    out
}

fn writes_in_block(block: &crate::cfg::Block) -> Vec<u32> {
    let mut out = Vec::new();
    for inst in &block.insts {
        if let Some(t) = writes_of(inst) {
            out.push(t.0);
        }
    }
    out
}

fn term_temp(block: &crate::cfg::Block) -> Option<TempId> {
    match &block.term {
        Some(crate::cfg::Terminator::Branch(c, _, _)) => Some(*c),
        Some(crate::cfg::Terminator::Return(v) | crate::cfg::Terminator::Raise(v, _)) => Some(*v),
        _ => None,
    }
}

fn writes_of(inst: &crate::cfg::Inst) -> Option<TempId> {
    use crate::cfg::Inst;
    match inst {
        Inst::StoreLocal(s, _) => Some(*s),
        Inst::LoadLocal(_, d) => Some(*d),
        Inst::Const(_, d)
        | Inst::LoadGlobal(_, d)
        | Inst::UnaryOp(_, _, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::Subscript(_, _, d)
        | Inst::Truthy(_, d)
        | Inst::BinOp(_, _, _, d)
        | Inst::AugOp(_, _, _, d)
        | Inst::DictGet(_, _, _, d)
        | Inst::Compare(_, _, _, d)
        | Inst::Call(_, _, d)
        | Inst::MatchExc(_, _, d)
        | Inst::StageExc(d) => Some(*d),
        _ => None,
    }
}

fn temps_of(inst: &crate::cfg::Inst) -> Vec<TempId> {
    use crate::cfg::Inst;
    match inst {
        Inst::LoadLocal(_, d)
        | Inst::Const(_, d)
        | Inst::LoadGlobal(_, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::Subscript(_, _, d)
        | Inst::Truthy(_, d) => vec![*d],
        // Tier-1 loop-body leaf: IsNone reads the operand, writes the bit.
        Inst::IsNone(_, d, _) => vec![*d],
        Inst::StoreLocal(s, _) => vec![*s],
        Inst::UnaryOp(_, a, d) => vec![*a, *d],
        Inst::BinOp(_, a, b, d) | Inst::AugOp(_, a, b, d) | Inst::Compare(_, a, b, d) => {
            vec![*a, *b, *d]
        }
        // P09 Stage B: fused d.get.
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
        Inst::IterNew(src, d) => vec![*src, *d],
        Inst::IterNext(it, d, st) => vec![*it, *d, *st],
        // PERF-R1 ghoist: the resolve rewrites the hoist temp; the probe
        // writes a boxed Bool bit.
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

fn temp_unboxable(info: &InferInfo, t: TempId) -> bool {
    info.temps
        .get(t.0 as usize)
        .copied()
        .unwrap_or(Inferred::Unknown)
        .unboxable()
}

/// Whether the plan has any typed region at all (a plan without regions is
/// equivalent to running the twin alone — the caller skips the install).
pub fn has_typed_regions(plan: &OptimizingPlan) -> bool {
    !plan.regions.is_empty()
}

/// Terminator-shape sanity for the region exits used by the typed emitter
/// (fail-closed at plan time: an unexpected terminator inside a region is
/// a finder bug, surfaced loudly).
pub fn verify_region_terminators(
    func: &Func,
    plan: &OptimizingPlan,
) -> Result<(), crate::CodegenError> {
    for region in &plan.regions {
        for &b in &region.blocks {
            let term = func.blocks[b as usize].term.as_ref().ok_or_else(|| {
                crate::CodegenError::Verify("region block unterminated".to_string())
            })?;
            match term {
                crate::cfg::Terminator::Goto(_)
                | crate::cfg::Terminator::Branch(..)
                | crate::cfg::Terminator::Return(_) => {}
                other => {
                    return Err(crate::CodegenError::Verify(format!(
                        "region {} member block {b} ends in {other:?} — finder bug",
                        region.entry.0
                    )))
                }
            }
        }
    }
    Ok(())
}
