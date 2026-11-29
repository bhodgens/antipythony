# t5small differential driver — the T5 small-items band (unicode
# classifiers / data-cell tokens / sound object-core subset). Runs
# byte-identical under antipythony (t5small extension via build-ext) and
# CPython 3.14 (t5small_cpython.so, same source compiled against
# Python.h).
import importlib.util
import os
import sys

sys.path.insert(0, ".")

if os.environ.get("T5SMALL_CPYTHON_RUN"):
    # The CPython arm: load the Python.h-compiled twin by explicit path.
    spec = importlib.util.spec_from_file_location(
        "t5small", "./t5small_cpython.so"
    )
    w = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(w)
else:
    import t5small as w


class Base:
    def the_member(self):
        return 1


class Sub(Base):
    pass


print(w.probe_classify(), end="")
print(w.probe_tokens())
print(w.probe_objcore())
print(w.probe_dealloc())
# _PyType_Lookup over a live class hierarchy: direct hit + MRO walk.
print("lookup direct:", w.typelookup(Base))
print("lookup mro:", w.typelookup(Sub))
print("DONE")
