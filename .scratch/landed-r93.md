# R93 landed - the GC self-deadlock named with 1761-sample proof; the try_lock twins fix kills the 33-min wedge (2026-12-28, main @ e3a5778e)

Landed e3a5778e (cherry-picked 12d8c0e4, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (unchanged).

## The round's headline: the wedge named with sampled-stack proof
`sample` shows 1761/1761 samples frozen in subscript_get ->
PyList::from_vec -> collect_gen -> edges_of -> is_unboxed ->
__ulock_wait: a non-reentrant std::Mutex SELF-WEDGE. subscript_get's
list-slice arm held the PyList items guard across from_vec ->
gc_register -> flush ladder -> collect_gen -> edges_of ->
l.is_unboxed() -> items.lock() on the SAME list, SAME thread -
violating edges_of's own documented try_lock invariant. Reproduced as a
90s deterministic mini-probe (vs R92's 33-min wedge cycles).

## THE FIX (two-sided, the R68 pattern)
(A) Collector: edges_of's List/Dict/Set arms, the Obj arm's inner
attrs/dunders walks, and seed_root_dict now use non-blocking twins
(new ap-obj APIs PyList::try_is_unboxed/try_items, PyDict::try_foreach,
PySet::try_foreach_ref); contention or poisoned guard sets
SCAN_CONTENDED and aborts the pass (the documented retry-at-next-
threshold contract). (B) Mutator: subscript_get's list-slice arm drops
the items guard in an explicit inner block before PyList::from_vec.

A/B: old binary wedges (watchdog kill, zero output); fixed binary
completes the same probe in 18.3s; the all-faces-ON probe now runs
past the wedge to the next named wall in 2.1s. Battery 108/0 across
all ten T5 suites; default posture bisect-proven against a clean
no-diff baseline; gates stay OFF (honesty rule).

## NEW named stop
All-faces-ON + 0xe + R92-mirror: past the GC wedge (2.1s vs 33 min),
now dies at the R92-era pc=0 cast blr on a SECOND declined impl
population - [impl+0x38]=_ubyte_rshift-inner (0xb8080),
[impl+0x40]=raw_array_assign_array+0x48 (0xd9914): a numpy-internal
ArrayMethod/ufunc-descr product whose slot layout the R92 FromSpec
gate declines 3x, leaving +0x60=0 -> NULL blr.

R94 priced: decode the ArrayMethod slot layout and extend the wire
gate. The iteration loop is now 2s/run instead of 33-min wedge cycles.
