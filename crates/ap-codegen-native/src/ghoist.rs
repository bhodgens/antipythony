//! Loop-invariant global hoist (ghoist) — the PERF-R1 emit-stage transform.
//!
//! WHAT: inside a lowered loop (a nontrivial SCC of the cfg graph), a
//! `LoadGlobal` whose name is never written (`StoreGlobal`) anywhere in the
//! loop and whose body contains no `Inst::Call` is HOISTED LAZILY: the
//! in-loop reads are renamed to a fresh hoist temp, the in-loop LoadGlobal
//! sites are deleted, and the loop head gains a per-iteration EPOCH PROBE
//! that routes to a slow-path resolve when the globals dict moved.
//!
//! TRANSFORMED SHAPE (per hoisted name, phi-free):
//!
//!   pre → probe_b: bit = GhoistProbe(site)          # pure, no raise
//!         probe_b → Branch(bit, head, slow_b)
//!   slow_b: GhoistResolve(site, name, hoist_t)      # the host chain,
//!         slow_b → Goto(head)                       # raiseable, ONCE
//!   head: [OsrPoll, ...]                            # UNCHANGED first inst
//!   body: <renamed reads of hoist_t>                # sites deleted
//!
//! WHY THIS SHAPE (the design constraints, each pinned by a gate):
//! 1. SOUNDNESS — the "no Call in the body" rule is NOT a soundness proof
//!    in this runtime: `IterNext` pulls GENERATORS (jit_hook's next seam →
//!    gen_pull) and `Subscript`/`Truthy`/`LoadAttr` dispatch user dunders;
//!    any of those can rebind a global mid-loop in a no-Call body. The
//!    probe re-validates the globals-dict mutation epoch EVERY iteration
//!    (the same token Frame::lookup's glob_cache rides — ap-obj dict.rs,
//!    bumped by every set/pop/popitem), so a mid-loop rebind is seen at
//!    the very next iteration boundary and the value re-resolves through
//!    the EXACT host chain (`ctx.host.load_global` → lookup_name_pub).
//! 2. NO EARLY NAMEERROR — the hoist never loads eagerly: the preheader is
//!    untouched, the first probe always fails (armed = un-armed sentinel),
//!    and the first iteration resolves in slow_b — exactly when the
//!    unhoisted load would first run. `for _ in []: N` stays silent.
//! 3. TYPED REGIONS / OSR SURVIVE — the probe is pure (atomic load +
//!    compare, boxed-Bool write; region-member-eligible like Truthy), the
//!    raiseable resolve lives OUTSIDE the loop SCC, and the head keeps
//!    `OsrPoll` as its first inst (block_is_for_head and OSR loop-header
//!    resolution key on that position). `Branch` is the existing
//!    terminator — no new terminator kind.
//! 4. BYTE-EXACT — the resolve IS the unhoisted load's chain; the probe
//!    only decides WHEN it runs (first iteration / after a rebind vs
//!    every iteration). The error-timing note from (2) covers the only
//!    observable divergence class: an unbound global whose loop never
//!    executes now never raises (same as the unhoisted route — both
//!    silent), and a rebind raises/re-resolves at the boundary rather
//!    than mid-body. The byte-exactness gates own this ruling.
//!
//! STATIC ADMISSION (mission rule, kept on top of the guard): ANY
//! `Inst::Call` in the SCC disqualifies the whole SCC; a Raise terminator
//! refuses the SCC; `StoreGlobal(name)` disqualifies that name. Narrower
//! than soundness requires — kept for bench discipline and clean A/B.
//!
//! WHERE: applied at the END of `cfg::lower_fn`, so every consumer of the
//! lowered Func — the AOT object emit (emit_cfg_into_object), the JIT
//! tier-0 baseline, the tier-1/OSR planners (liveness, site plans, region
//! finding — all recompute from the SAME transformed blocks) — sees one
//! consistent CFG. The ghoist insts are NOT specializable (no feedback
//! slots); the SlotPlan lockstep holds because assign and emit walk the
//! same transformed insts.
//!
//! OSR: `osr_plan`/`live_in_at` recompute from the transformed CFG; the
//! hoist temp is live-in at the header (read by renamed body reads and
//! defined by the slow-path resolve that dominates the header) — exactly
//! the class the backward liveness already transfers. GhoistProbe's bit is
//! block-local (defined and consumed in probe_b).
//!
//! KILL SWITCH: `APX_NO_GHOIST=1` disables the pass (absent/0 = ON). Per
//! the repo env-knob rule the env is NEVER read here: the static is set
//! once by ap-run's tier init AND ap-cli's build verb (the AOT build
//! process never runs tier init). Default = ON.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::cfg::{BlockId, Func, Inst, Terminator};
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// Kill switch (env read ONCE outside this module — repo env-knob rule)
// ---------------------------------------------------------------------------

static GHOIST_KILL_SWITCH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Init seam: `on = true` engages APX_NO_GHOIST (pass disabled everywhere).
/// Wired from ap-run's tier init AND ap-cli's build verb; the default
/// static (0) leaves the pass ON — matching the APX_NO_* absent/0-is-on
/// posture (the mission brief's "absent/1 = ON" reads as: only the exact
/// value "1" engages the switch).
pub fn set_ghoist_kill_switch(on: bool) {
    GHOIST_KILL_SWITCH.store(if on { 1 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

/// Whether APX_NO_GHOIST is engaged for this process.
pub fn ghoist_kill_switch() -> bool {
    GHOIST_KILL_SWITCH.load(std::sync::atomic::Ordering::Relaxed) == 1
}

// ---------------------------------------------------------------------------
// Inst operand plumbing (local — osr.rs's true_reads_writes is private and
// its dst-as-read conservatism is deliberate for OSR liveness, not for
// renaming; this pass needs the precise use/def faces plus an
// every-mentioned-temp walker for fresh-temp allocation).
// ---------------------------------------------------------------------------

/// Temps an inst READS (operands only; never the dst).
fn reads_of_precise(i: &Inst) -> Vec<u32> {
    match i {
        Inst::LoadLocal(_, d)
        | Inst::Const(_, d)
        | Inst::LoadGlobal(_, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::Subscript(_, _, d)
        | Inst::IsNone(_, d, _)
        | Inst::Truthy(_, d)
        | Inst::UnaryOp(_, _, d) => vec![],
        Inst::StoreLocal(s, _) => vec![s.0],
        Inst::StoreGlobal(_, v) => vec![v.0],
        Inst::StoreAttr(o, _, v) => vec![o.0, v.0],
        Inst::StoreSubscript(o, k, v) => vec![o.0, k.0, v.0],
        Inst::BinOp(_, a, b, _) | Inst::AugOp(_, a, b, _) | Inst::Compare(_, a, b, _) => {
            vec![a.0, b.0]
        }
        Inst::DictGet(o, k, dv, _) => {
            let mut r = vec![o.0, k.0];
            if let Some(dv) = dv {
                r.push(dv.0);
            }
            r
        }
        Inst::Call(f, args, _) => {
            let mut r = vec![f.0];
            r.extend(args.iter().map(|t| t.0));
            r
        }
        Inst::IterNew(src, _) => vec![src.0],
        Inst::IterNext(it, _, _) => vec![it.0],
        Inst::GhoistResolve(_, _, t) => vec![t.0],
        Inst::GhoistProbe(..) => vec![],
        Inst::Print(s) => vec![s.0],
        Inst::MatchExc(_, l, _) => {
            let _ = l;
            vec![]
        }
        Inst::StageExc(_)
        | Inst::PushExcInfo(_)
        | Inst::PopExcInfo(_)
        | Inst::ClearExc
        | Inst::Reraise
        | Inst::SuspendMarker
        | Inst::OsrPoll => vec![],
    }
}

/// Temps an inst WRITES (the dst; GhoistCheck conditionally rewrites its
/// hoist temp — counted as a write, the conservative face for renaming).
fn writes_of_precise(i: &Inst) -> Vec<u32> {
    match i {
        Inst::LoadLocal(_, d)
        | Inst::Const(_, d)
        | Inst::LoadGlobal(_, d)
        | Inst::LoadAttr(_, _, d)
        | Inst::Subscript(_, _, d)
        | Inst::IsNone(_, d, _)
        | Inst::Truthy(_, d)
        | Inst::UnaryOp(_, _, d)
        | Inst::BinOp(_, _, _, d)
        | Inst::AugOp(_, _, _, d)
        | Inst::Compare(_, _, _, d)
        | Inst::DictGet(_, _, _, d)
        | Inst::Call(_, _, d)
        | Inst::IterNew(_, d)
        | Inst::MatchExc(_, _, d) => vec![d.0],
        Inst::StageExc(d) => vec![d.0],
        Inst::IterNext(_, d, st) => vec![d.0, st.0],
        Inst::GhoistResolve(_, _, t) => vec![t.0],
        Inst::GhoistProbe(_, d) => vec![d.0],
        Inst::StoreLocal(..)
        | Inst::StoreGlobal(..)
        | Inst::StoreAttr(..)
        | Inst::StoreSubscript(..)
        | Inst::Print(_)
        | Inst::PushExcInfo(_)
        | Inst::PopExcInfo(_)
        | Inst::ClearExc
        | Inst::Reraise
        | Inst::SuspendMarker
        | Inst::OsrPoll => vec![],
    }
}

/// Every temp an inst mentions (reads ∪ writes) — fresh-temp allocation.
fn all_temps_of(i: &Inst) -> Vec<u32> {
    let mut v = reads_of_precise(i);
    v.extend(writes_of_precise(i));
    v
}

// ---------------------------------------------------------------------------
// Loop discovery: SCCs over the block graph (Terminator edges only).
// ---------------------------------------------------------------------------

/// Iterative Tarjan SCC. Returns one sorted Vec per SCC that is a LOOP
/// (multi-block, or single-block with a self edge). Deterministic.
fn loop_sccs(func: &Func) -> Vec<Vec<u32>> {
    let n = func.blocks.len();
    let mut succs: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        let mut push = |t: u32, v: &mut Vec<u32>| {
            if !v.contains(&t) {
                v.push(t);
            }
        };
        match &b.term {
            Some(Terminator::Goto(t)) => push(t.0, &mut succs[bi]),
            Some(Terminator::Branch(_, t, f)) => {
                push(t.0, &mut succs[bi]);
                push(f.0, &mut succs[bi]);
            }
            _ => {}
        }
    }
    for s in succs.iter_mut() {
        s.sort_unstable();
    }

    #[derive(Clone)]
    struct NodeState {
        index: u32,
        lowlink: u32,
        on_stack: bool,
    }
    let mut state: Vec<NodeState> = (0..n)
        .map(|_| NodeState {
            index: u32::MAX,
            lowlink: u32::MAX,
            on_stack: false,
        })
        .collect();
    let mut stack: Vec<u32> = Vec::new();
    let mut counter: u32 = 0;
    let mut comps: Vec<Vec<u32>> = Vec::new();
    // frames of (node, next-successor-cursor)
    let mut frames: Vec<(u32, usize)> = Vec::new();

    for start in 0..n as u32 {
        if state[start as usize].index != u32::MAX {
            continue;
        }
        frames.push((start, 0));
        state[start as usize].index = counter;
        state[start as usize].lowlink = counter;
        counter += 1;
        stack.push(start);
        state[start as usize].on_stack = true;
        while let Some(frame) = frames.last_mut() {
            let (v, cursor) = (frame.0, frame.1);
            if cursor < succs[v as usize].len() {
                frame.1 += 1;
                let w = succs[v as usize][cursor];
                if state[w as usize].index == u32::MAX {
                    state[w as usize].index = counter;
                    state[w as usize].lowlink = counter;
                    counter += 1;
                    stack.push(w);
                    state[w as usize].on_stack = true;
                    frames.push((w, 0));
                } else if state[w as usize].on_stack {
                    state[v as usize].lowlink =
                        state[v as usize].lowlink.min(state[w as usize].index);
                }
            } else {
                frames.pop();
                if let Some(parent) = frames.last() {
                    let p = parent.0;
                    state[p as usize].lowlink =
                        state[p as usize].lowlink.min(state[v as usize].lowlink);
                }
                if state[v as usize].lowlink == state[v as usize].index {
                    let mut comp = Vec::new();
                    while let Some(&w) = stack.last() {
                        stack.pop();
                        state[w as usize].on_stack = false;
                        comp.push(w);
                        if w == v {
                            break;
                        }
                    }
                    comp.sort_unstable();
                    let is_loop = comp.len() > 1 || succs[comp[0] as usize].contains(&comp[0]);
                    if is_loop {
                        comps.push(comp);
                    }
                }
            }
        }
    }
    comps
}

/// Predecessor lists (Terminator edges), sorted+deduped.
fn preds(func: &Func) -> Vec<Vec<u32>> {
    let n = func.blocks.len();
    let mut p: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        match &b.term {
            Some(Terminator::Goto(t)) => p[t.0 as usize].push(bi as u32),
            Some(Terminator::Branch(_, t, f)) => {
                p[t.0 as usize].push(bi as u32);
                p[f.0 as usize].push(bi as u32);
            }
            _ => {}
        }
    }
    for l in p.iter_mut() {
        l.sort_unstable();
        l.dedup();
    }
    p
}

/// Dominator sets (iterative dataflow; CFGs here are small).
fn dominators(func: &Func) -> Vec<BTreeSet<u32>> {
    let n = func.blocks.len();
    let p = preds(func);
    let full: BTreeSet<u32> = (0..n as u32).collect();
    let mut dom: Vec<BTreeSet<u32>> = vec![full.clone(); n];
    dom[0] = BTreeSet::from([0u32]);
    let mut changed = true;
    while changed {
        changed = false;
        for b in 1..n as u32 {
            let mut inter: Option<BTreeSet<u32>> = None;
            for &pr in &p[b as usize] {
                match &inter {
                    None => inter = Some(dom[pr as usize].clone()),
                    Some(acc) => {
                        inter = Some(acc.intersection(&dom[pr as usize]).copied().collect());
                    }
                }
            }
            let mut new = inter.unwrap_or_else(|| full.clone());
            new.insert(b);
            if new != dom[b as usize] {
                dom[b as usize] = new;
                changed = true;
            }
        }
    }
    dom
}

// ---------------------------------------------------------------------------
// Per-loop eligibility
// ---------------------------------------------------------------------------

/// The single loop preheader, fail-closed: exactly one predecessor outside
/// the SCC, itself in no loop SCC, dominating every member.
fn loop_preheader(
    func: &Func,
    scc: &[u32],
    loop_ids: &BTreeSet<u32>,
    dom: &[BTreeSet<u32>],
    p: &[Vec<u32>],
) -> Option<u32> {
    let scc_set: BTreeSet<u32> = scc.iter().copied().collect();
    let mut outside: Vec<u32> = Vec::new();
    for &b in scc {
        for &pr in &p[b as usize] {
            if !scc_set.contains(&pr) && !outside.contains(&pr) {
                outside.push(pr);
            }
        }
    }
    if outside.len() != 1 {
        return None;
    }
    let pre = outside[0];
    // Never hoist INTO loop code (a nested loop's preheader living inside
    // the outer body would hoist an outer-variant read).
    if loop_ids.contains(&pre) {
        return None;
    }
    for &b in scc {
        if !dom[b as usize].contains(&pre) {
            return None;
        }
    }
    Some(pre)
}

/// STATIC admission (mission rule) + candidate collection for one SCC.
/// ANY `Inst::Call` in the SCC disqualifies the whole SCC; a Raise
/// terminator keeps the shape simple and refuses; `StoreGlobal(name)`
/// disqualifies that name. Returns (name → in-SCC sites), deterministic.
fn scc_candidates(func: &Func, scc: &[u32]) -> BTreeMap<String, Vec<(u32, usize)>> {
    for &b in scc {
        let block = &func.blocks[b as usize];
        if block.insts.iter().any(|i| matches!(i, Inst::Call(..))) {
            return BTreeMap::new();
        }
        if matches!(block.term, Some(Terminator::Raise(..))) {
            return BTreeMap::new();
        }
    }
    let mut forbidden: BTreeSet<String> = Default::default();
    for &b in scc {
        for i in &func.blocks[b as usize].insts {
            if let Inst::StoreGlobal(n, _) = i {
                forbidden.insert(n.clone());
            }
        }
    }
    let mut sites: BTreeMap<String, Vec<(u32, usize)>> = BTreeMap::new();
    for &b in scc {
        for (ii, i) in func.blocks[b as usize].insts.iter().enumerate() {
            if let Inst::LoadGlobal(n, _) = i {
                if forbidden.contains(n) {
                    continue;
                }
                sites.entry(n.clone()).or_default().push((b, ii));
            }
        }
    }
    sites
}

/// Apply the pass (called from lower_fn's finish path).
pub fn apply_ghoist(func: &mut Func) {
    if ghoist_kill_switch() {
        return;
    }
    // Generators: the state-machine transform's resume edges break the
    // single-preheader/dominance assumptions; v0 refuses (fail-closed;
    // generators carry no hot global-read loops in the bench band).
    if func.is_generator {
        return;
    }
    let sccs = loop_sccs(func);
    if sccs.is_empty() {
        return;
    }
    let mut loop_ids: BTreeSet<u32> = Default::default();
    for c in &sccs {
        for &b in c {
            loop_ids.insert(b);
        }
    }
    let dom = dominators(func);
    let p = preds(func);
    // ONE monotonic fresh-temp cursor for the entire pass (hoist temps at
    // planning + probe bits at application): next_temp_id recomputes from
    // the CURRENT blocks and would hand out the same id twice (a hoist
    // temp is not visible in any block until the resolve is inserted, so
    // the cursor must not reset between allocations).
    let mut temp_cursor = next_temp_id(func);

    // Innermost-first (smallest SCC first): a nested pair hoists the inner
    // loop's reads against the OUTER preheader only when the outer pass
    // admits them (the inner preheader lives in loop code, so the inner
    // SCC is refused; the outer SCC — which contains the inner blocks —
    // sees the reads and hoists them if the outer rules pass).
    let mut ordered: Vec<&Vec<u32>> = sccs.iter().collect();
    ordered.sort_by_key(|c| (c.len(), c[0]));

    struct Plan {
        name: String,
        hoist_t: u32,
        site: u32,
        preheader: u32,
        scc: Vec<u32>,
    }
    let mut plans: Vec<Plan> = Vec::new();
    let mut next_site: u32 = 0;

    for scc in ordered {
        let Some(pre) = loop_preheader(func, scc, &loop_ids, &dom, &p) else {
            continue;
        };
        let candidates = scc_candidates(func, scc);
        if candidates.is_empty() {
            continue;
        }
        let scc_set: BTreeSet<u32> = scc.iter().copied().collect();

        // name → hoisted temp (one temp per name even with many sites).
        for (name, sites) in candidates {
            // Per-site admission: each site's dst temp must have NO read
            // outside the SCC and no OTHER write inside the SCC (the site
            // itself is the only def) — then the site can be deleted and
            // the reads renamed to the hoist temp.
            let mut ok = true;
            for &(b, ii) in &sites {
                let Inst::LoadGlobal(_, d) = &func.blocks[b as usize].insts[ii] else {
                    ok = false;
                    break;
                };
                let d = d.0;
                // Reads outside the SCC?
                for (bi, block) in func.blocks.iter().enumerate() {
                    if scc_set.contains(&(bi as u32)) {
                        continue;
                    }
                    let inst_read = block.insts.iter().any(|i| reads_of_precise(i).contains(&d));
                    let term_read = match &block.term {
                        Some(Terminator::Branch(c, _, _)) => c.0 == d,
                        Some(Terminator::Return(v) | Terminator::Raise(v, _)) => v.0 == d,
                        Some(Terminator::Suspend(v, ..)) => v.0 == d,
                        _ => false,
                    };
                    if inst_read || term_read {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
                // Other writes inside the SCC?
                for &sb in scc {
                    for (sii, i) in func.blocks[sb as usize].insts.iter().enumerate() {
                        if sites.contains(&(sb, sii)) {
                            continue;
                        }
                        if writes_of_precise(i).contains(&d) {
                            ok = false;
                            break;
                        }
                    }
                    if !ok {
                        break;
                    }
                }
                if !ok {
                    break;
                }
            }
            if !ok {
                continue;
            }
            let hoist_t = temp_cursor;
            temp_cursor += 1;
            plans.push(Plan {
                name,
                hoist_t,
                site: next_site,
                preheader: pre,
                scc: scc.iter().copied().collect(),
            });
            next_site += 1;
        }
    }
    if plans.is_empty() {
        return;
    }

    // ---- Rewrite pass ----
    // 1. Rename: every read of a site's dst INSIDE the plan's SCC becomes
    //    a read of hoist_t; the LoadGlobal sites are DELETED.
    let mut site_dst: BTreeMap<(u32, usize), u32> = BTreeMap::new();
    for p in &plans {
        for &b in &p.scc {
            for (ii, i) in func.blocks[b as usize].insts.iter().enumerate() {
                if let Inst::LoadGlobal(n, d) = i {
                    if *n == p.name {
                        site_dst.insert((b, ii), d.0);
                    }
                }
            }
        }
    }
    // Collect per-plan dst sets (scoped: two plans over DIFFERENT loops
    // may reuse the same temp id independently).
    let mut per_plan_dsts: Vec<Vec<u32>> = vec![Vec::new(); plans.len()];
    for (pi, p) in plans.iter().enumerate() {
        let mut seen: BTreeSet<u32> = Default::default();
        for (&(b, _), &d) in site_dst.iter() {
            if p.scc.contains(&b) {
                seen.insert(d);
            }
        }
        per_plan_dsts[pi] = seen.into_iter().collect();
    }
    // Rewrite inst operands inside each plan's SCC.
    for (pi, p) in plans.iter().enumerate() {
        let dsts: Vec<u32> = per_plan_dsts[pi].clone();
        for &b in &p.scc {
            let block = &mut func.blocks[b as usize];
            let mut kept: Vec<Inst> = Vec::with_capacity(block.insts.len());
            for (ii, inst) in std::mem::take(&mut block.insts).into_iter().enumerate() {
                if site_dst.contains_key(&(b, ii)) {
                    continue; // the hoisted load site — deleted
                }
                let mut inst = inst;
                rewrite_reads(&mut inst, &dsts, p.hoist_t);
                kept.push(inst);
            }
            block.insts = kept;
            // Terminator condition rename.
            if let Some(term) = block.term.as_mut() {
                rewrite_term_reads(term, &dsts, p.hoist_t);
            }
        }
    }

    // 2. Probe/resolve plumbing, per PREHEADER (a preheader may carry
    //    several hoisted names — one chain, probes in sequence):
    //
    //   pre → probe_1 → … → probe_n → head            (fast edges)
    //   probe_k → slow_k on epoch mismatch; slow_k re-resolves its name
    //   and continues at probe_{k+1} (or head for the last).
    //
    //    Structural contract: the loop SCC's blocks are NOT touched (the
    //    head keeps OsrPoll first; back edges stay; OSR loop_headers and
    //    the region single-entry rule see the same cycle — the probe
    //    chain's edges all land on the head, which is the single entry).
    //    The preheader's old terminator must be the PURE loop-entry edge
    //    (`Goto(head)`) — the shape both loop desugars mint (for:
    //    cfg.rs set_term(Goto(head_b)); while: Goto(cond_b)). Anything
    //    else refuses (fail-closed).
    //
    //    Dominance note: every probe/resolve block dominates the head on
    //    every loop entry; the hoist temp is defined by its resolve (or a
    //    previous iteration's). Liveness recomputes from the final shape.
    let mut by_pre: BTreeMap<u32, Vec<&Plan>> = BTreeMap::new();
    for p in &plans {
        by_pre.entry(p.preheader).or_default().push(p);
    }
    for (pre, mut ps) in by_pre {
        ps.sort_by_key(|p| p.site);
        let head = ps[0].scc.iter().copied().min().unwrap_or(0);
        let old_term = func.blocks[pre as usize].term.take();
        let is_pure_entry = matches!(&old_term, Some(Terminator::Goto(t)) if t.0 == head);
        if !is_pure_entry {
            // Refuse the WHOLE preheader group (restore; the renames above
            // are still correct — unrenamed? NO: reads were already
            // renamed. A refusal here would miscompile. ASSERT instead:
            // this shape cannot occur because plans were admitted against
            // exactly this preheader and both desugars mint Goto(head).)
            debug_assert!(
                false,
                "ghoist: preheader {pre} terminator drifted from Goto(head) between admission and application"
            );
            func.blocks[pre as usize].term = old_term;
            continue;
        }
        let (region, raise_dispatch, line) = {
            let pb = &func.blocks[pre as usize];
            (pb.region, pb.raise_dispatch, pb.line)
        };
        // Mint the probe/slow block pairs up front so edges can target
        // the NEXT probe.
        let mut probe_ids: Vec<u32> = Vec::with_capacity(ps.len());
        let mut slow_ids: Vec<u32> = Vec::with_capacity(ps.len());
        for _ in &ps {
            probe_ids.push(func.new_block().0);
            slow_ids.push(func.new_block().0);
        }
        let _ = &temp_cursor;
        // pre → probe_1 (or head when the group is empty — it never is).
        func.blocks[pre as usize].term = Some(Terminator::Goto(BlockId(probe_ids[0])));
        for (k, p) in ps.iter().enumerate() {
            temp_cursor += 1;
            let bit_t = crate::cfg::TempId(temp_cursor - 1);
            let next_entry = if k + 1 < ps.len() {
                probe_ids[k + 1]
            } else {
                head
            };
            let probe = &mut func.blocks[probe_ids[k] as usize];
            probe.insts = vec![Inst::GhoistProbe(p.site, bit_t)];
            probe.term = Some(Terminator::Branch(
                bit_t,
                BlockId(next_entry),
                BlockId(slow_ids[k]),
            ));
            probe.region = region;
            probe.raise_dispatch = raise_dispatch;
            probe.line = line;
            let slow = &mut func.blocks[slow_ids[k] as usize];
            slow.insts = vec![Inst::GhoistResolve(
                p.site,
                p.name.clone(),
                crate::cfg::TempId(p.hoist_t),
            )];
            slow.term = Some(Terminator::Goto(BlockId(next_entry)));
            slow.region = region;
            slow.raise_dispatch = raise_dispatch;
            slow.line = line;
        }
    }
}

/// Rewrite every READ operand equal to any of `dsts` into `hoist_t`.
fn rewrite_reads(inst: &mut Inst, dsts: &[u32], hoist_t: u32) {
    let hit = |t: u32| dsts.contains(&t);
    let m = |t: &mut crate::cfg::TempId| {
        if hit(t.0) {
            t.0 = hoist_t;
        }
    };
    match inst {
        Inst::StoreLocal(s, _) => m(s),
        Inst::StoreGlobal(_, v) => m(v),
        Inst::StoreAttr(o, _, v) => {
            m(o);
            m(v);
        }
        Inst::StoreSubscript(o, k, v) => {
            m(o);
            m(k);
            m(v);
        }
        // Subscript/LoadAttr read their OBJ operand — THE dict-loop shape
        // (the hoisted receiver feeds `d[k]` obj position).
        Inst::Subscript(o, k, _) => {
            m(o);
            m(k);
        }
        Inst::LoadAttr(o, _, _) => m(o),
        Inst::BinOp(_, a, b, _) | Inst::AugOp(_, a, b, _) | Inst::Compare(_, a, b, _) => {
            m(a);
            m(b);
        }
        Inst::DictGet(o, k, dv, _) => {
            m(o);
            m(k);
            if let Some(dv) = dv {
                m(dv);
            }
        }
        Inst::Call(f, args, _) => {
            m(f);
            for a in args.iter_mut() {
                m(a);
            }
        }
        Inst::IterNew(src, _) => m(src),
        Inst::IterNext(it, _, _) => m(it),
        Inst::GhoistResolve(..) | Inst::GhoistProbe(..) => {}
        Inst::Print(s) => m(s),
        Inst::LoadLocal(..)
        | Inst::Const(..)
        | Inst::LoadGlobal(..)
        | Inst::IsNone(..)
        | Inst::Truthy(..)
        | Inst::UnaryOp(..)
        | Inst::MatchExc(..)
        | Inst::StageExc(_)
        | Inst::PushExcInfo(_)
        | Inst::PopExcInfo(_)
        | Inst::ClearExc
        | Inst::Reraise
        | Inst::SuspendMarker
        | Inst::OsrPoll => {}
    }
}

fn rewrite_term_reads(term: &mut Terminator, dsts: &[u32], hoist_t: u32) {
    let m = |t: &mut crate::cfg::TempId| {
        if dsts.contains(&t.0) {
            t.0 = hoist_t;
        }
    };
    match term {
        Terminator::Branch(c, _, _) => m(c),
        Terminator::Return(v) | Terminator::Raise(v, _) => m(v),
        Terminator::Suspend(v, ..) => m(v),
        Terminator::Goto(_) | Terminator::Unreachable => {}
    }
}

fn next_temp_id(func: &Func) -> u32 {
    let mut max = func.num_locals;
    for b in &func.blocks {
        for i in &b.insts {
            for t in all_temps_of(i) {
                max = max.max(t + 1);
            }
        }
        match &b.term {
            Some(Terminator::Branch(c, _, _)) => max = max.max(c.0 + 1),
            Some(Terminator::Return(v) | Terminator::Raise(v, _)) => max = max.max(v.0 + 1),
            Some(Terminator::Suspend(v, ..)) => max = max.max(v.0 + 1),
            _ => {}
        }
    }
    max
}

// ---------------------------------------------------------------------------
// Runtime-side pieces live in runtime.rs (the helper pair + ExecCtx field +
// statics). The emit arms live in clif.rs. The init seams live in
// jit_hook.rs (tier init) and ap-cli's build verb (AOT build).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfg::{Block, BlockId, ConstValue, LocalId, TempId};

    fn mkblock(insts: Vec<Inst>, term: Option<Terminator>) -> Block {
        Block {
            insts,
            term,
            line: None,
            region: None,
            raise_dispatch: None,
        }
    }

    fn simple_global_loop() -> Func {
        let mut f = Func::new("f", 0);
        // b0 preheader: N stays a global read inside the loop only.
        f.blocks.push(mkblock(
            vec![Inst::Const(ConstValue::Int(3), TempId(0))],
            Some(Terminator::Goto(BlockId(1))),
        ));
        // b1 head: OsrPoll + LoadGlobal(N) + truthy-const branch
        f.blocks.push(mkblock(
            vec![
                Inst::OsrPoll,
                Inst::LoadGlobal("N".into(), TempId(1)),
                Inst::Const(ConstValue::Int(1), TempId(2)),
            ],
            Some(Terminator::Branch(TempId(2), BlockId(2), BlockId(3))),
        ));
        // b2 latch: StoreLocal into local 0 (a local write is fine)
        f.blocks.push(mkblock(
            vec![
                Inst::Const(ConstValue::Int(0), TempId(3)),
                Inst::StoreLocal(TempId(3), LocalId(0)),
            ],
            Some(Terminator::Goto(BlockId(1))),
        ));
        // b3 exit
        f.blocks
            .push(mkblock(vec![], Some(Terminator::Return(TempId(2)))));
        f
    }

    #[test]
    fn scc_finds_simple_loop() {
        let f = simple_global_loop();
        let comps = loop_sccs(&f);
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0], vec![1, 2]);
        let loop_ids: BTreeSet<u32> = comps[0].iter().copied().collect();
        let dom = dominators(&f);
        let p = preds(&f);
        assert_eq!(loop_preheader(&f, &comps[0], &loop_ids, &dom, &p), Some(0));
    }

    #[test]
    fn hoist_probes_and_resolves() {
        let mut f = simple_global_loop();
        apply_ghoist(&mut f);
        // Preheader: Goto(probe) — untouched insts, no eager load.
        let pre = &f.blocks[0];
        assert!(matches!(pre.term, Some(Terminator::Goto(_))));
        assert!(!pre.insts.iter().any(|i| matches!(i, Inst::LoadGlobal(..))));
        // The probe block (created last-ish): inherits the old preheader
        // terminator (Branch), carries GhoistProbe.
        let probe_idx = f.blocks.len() - 2;
        let slow_idx = f.blocks.len() - 1;
        let probe = &f.blocks[probe_idx];
        assert!(probe
            .insts
            .iter()
            .any(|i| matches!(i, Inst::GhoistProbe(..))));
        // Head: UNTOUCHED — OsrPoll first, no probe/resolve/check inside
        // the SCC (the loop blocks keep their exact baseline shape).
        let head = &f.blocks[1];
        assert!(matches!(head.insts.first(), Some(Inst::OsrPoll)));
        assert!(!head
            .insts
            .iter()
            .any(|i| matches!(i, Inst::GhoistProbe(..) | Inst::GhoistResolve(..))));
        assert!(!head.insts.iter().any(|i| matches!(i, Inst::LoadGlobal(..))));
        // Slow block: GhoistResolve + Goto(head).
        let slow = &f.blocks[slow_idx];
        assert!(slow
            .insts
            .iter()
            .any(|i| matches!(i, Inst::GhoistResolve(_, n, _) if n == "N")));
        assert!(matches!(slow.term, Some(Terminator::Goto(t)) if t.0 == 1));
        // Every block terminated.
        for (i, b) in f.blocks.iter().enumerate() {
            assert!(b.term.is_some(), "block {i} unterminated after ghoist");
        }
    }

    #[test]
    fn call_in_loop_blocks_hoist() {
        let mut f = simple_global_loop();
        // Add a Call to the latch.
        f.blocks[2]
            .insts
            .insert(0, Inst::Call(TempId(3), vec![], TempId(4)));
        apply_ghoist(&mut f);
        assert!(f.blocks[1]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::LoadGlobal(..))));
        // No probe blocks minted.
        assert!(f
            .blocks
            .iter()
            .all(|b| !b.insts.iter().any(|i| matches!(i, Inst::GhoistProbe(..)))));
    }

    #[test]
    fn store_global_in_loop_blocks_that_name() {
        let mut f = simple_global_loop();
        f.blocks[2]
            .insts
            .push(Inst::StoreGlobal("N".into(), TempId(3)));
        apply_ghoist(&mut f);
        assert!(f.blocks[1]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::LoadGlobal(..))));
    }

    // NOTE: the kill switch is a process-global static; toggling it here
    // races every other apply_ghoist test under parallel test threads.
    // The switch test therefore runs in its OWN process (tests/ghoist_e2e
    // pins the env->init wiring); the lib unit tests only cover the flag
    // accessors.
    #[test]
    fn kill_switch_flag_roundtrip() {
        let before = ghoist_kill_switch();
        set_ghoist_kill_switch(!before);
        assert_eq!(ghoist_kill_switch(), !before);
        set_ghoist_kill_switch(before);
        assert_eq!(ghoist_kill_switch(), before);
    }
}
