import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
import numpy as np
try:
    x = np.ones(2, dtype=np.float32)
    r = x.dot(x)
    print("dot returned:", type(r), repr(r))
    if isinstance(r, float):
        print("PASS", r)
except Exception as e:
    print("EXC", type(e).__name__, e)
