# NEXT-T5-SMALL2 — the _Py_Dealloc design leaf + the export remainder
# re-verification (chain R12)

Leaf: T5 small-items 2. Two parts: PART A the `_Py_Dealloc` DESIGN the
chain is blocked on (+ the bounded phase-1 implementation the design
showed), PART B the export remainder against the CURRENT binary.
**Both landed; the chain stop is now a DESIGNED (not just recorded)
boundary, and the torch demand is 344/345 covered.**

## PART A — DESIGN-PyDealloc.md (landed, with phase-1 code)

`plans/antipythony/05-ecosystem-t2/DESIGN-PyDealloc.md`. Verdict: a
real dealloc path IS compatible with the tracing-GC model — the
NEXT-T5-SMALL dilemma ("real free = use-after-free; no-op = torch
believes dead") resolves by splitting "free": **lease-count +
tombstone + one-shot destructor chain, memory stays with the GC.**

- The handle `ob_refcnt` is re-contracted as the C-LAYER LEASE count
  (the only thing INCREF/DECREF semantics pin down), NOT the runtime
  ownership count. Handle death ≠ runtime death: the Opaque payload's
  `Gc<T>` clones drop at dealloc (the real runtime-edge hand-back);
  weakrefs stay collector-driven.
- Cross-layer contract for torch: INCREF = lease extension; DECREF-to-
  zero = synchronous one-shot teardown (THPVariable dtor, capsule
  dtors); post-dealloc use = loud SystemError tombstone, never
  resurrection, never UB. The never-free cost is quantified: ~48B
  leaked box + ~64B lease row per churned C handle (~10–60 MB/min at
  training-churn) — a viable BRIDGE, with a phase-3 quarantine list
  (major-GC-drained Box release) as the steady state.
- Phased: P1 lease machinery (LANDED, below) → P2 export `_Py_Dealloc`
  (thin `#[no_mangle]` over `ce_dealloc`, needs its own nm + dual-
  compile dealloc-order gate cycle) → P3 quarantine (steady state) →
  P4 FromSpec tp_dealloc slot chain.

### Phase-1 code (the bounded first step, LANDED this leaf)

`crates/ap-ce/src/state.rs`: the lease table — `HandleLife {dead,
fired, dtor, dtor_ctx}`, `new_leased_handle()` (OPT-IN registration),
`ce_dealloc()` (tombstone-FIRST → payload take → one-shot dtor, C-21
fired-bit), `handle_is_dead()` accessor check, and the `ce_xdecref`
zero-crossing (leased handles only; plain mints and immortals keep the
historical never-acts behavior — no landed band changes semantics).
Unit gates `crates/ap-ce/tests/ce_pydealloc_units.rs` 6/6: zero-
crossing fires-once-and-tombstones, plain handles inert, immortal
short-circuit, dtor-free tombstone, payload take, lease independence.

Phase-1.5 recorded: capsule adoption needs a SHARED fired bit with
gcsupport's bridge_del (capsule dtors already fire at GC sweep,
FINALIZED_ADDRS-guarded) — forcing it now risks double-fire, so the
lease ships un-adopted (machinery + gates only).

## PART B — the export remainder: NOTHING was left to land

Re-verified the whole torch C-API demand against the fresh release
binary with the FULL nm dialect (T/D/S/B — the prior captures diffed
with T-only and UNDERCOUNTED data cells):

- libtorch_python 345 C-API names: **344 resolve; the sole missing
  symbol is `_Py_Dealloc` itself** (deliberately unexported, now the
  designed boundary above).
- The R11 capture's `remaining_total: 130` is STALE: 129 of those 130
  are already exported on main @23e1ea1 (S1-wrapper via R4+, the
  S2-buffer/capsule/structseq/weakref/dict-watcher slices, frameval,
  arena, era-manageddict R6, singletons/classifiers via t5-small).
- Chain re-measured 3/3: stop unchanged at `__Py_Dealloc` (the flat-
  namespace abort name; the C symbol is `_Py_Dealloc`).
- Machine-readable: `tests/t5-probe/torch_r12_remaining_after_small2.json`.

Rounds: R12 was the only round needed — with 1 design-gated symbol
missing, no further chain advance is possible via small exports;
rounds 2-3 were not spent (honest-stop: nothing landable).

## Verification (all first-hand)

1. `cargo test -p ap-ce -p ap-run`: **41 suites, 364 passed / 0 failed
   / 3 ignored** after helper bins pre-built release AND debug
   (`cargo build -p ap-cli --bins`, both profiles — the documented
   GOTCHA). `tier_seam_differential` hit the documented memory-pressure
   preflight refusal once (74k free pages); `purge` cleared it,
   standalone 3/3 green, then the full lane was clean end-to-end
   EXIT:0.
2. `ce_pydealloc_units` 6/6 (the phase-1 gates; RED-first finding: the
   first version shared one global counter across parallel tests —
   flaky by design; each gate now carries its own atomics).
3. Chain: 3× `antipythony /tmp/t5_torch2.py` → `symbol not found in
   flat namespace '__Py_Dealloc'` 3/3 (unchanged, by design).
4. nm: `_Py_Dealloc` count 0 on the release binary (deliberate);
   344/345 demand names resolve (programmatic full-dialect diff).

## Files (this leaf)

- `plans/antipythony/05-ecosystem-t2/DESIGN-PyDealloc.md` (new — PART A)
- `crates/ap-ce/src/state.rs` (the lease table + zero-crossing)
- `crates/ap-ce/tests/ce_pydealloc_units.rs` (new — 6 gates)
- `tests/t5-probe/torch_r12_remaining_after_small2.json` (new — the
  corrected capture)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-SMALL2.md` (this file)

## Next

- Phase 2 (own leaf): export `_Py_Dealloc` as the thin `ce_dealloc`
  wrapper — nm check + dual-compile dealloc-order differential vs
  CPython 3.14.7 (capsule dtor at DECREF-zero ordering), then the
  chain advances into libtorch_python for the first time (the entire
  demand set binds).
- Phase 1.5: the shared capsule fired-bit across the lease path and
  gcsupport bridge_del.
- The non-gating bulk (S1-wrapper quality audits, S2 tiers) is
  UNCHANGED in priority — the chain is now blocked ONLY on the phase-2
  gate cycle, not on open semantics.
