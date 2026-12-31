# gh #465 leg: g6_dynexc — class-roundtrip identity regressed on BOTH shapes

## Classification
LIVE-BUG vs our OWN committed antipythony pin (`expected/g6_dynexc_antipythony_
stdout.txt`, 4e44…4e4e43ea, 2026-11-29): pin records BOTH `B roundtrip is cls
True` and `A roundtrip is cls True`; live tip answers False on both rows.
The oracle pin (cpython314 twin, .scratch/465/cpyrun/oracle_g6_dynexc.txt)
matches the committed oracle pin byte-exact.

## Evidence
- ce04-lifecycle-probes.md "Deliberate divergences" item 5 records the A
  (name-collision) shape as an OPEN state.rs patch (`is_spec_type` arm),
  which landed as the `is_exception_class` arm (state.rs ~2905, still only
  added by 4e4e43ea per -S search). The committed pin (True/True) postdates
  that fix; live now FAILS the non-colliding shape B too — that arm only
  passes when from_value's exception-class guard holds, and heaptype
  identity work (gh#93 d9b2a560, eager spec-block registration) routes
  exception-derived spec classes through the block answer again.
- NOT stale-pin: the antipythony pin's rows were re-provable at the commit
  whose message names cluster 04; nothing since claims g6.

## Seam for the fixer
crates/ap-ce/src/state.rs from_value UserClass arm (~2905): the
is_exception_class guard reads class_ref MRO for BaseException; exception
classes minted through the post-gh93 heaptype bridge answer the SPEC block
before the guard runs (the `Some(idx) if !is_exception_class` match is
bypassed when the class WAS registered as spec type by name). Repro:
g6_dynexc_driver.py shape B, or any `PyErr_NewException("othermod.Dyn",...)`
round-tripped back through the C face.

Pins stay. Table reason -> LIVE-BUG pointer.
