def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class NS:
    __slots__ = ("a",)
ns = NS()
t("hash-none-slot", lambda: hash(ns))
class NS2:
    __slots__ = ()
ns2 = NS2()
t("hash-empty-slots", lambda: hash(ns2))
class NS3:
    __slots__ = ("a",)
    def __init__(self):
        self.a = 1
t("hash-set-slot", lambda: hash(NS3()))
t("eq-none-slot", lambda: ns == NS())
t("repr-none-slot", lambda: repr(ns))
class NS4:
    __slots__ = ("a", "b")
t("hash-two-slots", lambda: hash(NS4()))
