import enum
class C(enum.Enum):
    A = 1
    B = 2
# len via type slot vs via bound method
print("via-bound:", C.__len__())
class Meta2(type(enum.Enum)):
    pass
# does calling the bound method work?
try:
    print("getitem-bound:", C.__getitem__("A"))
except Exception as e:
    print("getitem-bound-err:", type(e).__name__, str(e))
try:
    print("iter-bound:", str(list(C.__iter__())))
except Exception as e:
    print("iter-bound-err:", type(e).__name__, str(e))
try:
    print("contains-bound:", C.__contains__(C.A))
except Exception as e:
    print("contains-bound-err:", type(e).__name__, str(e))
try:
    print("call-bound:", repr(C.__call__(2)))
except Exception as e:
    print("call-bound-err:", type(e).__name__, str(e))
