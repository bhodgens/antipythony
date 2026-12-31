import sys
sys.path.insert(0, "/tmp/r108np")
import numpy as np
x = np.ones(2, dtype=np.float32)
r = x.dot(x)
print("DOT", repr(r))
