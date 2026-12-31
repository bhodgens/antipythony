## Summary
`type(tb).__name__` renders `<traceback>` (and `type(frame).__name__` renders `<frame>`) where CPython 3.14.7 answers `traceback` / `frame` (no angle brackets).

## Found
Wave-3 landing verification (2026-12-19) at final tip 9ec87c50 - pre-existing on main, inside the objmodel types-band remaining set; the objmodel landing did not regress it but also did not fix it (the leaf's fixup addressed co_varnames ordering only).

## Repro
```
import sys
try:
    1/0
except Exception as e:
    print(type(e.__traceback__).__name__)   # oracle: traceback   / antipythony: <traceback>
    print(type(sys._getframe()).__name__)   # oracle: frame       / antipythony: <frame>
```

## Fix direction
The synthesized traceback/frame type faces mint their display name with angle brackets; the `__name__` slot should be the bare class name while `__repr__` keeps `<class 'traceback'>`-style formatting.
