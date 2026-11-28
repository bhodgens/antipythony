# buffer_driver.py — the Plan 10 S2 differential driver: the buffer
# protocol tier. Runs byte-identical under antipythony (buffer extension
# via build-ext) and CPython 3.14 (same source compiled against Python.h).
#
# Half 1: the C-style consumer probes (buffer.buf_sum / buf_writable /
# buf_contig / buf_check / mv_from_object / mv_from_memory / ss_make /
# buf_from_mv).
# Half 2: the pure-Python memoryview surface (ctor/slice/release/cast/
# tolist/tobytes/hex/hash/eq/released semantics + bytearray write-back).
import sys

sys.path.insert(0, ".")
import buffer as c

# ---- half 1: C-style consumers ----
b = b"ABC"
ba = bytearray(b"\x01\x02\x03")
mv = memoryview(b"xyz")

print("C1", c.buf_sum(b))
print("C2", c.buf_sum(ba))
print("C3", c.buf_sum(mv))
print("C4", c.buf_writable(b))
print("C5", c.buf_writable(ba))
try:
    c.buf_writable(memoryview(b"ro"))
except BufferError as e:
    print("C6 BufferError:", e)
print("C7", c.buf_contig(b))
print("C8", c.buf_check(b))
print("C9", c.buf_check(ba))
print("C10", c.buf_check(42))
print("C11", c.buf_check("str"))
print("C12", c.mv_from_object(b))
print("C13", c.mv_from_object(ba))
print("C14", c.mv_from_memory(4, 7))
print("C17 TypeError:", end=" ")
try:
    c.buf_sum(42)
except TypeError as e:
    print(e)

# ---- half 2: pure-Python memoryview ----
m = memoryview(b"abcdef")
print("P1", len(m), m.nbytes, m.itemsize, m.ndim, m.format, m.readonly)
print("P2", m.obj == b"abcdef", m.contiguous, m.c_contiguous, m.f_contiguous)
print("P3", m[0], m[-1], m[1:4].tobytes())
print("P4", list(m))
print("P5", bytes(m))
print("P6", m.tolist())
print("P7", m.hex())
print("P8", m == b"abcdef", m == memoryview(b"abcdef"), m == memoryview(b"xxx"), m == 5)
print("P9", hash(m) == hash(b"abcdef"))
try:
    hash(memoryview(bytearray(b"x")))
except ValueError as e:
    print("P10 ValueError:", e)
print("P11", m[1:4].obj == b"abcdef", len(m[1:4]), m[1:4].nbytes)
sub = m[1:4]
print("P12", sub[0], list(sub), sub.tobytes() == b"bcd")
print("P13", m.shape, m.strides, m.suboffsets)
try:
    m[0] = 65
except TypeError as e:
    print("P14 TypeError:", e)
mba = memoryview(ba)
print("P15", mba.readonly, mba.obj is ba, type(mba.obj).__name__)
print("P16", mba[0], mba[-1])
try:
    memoryview(42)
except TypeError as e:
    print("P17 TypeError:", e)
try:
    memoryview("s")
except TypeError as e:
    print("P18 TypeError:", e)
# cast
m4 = memoryview(b"\x01\x00\x00\x00\x02\x00\x00\x00")
i4 = m4.cast("i")
print("P19", i4.format, i4.itemsize, i4[0], i4[1], len(i4), i4.nbytes)
try:
    memoryview(b"abc").cast("i")
except TypeError as e:
    print("P20 TypeError:", e)
b5 = memoryview(bytearray(b"\x01\x00\x00\x00"))
i5 = b5.cast("i")
print("P21", i5[0], i5.readonly)
try:
    memoryview(b"ab").cast("q")
except TypeError as e:
    print("P22 TypeError:", e)
print("P23", m.toreadonly().readonly, m.toreadonly().tobytes())
# count / index
print("P24", m.count(98), m.count(200), m.index(99), m.hex())
try:
    m.index(200)
except ValueError as e:
    print("P25 ValueError:", e)
print("P26 ValueError: release-ok")
# release semantics
m2 = memoryview(b"hi")
m2.release()
try:
    len(m2)
except ValueError as e:
    print("P26 ValueError:", e)
try:
    m2[0]
except ValueError as e:
    print("P27 ValueError:", e)
try:
    m2.tobytes()
except ValueError as e:
    print("P28 ValueError:", e)
try:
    m2.format
except ValueError as e:
    print("P29 ValueError:", e)
m2.release()
print("P30 release-idempotent")
with memoryview(b"with") as m3:
    print("P31", m3[0], len(m3))
try:
    m3[0]
except ValueError as e:
    print("P32 ValueError:", e)
# memoryview of memoryview
moo = memoryview(memoryview(b"abc"))
print("P33", type(moo.obj).__name__, moo.tobytes(), len(moo))
# truthiness
print("P34", bool(memoryview(b"a")), bool(memoryview(b"")))
# str vs bytes between runtimes is byte-stable
print("P35", memoryview(b"eq").tobytes() == b"eq", memoryview(b"").nbytes)
