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
t("meta-len", lambda: len(C1))
class MetaCall(type):
    def __call__(cls):
        return 42
class C2(metaclass=MetaCall):
    pass
t("meta-call", lambda: C2())
class MetaStr(type):
    def __str__(cls):
        return "META!"
    def __repr__(cls):
        return "<META C3>"
class C3(metaclass=MetaStr):
    pass
t("meta-str", lambda: str(C3))
t("meta-repr", lambda: repr(C3))
class MetaLt(type):
    def __lt__(cls, other):
        return "LT"
class C4(metaclass=MetaLt):
    pass
class C5(metaclass=MetaLt):
    pass
t("meta-lt", lambda: C4 < C5)
