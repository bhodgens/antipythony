# G3 differential driver: an instance converted twice through two separate
# C-API calls must yield the same value both times (CPython-exact).
from g3conv import Box

b = Box(21)
print("G3-twice", b.twice())
print("G3-weight", b.weight)

b2 = Box(5)
print("G3-twice2", b2.twice())
print("G3-weight2", b2.weight)
