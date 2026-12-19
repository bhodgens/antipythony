# gh #455 differential driver — PyErr_SetObject instance fidelity (FACE 1)
# + PyObject_Call dispatching the Python-defined class's __init__ (FACE 2).
# Same driver runs under CPython 3.14 (extension compiled against
# Python.h) and antipythony (build-ext); stdout must be byte-identical.
import ceexc


class CExc(ValueError):
    init_ran = 0

    def __init__(self, title, payload):
        CExc.init_ran += 1
        ValueError.__init__(self, "MSG:" + title)
        self.title = title
        self.payload = payload

    def describe(self):
        return "DESC:" + self.title


ceexc.setcls(CExc)

# M1 — PyObject_Call from C runs __init__ and returns a real instance.
inst = ceexc.make("T1", [1, 2])
print("M1", type(inst) is CExc, CExc.init_ran, inst.title, inst.payload)

# M2..M5 — PyErr_SetObject(CExc, inst) delivers THE SAME instance.
try:
    ceexc.raiseit("T2", {"k": 9})
    print("M2 no-raise")
except CExc as e:
    parked = ceexc.last()
    print("M2 identity", e is parked)
    # NOTE: no e.args / str(e) rows — user-exception __init__ storing
    # args via a BaseException.__init__ super-call is a pre-existing
    # pure-Python face gap (gh #438 stage-2 family), out of #455's
    # ce-fidelity scope. The rows below are the #455 contract.
    print("M3 attrs", e.title, e.payload)
    # M6 — the attribute set in C (PyObject_SetAttrString on the shim's
    # instance) reaches the handler too (the ValidationError.errors() face).
    print("M6 cattr", getattr(e, "cpayload", "MISSING"))
    print("M4 method", e.describe())
    print("M5 isinstance", isinstance(e, CExc), isinstance(e, ValueError),
          type(e) is CExc)
print("INITCOUNT", CExc.init_ran)
