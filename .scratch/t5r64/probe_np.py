import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
import numpy as np
print("NUMPY-OK", np.__version__)
a = np.zeros(3, dtype=np.float32)
print("zeros-f32:", a.dtype, a.shape)
print("f32 scalar:", np.float32(1.5) + np.ones(2, dtype=np.float64))
print(np.arange(5).sum(), np.linspace(0,1,5))
