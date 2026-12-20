# gh439_driver.py — gh #439 (bf_getbuffer band) differential driver: the
# memoryview/buffer interplay the issue repro names, plus the writable
# view assignment face it exercises. Runs byte-identical under
# antipythony (release binary) and CPython 3.14.
#
# RED (pre-fix, antipythony arm): mv[0] = 72 over a bytearray-backed
# view raised "BufferError: memoryview: invalid assignments on casted/1-d
# views (v0)"; bytearray mutation visibility (row E) never reached the
# view; array.array views were read-only; element-view slices were
# byte-faced-restricted. GREEN: byte-exact vs expected/.
#
# Error arms print class+str(e) — the exact CPython 3.14.7 texts.
ba = bytearray(b"hello")
mv = memoryview(ba)
mv[0] = 72
print("A", bytes(ba))
mv[1:3] = b"EL"
print("B", bytes(ba))
mv[3:5] = bytearray(b"lo")
print("C", bytes(ba))
try:
    mv[0:2] = 5
except TypeError as e:
    print("D", e)
try:
    mv[0:2] = b"abc"
except ValueError as e:
    print("E", e)
ro = memoryview(ba).toreadonly()
try:
    ro[0] = 65
except TypeError as e:
    print("F", e)
try:
    del mv[0]
except TypeError as e:
    print("G", e)
try:
    del mv[0:2]
except TypeError as e:
    print("H", e)
try:
    mv[0] = b"A"
except TypeError as e:
    print("I", e)
try:
    mv[0] = 300
except ValueError as e:
    print("J", e)
try:
    mv[0] = "a"
except TypeError as e:
    print("K", e)
try:
    mv[99] = 1
except IndexError as e:
    print("L", e)
try:
    mv[::2] = b"xy"
except ValueError as e:
    print("M", e)
try:
    mv[0:2] = memoryview(b"xy")
    print("N", bytes(ba))
except Exception as e:
    print("N FAIL", type(e).__name__, e)
# Live visibility: mutating the bytearray shows through the view.
ba[0] = ord("J")
print("O", bytes(mv), mv.tobytes(), mv[0])
# bytes(mv) snapshots.
snap = bytes(mv)
ba[1] = ord("A")
print("P", snap, bytes(mv))
# Writable array.array views: element-unit item assignment + slicing.
import array

a = array.array("i", [1, 2, 3])
av = memoryview(a)
print("Q", av.format, av.itemsize, av.nbytes, len(av), av.tolist(), av.readonly)
av[0] = 9
print("R", a.tolist(), av.tolist())
sv = av[1:]
print("S", sv.tolist(), len(sv), sv.nbytes)
try:
    av[0] = b"x"
except TypeError as e:
    print("T", e)
# cast('B') round trip over a writable exporter.
c = memoryview(bytearray(b"abcdef")).cast("B")
c[0] = 65
print("U", c.tobytes())
# bytes-over-mv + eq keep the pre-existing faces.
print("V", bytes(memoryview(b"xy")), memoryview(ba) == memoryview(bytes(ba)))
