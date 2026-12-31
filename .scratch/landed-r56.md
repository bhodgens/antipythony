# R56 landed - numpy reaches the linalg C-extension bootstrap (2026-12-24, main @ c65f47d9)

**The PEP 604 union-subscription wall is cleared.** Landed c65f47d9
(cherry-picked bfc7b37c from fix/t5-r56, linear, fmt-clean). Verified
first-hand on the pushed tip's fresh build.

Root cause: numpy's `_DualArrayLike` (a PEP 604 union of TypeVar-bearing
aliases) is the Opaque `__union__` marker on our engine; its 2-arg
subscription had no dispatch arm and fell into subscript_get's structseq
catch-all, which subscripted the arms tuple ->
`'tuple' object is not subscriptable`.

Fix (methods.rs subscript_get, ahead of the catch-all): a CPython-faithful
union-subscription arm - distinct-TypeVar identity binding (recursing into
alias __args__), arity/rejection messages byte-exact vs 3.14.7, recursive
alias substitution with a shared cursor, products re-canonicalized through
make_union_pub. No new marker kinds, no TypeRef synthesis.

**NEW NAMED STOP**: numpy/linalg/_linalg.py:81 -
`from numpy.linalg import _umath_linalg` -> `ImportError: numpy._core.
multiarray failed to import`. The C-extension bootstrap band: numpy's
compiled `_umath_linalg` (a dlopen'd .so) fails its
PyArray_API-multiarray import check. This is the Plan 10 C-extension
bootstrap face (gh #444's PyInit/multi-phase-init territory), not a
Python-level band.

Gates on the landed tip: r56 pin 12/12, r50 11/11, r53 11/11, r55 10/10,
numpyexec 11/0, npband 10/0, stdlib 60/60, dtypes 11==11, .so stock
(19/19 RECORD hashes), zero signal exits.

Cleanup: fix/t5-r56 branch + worktree + target dir reclaimed.

## R57 priced (next leaf)
The `_umath_linalg` C-extension bootstrap: dlopen of numpy's compiled
multi-phase-init extension module and its numpy._core.multiarray API-table
import check. PRICED CONTEXT ALREADY EXISTS: gh #444 (PyInit/multi-phase
init registration for dlopen'd extensions - CLOSED, the PEP 489 face
landed), the R46 ufunc-token faces, and the t5_release_chain_smoke probe.
The question R57 answers: why does the API-table import check fail (which
symbol/capsule is missing from our numpy._core.multiarray face) and can the
bootstrap be satisfied with the existing ce-shim posture or does it need
real multiarray .so loading.
