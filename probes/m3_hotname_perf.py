"""M3 hot name-path perf probe (L12 evidence): closure-heavy nested defs
in hot loops + global-heavy loop; prints wall times. RSS measured externally."""
import time

t0 = time.perf_counter()

def maker(base):
    acc = []
    def step(i):
        acc.append(i + base)
        return i
    return step, acc

steps = []
for k in range(1000):
    steps.append(maker(k))
total = 0
for rep in range(30):
    for fn, _acc in steps:
        total += fn(rep)

t1 = time.perf_counter()

# global-heavy: reads a module global in a tight loop
GLOB = 12345
s = 0
for i in range(300_000):
    s += GLOB % 100

t2 = time.perf_counter()
print(f"total {total} s {s}")
print(f"t_closures {t1 - t0:.3f} t_globals {t2 - t1:.3f}")
