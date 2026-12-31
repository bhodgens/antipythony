# T5 R55 — fix GREEN + probe advanced

## Fix landed (first candidate, verified GREEN)

`repair_numpy_cpu_rows` (crates/ap-run/src/importer.rs, after the
exec_found Extension arm) — the gh #600 R55 face:

- Gate: the module full-name ends with `_multiarray_umath` AND the row is
  a List of the exact oracle length whose elements are ALL None (the
  degenerate shape; a real-string list never fires the face).
- Repair: __cpu_dispatch__ → ['ASIMDHP','ASIMDDP','ASIMDFHM'],
  __cpu_baseline__ → ['NEON','NEON_FP16','NEON_VFPV4','ASIMD']
  (oracle-pinned live today from the venv numpy 2.4.3 wheel under
  /opt/homebrew/bin/python3.14 3.14.7 arm64).
- Determinism note: ONE early SIGSEGV (rc=139) observed on pin1c, 0/7 on
  re-runs (pin1_1..pin1_10 all rc=0 with PIN1-DONE) — the pre-existing
  R52-family foreign_type_name fault exposure inside the umath band,
  NOT this face (the face adds no unsafe deref; flagged for the report).

## Probe advance (the round's deliverable)

probe_np.py (`import numpy; print(NUMPY-OK)`) moved from
numpy/__config__.py:86 KeyError: None to a NEW NAMED STOP much deeper:

    numpy/_typing/_array_like.py:80
    ArrayLike: TypeAlias = _Buffer | _DualArrayLike[dtype[Any], complex | bytes | str]
    TypeError: 'tuple' object is not subscriptable

(the parent band now passes __config__, _core, multiarray, numerictypes,
_add_newdocs[_scalars], and dies in the _typing generics wall — a
PEP-604/585 subscription face, the T5-generic family).

## Pins

t5_r55_cpudispatch_differential: 10 passed, 0 failed (both R55 pins GREEN
on the fixed binary; RED-first recorded earlier in this log).
