import typing
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    import re as _re
    r = _re.sub(r"0x[0-9a-f]+", "0xX", r)
    print("T %s -> %s" % (name, r))
P = typing.NamedTuple("P", [("x", int), ("y", int)])
t("nt-call-type", lambda: P.__name__)
t("nt-call-ctor", lambda: repr(P(1, 2)))
t("nt-call-fields", lambda: P._fields)
t("nt-call-annots", lambda: str(getattr(P, "__annotations__", None)))
t("nt-call-mod", lambda: P.__module__)
class G(typing.Generic[int]):
    pass
t("generic-mod", lambda: G.__module__)
t("generic-name", lambda: G.__name__)
t("generic-orig-bases", lambda: str(G.__orig_bases__))
t("generic-mro", lambda: str([c.__name__ for c in G.__mro__]))
class L(typing.List[int]):
    pass
t("sub-list-mod", lambda: L.__module__)
T = typing.TypeVar("T")
class A2(typing.Generic[T]):
    pass
t("generic-tv-mod", lambda: A2.__module__)
