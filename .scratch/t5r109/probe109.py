import sys, traceback
sys.path.insert(0, "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages")
try:
    import numpy as np
    print("IMPORT-OK")
except Exception as e:
    tb = traceback.format_exc()
    # keep only the last frames + message
    print("IMPORT-FAIL", type(e).__name__)
    print("MSG:", str(e)[:500])
    lines = tb.splitlines()
    print("\n".join(l for l in lines if not l.startswith("  File \"/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_add"))[-1500:])
sys.exit(0)
