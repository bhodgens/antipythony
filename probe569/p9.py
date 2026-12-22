def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class EqOnly:
    __slots__ = ("a",)
    def __eq__(self, other):
        return True
eo = EqOnly()
t("hash-eqonly", lambda: hash(eo))
class EqSlots2:
    def __eq__(self, other):
        return True
t("hash-eqonly-noslots", lambda: hash(EqSlots2()))
t("eq-eqonly", lambda: eo == EqOnly())
t("set-add-eqonly", lambda: (lambda s: (s.add(eo), len(s))[1])(set()))
