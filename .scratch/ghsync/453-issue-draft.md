# [draft issue, from sl-triage / gh #453 disposition] tp_new cached-instance return loses identity + type name ("B identity: False | type: object"); FromSpec type-name refinement regressed

Found disposing gh #453 (leaf sl-triage, tree sl/triage-453-461 @ af1e972d).

## Symptom (tests/ce-s1/g10_tp_new leg, manual recipe in
tests/ce-s1/ce04-lifecycle-probes.md)

antipythony tip arm (rc=0):

    A is None: True | type: NoneType | inits: 0     (matches pin)
    B identity: False | type: object | inits: 0     (pin: B identity: True | type: B | inits: 2)

CPython 3.14.7 arm (recompiled fresh from the same g10_tp_new.c this
session): byte-exact vs expected/g10_tp_new_cpython314_stdout.txt. The
expected/g10_tp_new_antipythony_stdout.txt pin is byte-identical to the
CPython pin — the leaf 04 fix (4e4e43ea) genuinely passed both rows then;
this is a REGRESSION since, not a stale pin.

Variant B = tp_new returns a PyType_GenericAlloc'd cached instance of the
same type; CPython honors it (identity across calls, tp_init runs on it).
antipythony now mints/answers a fresh object whose type name resolves to
"object", and tp_init never fires (inits 0 vs 2).

## Related same-family face
The weakdict differential's W4 row (gh #461 disposition) shows the SAME
signature: a ce-minted `_weakref_token` instance answers
`type(x).__name__ == "object"` (repr is correct: `<_weakref_token object
at 0x...>`). Suspect shared root: the "object" default at
crates/ap-ce/src/state.rs:3443-3444 whose "refined via spec name at
bridge" refinement no longer applies for these shapes. Likely window:
gh #444 multiphase (9a66bce9) / mint-registry + identity reworks
(cda94c86, ba2a6338) churn, 4e4e43ea..tip.

## CI blind spot
- The ce-s1 g10 leg is manual-only: zero .github/workflows references to
  ce-s1/*_driver.py (grep-verified). Wiring it as-is would go RED because
  of this bug.
- The CI sibling build_ext_gate.rs::build_ext_tp_new_return_honored_
  byte_exact_vs_cpython PASSES but tests tests/ce-examples/g10new.c only
  (Py_None + substitute-arg shapes) — NOT the cached-instance identity
  shape. Extend g10new.c with the B variant (it is a live dual differential,
  so it would have caught this mechanically) once behavior lands.

## Definition of done
1. g10_tp_new antipythony arm byte-exact vs expected (both rows).
2. W4/`type(x).__name__` face: ce-minted token + FromSpec instances report
   their real type names (weakdict pin rows 1-3 close with it, see #461 draft).
3. g10new.c extended with the cached-instance arm; gate green in CI.
