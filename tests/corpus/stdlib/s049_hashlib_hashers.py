# Cites: S-05-4 (row hashlib); GitHub issue #5 (byte-divergence)
# Slice: stdlib-v1 (T-11, gates 02.08). Reference bytes pinned by
# /opt/homebrew/bin/python3.14 (3.14.7). RED-first: hash objects exposed
# digest/hexdigest as precomputed attrs; they are CALLABLE METHODS with a
# live update()/copy() state machine.
import hashlib
h = hashlib.md5(b"x")
print(type(h))
print(type(h.hexdigest))
print(h.hexdigest())
h.update(b"y")
print(h.hexdigest())
h2 = h.copy()
h2.update(b"z")
print(h2.hexdigest())
print(h.hexdigest())
print(h.digest())
print(h.name, h.digest_size, h.block_size)
print(hashlib.sha256(b"abc").hexdigest())
print(hashlib.sha1(b"").hexdigest())
try:
    h.update("str")
except TypeError as e:
    print("TypeError:", e)
try:
    h.update(1)
except TypeError as e:
    print("TypeError:", e)
try:
    h.update()
except TypeError as e:
    print("TypeError:", e)
print(hashlib.blake2s(b"a").hexdigest())
print(hashlib.blake2s(b"a", digest_size=8).hexdigest())
print(hashlib.blake2b(b"a", key=b"k").hexdigest())
print(hashlib.new("sha1", b"x").hexdigest())
k = hashlib.sha256(b"seed")
k2 = k.copy()
k.update(b"more")
print(k2.hexdigest() == hashlib.sha256(b"seed").hexdigest())
print(hashlib.shake_128(b"ab").hexdigest(8))
print(hashlib.shake_128(b"ab").digest(4))
