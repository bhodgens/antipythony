# t5efh differential driver — the T5 EFH eval-frame-hooks band
# (fix-t5-efh). Runs byte-identical under antipythony (t5efh extension
# via build-ext) and CPython 3.14 (t5efh_cpython.so, same source
# compiled against Python.h). The CPython standalone face uses the
# internal-API declarations from the C source (no extension import
# needed — the probe is pure C against libpython).
import importlib.util
import os
import sys

sys.path.insert(0, ".")

if os.environ.get("T5EFH_CPYTHON_RUN"):
    spec = importlib.util.spec_from_file_location("t5efh", "./t5efh_cpython.so")
    w = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(w)
else:
    import t5efh as w

print(w.probe())
print("DRIVER-DONE")
