# Bughunt fix-all wave — 2026-11-29 (4 subagent fixers, merged to fixwave-unsafe-soundness)

All 11 remaining open bughunt issues from the 2026-11-26/27 audits
(.hermes/audits/2026-11-28-open11-reprobe.md) dispatched to 4 parallel
fixer subagents; every fix RED-probe-first, byte-exact vs CPython 3.14.7.

## Fix ledger (all merged to fixwave-unsafe-soundness)

| ID | Fix | Commits |
|---|---|---|
| A2 | rjust/ljust/center/zfill/str-mul try_reserve -> MemoryError (was rc-134 abort); center pad-parity side-fix (unicode_pad rule) | 477f34b |
| A11 | slice.indices ports _PySlice_GetLongIndices exactly; 16 shapes byte-exact | 32824d9 |
| G9 | 21 apx_PyExc_* accessors -> cached immortal singletons (identity==1) | 251991a |
| B2/F1 | WTF-8 byte-cursor walkers (json dumps escape, format-spec errors, strict-utf8 stdout UnicodeEncodeError per-argument) — no char panic | 1c40310 |
| C1 | weakref flips dead on refcount-death: sc==1 registry liveness + serial-stamped tokens (address reuse cannot revive); false-alives 47->0 both ways | 973c56c |
| I5 | json.decoder/encoder/scanner = real module-kind submodules; dotted __import__ returns top package | fade5a9 (on fix-bh-I5-G7-G1, merged e802cf6) |
| G1 | C-API attr reads route through interpreter attr walk + VectorcallMethod forwards tail args array (not a tuple handle) | 52e2e61 + 18127c6 + pin 5f27f0e |
| wasm D9 | constant floats render CPython-exact reprs (compile-time repr port + emit-time float const-fold); dynamic float repr fails LOUD rc=1 (recorded 03.02c gap) | d3cab46 (merged 33173e9) |
| wasm D10/D2 | real root cause fixed: SEG0_BASE literal-corruption bug (every >i64::MAX literal was garbage); big-operand binops through exact limb drivers with Python-% fold; unimplemented big shapes fail loud; 2 pre-existing limb-core bugs fixed en route | 0332535 (merged 33173e9) |

## Closed without a code change

- **G7**: the audit's premise was WRONG. Probed live CPython 3.14.7 with
  the same extension shape: it KEEPS the error flag set after a non-NULL
  return (only PyErr_Clear drops it). Ours already matched byte-for-byte.
  The proposed err_clear-on-non-NULL would have DIVERGED. Pinned the
  probed contract instead (b98761b).
- **E1** (JIT match_region): not reproducible — original probe shape never
  preserved. Left open pending the original probe.

## Merge conflicts (resolved, both verified against CPython)

- center() formula: fix-bh-B2F1-C1 proposed plain total/2 and REVERTED the
  A2 sibling's formula claiming it wrong. Probed: HEAD's
  `left = total/2 + (total & width & 1)` matches CPython for
  'ab'.center(5)='  ab ' / 'a'.center(4)=' a  ' / 'ab'.center(6)='  ab  '.
  KEPT HEAD's formula. (Lesson: the child's "probed" claim was stale-binary.)
- B2F1 pin tests vs wasm branch (branched before them): kept both/HEAD.

## En-route hazard (recurring)

The final probe battery FAILED with the B2 panic after the merges — the
binary was 30 min stale vs the merge commits. Rebuild cleared it (7/7
PASS). Same class as the AGENTS.md stale-target-dir GOTCHA: after ANY
merge, rebuild before probing.

## Gates (merged tree @ post-fixup commit)

- bughunt_builtinsfix 16/0, interpfix 8/0, gcfix 5/1ign, gcfix_slice 5/0
- method_surface 34/0, gc_differential 2/0, ap-gc all green, ap-ce all
  green (incl. 3 new G-pins), ap-codegen-wasm all green, build_ext_gate 6/0
  (incl. G1 dual-compile byte-exact row)
- ap-conform stdlib slice 50/50 (impl face)
- Final probe battery: 7/7 PASS (A2/A11/B2/C1/I5/center-parity/A10-guard)
- unsafe --clippy ratchet: 0 undocumented (baseline 0) — one SAFETY
  comment added post-merge for the G1 tail-forward block

## Remaining honest gaps (documented, not bugs)

- wasm dynamic-float repr: loud rc=1 (03.02c gap)
- wasm 3+-limb PRINT truncation (compute exact): issue #31, priced separately
- E1: needs original probe
- G3/G8/G10/G12: dispositioned in Wave 2 (see the addendum below)

## ADDENDUM 2026-11-29 (Wave 2): G3/G8/G10/G12 dispositioned

Branch fix-bh-G3G8G10G12 (isolated worktree ~/git/anticoagulant-bhG, off
e9b957b), merged as 361545db. All four now have definite dispositions:

- **G3 FIXED** (108ca0ca): the CeInstance conversion arm called
  `take_runtime_value` (TAKE) — the FIRST conversion consumed the map
  entry, so the second found nothing -> SystemError "PyObject_GetAttr:
  NULL object", exactly the audit symptom. Fix: peek (`get_runtime_value`)
  + Arc-clone identity. Probe g3conv dual-compiled: was 'CONV-FAIL', now
  STDOUT-MATCH vs CPython.
- **G8 FIXED + UNSAFE REMOVED** (a3247fd3): the audit was right — the
  frame-buffer fill did `*out.rows.add(i) = r` into uninitialized memory,
  running String drop glue on garbage (reproduced: abort rc=134). Fix
  DELETED the raw-pointer FrameBuf seam; new safe `fill_frame_buf` appends
  via `Vec::extend` (no drop of spare capacity). Repro in /tmp/bhG/.
- **G10 FIXED** (5015ed85): CPython's type_call honors the tp_new return;
  the bridge's is_new arm discarded it and allocated fresh. Now a non-class
  return (Py_None / substituted / cached) becomes the call result; the S1
  `return cls` convention is unchanged. Probe g10new STDOUT-MATCH.
- **G12 FIXED (re-attach leak) + ACCEPTED-DIVERGENCE (at-GC free)**
  (3bcb597b): re-attach leaked the previous malloc block (plain
  HashMap::insert dropped only a usize). Fix: free the stale block under
  the SLOTS lock before replacement + payload_take releases the value_map
  entry. At-GC free (tp_dealloc -> payload_take) is NOT wired — a GC cycle
  collector does not know the registry; measured ~563 B/instance
  (~= tp_basicsize), bounded, documented S1 follow-up.

Gates: ap-ce 16/14/15 all green (incl. new G3/G8/G12 pins), build_ext_gate
8/8 (2 new dual-compile rows), regression probes vs the base binary
byte-identical, final battery 7/7, clippy ratchet 0.

## ADDENDUM 2026-11-29 (Wave 3): carried-ledger items dispositioned

- **generators.rs fiber-stack MemoryError — CLOSED (already fixed)**: the
  `.expect("generator fiber stack")` no longer exists. Both generator-fiber
  construction sites (`generators.rs:952` and `:1076`) now
  `PooledStack::new(...).map_err(make_fiber_alloc_error)?` → Flow::Raise
  (MemoryError) with the errno in the message (the RESID-fiber memperf-M1
  fix, unit-tested directly). The scheduler twin (`scheduler.rs:613`)
  handles the Err with a loud [SCHED] log + registry-protocol completion.
  Two remaining `.unwrap()`s (`generators.rs:895/905`) are on
  alignment-constant StackPointers — infallible by construction, not
  allocation. No user-triggerable panic path remains.
- **E1 — filed as issue #53**: not reproducible on this branch (three
  bare-except shapes byte-exact vs CPython 3.14.7). Root cause + fix live on
  the sibling branch `plan/bh-e1` (commit `2a77d538`: drop the vestigial
  `ctx.match_region` check in `h_match_exc` — nothing ever wrote it, so every
  bare `except:` under JIT rejected). #53 tracks integrating that fix onto
  the landing branch.
- **tier_seam_differential — RESOLVED (re-run GREEN)**: the preflight refuses
  below 2 GB free pages; a sibling heavy cargo lane dropped the host to
  ~0.48 GB during the wave. Re-run at the end of the wave (2.95 GB free):
  **3 passed / 0 failed**. Not a code defect — environment-gated only.
- **wasm dynamic-float repr (gh #43) + 3+-limb print (gh #31 tail)**:
  dispatched to a fixer subagent (branch fix-bh-wasm2, isolated worktree).

## ADDENDUM 2 2026-11-29 (Wave 3): the two wasm-backend residuals CLOSED

Branch fix-bh-wasm2 (worktree ~/git/anticoagulant-w2, off 5e3d1dab). Both
"Remaining honest gaps" wasm entries are now FIXED and gated.

- **wasm D9 dynamic-float repr** (72f3e4ea): a float
  computed at RUNTIME no longer fail-closes. Approach (b) — a new host
  import `aprt.float_repr(f64, i32)->i32` writes the CPython-exact repr
  bytes into linear memory; py_str's float arm reads them back into a $str.
  The host reuses ap-codegen-wasm's float_repr::py_float_repr, so the
  dynamic repr is byte-identical to the constant path. Because a function
  import precedes every defined function, all emitter_state FN_* consts
  were bumped +1 (FN_RT_INIT 3->4, FN_FIRST_USER 89->90). NOTE: this
  amends the checks.rs §4 "no host imports for repr" decision — recorded as
  the one sanctioned repr host-call (the runtime f64 shortest-roundtrip
  cannot be reproduced in wasm bytecode without a Ryu/Grisu port).
- **wasm #31 3+-limb PRINT** (8d98a7b8): FN_BIG_DECSTR (which existed but was never
  wired, and carried two latent bugs — a never-written i32 local for the
  limb count, and a 1e9-vs-10 constant in the 9-digit chunk loop) was
  rewritten as a one-digit-per-pass renderer; int_to_str's bigint branch
  delegates to it. 2**64 now prints 18446744073709551616.

New corpus families/cases (only grow): float_wasm FLT01 (runtime-float
repr battery) + int_wasm INT02/INT05/INT06/INT09/INT10/INT11/INT12, all
pinned against CPython 3.14.7. Still fail-closed (documented, unchanged):
`//` FLOORDIV/DIV and bitwise/shift with a >i64 operand.

Probe record (antipythony host): hello byte-exact; a 28-case bigint battery
26/28 byte-exact (the 2 fails are the `//`-with-big fail-closed gap, not
printing); a 17-line runtime-float battery byte-exact incl.
0.30000000000000004, 0.7999999999999999, 1e20, 1e16, 1e-5, -0.0, inf, nan.
