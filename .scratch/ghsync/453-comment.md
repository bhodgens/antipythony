# Disposition: STALE-VS-DEAD answer = BOTH halves confirmed, plus a third finding (real product divergence)

Triage leaf sl-triage, tree sl/triage-453-461 @ af1e972d, debug build (fresh
`cargo build -p ap-cli`, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-triage).

## 1. The g10 leg is NOT dead-quiet — it is MANUAL-ONLY (wiring gap confirmed)

`tests/ce-s1/g10_tp_new.c` + `g10_tp_new_driver.py` are executed only by the
documented manual recipe (tests/ce-s1/ce04-lifecycle-probes.md "Build / run").
grep over .github/workflows/*.yml: ZERO references to `ce-s1`,
`g10_tp_new`, or any *_driver.py. CI never runs this leg.

The CI-RUNNING sibling gate is `crates/ap-cli/tests/build_ext_gate.rs::
build_ext_tp_new_return_honored_byte_exact_vs_cpython` — it passes (ran it
first-hand this session: 1 passed / 0 failed), but it exercises a DIFFERENT
source, `tests/ce-examples/g10new.c`, which covers only the Py_None and
substitute-arg shapes. It does NOT cover g10_tp_new.c's cached-instance
identity shape (variant B) — which is exactly the row that diverges. So the
sibling gate gives false comfort for this finding.

## 2. The antipythony-arm divergence is a REAL product divergence, not a stale expected file

Ran the leg on tip (rc=0):

    A is None: True | type: NoneType | inits: 0     <- MATCHES expected
    B identity: False | type: object | inits: 0      <- diverges (expected: B identity: True | type: B | inits: 2)

Re-verified A/B first-hand this session:
- CPython 3.14.7 arm recompiled fresh from the SAME source: byte-exact vs
  `expected/g10_tp_new_cpython314_stdout.txt` (diff clean).
- `expected/g10_tp_new_antipythony_stdout.txt` is byte-IDENTICAL to the
  cpython314 file (diff rc=0) — i.e. the antipythony pin claims the same
  GREEN text the leaf 04 commit message recorded ("GREEN == CPython
  3.14.7, byte-identical (diff clean)" at 4e4e43ea).

So the expected file is NOT stale: it recorded a state that held when the
pin landed (4e4e43ea, both files in that one commit). The current
antipythony arm REGRESSED since then — variant B (tp_new returning a
CACHED instance of the same type) now loses identity, reports `type:
object`, and tp_init never runs (inits: 0 vs CPython 2). Variant A (the
Py_None shape) still works. The regression window spans 4e4e43ea..tip;
prime suspects are the FromSpec bridge/slots churn (gh #444 multiphase
9a66bce9, the mint-registry/identity reworks cda94c86/ba2a6338) — the
`type: object` text also suggests a from_value/name-refinement face change
(crates/ap-ce/src/state.rs:3443 answers "object" pre-bridge-refinement).

## 3. Recommended disposition (per byte-divergence rule A-3)

- DO NOT regenerate the expected file — that would pin a real behavioral
  divergence against a CPython arm that still matches. This is a product
  bug: file-not-fix behavior regression (new issue draft in
  .scratch/triage/453-issue-draft-g10-tpnew-cached-instance.md).
- Wiring gap: adding the ce-s1 g10 leg to CI as-is would go RED (it pins
  antipythony-vs-CPython and they differ) — so the wiring fix is BLOCKED on
  the behavior issue. Cheapest mechanical alternative once the behavior
  lands: extend tests/ce-examples/g10new.c with the cached-instance shape
  (the CI sibling is self-differential, live-vs-live — it would then catch
  the regression mechanically). Drafted as the same issue's second checkbox.
- Close-this-issue note: the issue's "fix one row" = classification, done
  here: NOT stale, gate NOT wired into CI, divergence is REAL and
  pre-existing (A/B-proven again at tip). Recommend closing #453 with this
  comment + filing the behavior issue.
