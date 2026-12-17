# gh #454 differential driver: kwargs reach the ce marker method via the
# bridge's trailing-dict forwarding. Run under BOTH:
#   antipythony: `antipythony build-ext gh454_kw.c` + `antipythony run`
#   CPython:     cc -DAPX_CPYTHON_BUILD + python3.14 with PYTHONPATH
# stdout must be byte-identical.
import gh454_kw

k = gh454_kw.KT()
# positional-only call: no trailing dict, unchanged path
print(k.kw({"a": 1}))
# the issue's exact shape: fn(x, kw=1) must arrive WITH the kw
print(k.kw({"a": 1}, self_instance=k))
# kwargs-only call (silent-drop pre-fix): fn(x=5)
print(k.kw(x=5))
# two positionals + kwargs
print(k.kw({"a": 1}, [1, 2], strict=True))
# receiver binding intact (self rides the C handle)
print(k.ident())
print("GH454_DONE")
