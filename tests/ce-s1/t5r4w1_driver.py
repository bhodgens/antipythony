# t5r4w1 differential driver — the T5 R4 wave-1 slice of the S1-wrapper
# band (bytes/complex/error/long-numeric wrappers). Runs byte-identical
# under antipythony (t5r4w1 extension via build-ext) and CPython 3.14
# (same source compiled against Python.h).
import sys

sys.path.insert(0, ".")
import t5r4w1 as w

print(w.probe())
print(w.probe2())
print(w.probe3())
print(w.probe4())
print(w.probe5())
print(w.probe6())
print(w.probe7())
print(w.probe8())
print(w.probe9())
print(w.probe10())
print(w.probe11())
print(w.probe12())
print(w.probe13())
e1 = ValueError("ctx-src")
e2 = ValueError("has-ctx")
print(w.probe14(e1, e2))
print("E1b", type(e2.__context__).__name__, str(e2.__context__))
print("DONE")
