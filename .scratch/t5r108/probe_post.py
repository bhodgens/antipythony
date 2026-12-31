import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
try:
    import numpy as np
except Exception as e:
    print("IMPORT-WALL", type(e).__name__)
    # numpy partially initialized; try reaching the module
    import sys as _s
    np = _s.modules.get("numpy")
    if np is None:
        print("NO-NUMPY-MODULE")
        _s.exit(3)
print("HAVE-NP", np is not None)
x = np.ones(2, dtype=np.float32)
print("XV", repr(x[0]), repr(x[1]))
r = x.dot(x)
print("DOT", repr(r))
