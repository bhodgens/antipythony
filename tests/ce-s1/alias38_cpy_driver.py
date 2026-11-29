# alias38 CPython-arm reference driver — mirrors alias38_driver.py exactly
# (kept as a separate file so the reference run is reproducible first-hand).
import sys

sys.path.insert(0, "/tmp/alias38ref")
import alias38 as a

print("T1", a.t_type_tokens())
print("T2", a.t_bool_identity())
print("T2b", type(True) is bool)
print("E1", a.e_exc_tokens())
try:
    a.e_raise_value()
except ValueError as e:
    print("E2", type(e).__name__, e)
print("E3", a.e_matches())
t = a.p_pack3("x", 2, [3])
print("P1", len(t), t[0], t[1], t[2], repr(t))
print("P2", a.p_iter_check())
print("P3", a.p_add_functions())
print("P4", a.added_fn(21))
try:
    rc = a.spec_new(7)
    print("F1 spec-ok")
    print("F2", "ok" if rc >= 0 else "bad")
except Exception as e:
    print("F1", type(e).__name__)
print("DONE")
