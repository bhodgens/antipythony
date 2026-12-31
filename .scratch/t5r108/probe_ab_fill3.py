import sys
sys.path.insert(0, "/tmp/r108np")
import numpy as np
a = np.arange(2, dtype=np.float64)
print("DOT-ARANGE-F64", repr(a.dot(a)))     # 1.0 expected if f64 gemv works on numpy-filled data
af = np.arange(2, dtype=np.float32)
print("DOT-ARANGE-F32", repr(af.dot(af)))   # 1.0 expected
