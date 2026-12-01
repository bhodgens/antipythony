import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
lines = []

def probe(label, fn):
    try:
        lines.append(f"{label}={fn()}")
    except Exception as e:
        lines.append(f"{label}=RAISE {type(e).__name__}: {e}")

# The pybind enum class token face (gh #95): reached through the same
# path the torch chain uses. Standalone: import torch._C and probe a
# pybind class found via the module walk (works on both runtimes even
# when the exact attribute name differs).
try:
    import torch._C as C
    # Find a pybind class token deterministically: the enum class whose
    # tp_name is torch._C._onnx.TensorProtoDataType is exposed as
    # C._onnx.TensorProtoDataType? On CPython it lives inside the _onnx
    # submodule; the dir() walk below mirrors torch/__init__.py's loop.
    found = None
    for n in dir(C):
        o = getattr(C, n)
        if type(getattr(type(o), "__name__", "")) is str and type(o).__name__ == "pybind11_type":
            found = (n, o)
            break
    if found is None:
        lines.append("NO_PYBIND_CLASS")
    else:
        n, o = found
        probe(f"pybindclass:{n}:__qualname__", lambda: repr(o.__qualname__))
        probe(f"pybindclass:{n}:__name__", lambda: repr(o.__name__))
        probe(f"pybindclass:{n}:__module__", lambda: repr(o.__module__))
        probe(f"pybindclass:{n}:repr", lambda: repr(o)[:80])
except Exception as e:
    lines.append(f"IMPORT-FAIL {type(e).__name__}: {e}")

for l in lines:
    print(l, flush=True)
