# G10 differential driver: a tp_new that returns a substitute object must
# become the call result (CPython type_call honors the return).
from g10new import NoneRet, Subst, cached_inits

n = NoneRet()
print("G10none", type(n).__name__, n is None)

s = Subst("hello")
print("G10subst", type(s).__name__, s)
print("G10subst-eq", s == "hello")

# gh #462/#453: cached-instance identity arm (g10_tp_new variant B).
from g10new import Cached

b1 = Cached()
b2 = Cached()
print("G10cached-ident", b1 is b2)
print("G10cached-type", type(b1).__name__)
print("G10cached-inits", cached_inits())
