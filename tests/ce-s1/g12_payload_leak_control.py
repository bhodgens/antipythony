# G12 control — the SAME loop with a pure-Python class of the same name, so
# RSS(basicsize-0 C type) - RSS(control) isolates the value_map/registry
# retention (the non-C half of the leak).
import gc
import os

N = int(os.environ.get("N", "5000"))


class Big:
    pass


for i in range(N):
    o = Big()
    o = None
gc.collect()
print("N", N, "kind control", flush=True)
