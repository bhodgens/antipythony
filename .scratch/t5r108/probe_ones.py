import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
import numpy as np
print("IMPORTED-NO-CHECK")
x = np.ones(2, dtype=np.float32)
print("ONES-OK")
print("XV", repr(x[0]), repr(x[1]))
