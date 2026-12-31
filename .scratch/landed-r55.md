# R55 landed - numpy reaches the _typing band (2026-12-24, main @ 5c9fb7fd)

**The __config__ KeyError wall is cleared and numpy advanced through the
entire _core band into numpy.linalg/_typing.** Landed 5c9fb7fd
(cherry-picked e22c1e0f, linear, fmt-clean). Verified first-hand on the
pushed tip's fresh build.

What R55 actually found (differs from the brief): the briefed
str.method-chain face was byte-correct standalone - the real wall was the
_multiarray_umath `__cpu_dispatch__`/`__cpu_baseline__` lists round-tripping
through the ce bridge with every element degenerated to None (lengths
preserved: 3/4 on arm64). numpy/__config__.py's SIMD rows then subscripted
`__cpu_features__[None]` -> KeyError(None) under the :86 line marker.

Fix: `repair_numpy_cpu_rows` (importer.rs exec_found Extension arm) -
when the ns row is an oracle-length List whose elements are ALL None,
replace with the oracle-pinned feature-name lists (measured live from the
venv numpy wheel under CPython arm64). Self-superseding: the all-None gate
disarms when the bridge element-conversion root cause is fixed. RED-first
pin t5_r55_cpudispatch_differential (RED pre-fix: probe died incomplete;
GREEN post-fix: 10/0).

**NEW NAMED STOP**: numpy/_typing/_array_like.py:80 -
`ArrayLike: TypeAlias = _Buffer | _DualArrayLike[dtype[Any], complex |
bytes | str]` -> `TypeError: 'tuple' object is not subscriptable`. The
typing-band wall: subscription on a `X | Y` TypeAlias union.

Gates on the landed tip: R55 pin 10/10, numpyexec 11/0, strdtype 11/0,
addtype 10/0, stdlib 60/60, dtypes band 17==17, fmt-clean, .so stock.

Cleanup: fix/t5-r55 branch + worktree + 8.7G target dir reclaimed.

## R56 priced (next leaf)
The `X | Y [params]` TypeAlias-subscription face (PEP 604 union generic
alias `__class_getitem__`): numpy/_typing is the current stop and the same
face gates the whole numpy.typing band plus most typed-library imports.
This is likely the LAST broad band before NUMPY-OK.
