# Cites: S-01-17, S-01-40/41 (repr rules); GitHub issue #6 (byte-divergence)
# Pins: bytearray.fromhex / bytearray() ctor return BYTEARRAY values —
# repr carries the bytearray(...) prefix, type name is bytearray, len/index/
# eq/hash-bytes semantics. RED-first: the wave-1 build returned bytes-backed
# values (b'ab') here.
import binascii
print(bytearray.fromhex("61 62"))
print(repr(bytearray.fromhex("61 62")))
print(type(bytearray(b"")).__name__)
b = bytearray(b"abc")
print(b, len(b), b[0], b == b"abc")
try:
    hash(b)
except TypeError as e:
    print("unhashable:", e)
print(bytearray(3), bytearray([1, 2]))
print(binascii.a2b_qp(b"=41"))
