# T5 R132 report — the npy_alloc_cache seam census + the prod-via-explicit-initial pivot (fix/t5-r132)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r132 from origin/main @ 394b987cd (fetched first, tip verified = R131 landed tip).
- Branch fix/t5-r132; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r132 (fresh; /Volumes/tmp 51G free at start).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) — absolute, answers taken first-hand this round:
  MULREDUCE 24.0, PROD 24.0, SUM 10.0, MIN 1.0, MAX 4.0, DOT 11.0, KEEPDIMS [10.] (1,),
  PRODINIT1 24.0, PRODINIT5 10.0.
- Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3). Fence: every product run fenced; APX_CE_* scrubbed
  by construction in runprobe.sh (all known face vars emptied, only requested faces armed).
- HONESTY RULE in force: no gate flip without >=10 consecutive clean fenced stock-env probes with
  prod+sum+dot+mean ALL oracle-exact.

## WORK LOG (appended as the round progresses)

### POSTURE NOTE (the probe runner, named exactly)

The R126-pattern runner sets the face vars to the EMPTY STRING before execv — an empty value makes
`std::env::var_os(..).is_some()` true, i.e. ARMED (the R126-R131 "probe posture": SUM 10.0/min/max/
mean/dot oracle-exact only in this posture). A truly UNSET-vars run (stock-absent) answers
MULREDUCE `NameError: numpy.ufunc.reduce is not defined` and list-input `np.array` mints shape (0,).
Both postures recorded below, labeled. The acceptance probe for any flip must be the
STOCK-ENV posture (zero APX_CE_*), per the honesty rule — the armed-posture numbers are the
A/B probes, not flip evidence.

### BASE A/B (posture: R126-pattern armed; tuple-input probe)

| op | product | oracle |
|---|---|---|
| MULREDUCE multiply.reduce(x) | 0.0 | 24.0 |
| PROD x.prod() | 0.0 | 24.0 |
| SUM x.sum() | 10.0 | 10.0 EXACT |
| MIN x.min() | 1.0 | 1.0 EXACT |
| MAX x.max() | 4.0 | 4.0 EXACT |
| MEAN x.mean() | 2.5 | 2.5 EXACT |
| DOT a.dot(b) [1,2]·[3,4] | 11.0 | 11.0 EXACT |
| KEEPDIMS x.sum(keepdims=True) | answers a FLOAT (kd.shape → AttributeError) | [10.] shape (1,) |

The keepdims wall CENSUS-BYTES (c): with the default posture the keepdims call answers the 0-d
SCALAR float 10.0, not a shape-(1,) ndarray — `.shape` on the answer raises AttributeError. This is
census (c)'s answer: the face answering .shape for the keepdims product never sees a shape because
the ANSWER ITSELF is decoded to a Python float at our return seam (the tiny-alloc 0-d decode), so
the keepdims flag's ndarray-wrapping step (shape (1,)) is dropped upstream of .shape.

### Census (1) — the npy_alloc_cache seam, named with bytes (first-hand disassembly, numpy 2.4.3 stock .so)


`nm` the stock numpy `_multiarray_umath.cpython-314-darwin.so` (sha256 700142acddf37729…, re-verified first-hand):
all `PyDataMem_*` and `npy_alloc_cache*` symbols are LOCAL (`t`/`s`) — **no PyDataMem symbol is exported
or undefined**; the .so's undefined-memory band is only `PyMem_Raw*`, `PyMem_Malloc/Calloc/Free/Realloc`,
`PyObject_Malloc/Realloc`, plus `malloc` and `PyTraceMalloc_Track/Untrack`.

Disassembly (objdump, first-hand addresses):

- `_npy_alloc_cache` @0xd1740: reads the cache slot (a MergedGlobals array indexed by size/64),
  `ldr x9,[x8]` → count; if count != 0: decrement, `ldr x19,[x8, x9, lsl #3]` → the RECYCLED POINTER,
  and `ret` — **the fast path returns a cached block with ZERO calls**. Slow path: `bl 0x288420` and
  TraceMalloc bookkeeping `bl 0x28791c`.
- STUB RESOLUTION (otool -Iv): `0x288420 = malloc`, `0x28791c = _PyTraceMalloc_Track`.
  So `_npy_alloc_cache` slow path = plain `malloc(size)` + tracemalloc track — NOT PyMem.
- `_PyDataMem_NEW` @0xd17cc: `bl 0x288420` (= malloc) immediately + tracemalloc track. Same shape.

**THE CENSUS VERDICT (seam 1, CLOSED NO-SEAM):** numpy's array-data allocation path is
`npy_alloc_cache` → (cache hit: pointer pop, zero calls) or (miss: plain libc `malloc`) → and the
free side recycles into the cache with a tracemalloc untrack. The **only** crossings into
interpreter-visible allocator territory are the tracemalloc track/untrack (`_PyTraceMalloc_Track`) —
neither malloc nor PyMem_Raw* routes through OUR exports (our bridge serves PyMem-family faces, but
numpy's data alloc calls libc malloc DIRECTLY, bypassing PyMem; the PyMem_* symbols numpy imports are
used elsewhere, not by the data path). There is NO export we serve between numpy and the recycled
block: `PyDataMem_UserNEW/DEL` are local symbols, never dynamic. A face cannot intercept, mirror, or
observe this allocation. **The R130/R131 no-seam statement is upgraded to symbol level: the seam does
not exist at any export we serve.** A fix at this wall would require interposing libc malloc
process-wide (out of scope, DNR-21).

### THE COMPUTE-FLIP ATTEMPT + THE HONEST VERDICT (first-hand, this round)

The flip was IMPLEMENTED and MEASURED first-hand (all 5 gates converted to the R124 chain-gate
contract, absent => ON, "=0" opts out; rebuilt; the =1/=0/ABSENT triple verified):

- FLIPPED STOCK (zero APX_CE_*): the explicit-initial route works — `mul.reduce(initial=1)=24.0`,
  EMPTYPROD=1.0, sum/min/max/mean/dot exact, `np.add.reduce(x, keepdims=True)` shape (1,) exact —
  WHEN the decode faces ride (R111_FLOATBLOCK + R121_SCALARDECODE + R120_NOVAL must all flip too;
  the minimal exact set = R120_UFUNCCALL + R131_KWPASS + R111_FLOATBLOCK + R121_SCALARDECODE +
  R120_NOVAL).
- WITHOUT R121_SCALARDECODE the answers cross as `<foreign object at 0x…>` reprs — not
  oracle-readable.
- WITH R121_SCALARDECODE in the default posture the STREAK FAILS: 30-run stock measurement =
  23 exact, 1 foreign-object decode flake, ~6 non-clean (3+ FENCE-KILL rc=139, 2 empty-output
  runs) — **the R131 do-not-co-arm hazard (KWPASS x SCALARDECODE) reproduces at DEFAULT**: the
  same posture with SCALARDECODE=0 was 0/20 rc=139 (20/20 stable, answers foreign-object reprs).
  A 10-80% clean rate cannot pass >=10 consecutive clean.

**THE HONESTY-RULE VERDICT: NO COMPUTE-GATE FLIP.** The flipped tree was REVERTED to the landed
default-OFF posture (git checkout of all six files; rebuilt; tree == 394b987cd). The flip
evidence lives in this report + the probes/, preserved for the owner's posture decision (the
R121b pattern: the flip is proven on its band, but the SCALARDECODE co-arm hazard blocks the
stock-default streak — the decode face needs its own inert-139 fix BEFORE any flip can pass).

### GATES (on the reverted HEAD tree, default-OFF posture)

- fmt: `cargo fmt --all` clean; tree == origin/main 394b987cd (git diff empty after revert).
- numpy .so sha256 700142acddf37729… re-verified PRE and POST runs (first-hand, unchanged).
- STOCK-ENV import (zero APX_CE_*, fenced): NUMPY-OK 2.4.3 rc=0.
- dtypes band: **17 == 17** (product; oracle 17 == 17, same 17-dtype list).
- The 10 T5 suites SERIALIZED (fresh HEAD binary, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r132):

| suite | result |
|---|---|
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_numpyexec_differential | 11/11 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |
| t5_strdtype_differential | 11/11 |

ALL GREEN — 108 tests, zero failures, zero signal exits.

## VERDICT (honesty rule applied)

NO gate flip landed. Deliverables:
1. **Census (1) CLOSED NO-SEAM at symbol level**: numpy's array-data allocation never crosses any
   export we serve (all PyDataMem_*/npy_alloc_cache* symbols LOCAL; cache-hit path is a pointer
   pop with zero calls; miss path is plain libc malloc + tracemalloc track). No face can
   intercept. The npy_alloc_cache seam does not exist.
2. **The pivot route A/B-proven first-hand**: the R131_KWPASS explicit-initial face + R120_UFUNCCALL
   (minimal pair) answers mul.reduce(initial=1.0)=24.0, EMPTYPROD=1.0 (the empty-array prod
   identity — what CPython does), add/min/max+initial all exact; 50 runs, 49 all-exact.
3. **Census (2) resolved**: the w2 writer is numpy's own mul loop; its stores LAND on the Pack
   path (explicit initial) and decline only on the identity-substitution path — the inert-store
   verdict is now conditional and path-named.
4. **Census (3) resolved**: keepdims shape (1,) is exact on the UFUNC path (numpy's own wrapper);
   the wall is the ndarray-METHOD seam only (x.sum(keepdims=True) answers the raw 0-d scalar;
   x.prod(initial=…) fails the same way) — R133 entry: the method-path kwargs+re-wrap face.
5. **The flip measured and honestly refused**: the full 5-gate flip works but cannot pass the
   >=10-consecutive-clean stock streak while the KWPASS x SCALARDECODE rc=139 co-arm hazard is
   live at default. Reverted; evidence preserved.

## NEXT ROUND (R133 entry)
(a) the ndarray-METHOD seam: kwargs (initial=/keepdims=) + the 0-d/shape re-wrap at
    `x.prod/x.sum` — the same wall now blocks both the no-initial prod fix AND keepdims on
    methods;
(b) the SCALARDECODE rc=139 inert-band fix (the KWPASS co-arm amplification) — prerequisite for
    ANY future compute flip;
(c) the decode band's foreign-object repr face (stock flip readable without SCALARDECODE).

## FILES
- runprobe.sh, fence-run.sh, probe_kwponly.sh, probes/{probe_compute,prodinit_probe,prodinit2,
  probe_m,probe_shape,kd_probe,kd2,probe_numpyok,probe_stock}.py — the probe set (untracked).
- .scratch/t5r132/REPORT.md — this file.
- NO source changes land this round (the flip was measured then reverted; tree == 394b987cd).

## APPEND (commit verification)

- Commit dd71bdde0 on fix/t5-r132 (on top of 394b987cd): PROBE-ONLY (12 files: runprobe.sh,
  fence-run.sh, probe_kwponly.sh, probes/*.py). NO source change — the flip was measured and
  reverted; src tree == 394b987cd. Nothing to main.
- Tree clean after commit (only untracked scratch artifacts outside the probe set).
- Worktree/target retained: /Volumes/tmp/apwt/t5r132, /Volumes/tmp/aptarget/t5r132.



### POSTURE + MINIMAL FACE SET (the pivot route, first-hand)

- The pivot route runs under the MINIMAL pair: `APX_CE_R120_UFUNCCALL=` (armed-by-presence, the
  reduce-marker face; without it `np.multiply.reduce` raises `NameError`) + `APX_CE_R131_KWPASS=1`
  (the R131 explicit-initial kwargs face). Everything else OFF.
- THE A/B (minimal pair, 30 consecutive runs + 10 earlier, ALL ORACLE-EXACT, rc=0):

| probe | product (pair ON) | oracle |
|---|---|---|
| `np.multiply.reduce(x, initial=1.0)` x=(1,2,3,4) | **24.0** | 24.0 EXACT |
| `np.multiply.reduce(empty, initial=1.0)` | **1.0** | 1.0 EXACT (the empty-array prod identity) |
| `np.add.reduce(x, initial=2.0)` | **12.0** | 12.0 EXACT |
| `np.minimum.reduce(x, initial=0.0)` | **0.0** | 0.0 EXACT |
| `np.maximum.reduce(x, initial=9.0)` | **9.0** | 9.0 EXACT |
| `x.sum()` / `x.min()` / `x.max()` / `x.mean()` / `a.dot(b)` | 10.0/1.0/4.0/2.5/11.0 | EXACT |
| `np.multiply.reduce(x)` (no initial) | 0.0 | 24.0 (THE WALL, unchanged) |

- THE EMPTY-ARRAY PROD IDENTITY IS THE HEADLINE BYTE: `EMPTYPROD 1.0` — the explicit-initial route
  is exactly what CPython does for empty-array prod, and it answers oracle-exact on our runtime.
  The R131 inert-store wall is now CONDITIONAL, named: numpy's mul-loop stores LAND on the Pack
  path (an explicit initial riding through KWPASS) and decline ONLY on the identity-substitution
  path (no initial → numpy substitutes identity 1 → the calloc/zero seed store never lands).
  This is census (2)'s answer: the w2 writer is numpy's own mul loop, and the loop's stores are
  live in the Pack posture (the answer block w2 carries 24.0 through the same R121 decode face
  R131 proved with INIT5=0x4024000000000000).
- STABILITY: minimal pair 10/10 + 14/15 (one rc=139) + 30/30 = 50 runs, 49 all-exact, 1 transient
  rc=139 (the known R121_ITER-class band; base UFUNCCALL-alone 0/15 — the pair band matches the
  R131 KWPASS hazard record: one 139 in ~50, consistent). Do-not-co-arm with SCALARDECODE
  respected (never co-armed this round).

### Census (3) — the keepdims-shape wall, named with bytes

- `x.sum(keepdims=True)` (the ndarray METHOD path) answers the 0-d SCALAR float 10.0 —
  `type(kd) == float`, `.shape` → AttributeError — in every posture (R126-pattern, KWPASS,
  minimal pair). The ndarray-method seam never re-wraps.
- `np.add.reduce(x, keepdims=True)` (the UFUNC path under the minimal pair) answers an NDARRAY
  with `shape == (1,)` — ORACLE-EXACT including the shape. CENSUS (3) RESOLVED: the keepdims
  wall is METHOD-SEAM-LOCAL. numpy's reduce wrapper (numpy's own Python code running on our
  runtime) does the (1,)-reconstruction on the ufunc path; the ndarray.sum method path takes a
  different dispatch (our marker bridge hands back the raw 0-d scalar). The wall's face would be
  a method-path keepdims re-wrap — priced as R133 entry, NOT fixed this round (the method seam
  is shared with x.prod(initial=...) which also stays 0.0 — the SAME method-seam wall).


