# Set iteration order is INTERNAL (C-26: hash-bucket order, unspecified).
# The corpus contract: iteration order matches s.iter().collect() (the
# elements_snapshot source), and every element appears exactly once.
# This probe asserts the SET-LEVEL facts that must byte-match CPython:
# membership, len, element types as a sorted multiset, and round-trip.
st = {1, "two", (3, 4), 5.5}
got = []
for e in st:
    got.append(e)
print(len(got), len(set(got)))
print(set(got) == st)
print(sorted(type(e).__name__ for e in got))
fs = frozenset([7, 8, 9])
acc = 0
for e in fs:
    acc = acc + e
print("frozen sum", acc)
print(list(iter(frozenset())))
print(1 in fs, 99 in fs)
big = set(range(1000))
c = 0
for e in big:
    c += 1
print("big count", c)
print(sum(big))
