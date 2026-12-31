import sys
sys.path.insert(0, "/tmp/r108np")
import numpy as np
e2 = np.empty(2, dtype=np.float64)
e2.fill(5.0)
print("DOT-F64-FILL5", repr(e2.dot(e2)))
