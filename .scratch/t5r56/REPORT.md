# T5 R56 leaf report - the TypeAlias union-subscription face (gh #600)

Oracle: /opt/homebrew/bin/python3.14 (3.14.7, absolute). Worktree: /Volumes/tmp/apwt/t5r56, branch fix/t5-r56, base origin/main 5c9fb7fd. CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r56.

## Wave 0-1 - RED localization (DONE)

Live trace (AP_IMPORT_TRACE=1, release binary, fenced) pins the stop at
numpy/_typing/_array_like.py:80: `ArrayLike: TypeAlias = _Buffer | _DualArrayLike[dtype[Any], complex | bytes | str]`
-> TypeError: 'tuple' object is not subscriptable.

ROOT CAUSE (confirmed with minimal repro, engine vs oracle):
- numpy's `_DualArrayLike` is itself a PEP 604 union of TypeVar-bearing
  aliases (`_SupportsArray[_DTypeT] | _NestedSequence[_SupportsArray[_DTypeT]] | _T | _NestedSequence[_T]`).
  On our engine that union is the Opaque `__union__` marker (eval_binop
  PEP604 band, arms in slice_parts).
- Subscripting the marker with the 2-arg param list (`_DualArrayLike[dtype[Any], complex|bytes|str]`)
  dispatched into the structseq catch-all in subscript_get (methods.rs:
  Opaque + non-empty slice_parts -> subscript the parts TUPLE as a
  sequence). The key is a 2-tuple -> Key::Other -> the tuple arm raised
  `'tuple' object is not subscriptable`.
- CPython: types.UnionType.__getitem__ binds by DISTINCT TypeVar
  identity (the same TypeVar at several arm positions takes ONE param
  value), substitutes recursively into alias args, and returns a NEW
  canonicalized union; with zero free TypeVars it raises
  `'{repr} is not a generic class`.

## Wave 2 - fix (DONE, probes green 3/3 release)

crates/ap-run/src/methods.rs:
1. New subscript_get arm BEFORE the structseq catch-all matching
   (Opaque "__union__" | Namespace "_Union"):
   - collect DISTINCT TypeVars by identity (addr_of_value; the same
     TypeVar object recurs across arms -> counted once);
   - 0 tvs -> CPython bytes `{repr} is not a generic class`;
   - arity mismatch -> CPython bytes `Too few/many arguments for {repr}; actual N, expected [at least] M`;
   - substitution by IDENTITY BINDING map (first-encounter order), recursive
     into alias args (both the Opaque typing._GenericAlias placeholder and
     the Namespace _GenericAlias/GenericAlias mint);
   - substituted aliases re-park repr from origin + fresh args
     (r56_origin_repr: Type origins strip module - park_generic_alias_repr
     would have rendered `__main__.list[int]`);
   - product re-canonicalized through make_union_pub (dedup, None->NoneType,
     single-arm collapse), marker kind/name preserved (no new marker kind,
     no TypeRef synthesis).

Differential faces byte-matched vs oracle after fix:
- `D = list[T] | int; D[int]` -> `list[int] | int` (both)
- `D[int, str]` -> `Too many arguments for list[~T] | int; actual 2, expected 1` (both)
- `list[T1] | int | T2` one/two/three args -> identical bytes (both)
- `int | str[None]` -> `int | str is not a generic class` (both)

RED-first evidence: the pin suite's original Pin-1 assertion pinned the
PRE-FIX tuple face and went RED on the fixed binary before the assertion
flip (first cargo-test run: union_typevar_subscription_substitutes FAILED
with "RED-face contract drift ... PIN1-OK list[int] | int" - the fix
demonstrably changed the watched behavior). Post-fix run: all green.

## Wave 2.5 - the numpy advance gate (NEW NAMED STOP)

import numpy (release, fenced) now passes _array_like.py:80 AND the whole
numpy._typing band, and advances to a NEW NAMED STOP:

    numpy/linalg/_linalg.py:81: from numpy.linalg import _umath_linalg
    ImportError: numpy._core.multiarray failed to import

(the linalg umath C-extension bootstrap band - NOT a typing face). The
add_newdoc UserWarnings on stderr are pre-existing noise, not the stop.
NUMPY-OK was NOT reached this round; the full #600 chain re-run is
therefore not yet due.

## Wave 3 - pin suite + band gates (ALL GREEN on the fix tree)

Pin suite: crates/ap-cli/tests/t5_r56_unionsub_differential.rs - 12 passed,
0 failed (release binary mtime 18:51 > newest source edit).

| gate | result |
|---|---|
| t5_numpyexec | 11 passed / 0 failed |
| t5_strdtype | 11 / 0 |
| t5_addtype | 10 / 0 |
| t5_npband | 10 / 0 |
| t5_r50_slotwrap | 11 / 0 |
| t5_r53_scalarmethod | 11 / 0 |
| t5_r55_cpudispatch | 10 / 0 |
| t5_r56_unionsub (new) | 12 / 0 |

- DTYPES-REGISTERED 11 == 11 engine vs oracle (venv numpy 2.4.3; the
  band A/B row - band intact, no R46-style derailment).
- numpy .so stock: all 19 venv .so files hash-match the wheel RECORD.
- zero signal exits (all fenced runs RC clean; band suites assert
  fence-clean output).

## Landing

Commit bfc7b37c on fix/t5-r56 (2 files: methods.rs +276, new pin suite
+244), fmt --all --check clean, committed by explicit pathspec, nothing
pushed to main.

## Next round (R57) pointer

The stop moved from a typing face to the linalg C-extension bootstrap:
`from numpy.linalg import _umath_linalg` -> ImportError
"numpy._core.multiarray failed to import". This is numpy's C-image
submodule init face (multiarray multi-phase init inside the linalg
extension import) - coordinate with the R22 runtime one-byte-patch seam
work in NEXT-T5-SCALAR-R21.md before probing.

## Debug signal gate (per-wave discipline)

Debug binary (target debug/antipythony, 19:00, post-fix tree) fenced runs:
pin1/oracle_arity/dtypes_band2 all RC=0, byte-identical faces vs oracle
(list[int] | int substitution; the three arity rows; DTYPES-REGISTERED
11; NUMPY-STOP ImportError at the linalg band), no signal exits.
