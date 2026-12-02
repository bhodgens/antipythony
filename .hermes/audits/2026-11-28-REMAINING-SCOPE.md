# Remaining scope of work to project completion (2026-11-28; T5 chain section
# REFRESHED 2026-11-29 #2, record-derived)

Committed from this session's final audits. Order = dispatch order. Each item is
a leaf-sized unit unless noted.

## In flight (dispatched, reports pending)
- W-A: Class-X #2 (traceback frames/formatting), #4 (error-message umbrella),
  #38 (hashlib __name__) — leaf fix-classx-tb.
- W-B: Plan 10 S2 slice 2, capsule family (8 members, S2-core floor 15 -> 7) —
  leaf fix-plan10-caps.
- W-C: #57 torch `open()`-int-fd (the current T5 chain stop) — leaf
  fix-t5-openfd (worktree live at 50aaf65b).

## Queued next (dispatch as lanes free)
0. **RESTORE THE PARKED T5 EXPORT SURFACE TO MAIN (new top item).** The
   fixwave merge (74ad3955) landed via parked-WIP commits (755863d0/68bed27a)
   that swept ~9.5k lines of T5 work OUT of main's tree:
   exports_{t5r4,t5small,typelayout,pyfunc,alias,buffer,capsule,weakdict,
   dlopen}.rs, apx_shim.c, unicode_classify.rs, runtime_ctx.rs, capsule_ctx.rs,
   and all 20 tests/t5-probe capture JSONs. The parked commits carry the state
   verbatim (owner sessions cherry-pick/rebase per the commit message).
   Until restored, a fresh main binary re-measures ~159/320 covered. Every
   T5 number below describes the bands as LANDED (preserved in the park);
   fresh-binary re-verify after restore = NEEDS-FRESH-BUILD.
1. Plan 10 S2 slice 3: weakref (3) + dict-watchers (3) + misc (1) -> S2-core
   closes at 0; T5 pricing refresh against the new coverage.
   (DONE at the record level — S2-core closed 24 -> 0 and the pricing was
   refreshed twice on 2026-11-29; the restore in item 0 gates the physical
   re-verify.)
2. Plan 02 residual re-verifies (issue #19; re-verify each against CURRENT main
   first — premises age): 02.08 AOT vendored-stdlib embedding for linecache;
   Tier-1 OSR follow-ups (For-loop OSR, generator OSR, no-GIL registry,
   02.05f Cranelift-verify emit bug, adaptive traceback attribution).
3. T121 scaling-gate re-baseline ADOPTION — BLOCKED on user ruling (issue #19
   item 1: release >=1.0x vs debug 3x).
4. Memperf deferrals: L01 by_path compaction (quiescent-sweep design first),
   L11 cell-arena IMPLEMENTATION (design doc landed f5a37ef), M29 string-key
   residual, sha256/md5 backend class.
5. Issue #37: t10 threading 2 macos-only CI failures (threading.py line drift,
   T133 empty stdout). (RE-VERIFIED 2026-11-29: #37 is CLOSED on GitHub.)

## T5 chain state (torch/comfyui — REFRESHED 2026-11-29 #2; details +
   R-table in plans/antipythony/05-ecosystem-t2/NEXT-T5.md "PRICING
   RE-REFRESH 2026-11-29 #2")

- ALL C-LEVEL INIT WALLS CLEARED (record-evidenced, 3/3 deterministic each):
  torch/_C dlopen (all 345 demand names bind, incl. `_Py_Dealloc` after P2),
  every C++ static initializer (TypeLayoutCell posture), PyInit registration +
  call (wheel-shaped multi-phase), THP*_init class mints, pybind internals
  incl. PyType_Type tp_new + initialize_generic + initONNXBindings. The
  torch import chain COMPLETES rc=0 3/3 (NEXT-T5-REPRDEF).
- Symbol denominators: demand 345 (320 public + 25 private); the 161-symbol
  delta of the first refresh is FULLY COVERED on the export set per the
  record chain (SMALL2 nm-dialect correction: 129 of the "remaining 130"
  were already exported; P2 closed the sole real gap `_Py_Dealloc`).
  NEEDS-FRESH-BUILD for any nm re-measurement (and gated on item 0).
- Current stop: PYTHON-LEVEL — gh #57 (builtin `open()` rejects an int fd
  argument in torch's import chain); sibling leaf in flight. Behind it:
  gh #58 heap-type machinery (S2-class, filed), pybind call-time
  (self,args,kwargs) ABI still unproven, numpy S3 demand re-price pending,
  S2-buffer real exporter/consumer depth exercised only at run-stage.
- Successor queue (dependency order): S1 restore-parked-surface -> S2 #57 ->
  S3 #58 heap-type -> S4 pybind call ABI -> S5 buffer depth -> S6 numpy
  re-price -> S7 run-stage walls (unpriced until reached).

## Larger blocks (plan-gated, multi-leaf)
- Wave P — fast-path exit gate (issue #33): 18 walk-bound rows to >=1.0x CPython
  in bytecode mode + simple mean >=1.5x, then the bytecode-default flip. Levers
  filed: dict registry-insert floor, BoundMethod mint, homogeneous int-list
  sort/compare, str.join/split fast paths, json.loads bulk scan. Sibling session
  owns fp-* worktrees (join-fast/split-fuse/sort-fair) — coordinate before dispatch.
- Plan 10 S2/S4 remainder (pricing REFRESHED twice 2026-11-29; live state in
  the T5 chain section above + NEXT-T5.md): R1-R7 all DONE at the record level
  (R4/token-cells, R5/manageddict, R6/threadstate, R7/frame-eval, R8b
  startup-attach, R10 _datetime + conventions, PYFUNC layout blocks, REPRDEF
  foreign/heap-type/tp_new faces); R8 partial (byte-capture superseded by
  rc=0 completion; numpy re-price still open). Old walls Wall1/F1/F2/F3 all
  FIXED; comfyui stages 1-2 still green (record level; re-verify post-restore).
- Plan 05 deep surfaces: serialization round-trips, model_config deprecation
  walk, real pydantic_core extension face beyond the shim (complements the
  landed shim; T4 fastapi import env = starlette/anyio staging).
- Issue #31 remainder: >=3-limb decimal print (engine-level walker divergence;
  plan documented in NEXT-WASM-BIGINT.md — flat If(Empty)+LocalSet only).
- Issue #41: os.stat errno->OSError-subclass mapping (FileNotFoundError etc.)
  — open; will bite the T5 chain at run-stage file access.

## User decisions required (no dispatch possible)
- Issue #1: random module IN vs OUT of v1 (C-05 vs S-05-19 contradiction).
- Issue #19 item 1: T121 re-baseline adoption (release >=1.0x vs debug 3x).
- Issue #32: transpile backend (Nuitka-style) — whether in scope at all.
- Push authorization (everything this session is local; main at 74ad3955 —
  NOTE: that HEAD carries the parked-WIP deletions of item 0; the user may
  prefer to rule on restore-vs-revert before any push).

## Known documented envelope limitations (not defects; no fix scheduled)
- staged-source traceback degradation envelope (qualname tb shape, s016
  warning frame LINE) — the fixable subset is in W-A.
- genexp-body closure capture; comp attribute loop-target (for self.v in ...).
- validation store-kwargs posture (shim); ce-ns snapshot timing.
- 3-limb print is NOT an envelope item — it is issue #31's open remainder.
- T5 recorded divergences (R7 threadstate dialect: Get-while-detached,
  Acquire-on-attached, Next(NULL), tss_get-never-created) — all outside
  torch's import dialect; REPRDEF unminted-synthetic repr
  (`<foreign object at 0x…>`) — plausible-not-byte-exact.

## Exit criteria (from the master contracts)
- Plans 00/01: COMPLETE.
- Plan 02: 02.08 slice 48/48 + residuals dispositioned; post-gate divergences
  closed; T121 adopted; OSR follow-ups landed or priced-off.
- Plan 03: exit gate PASSED + HARDEN closed; wasm perf items (issue #31 print
  gap) closed or priced-off with user sign-off.
- Plan 04: leaves landed; musl matrix CI-gated; emit-wasm refusal diagnostics
  optional (documented envelope).
- Plan 05: T3-T5 verdicts GREEN or documented reach-blocker per tier (S2 GREEN
  landed; T4-W6 GREEN; T5 = C-init walls cleared, reach blocked at run-stage
  on #57/#58/pybind-call-ABI/numpy).
- Plan 10: S1 landed; S2-core at 0 (record level; physical re-verify gated on
  the item-0 restore); S2/S4 structural tiers priced or landed per T5 demand.
- All filed issues closed or explicitly priced-off with user sign-off.


## Plan-02 residual audit (2026-12-01, gate-grade probes on fresh binary)

10 of 13 named residuals FIXED at HEAD (Counter, ast.unparse, typing
repr/origin, enum mangle, pprint, argparse, warnings attribution,
For-loop OSR, 02.05f emit bug, 02.10 scheduler stages 2a-2c; optional
2d skipped). Still open:
- #183 lru_cache wrapper type not module-qualified (small)
- generator OSR: generators lower-rejected from JIT by design (open item in #19 sec 3)
- no-GIL OSR registry: still thread_local at jit_hook.rs:588 (open item in #19 sec 3)
- #184 AugAssign (+=) in loops lower-rejects to tree-walk (perf-only)
- 02.10 stage 2d: explicitly optional, skipped

