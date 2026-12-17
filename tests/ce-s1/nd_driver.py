# nd_driver.py — leaf slice-B/C (gh #439 residual) differential driver:
# N-D buffer fills (hand-filled 2-D slot exporter), FillContiguousStrides
# real 'C'/'F', IsContiguous ndim>1 truth table, FillInfo error dialect,
# and the slice-C helper tokens (PyMemoryView_Check/GET_BUFFER, legacy
# PyWeakref_GetObject, PyStructSequence_UnnamedField). Runs byte-identical
# under antipythony (nd.c via build-ext) and CPython 3.14 (same source vs
# Python.h).
#
# RED (pre-fix, antipythony arm): the extension does not even LINK (the
# helper tokens are absent from the binary); after linking, the Q1 FCS
# rows come back 1-D-stub-shaped and the Q2/Q3 'F' answers are wrong.
#
# All output rides Python prints (the C probes never printfs): one
# deterministic write order on both arms. Error arms print class+str(e).
import gc
import sys
import weakref

sys.path.insert(0, ".")
import nd as c

o = c.NdBuf()

# --- Q1: FillContiguousStrides — real 'C'/'F' multi-dim (oracle:
# abstract.c loops; 23130 = untouched tail slot, proving the bound).
print("Q1 C 2x4 isz4:", c.fcs(2, "2,4", 4, "C"))
print("Q1 F 2x4 isz4:", c.fcs(2, "2,4", 4, "F"))
print("Q1 C 3x4x5 isz4:", c.fcs(3, "3,4,5", 4, "C"))
print("Q1 F 3x4x5 isz4:", c.fcs(3, "3,4,5", 4, "F"))
print("Q1 C 1d7 isz7:", c.fcs(1, "7", 7, "C"))
print("Q1 F 1d7 isz7:", c.fcs(1, "7", 7, "F"))
print("Q1 badfort Q:", c.fcs(2, "2,4", 4, "Q"))
print("Q1 nd0:", c.fcs(0, "2,4", 4, "C"))

# --- Q2: IsContiguous truth table (abstract.c _IsCContiguous/_IsF:
# len==0, strides NULL, shape<=1 slack, suboffsets veto)
print("Q2 2dC{16,4}:", c.ic(2, 4, 8, "2,4", "16,4", "NONE"))
print("Q2 2dF{4,8}:", c.ic(2, 4, 8, "2,4", "4,8", "NONE"))
print("Q2 2dJ{20,4}:", c.ic(2, 4, 8, "2,4", "20,4", "NONE"))
print("Q2 2d nullstrides:", c.ic(2, 4, 8, "2,4", "NONE", "NONE"))
print("Q2 1d itemstrides:", c.ic(1, 4, 8, "8", "4", "NONE"))
print("Q2 1d nullstrides:", c.ic(1, 4, 8, "8", "NONE", "NONE"))
print("Q2 0d:", c.ic(0, 4, 1, "NONE", "NONE", "NONE"))
print("Q2 len0:", c.ic(2, 4, 0, "0,4", "16,4", "NONE"))
print("Q2 suboffsets:", c.ic(2, 4, 8, "2,4", "16,4", "-1,-1"))
print("Q2 shape<=1 {4,4}:", c.ic(2, 4, 8, "1,2", "4,4", "NONE"))
print("Q2 isz1 {4,1}:", c.ic(2, 1, 8, "2,4", "4,1", "NONE"))
print("Q2 isz1 {1,2}:", c.ic(2, 1, 8, "2,4", "1,2", "NONE"))

# --- Q3: the N-D slot exporter roundtrip (slice-A plumbing carries the
# bf_getbuffer slot; the fill itself is the slice-B hand-fill idiom).
c.nd_set_order("C")
print("Q3 C RECORDS_RO:", c.nd_probe(o, 0x0010 | 0x0008 | 0x0004))
print("Q3 C ND only:", c.nd_probe(o, 0x0008))
print("Q3 C STRIDED_RO:", c.nd_probe(o, 0x0010 | 0x0008))
print("Q3 C SIMPLE:", c.nd_probe(o, 0))
c.nd_set_order("F")
print("Q3 F RECORDS_RO:", c.nd_probe(o, 0x0010 | 0x0008 | 0x0004))
# demand errors ride the driver's except (class+text pinned; F-layout
# refuses the C-demand, answers the F-demand).
for name, flags in (("C-contig", 0x0020 | 0x0018), ("F-contig", 0x0040 | 0x0018),
                    ("ANY", 0x0080 | 0x0018)):
    try:
        r = c.nd_probe(o, flags)
        print("Q3e", name, "no-raise", r)
    except Exception as e:
        print("Q3e", name, type(e).__name__ + ":", e)
c.nd_set_order("C")
for name, flags in (("C-contig", 0x0020 | 0x0018), ("F-contig", 0x0040 | 0x0018),
                    ("ANY", 0x0080 | 0x0018)):
    try:
        r = c.nd_probe(o, flags)
        print("Q3eC", name, "no-raise", r)
    except Exception as e:
        print("Q3eC", name, type(e).__name__ + ":", e)

# --- Q4: payload (non-slot) path stays honest 1-D.
print("Q4 bytes RECORDS_RO:", c.bytes_probe(b"abcdefgh", 0x0010 | 0x0008 | 0x0004))
print("Q4 bytearray CONTIG:", c.bytes_probe(bytearray(b"abcd"), 0x0008 | 0x0001))

# --- Q5: FillInfo dialect arms ---
try:
    c.fi_nullview()
    print("Q5 nullview no-raise")
except Exception as e:
    print("Q5 nullview", type(e).__name__ + ":", e)
try:
    r = c.fi_readflag()
    print("Q5 readflag rc:", r)
except Exception as e:
    print("Q5 readflag", type(e).__name__ + ":", e)
try:
    r = c.fi_writeflag()
    print("Q5 writeflag rc:", r)
except Exception as e:
    print("Q5 writeflag", type(e).__name__ + ":", e)

# --- Q6: slice-C PyMemoryView_Check / PyMemoryView_GET_BUFFER ---
ba = bytearray(b"0123456789AB")
mv = memoryview(ba)
print("Q6 check mv:", c.mv_check(mv))
print("Q6 check bytes:", c.mv_check(b"xx"))
print("Q6 check int:", c.mv_check(5))
print("Q6 getbuf mv(B):", c.mv_getbuf(mv))
mvs = memoryview(b"hello")
print("Q6 getbuf ro:", c.mv_getbuf(mvs))
mvr = mvs[1:4]
print("Q6 getbuf slice:", c.mv_getbuf(mvr))
try:
    c.mv_getbuf(b"x")
    print("Q6 getbuf non-mv no-raise")
except TypeError as e:
    print("Q6 getbuf non-mv TypeError:", e)

# --- Q7: slice-C legacy PyWeakref_GetObject ---
class T:
    pass

t = T()
w = weakref.ref(t)
got = c.wr_getobj(w)
# identity: on CPython ptr-identity holds; on the shim each GetRef mints
# a fresh handle (the weakdict W1 precedent) — value-level comparison.
print("Q7 live type:", type(got).__name__, repr(got) == repr(t))
t2 = T()
w2 = weakref.ref(t2)
del t2
gc.collect()
got2 = c.wr_getobj(w2)
print("Q7 dead is None:", got2 is None)
try:
    c.wr_getobj(42)
    print("Q7 non-weakref no-raise")
except Exception as e:
    print("Q7 non-weakref", type(e).__name__ + ":", e)
try:
    c.wr_getobj(None)
    print("Q7 None no-raise")
except Exception as e:
    print("Q7 None", type(e).__name__ + ":", e)

# --- Q8: slice-C UnnamedField token ---
print("Q8 unnamed:", c.unnamed_field())

# --- Q9: stdlib-side roundtrip of the exported N-D view: memoryview(o)
# shape/strides via GET_BUFFER after slice-B fills are real.
# (RECORDED OUT OF PIN: memoryview-of-slot-instance rides the ap-run
# payload face — sibling-owned, the slice-A verdict's honest stop. The
# C-side GET_BUFFER probe Q6 is the in-scope roundtrip.)

print("END")
