import sys
sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
import sys, numpy as np
print("python", sys.version.split()[0])
print("numpy", np.__version__)
# The classic wall: _sanity_check's "Cannot interpret" TypeError band.
a = np.zeros(3, dtype=np.float32)
print("zeros float32:", a)
print("a.dtype:", a.dtype)
x = np.float32(1.5)
print("scalar:", x, x.dtype)
b = a + x
print("add:", b)
c = np.empty((2,2), dtype=np.int8)
print("empty int8:", c)
print("int8 scalar:", np.int8(7))
d = np.array([1,2,3], dtype=np.int64) + np.int64(10)
print("int64 add:", d)
print("VERSION-BANNER-OK")
