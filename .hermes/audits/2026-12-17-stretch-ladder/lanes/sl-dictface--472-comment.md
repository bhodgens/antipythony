# gh #472 fix — containers leg: uncleared-error leak + R1 refcount row

**Verdict: FIXED — leg byte-exact vs pin, removed from `known_red_reason`
(scripts/ce-s1-battery.sh), now one of the enforcing blocking legs.**

## #455 interaction check (asked FIRST)
Re-ran the leg on the post-#455 tip (05f9b0d7) before touching anything:
the leak still presents identically to the triage evidence — one
`dict_contains(list)` row answers
`SystemError <built-in function dict_contains> returned a result with an
exception set` and R1 reads `[1, 0, 0, 0]`. #455 changed the SystemError's
*cause carriage* (`err_take_full` now parks the exception instance on the
wrapper's `__cause__`), not the trigger. The trigger is the gh#462-era
`_Py_CheckFunctionResult` seam in ap-run/src/ce_bridge.rs
(`handle_to_result`): an error indicator left set when the C fn returns a
NON-NULL value is wrapped into SystemError.

## Root cause 1 (SystemError row)
`PyDict_Contains` (crates/ap-ce/src/exports_containers.rs, `contains_answer`)
returned **0 (MISS) with a TypeError already raised** by `dict_key_hash`
for unhashable keys. CPython's PyDict_Contains *raises* for unhashable keys
(rc -1 + error set). The prior unhashable probe left the indicator set
under the "return 0 success-shaped" lie, and the NEXT call boundary saw
"returned a result with an exception set" → SystemError.
**Fix:** the unhashable-key arm now returns -1 (the TypeError dict_key_hash
raised is surfaced by the boundary as the real exception — the pin's
`ERR TypeError cannot use 'list' as a dict key (unhashable type: 'list')`
row). The t5-scalar R19/R20 numpy MISS(0) posture is KEPT untouched for the
null/non-dict-receiver and unconsummated-handle arms (numpy's dedupe keys
are live dtype objects; it never passes unhashable keys), with a comment
recording the scoping. All 7 unhashable rows + the cascade row now match.

## Root cause 2 (R1 [1,0,0,1] → [1,0,0,0])
rc_probe's 4th row is the `PyList_GetItemRef` +1 new-reference delta. The
item is a `PyUnicode_FromStringAndSize` mint = a layout-backed **str
block**; `ce_newref` → `bump_refcnt` no-ops on block faces (the pybind
immortal-encoding posture), silently swallowing the observable +1.
**Fix:** `PyList_GetItemRef` routes its new-ref bump through a local
`ce_newref_refcnt_observable`: for str blocks it bumps the block's own
refcnt word 0 (the field Py_REFCNT/`Py_Refcnt` reads; never drives
reclamation — the tracing GC owns lifetime), everything else keeps
`ce_newref`. R1 reads [1, 0, 0, 1].

## Files
- crates/ap-ce/src/exports_containers.rs (2 seams + docs)
- scripts/ce-s1-battery.sh (row removed)

## A/B evidence
- RED baseline: .scratch/dictface-red-baseline.log (2 diffs above, pre-fix)
- GREEN: `CE_S1_LEGS=containers scripts/ce-s1-battery.sh <debug-bin>` →
  `PASS containers`; CPython twin unchanged (pin byte-exact vs live oracle
  per triage — pin kept, corpus only grows).
