# T9 PyNum: numeric-array band (new stretch tier, owner ruling 2026-12-21)

Parent: #20. New stretch-ladder target. PyNum (pure-Python arbitrary
precision numerics library) is the pure-Python numeric gate that slots
ahead of Django and complements the numpy chain (Plan 05 / T5): it
exercises decimal, math, cmath, operator overloading depth
(__add__/__radd__/__pow__ dispatch), numbers ABC hierarchy, and heavy
int/str conversion surfaces - all pure-Python, so the gate tests the
interpreter and stdlib rather than the C-API shim band.

Owner said "PyNum"; pin confirmation needed at dispatch (candidates:
pynum on PyPI, or the owner may mean SymPy-adjacent numeric stacks -
verify the exact package + version before staging).

## Gate definition (GREEN)

GREEN = a fixed arithmetic/precision corpus (big-int ops, precision-
rounded division, transcendental functions to N digits, number-theory
routines) computes byte-identical results vs CPython 3.14, gated in CI:

1. Corpus of 20-50 fixed computations with string-formatted outputs
   (exact decimal strings - byte-comparable).
2. Both arms byte-compared: stdout + rc.
3. Includes ABC dispatch checks (`isinstance(x, numbers.Number)`,
   registered virtual subclasses), copy/deepcopy of numeric objects,
   pickling round-trip.

## Known walls to survey first

- decimal module C-accelerated `_decimal` face (pure-Python `_pydecimal`
  fallback may diverge in repr edges - pin which arm each side loads)
- int<->str conversion limits (sys.set_int_max_str_digits)
- numbers ABC registration machinery
- math/cmath constant precision formatting

## Exit criterion

pytest differential suite green in CI on two consecutive main runs.
