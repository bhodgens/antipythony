import types
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    import re as _re
    r = _re.sub(r"0x[0-9a-f]+", "0xX", r)
    print("T %s -> %s" % (name, r))
ns = types.new_class("NC")
t("nc-mod", lambda: ns.__module__)
t("nc-name", lambda: ns.__name__)
t("nc-qualname", lambda: ns.__qualname__)
def cb(dic):
    dic["k"] = 1
nc2 = types.new_class("NC3", (), {}, cb)
t("nc3-k", lambda: nc2.k)
t("nc3-mod", lambda: nc2.__module__)
t("new-class-kwargs-mod", lambda: types.new_class("NC4", (), {"metaclass": type, "module": "fakemod"}).__module__)
