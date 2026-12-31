import sys, faulthandler
faulthandler.enable()
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
import numpy as np
x = np.ones(2, dtype=np.float32)
print("XMARK ones", x.dtype)
r = x.dot(x)
print("XMARK dot", repr(r))
