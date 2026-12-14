# fs93_probe.py — the fs93.c differential probe (both arms).
import fs93

P = fs93.Point
# The type face: bare __name__ + dotted-prefix __module__.
print("Point", P.__name__, P.__module__)
# The heaptype face: docstring (Py_tp_doc through the spec walk).
try:
    print("doc", P.__doc__)
except AttributeError as e:
    print("doc FAIL", e)
# Instantiation: type_call -> tp_new -> alloc -> instance.
inst = P(42)
# Identity + isinstance.
print("isinstance", isinstance(inst, P))
# Method call (Py_tp_methods through the marker dispatch).
print("double", inst.double(3))
# Getset (Py_tp_getset through the property face).
print("v", inst.v)
# Negative arg round-trips the same identity face.
inst2 = P(-7)
print("isinstance2", isinstance(inst2, P))
print("v2", inst2.v)
# The class round-trip identity face: repr of the class.
print("repr", repr(P))
print("DONE")
