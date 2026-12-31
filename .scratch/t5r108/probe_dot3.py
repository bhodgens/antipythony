import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
import numpy as np
x = np.array([3.0, 4.0], dtype=np.float32)
print("XV", x[0], x[1])
r = x.dot(x)
print("DOT", repr(r))
