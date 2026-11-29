# t5r4w4 differential driver — the T5 R4 wave-4 slice of the S1-wrapper
# band (call/unicode/format-string wrappers). Runs byte-identical under
# antipythony (t5r4w4 extension via build-ext) and CPython 3.14.
import sys

sys.path.insert(0, ".")
import t5r4w4 as w

print(w.probe())
print(w.probe2())
print(w.probe3())
print(w.probe4())
print(w.probe5())
print(w.probe6())
print(w.probe7())
print(w.probe8())
print(w.probe9())
print("DONE")
