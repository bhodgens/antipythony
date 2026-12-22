def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class EqNoHash:
    __slots__ = ()
    def __eq__(self, other):
        return True
t("hash-eq-nohash", lambda: hash(EqNoHash()))
class NoEqNoHash:
    __slots__ = ()
t("hash-noeq", lambda: hash(NoEqNoHash()))
class EqBase:
    def __eq__(self, o): return True
class Sub1(EqBase):
    pass
t("hash-eq-subclass", lambda: hash(Sub1()))
class DefHash:
    def __eq__(self, o): return True
    def __hash__(self): return 7
class Sub2(DefHash):
    __slots__ = ()
t("hash-defhash-sub", lambda: hash(Sub2()))
