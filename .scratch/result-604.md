## Gate result (2026-12-22, no-build lane on pushed tip 50aee682)

**Verdict: RED - 26-case corpus, oracle 26/26 OK, antipythony 23/26 (4 walls).**

TheGREEN news: all big-int ops, decimal 50-digit mul/div rounding (HALF_EVEN
vs HALF_UP), decimal ln/exp/sqrt to 50 digits, numbers-ABC
isinstance/registration/hierarchy, operator dispatch, copy/deepcopy, and
str<->int surfaces are byte-identical vs CPython 3.14.7.

**Walls (each with a minimal repro saved in .scratch/t9pynum/):**
1. `sys.set_int_max_str_digits(0)` rejected + wrong message text.
2. Pickle round-trip wrong value for ints > 2^64; PicklingError for Decimal.
3. `%f` / `%e` of Decimal zero out.
4. `%.17g` float formatting loses exact digits (math constants case).

Full report: .scratch/t9pynum/REPORT.md (both arms' bytes + repros).

**PIN QUESTION FOR OWNER**: the PyPI package `pynum` is version 0.0.1, a
13-line pure-Python factorial toy - almost certainly not the intended
target. If the intended target is mpmath (arbitrary-precision float
library) or bigfloat, say so and the corpus re-runs against it; the four
walls above are engine bugs regardless of which package gates.
