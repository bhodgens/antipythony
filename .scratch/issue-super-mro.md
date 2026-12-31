Two walls from the T6 pip gate (gh #601, 2026-12-22). Both repro without
pip; CPython 3.14.7 passes both; controls included.

**W2: zero-arg super() inside a property getter raises
`RuntimeError: super(): no arguments`.**

```python
class A:
    @property
    def x(self): return "A.x"
class B(A):
    @property
    def x(self): return super().x + "!"
print(B().x)
```

CPython: `A.x!`. Product: RuntimeError. A plain-method control case (same
shape, def instead of @property) is green on both arms - the property
getter's frame is not wired into the zero-arg super() frame-context walk.
Related but distinct from gh #481 (fixed zero-arg super() through
FastAPI.__init__; this is the property-getter frame class). Repro:
/Volumes/tmp/t6pip/repro_super0.py.

**W3: dual-base class Generic[KT, VT] + typing.MutableMapping[KT, VT]
fails with `TypeError: failed to create type (MRO error)` at
vendored_stdlib/abc.py:106.**

```python
from typing import Generic, MutableMapping, TypeVar
KT, VT = TypeVar("KT"), TypeVar("VT")
class C(Generic[KT, VT], MutableMapping[KT, VT]): pass
```

CPython: fine. Product: MRO error. Blocks urllib3's _collections.py import
-> blocks pip main. Repro: /Volumes/tmp/t6pip/repro_mro_generic.py.
