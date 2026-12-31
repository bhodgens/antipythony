## Gate result (2026-12-23, run from the parent after the child's server launch was approval-blocked)

**Verdict: RED at the first request - the matrix never ran.** Servers on
fresh ports (19701/2/3; the original 8901/8902 are held by unrelated
long-lived foreign processes; 8903 never listened). Harness files:
/Volumes/tmp/t8httpx/{server2.py,client2.py,mini.py}; oracle reference bytes:
/Volumes/tmp/t8httpx/oracle.out (full 8-case matrix GREEN, rc=0).

**Wall H1 (blocker): `isinstance(value, typing.Mapping)` inside httpcore
raises `TypeError: isinstance() arg 2 must be a type, a tuple of types, or a
union`.** httpcore/_models.py:62 `enforce_headers` does
`isinstance(value, typing.Mapping)` (an ABC alias). On CPython this is
valid: typing.Mapping is a runtime-checkable ABC alias. Minimal chain:
import httpx; httpx.get(...) -> httpcore Request.__init__ -> enforce_headers.
This is the typing-alias-as-isinstance-second-arg face - the same family the
T6 pip gate hit from the other side (W3 MRO error on Generic+MutableMapping
dual bases, gh #618). Root-cause candidate: typing.Mapping here is our
vendored typing's alias object; the engine's isinstance() dispatch rejects
alias objects instead of resolving their ABC origin.

**Wall H2 (face, non-blocking): `httpx.__version__` binds as a MODULE on the
product arm** (`<module 'httpx.__version__' from .../__version__.py>`) vs
CPython's string `'0.28.1'` - the package's `from ..__version__ import
__version__`-style re-export resolves the module instead of the attribute.

**Wall H3 (silent-output class, second instance): the first full-matrix run
printed ONLY 'T8-CLIENT-DONE' with rc=0** - every case's print vanished
silently (module-not-found in the case wrappers was swallowed by the case()
decorator, consistent with rich Wall D's silent-swallow behavior; but here
the root cause was simply the missing httpx import path - ANTIPTYHONY_PATH
was not set in the harness env). Note for the #602 Wall D re-verify: silent
empty-stdout rc=0 may reproduce anywhere an unhandled import error is
absorbed by a try/except wrapper - check stderr plumbing in fenced runs.

Re-run recipe (after #618/H1 fix): same server2.py + client2.py, product arm
env ANTIPTYHONY_PATH=/Users/caimlas/.venv/lib/python3.14/site-packages.
