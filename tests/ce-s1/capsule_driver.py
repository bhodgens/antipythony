# capsule_driver.py — the Plan 10 S2 slice-2 differential driver: the
# capsule tier. Runs byte-identical under antipythony (capsule extension
# via build-ext) and CPython 3.14 (same source compiled against Python.h).
#
# Half 1: the C-style C-API probes (capsule.cap_new / cap_null_name /
# cap_getptr / cap_invalid_obj / cap_new_null / cap_context / cap_setname /
# cap_dtor / cap_dtor_fired / cap_check).
# Half 2: the pure-Python capsule object surface (repr prefix / truthiness /
# type name / identity eq / hash / subclass + weakref rejections) and the
# destructor-fired-on-GC lifecycle (del + gc.collect()).
import sys

sys.path.insert(0, ".")
import gc

import capsule as c

# ---- half 1: C-style C-API probes ----
print("C1", c.cap_new("myname"))
print("C2", c.cap_new(None))
print("C3", c.cap_null_name())
print("C4", c.cap_getptr("myname", "myname"))
print("C5", c.cap_getptr("myname", "wrong"))
print("C6", c.cap_getptr(None, None))
print("C7", c.cap_invalid_obj())
print("C8", c.cap_new_null())
print("C9", c.cap_context("ctxname"))
print("C10", c.cap_setname())
print("C11", c.cap_check())

# ---- half 2: the lifecycle (destructor-fired-on-GC) ----
d = c.cap_dtor("lifecycle")
print("P1", type(d).__name__, bool(d))
print("P2", repr(d).startswith('<capsule object "lifecycle" at 0x'), repr(d).endswith(">"))
print("P3", str(d) == repr(d))
print("P4", d == d, d is d)
try:
    hash(d)
    print("P5 hash-ok")
except TypeError as e:
    print("P5 TypeError:", e)
try:
    class Sub(type(d)):
        pass
    print("P6 subclass-ok")
except TypeError as e:
    print("P6 TypeError:", e)
import weakref

try:
    weakref.ref(d)
    print("P7 weakref-ok")
except TypeError as e:
    print("P7 TypeError:", e)
try:
    d.nonexistent_attr
except AttributeError as e:
    print("P8 AttributeError:", e)
print("P9", c.cap_dtor_fired())
del d
gc.collect()
print("P10", c.cap_dtor_fired())
# The named capsule with dtor=None (the common shape): no crash on GC.
e = c.cap_new("plain")
del e
gc.collect()
print("DONE")
