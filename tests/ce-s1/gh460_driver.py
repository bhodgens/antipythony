# gh460_driver.py — leaf sl-460 (gh #460) differential driver: the
# PYTHON-side memoryview() over a SPEC-SLOT buffer exporter (nd.NdBuf,
# the slice-A/B/C extension). Runs byte-identical under antipythony
# (nd.so via build-ext) and CPython 3.14 (same source vs Python.h).
#
# RED (pre-fix, antipythony arm): memoryview(o) raises
# "TypeError: memoryview: a bytes-like object is required" — the ctor
# only knew the payload face; the C-side PyObject_GetBuffer was already
# slot-routed (slice-A). GREEN: byte-exact vs expected/.
#
# All output rides Python prints; addresses are stripped (repr prefix
# only). Error arms print class+str(e) — the exact CPython texts.
import sys

sys.path.insert(0, ".")
import nd as c

o = c.NdBuf()
print("T", type(o).__name__)


def row(name, fn):
    try:
        print(name, "->", repr(fn())[:90])
    except Exception as e:
        print(name, "FAIL", type(e).__name__, ":", e)


# --- the ctor face (gh #460): the export's view fields ---
m = memoryview(o)
print("M1", m.ndim, m.itemsize, m.format, m.readonly, m.nbytes, m.shape,
      m.strides, len(m), m.c_contiguous, m.f_contiguous, m.contiguous,
      m.suboffsets)
print("M1 obj", type(m.obj).__name__, m.obj is o)
row("M2 tobytes", lambda: m.tobytes().hex())
row("M2 tolist", lambda: m.tolist())
row("M2 hex", lambda: m.hex())
row("M2 bytes", lambda: len(bytes(m)))

# --- subscript arms (CPython texts: ND multi-index rides the stride
# face; an int index demands a sub-view: NotImplementedError) ---
row("S m[1,2]", lambda: m[1, 2])
row("S m[0,0]", lambda: m[0, 0])
row("S m[-1,-1]", lambda: m[-1, -1])
row("S m[5,0]", lambda: m[5, 0])
row("S m[1,2,3]", lambda: m[1, 2, 3])
row("S m[0]", lambda: m[0])
row("S m[0:1]", lambda: (m[0:1].ndim, m[0:1].shape, m[0:1].tolist()))

# --- iteration / lookup (CPython: multi-dim NotImplementedError) ---
row("I iter", lambda: list(iter(m)))
row("I count", lambda: m.count(7))
row("I index", lambda: m.index(7))

# --- hash (CPython: writable raises; ro non-byte format raises) ---
row("H writable", lambda: hash(m))
ro = m.toreadonly()
print("RO", ro.ndim, ro.shape, ro.strides, ro.readonly, ro.format,
      ro.nbytes, ro.tolist())
row("H ro ND", lambda: hash(ro))

# --- cast (C-contig gate; non-byte family) ---
row("C cast B", lambda: (m.cast("B").ndim, m.cast("B").nbytes,
                         m.cast("B").tobytes().hex()))
row("C cast i", lambda: m.cast("i"))

# --- re-export carries the N-D face ---
r = memoryview(m)
print("RE", r.ndim, r.shape, r.strides, r.nbytes, r.format, r.itemsize,
      r.readonly, r.tolist())

# --- release stays honest ---
m.release()
row("REL attr", lambda: m.ndim)
row("REL ctor", lambda: memoryview(m))
try:
    memoryview(42)
    print("N42 no-raise")
except TypeError as e:
    print("N42 TypeError:", e)
try:
    memoryview("str")
    print("NS no-raise")
except TypeError as e:
    print("NS TypeError:", e)

# --- F-order leg: the nd.c exporter fills F-strides {4,8} for {2,4}
# (c_contig False: the cast gate + the pinned F tobytes truncation) ---
c.nd_set_order("F")
f = memoryview(c.NdBuf())
print("F1", f.ndim, f.shape, f.strides, f.nbytes, f.c_contiguous,
      f.f_contiguous, f.contiguous)
row("F tobytes", lambda: f.tobytes().hex())
row("F tolist", lambda: f.tolist())
row("F m[1,2]", lambda: f[1, 2])
row("F cast B", lambda: f.cast("B"))
row("F hash", lambda: hash(f.toreadonly()))
c.nd_set_order("C")
