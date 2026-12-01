# heaptype_probe.py — the heaptype.c differential probe (both arms).
import htmod

# The type face: __name__ (bare) + __module__ (the dotted prefix) — the CPython
# FromSpec contract probed live (repr is type.__repr__ = module + qualname, a
# runtime repr-face surface outside this leaf's scope).
print("HT", htmod.HT.__name__, htmod.HT.__module__)
t = htmod.HT
# Instantiation: type_call -> tp_new -> alloc -> instance.
inst = t(42)
print("isinstance", isinstance(inst, t))
# attr face
print("v", inst.v)
# negative arg
inst2 = t(-7)
print("v2", inst2.v)
print("DONE")
