import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
import numpy as np
x = np.ones(2, dtype=np.float32)
print("XDATA", hex(id(x)))
print("XV", x[0], x[1])
r = x.dot(x)
print("DOT", repr(r))
