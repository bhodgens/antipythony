import sys

s = "héllo→w"
out = []
for ch in s:
    out.append(ch)
print("".join(out))
print(type(s[0]).__name__, type(list(iter(s))[0]).__name__)
print(list(iter(s)) == [c for c in s])
big = "ab" * 20000
n = 0
for c in big:
    n += 1
print("bigstr count", n)

b = b"\x00\x01\xffabc"
print(list(iter(b)))
print(type(list(iter(b))[0]).__name__)
bb = bytes(range(256))
tot = 0
for x in bb:
    tot += x
print("bigbytes sum", tot)

st = {1, "two", (3, 4), 5.5}
got = set()
for e in st:
    got.add(e)
print(got == st, len(got))
print(sorted(type(e).__name__ for e in st))
fs = frozenset([7, 8, 9])
acc = 0
for e in fs:
    acc = acc + e
print("frozen sum", acc)
print(list(iter(frozenset())))

su = "a\ud800b"
parts = [c for c in su]
print(len(parts), [hex(ord(c)) for c in parts])

try:
    print(no_such_global_xyz)
except NameError as e:
    print("NameError", str(e)[:40])

import asyncio


async def agen():
    for i in range(3):
        yield i * 10


async def main():
    total = 0
    async for v in agen():
        total += v
    return total


print("agen total", asyncio.run(main()))


class AIter:
    def __init__(self, n):
        self.n = n
        self.i = 0

    def __aiter__(self):
        return self

    async def __anext__(self):
        if self.i >= self.n:
            raise StopAsyncIteration
        self.i += 1
        return self.i


async def main2():
    vals = []
    async for v in AIter(4):
        vals.append(v)
    return vals


print("aiter vals", asyncio.run(main2()))


async def agen2():
    yield "x"
    yield "y"
    yield "z"


async def main3():
    seen = []
    async for v in agen2():
        seen.append(v)
        if v == "y":
            break
    return seen


print("agen break", asyncio.run(main3()))

import json, os, re
print("mods ok", json.__name__, os.getpid() >= 0, re.__name__)
import collections
print("Counter", collections.Counter("ab")["a" + ""])
import importlib
print("importlib mod", importlib.import_module("math").sqrt(4))

d = {"a": 1, "b": 2}
ks = d.keys()
vs = d.values()
its = d.items()
d["c"] = 3
del d["a"]
print("keys", list(ks))
print("vals", list(vs))
print("items", list(its))
print("len", len(ks), len(vs), len(its))
print("truthy", bool(ks))
e = {}
ev = e.keys()
print("empty", bool(ev), len(ev), list(ev))
dd = {1: 2, 3: 4}
print(repr(dd.keys()))
print(repr(dd.values()))
print(repr(dd.items()))
print(repr({}.keys()))
print("b" in ks, "a" in ks, "z" in ks)
d2 = {1: 1}
kv = d2.keys()
l1 = list(kv)
d2[2] = 2
l2 = list(kv)
print("two iters", l1, l2, l1 != l2)
print(dict(dd.items()))
print(dict(dd))
print(sorted(dd.keys()))
print(sum(dd.values()))
