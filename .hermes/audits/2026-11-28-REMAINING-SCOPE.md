# Remaining scope of work to project completion (2026-11-28)

Committed from this session's final audits. Order = dispatch order. Each item is
a leaf-sized unit unless noted.

## In flight (dispatched, reports pending)
- W-A: Class-X #2 (traceback frames/formatting), #4 (error-message umbrella),
  #38 (hashlib __name__) — leaf fix-classx-tb.
- W-B: Plan 10 S2 slice 2, capsule family (8 members, S2-core floor 15 -> 7) —
  leaf fix-plan10-caps.

## Queued next (dispatch as lanes free)
1. Plan 10 S2 slice 3: weakref (3) + dict-watchers (3) + misc (1) -> S2-core
   closes at 0; T5 pricing refresh against the new coverage.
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
   T133 empty stdout).

## Larger blocks (plan-gated, multi-leaf)
- Wave P — fast-path exit gate (issue #33): 18 walk-bound rows to >=1.0x CPython
  in bytecode mode + simple mean >=1.5x, then the bytecode-default flip. Levers
  filed: dict registry-insert floor, BoundMethod mint, homogeneous int-list
  sort/compare, str.join/split fast paths, json.loads bulk scan. Sibling session
  owns fp-* worktrees (join-fast/split-fuse/sort-fair) — coordinate before dispatch.
- Plan 10 S2/S4 remainder (pricing REFRESHED 2026-11-29, commit 25a710a):
  R1 LANDED (timeit/getopt + exec-locals + %.*g fixes); R2 LANDED
  (native _ctypes/dlopen: ctypes_mod.rs, RTLD consts, CDLL face,
  platform.system Darwin, extension-suffix probe); R3-R4 LANDED
  (alias band 38 + S1-wrapper 81); R8 capture: 345-symbol demand
  (320 public + 25 private), 89 mangled C++ out-of-scope; R5-token/
  R7-threadstate/manageddict/eval-frame-hooks/arena/unicode-classify
  ALL LANDED. Static-init SEGV ROOT-CAUSED (class a: token-handle
  posture) and FIXED - the 15 torch-demand _Type exports are now
  416-byte CPython-ABI TypeLayoutCell statics (exports_typelayout.rs,
  lldb evidence in tests/t5-probe/lldb-evidence-r14/). Chain state:
  torch/_C dlopen + ALL static initializers COMPLETE, exits GRACEFULLY
  rc=0 with the PyInit-registration wall (issue #42: PyInit surface
  never invoked after dlopen + 13 still-token-cell _Type symbols). Leaf list R1-R9 with effort estimates in
  NEXT-T5.md: R1 stdlib sweep 2-4h, R2 _ctypes 6-12h, R3 alias band
  (38 members, impls exist) 2-4h, R4 S1-wrapper 85 ~20-25h, R5 S1-token
  47 ~4-6h, R6 manageddict/unstable 7 ~4-6h, R7 threadstate/tss 17
  ~8-12h, R8 frame-eval 5 ~6-10h, R9 byte-capture/numpy re-price 2-4h.
  Denominators on fresh e95174e build: demand 320, covered 159,
  delta 161, S2-core 0 COMPLETE. Old walls Wall1/F1/F2/F3 all FIXED
  (re-verified first-hand); comfyui stages 1-2 still green.
- Plan 05 deep surfaces: serialization round-trips, model_config deprecation
  walk, real pydantic_core extension face beyond the shim (complements the
  landed shim; T4 fastapi import env = starlette/anyio staging).
- Issue #31 remainder: >=3-limb decimal print (engine-level walker divergence;
  plan documented in NEXT-WASM-BIGINT.md — flat If(Empty)+LocalSet only).

## User decisions required (no dispatch possible)
- Issue #1: random module IN vs OUT of v1 (C-05 vs S-05-19 contradiction).
- Issue #19 item 1: T121 re-baseline adoption.
- Issue #32: transpile backend (Nuitka-style) — whether in scope at all.
- Push authorization (everything this session is local; main at 05cb140).

## Known documented envelope limitations (not defects; no fix scheduled)
- staged-source traceback degradation envelope (qualname tb shape, s016
  warning frame LINE) — the fixable subset is in W-A.
- genexp-body closure capture; comp attribute loop-target (for self.v in ...).
- validation store-kwargs posture (shim); ce-ns snapshot timing.
- 3-limb print is NOT an envelope item — it is issue #31's open remainder.

## Exit criteria (from the master contracts)
- Plans 00/01: COMPLETE.
- Plan 02: 02.08 slice 48/48 + residuals dispositioned; post-gate divergences
  closed; T121 adopted; OSR follow-ups landed or priced-off.
- Plan 03: exit gate PASSED + HARDEN closed; wasm perf items (issue #31 print
  gap) closed or priced-off with user sign-off.
- Plan 04: leaves landed; musl matrix CI-gated; emit-wasm refusal diagnostics
  optional (documented envelope).
- Plan 05: T3-T5 verdicts GREEN or documented reach-blocker per tier (S2 GREEN
  landed this session; T4-W6 GREEN; T5 gated on S2 remainder).
- Plan 10: S1 landed; S2-core at 0; S2/S4 structural tiers priced or landed
  per T5 demand.
- All filed issues closed or explicitly priced-off with user sign-off.
