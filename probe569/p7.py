def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class MetaLen(type):
    def __len__(cls):
        return 5
class C1(metaclass=MetaLen):
    pass
t("len-instance-cl", lambda: len(C1()))
class MetaIter(type):
    def __iter__(cls):
        return iter((1, 2, 3))
class C2(metaclass=MetaIter):
    pass
t("meta-iter", lambda: str(list(C2)))
class MetaContains(type):
    def __contains__(cls, x):
        return True
class C3(metaclass=MetaContains):
    pass
t("meta-contains", lambda: 1 in C3)
class MetaIndex(type):
    def __index__(cls):
        return 7
class C4(metaclass=MetaIndex):
    pass
t("meta-index", lambda: int(C4))
