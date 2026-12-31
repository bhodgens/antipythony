import sys
sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
from numpy._core import overrides
D = overrides._ArrayFunctionDispatcher
print("disp:", D)
d = D(None, 42)
print("impl attr:", getattr(d, "_implementation", "MISSING"))
print("dict:", getattr(d, "__dict__", None))
print("type:", type(d).__name__)
