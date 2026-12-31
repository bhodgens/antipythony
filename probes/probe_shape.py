
import numpy as np
x = np.array([1.0, 2.0, 3.0, 4.0])
print("LIST", repr(x.shape), repr(x.tolist()))
y = np.array((1.0, 2.0, 3.0, 4.0))
print("TUPLE", repr(y.shape), repr(y.tolist()))
z = np.array([1.0, 2.0, 3.0, 4.0], dtype=float)
print("LISTDT", repr(z.shape))
print("NPON", repr(np.ones(4).shape), repr(np.ones(4).tolist()))
