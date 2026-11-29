# alias38_driver.py — the T5 R3 alias-band differential driver: the 38
# unprefixed alias exports. Runs byte-identical under antipythony (alias38
# extension via build-ext) and CPython 3.14 (same source compiled against
# Python.h).
#
# T: the _Type token battery (nonnull/stable/distinct + PyBool identity).
# E: the PyExc_* battery (nonnull + the real raise/match routes).
# P: PyTuple_Pack round-trip + PyIter_Check + PyModule_AddFunctions.
# F: PyType_FromSpec heap type (antipythony arm; on CPython the spec face
#    is exercised through the compat macro shape — the 2-arg form).
import sys

sys.path.insert(0, ".")
import alias38 as a

# ---- T: the _Type tokens ----
print("T1", a.t_type_tokens())
print("T2", a.t_bool_identity())
print("T2b", type(True) is bool)

# ---- E: the PyExc_* tokens ----
print("E1", a.e_exc_tokens())
try:
    a.e_raise_value()
except ValueError as e:
    print("E2", type(e).__name__, e)
print("E3", a.e_matches())

# ---- P: the function aliases ----
t = a.p_pack3("x", 2, [3])
print("P1", len(t), t[0], t[1], t[2], repr(t))
print("P2", a.p_iter_check())
print("P3", a.p_add_functions())
print("P4", a.added_fn(21))

# ---- F: PyType_FromSpec ----
# (Instance creation of a tp_new-less spec type raises TypeError on
# CPython vs AttributeError on antipythony, and only the CPython arm
# self-installs the heap type into the module — FromSpec-owner dialects,
# RECORDED, not the alias band; F1/F2 pin the FromSpec route's success
# code, >= 0 on both arms.)
try:
    rc = a.spec_new(7)
    print("F1 spec-ok")
    print("F2", "ok" if rc >= 0 else "bad")
except Exception as e:
    print("F1", type(e).__name__)
print("DONE")
