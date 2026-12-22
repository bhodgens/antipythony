def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class MetaEq(type):
    def __eq__(cls, other):
        return "EQ"
    def __ne__(cls, other):
        return "NE"
class C1(metaclass=MetaEq):
    pass
class C2(metaclass=MetaEq):
    pass
t("meta-eq", lambda: C1 == C2)
t("meta-ne", lambda: C1 != C2)
class MetaHash(type):
    def __hash__(cls):
        return 123
class C3(metaclass=MetaHash):
    pass
t("meta-hash", lambda: hash(C3))
class MetaBool(type):
    def __bool__(cls):
        return False
class C4(metaclass=MetaBool):
    pass
t("meta-bool", lambda: bool(C4))
class MetaGE(type):
    def __ge__(cls, other):
        return "GE"
class C5(metaclass=MetaGE):
    pass
t("meta-ge", lambda: C5 >= C5)
class MetaFormat(type):
    def __format__(cls, spec):
        return "F"
class C6(metaclass=MetaFormat):
    pass
t("meta-format", lambda: format(C6))
