import sys
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
try:
    import numpy as np
except Exception as e:
    print("IMPORT-WALL", type(e).__name__)
    np = sys.modules.get("numpy")
    if np is None:
        try:
            import importlib
            np = importlib.import_module("numpy")
            print("REIMPORT-OK")
        except Exception as e2:
            print("REIMPORT-WALL", type(e2).__name__)
            sys.exit(3)
print("HAVE-NP")
x = np.ones(2, dtype=np.float32)
print("XV", repr(x[0]), repr(x[1]))
r = x.dot(x)
print("DOT", repr(r))
