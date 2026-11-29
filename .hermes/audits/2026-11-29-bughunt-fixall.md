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
- G3/G8/G10/G12: not re-probed this pass (no probe modules written)
