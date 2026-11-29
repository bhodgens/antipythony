# t5thread differential driver — the T5 R7 threadstate/tss/interp band
# (fix-t5-r7). Runs byte-identical under antipythony (t5thread extension
# via build-ext) and CPython 3.14 (t5thread_cpython.so, same source
# compiled against Python.h).
import importlib.util
import os
import sys

sys.path.insert(0, ".")

if os.environ.get("T5THREAD_CPYTHON_RUN"):
    # The CPython arm: load the Python.h-compiled twin by explicit path.
    spec = importlib.util.spec_from_file_location(
        "t5thread", "./t5thread_cpython.so"
    )
    w = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(w)
else:
    import t5thread as w

print(w.probe())
print("DRIVER-DONE")
