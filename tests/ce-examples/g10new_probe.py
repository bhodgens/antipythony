# G10 differential driver: a tp_new that returns a substitute object must
# become the call result (CPython type_call honors the return).
from g10new import NoneRet, Subst

n = NoneRet()
print("G10none", type(n).__name__, n is None)

s = Subst("hello")
print("G10subst", type(s).__name__, s)
print("G10subst-eq", s == "hello")
