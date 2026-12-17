import sys, os
mode = os.environ.get("NP_MODE", "homebrew")
sys.path = [p for p in sys.path if 'site-packages' not in p]
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages" if mode == "homebrew" else "/Users/caimlas/.venv/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/lib/python3.14")
try:
    import numpy as np
    print("NUMPY", np.__version__, np.__file__)
    a = np.arange(4)
    print("ARR", a.sum())
except Exception as e:
    import traceback; traceback.print_exc()
    print("NUMPY-FAIL", type(e).__name__, str(e)[:300])
print("DONE")
