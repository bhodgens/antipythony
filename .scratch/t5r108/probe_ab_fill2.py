import sys
sys.path.insert(0, "/tmp/r108np")
import numpy as np
a = np.arange(2)     # numpy's own fill: [0,1] - dot = 1
print("DOT-ARANGE", repr(a.dot(a)))
a.fill(3)            # our face: [3,3] - dot = 18
print("DOT-AFTER-FILL", repr(a.dot(a)))
