# t5mddict differential driver — the T5 R6 manageddict/unstable band
# (fix-t5-r6). Runs byte-identical under antipythony (t5mddict extension
# via build-ext) and CPython 3.14 (t5mddict_cpython.so, same source
# compiled against Python.h). The DRIVER builds every runtime object
# (instance / int / code objects) in Python — no exec dependency in the
# extension face. The two families run as separate probe calls.
import importlib.util
import os
import sys

sys.path.insert(0, ".")

if os.environ.get("T5MDDICT_CPYTHON_RUN"):
    spec = importlib.util.spec_from_file_location(
        "t5mddict", "./t5mddict_cpython.so"
    )
    w = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(w)
else:
    import t5mddict as w


class C:
    pass


inst = C()
inst.x = 1
inst.y = 2
inst.z = 3

code1 = compile("pass", "<u>", "exec")
code2 = compile("pass", "<v>", "exec")

print(w.probe_managed(inst, 7))
print(w.probe_unstable(code1, code2, []))
print("DRIVER-DONE")
