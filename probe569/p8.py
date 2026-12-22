import collections
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
P = collections.namedtuple("P", ["x", "y"])
t("nt-mod", lambda: P.__module__)
t("nt-name", lambda: P.__name__)
t("nt-repr-inst", lambda: repr(P(1, 2)))
t("nt-fields", lambda: P._fields)
P2 = collections.namedtuple("P2", ["x"], module="zzz")
t("nt-mod-kw", lambda: P2.__module__)
import typing
T = typing.NamedTuple("T", [("x", int)])
t("typing-nt-mod", lambda: T.__module__)
t("typing-nt-name", lambda: T.__name__)
t("typing-nt-inst", lambda: repr(T(5)))
