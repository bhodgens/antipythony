import sys
sys.path.insert(0, "/tmp/r108np")
import numpy as np
a = np.arange(5)
af = a.astype(np.float32)
print("CAST-OK")
print("DOT-ARANGE-F32", repr(af.dot(af)))
