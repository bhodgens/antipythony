import sys
sys.path.insert(0, "/tmp/r108np")
import numpy as np
x = np.ones(2, dtype=np.float32)
r = x.dot(x)
print("DOT-F32", repr(r))
e = np.empty(2, dtype=np.int64)
e.fill(5)
print("DOT-I64-FILL5", repr(e.dot(e)))
