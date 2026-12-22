def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class Meta(type):
    def mmethod(cls):
        return "MM"
class C(metaclass=Meta):
    pass
t("meta-attr-call", lambda: C.mmethod())
class Meta2(type):
    @property
    def prop(cls):
        return "PROP"
class C2(metaclass=Meta2):
    pass
t("meta-prop", lambda: C2.prop)
class Meta3(type):
    def __getattr__(cls, name):
        return "GA:" + name
class C3(metaclass=Meta3):
    pass
t("meta-getattr", lambda: C3.whatever)
