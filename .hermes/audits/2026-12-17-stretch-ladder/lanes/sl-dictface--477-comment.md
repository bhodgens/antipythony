# gh #477 fix — t5mddict leg: M1 manageddict stable=0

**Verdict: FIXED — leg byte-exact vs pin, removed from `known_red_reason`,
now enforcing.**

## Root cause: LOST face (same merge-churn class as gh #471)
`PyObject_GenericGetDict` (crates/ap-ce/src/exports_pydantic.rs) at tip
minted a FRESH EMPTY `PyDict` on every call for non-dict Values
(`let d = PyDict::new(); new_ref(&Value::Dict(d))`). But the ORIGINAL
landing **1f796871** (T5 R6 manageddict band) already implemented the
CPython contract: attrs-store Gc<PyDict> behind a per-handle HOLDERS cache
(identity-stable across calls). The empty-dict face arrived in
**ed8564e1** (unsafe-soundness2 era merge churn) — a landed-then-lost
regression, exactly the pattern #462/#471 record; the triage's #468
attr_set_protocol suspect window is DISPROVEN (bisection: ed8564e1 is the
first commit carrying the "S1 returns an EMPTY dict handle" body).

## Fix
Value::Obj arm now routes the object's attrs store — the SAME Gc<PyDict>
the runtime getattr/setattr already answer from (the exports_t5small
manageddict model: managed dict IS the attrs store) — through a
per-handle dict-handle cache (handles are never freed → stable key, the
`_PyObject_GetDictPtr` HOLDERS precedent). Identity holds across calls;
Clear/Visit/Set managed-dict ops (which share that store) keep working
unchanged — M2/M2b/M3 rows already passed and still do.
Value::Dict keeps the direct answer; the non-object fallback keeps its
recorded posture.

## A/B + gates
- RED baseline: `M1 stable=0` (.scratch/dictface-red-baseline.log)
- GREEN: `CE_S1_LEGS=t5mddict` → PASS; full battery `28 passed, 0 failed`
- t5mddict_units (cargo twin gate): 6/6 ok, no-regression
