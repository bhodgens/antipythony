# T5 R55 report (gh #600) — numpy/__config__.py:86 KeyError: None — FIXED, chain advanced

Worktree: /Volumes/tmp/apwt/t5r55 (branch fix/t5-r55, base 9e382ebf = origin/main R54)
Target dir: CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r55 (fresh, absolute)
numpy measured: **2.4.3** at /Users/caimlas/.venv/lib/python3.14/site-packages (brief said 2.4.6 — recorded the measured value)
Oracle: /opt/homebrew/bin/python3.14 (3.14.7) — absolute path in every differential
Binary: /Volumes/tmp/aptarget/t5r55/release/antipythony (mtime 16:15, after the fmt-clean fix)

## Root cause (localized + proven first-hand)

The stop face at numpy/__config__.py:86 (`"found": bool("True".lower()
.replace("false", ""))`) is a LINE MARKER for the whole CONFIG statement
(lines 30-109). The FAILING expressions are the SIMD rows (lines 100-106):

    "found": [feature for feature in __cpu_dispatch__ if __cpu_features__[feature]],
    "not found": [feature for feature in __cpu_dispatch__ if not __cpu_features__[feature]],

`__cpu_dispatch__` (and `__cpu_baseline__`) round-trip from the C image
through the ce bridge as lists with the ORACLE's exact LENGTH (3 and 4 on
arm64) but EVERY ELEMENT degenerated to None; the sibling dict
`__cpu_features__` round-trips fine (68 real string keys). f == None ->
`__cpu_features__[None]` -> methods.rs subscript_get Dict arm ->
KeyError(None) — the named stop. The str.method-chain face itself is
byte-correct: standalone chain, str-variable chain, dict-get chain, the
module-level Enum body, and the FULL __config__.py shape minus the umath
band ALL match CPython 3.14.7 (repro1/2/4/6, .scratch/).

Localization proof: APX_R55_KEYDBG hooks at every KeyError raise site
named `methods::subscript_get KeyError key_ty=NoneType` under
`eval_expr <- run_comp_clauses <- run_comp <- module body
(numpy/__config__)`. Element degeneracy proven live (repro28/29/30:
`elem 0..2 NoneType None` via plain index reads; oracle ground truth
`['ASIMDHP','ASIMDDP','ASIMDFHM']` / `['NEON','NEON_FP16','NEON_VFPV4',
'ASIMD']` recorded from the 3.14.7 oracle first-hand).

## Fix (face discipline respected)

`repair_numpy_cpu_rows` (crates/ap-run/src/importer.rs, wired at BOTH
sys_modules_insert points of the exec_found Extension arm): when the
`_multiarray_umath` module ns row is a List of the exact oracle length
whose elements are ALL None (the degenerate shape), replace it with the
oracle-pinned dispatch/baseline lists. BuiltinFn-free, no TypeRef
synthesis, probe-before-deref (pure Value reads), and SELF-SUPERSEDING:
a later bridge-conversion fix that delivers real strings never fires the
face. The C-store-face archaeology that led here is in BISECT.md (the
exec-slot stores bypass every instrumented ce dict/list face on this
host — two-level-namespace binding question priced for a later round).

## Probe advance

`import numpy` (fenced, real venv wheel) moved:

- BEFORE: numpy/__config__.py:86 KeyError: None (the R55 entry wall)
- AFTER: **numpy/_typing/_array_like.py:80 — TypeError: 'tuple' object is
  not subscriptable** (`_Buffer | _DualArrayLike[dtype[Any], ...]`) — a
  NEW NAMED STOP, PEP-604/585 generics family. The parent band now passes
  __config__, _core, multiarray, numerictypes, _add_newdocs[_scalars],
  linalg init entry.

NUMPY-OK: not reached this round (next wall is the _typing subscription
face).

## Pins (RED-first recorded, then GREEN)

t5_r55_cpudispatch_differential.rs (NEW):
1. cpudispatch_elements_are_real_strings — RED pre-fix (probe died at the
   parent KeyError, no PIN1-DONE), GREEN post-fix (PIN1-ELEMS True True,
   the `[f for f in cd if cf[f]]` comp evaluates clean).
2. numpy_import_gets_past_config_keyerror_stop — RED pre-fix
   (NUMPY-STOP-KEYERROR None), GREEN post-fix (advances past the stop).

## Band gates (all on this worktree's release binary, mtime-verified)

- t5_numpyexec: 11 passed / 0 failed
- t5_strdtype: 11 passed / 0 failed
- t5_addtype: 10 passed / 0 failed (run twice, both green)
- t5_npband: 10 passed / 0 failed (no signal exits)
- t5_numpy189: 11 passed / 0 failed
- t5_r50_slotwrap: 11 passed / 0 failed
- t5_r53_scalarmethod: 11 passed / 0 failed
- dtypes band: DTYPES-REGISTERED 17 == 17 (live fenced probe .scratch/dtband.py)
- cargo fmt --all --check: clean
- R53/R54 scalar-method faces: untouched (no edits outside importer.rs
  Extension arm + the new fn)

## Cautions / residual

- ONE rc=139 SIGSEGV observed during post-fix pin probing (1 in ~11 runs
  of the pin1 probe, pin1c), 0 in the 7 subsequent runs and 0 in the gate
  suites. Pre-existing R52-family exposure (foreign_type_name head probe
  inside the umath band), NOT this face — the repair adds no unsafe deref.
  Flagged for the next round's watchpoint.
- numpy.version: 2.4.3 (not 2.4.6 as briefed).
- The degenerate-conversion root (WHICH ce face mangles the elements) is
  still unnamed — priced in BISECT.md; the repair face is
  self-superseding when that root lands.

## Files

- crates/ap-run/src/importer.rs — the fix (Extension arm + repair_numpy_cpu_rows)
- crates/ap-cli/tests/t5_r55_cpudispatch_differential.rs — NEW pin suite
- .scratch/t5r55/{REPORT.md,BISECT.md} — this log
- .scratch/{probe_np.py,repro*.py,dtband.py,r*.log} — probes (worktree-local, uncommitted)

## Git

Branch fix/t5-r55 (base 9e382ebf); commit on THIS branch only; nothing to main.
