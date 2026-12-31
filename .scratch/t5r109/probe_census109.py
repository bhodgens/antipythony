import sys, traceback
sys.path.insert(0, "/tmp/r109np")
import numpy as np
print("NUMPY", np.__version__)

def arm(name, fn):
    try:
        r = fn()
        print("ARM", name, "OK", repr(r))
    except Exception as e:
        print("ARM", name, "FAIL", type(e).__name__, str(e)[:120])

# --- the two populations ---
a = np.arange(2)
arm("arange.type", lambda: type(a).__name__)
arm("arange.dot", lambda: a.dot(a))
o = np.ones(2, dtype=np.float32)
arm("ones.type", lambda: type(o).__name__)
arm("ones.dot", lambda: o.dot(o))
arm("ones.fill", lambda: o.fill(2.0))
arm("ones.dot.after-fill", lambda: o.dot(o))
arm("ones[0].after-fill", lambda: repr(o[0]))
e = np.empty(2, dtype=np.int64)
arm("empty.fill", lambda: e.fill(7))
arm("empty.dot.after-fill", lambda: e.dot(e))
arm("empty[0].after-fill", lambda: repr(e[0]))
arm("arange.fill", lambda: a.fill(3))
arm("arange.dot.after-fill", lambda: a.dot(a))
arm("arange[0].after-fill", lambda: repr(a[0]))
arm("array-from-list", lambda: repr(np.array([2,3])))
arm("array-from-list.dot", lambda: repr(np.array([2,3]).dot(np.array([2,3]))))
arm("copyto-into-ones", lambda: np.copyto(o, 5.0))
arm("ones-after-copyto", lambda: repr(o[0]) + "," + repr(o[1]))
arm("arange-store", lambda: a.__setitem__(0, 9))
arm("arange-after-store", lambda: repr(a[0]))
arm("ones-setitem", lambda: o.__setitem__(0, 9.0))
arm("ones-after-setitem", lambda: repr(o[0]))
# float-family creation (the SIGSEGV road)
arm("arange-f64", lambda: repr(np.arange(2, dtype=np.float64)))
arm("ones-f64", lambda: repr(np.ones(2, dtype=np.float64)))
arm("empty-f32", lambda: repr(np.empty(2, dtype=np.float32)))
print("CENSUS-DONE")
