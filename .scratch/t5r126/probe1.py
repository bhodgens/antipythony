import numpy as np
print("IMPORT OK")
x = np.array([1.0, 2.0])
print("x+1:", x + 1.0)
m = np.array([[1.0, 2.0], [3.0, 4.0]])
print("m.sum:", m.sum())
print("m.prod:", m.prod())
r = m[0]
print("m[0]:", r)
print("m[0][0]:", r[0])
print("keepdims:", m.sum(keepdims=True))
y = np.array([1.0, 2.5])
print("astype:", y.astype(np.int64), y.astype(np.int64).dtype)
print("mean/max:", x.mean(), x.max())
