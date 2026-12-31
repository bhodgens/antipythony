# Leaf brief: T5 R56 - the TypeAlias union-subscription face (gh #600, continues from R55)

## Mission
R55 landed (5c9fb7fd): the __config__ KeyError wall is dead and numpy
advanced through the whole _core band into numpy.linalg/_typing. The new
named stop is numpy/_typing/_array_like.py:80:

```python
ArrayLike: TypeAlias = _Buffer | _DualArrayLike[dtype[Any], complex | bytes | str]
# TypeError: 'tuple' object is not subscriptable
```

The `X | Y[params]` TypeAlias-subscription face (PEP 604 union generic
alias __class_getitem__). This band gates the whole numpy.typing import
and most typed-library imports - likely the LAST broad band before
NUMPY-OK.

## Current state (orchestrator-verified live on pushed tip 5c9fb7fd, 2026-12-24)
- Probe: sys.path.insert(0, '/Users/caimlas/.venv/lib/python3.14/site-packages');
  import numpy; print('NUMPY-OK', numpy.__version__). numpy 2.4.6 (venv).
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7, absolute) -> NUMPY-OK 2.4.6.

## Approach guidance
- Diagnose first: what does `X | Y` produce on our engine (types.UnionType?
  a synthesized alias? a tuple?), and what does subscripting it dispatch to?
  CPython: Union[X, Y][params] -> types.GenericAlias/typing._GenericAlias
  __class_getitem__ -> a new _GenericAlias with origin=Union. The engine
  likely materializes the union as something whose __class_getitem__ is
  missing or answers a tuple.
- Where the fix lives: vendored_stdlib/types.py or typing.py
  (__class_getitem__ on the union object) OR the engine's binary-subscript
  dispatch on alias objects (crates/ap-run/src/interp.rs subscript_get /
  binop band) - let the trace decide.
- Check prior art first: gh #470 (union identity), the R49
  APX_CE_R49_DOTTEDNAME lessons, and how `dict[str, int]`-style builtin
  generics already work on our engine (they do - find that path and mirror
  it for unions).
- Non-negotiables: BuiltinFn-kind markers only for foreign faces,
  probe-before-deref, NO TypeRef synthesis, R49 short-__name__ contract.

## Waves
1. RED-first pin: `X = int | str; X[None]`-style minimal repro (whatever
   reproduces the tuple-not-subscriptable) + the numpy row shape;
   byte-compared vs the oracle.
2. Fix; probe 3/3 release AND debug at the NEW named stop.
3. Band gates per wave: t5_numpyexec 11/0, t5_strdtype 11/0, t5_addtype
   10/0, t5_npband 10/0, t5_r50/r53/r55 pins, dtypes band 17==17, numpy
   .so stock, zero signal exits.
4. Iterate toward NUMPY-OK. On NUMPY-OK: re-run the full #600 chain
   (t5_npband included) and report the complete table.

## Discipline (binding)
- Load skill software-development/antipythany first (skill_view).
- Own worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t5r56 --detach origin/main (fetch first; tip >=
  5c9fb7fd). CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r56 (absolute,
  fresh, 41G free; export explicitly in EVERY cargo invocation,
  mtime-verify binaries before probes).
- RELEASE probes; one debug run per wave for the signal gate.
- Branch fix/t5-r56; commit on YOUR branch only (fmt-clean,
  ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag if the hook demands); nothing
  to main.
- Fence every antipythony run. Oracle absolute path.
- Report EARLY and APPEND: /Users/caimlas/git/antipythony/.scratch/t5r56/REPORT.md
- Budget: 3h wall.
