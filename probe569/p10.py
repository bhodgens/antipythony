def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class Base:
    def __eq__(self, other):
        return True
    def __hash__(self):
        return 99
class Child(Base):
    __slots__ = ("a",)
t("hash-inherited", lambda: hash(Child()))
class OnlyHash:
    __slots__ = ()
    def __hash__(self):
        return 5
t("hash-only", lambda: hash(OnlyHash()))
class ExplicitNone:
    __slots__ = ()
    __hash__ = None
t("hash-explicit-none", lambda: hash(ExplicitNone()))
class EqInherit2:
    __slots__ = ()
t("plain-slots-hash", lambda: hash(EqInherit2()))
class EqThenDel:
    def __eq__(self, o): return True
    __hash__ = None
t("hash-del", lambda: hash(EqThenDel()))
