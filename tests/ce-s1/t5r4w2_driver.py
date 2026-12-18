# t5r4w2 differential driver — the T5 R4 wave-2 slice of the S1-wrapper
# band (module/import/function/iter/mapping wrappers). Runs byte-identical
# under antipythony (t5r4w2 extension via build-ext) and CPython 3.14.
import sys

sys.path.insert(0, ".")
import t5r4w2 as w

print(w.probe())
print(w.probe2())
print(w.probe3())
print(w.probe4())
print(w.probe5())
print(w.probe6())
print(w.probe7())
print(w.probe8())
print(w.probe9())
def q(a=3):
    pass
print(w.probe10(q))
print(w.probe11())
print("DONE")
