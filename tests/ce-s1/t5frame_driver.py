# t5frame differential driver — the T5 frame-eval introspection band
# (fix-t5-frameval). Runs byte-identical under antipythony (t5frame
# extension via build-ext) and CPython 3.14 (t5frame_cpython.so, same
# source compiled against Python.h).
import builtins
import importlib.util
import os
import sys

sys.path.insert(0, ".")

if os.environ.get("T5FRAME_CPYTHON_RUN"):
    # The CPython arm: load the Python.h-compiled twin by explicit path.
    spec = importlib.util.spec_from_file_location(
        "t5frame", "./t5frame_cpython.so"
    )
    w = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(w)
else:
    import t5frame as w


# P1 inside a FUNCTION frame: the probed local lives in THIS frame.
def in_frame():
    apx_local = 42
    print(w.probe_in_frame())
    # Python-level identity pins (the runtime-object contract; C-pointer
    # identity across CeHandle mints is not comparable).
    b = w.getbuiltins()
    print("P1b builtins-is-dict-identity=", b is builtins.__dict__, sep="")
    f = w.getframe()
    mine = sys._getframe(0)
    print("P1b frame-is-current=", f is mine or (f is not None and f.f_code.co_name == mine.f_code.co_name), sep="")
    # Fresh dict per call inside a FUNCTION frame (CPython 3.14 dialect).
    fl1 = w.getframelocals()
    fl2 = w.getframelocals()
    print("P1c fn-locals-fresh=", fl1 is not fl2, sep="")


# P2: the code object the addr2line probe walks. A REAL module-level def
# in THIS driver file (one statement per line) — every interior line is
# confined to the def-line window on both runtimes. (The exact per-offset
# line values are runtime-internal — see NEXT-T5-FRAMEVAL.md.)
def pf():
    a = 1
    b = 2
    return a + b


in_frame()
print(w.probe_addr2line(pf.__code__))

# P1 again at MODULE level (GetFrameLocals answers the globals dict ITSELF;
# GetFrame answers the module frame on both runtimes).
print(w.probe_in_frame())
bm = w.getbuiltins()
print("P4 module-builtins-is-dict-identity=", bm is builtins.__dict__, sep="")
ml1 = w.getframelocals()
ml2 = w.getframelocals()
print("P4 module-locals-identity=", ml1 is ml2, sep="")

print(w.probe_setprofile())
print("DONE")
