import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/lib/python3.14")   # stdlib fallback for missing vendored modules
try:
    import torch
    print("TORCH-IMPORT-OK", torch.__version__)
except Exception as e:
    import traceback; traceback.print_exc()
    print("TORCH-FAIL", type(e).__name__, str(e)[:300])
