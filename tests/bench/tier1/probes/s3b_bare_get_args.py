# bare-get VALUE shape with ARG-PARAM fn (the pc_s3_fused_loop shape but the
# loop is the WORKLOAD body — dispatch shape that tiers up per gh196 record)

def loop(d, keys):
    hit = 0
    for k in keys:
        hit += d.get(k)
    return hit


keys = [(i * 2654435761 % (1 << 40)) for i in range(6144)]
d = {}
for k in keys:
    d[k] = k
total = 0
for _ in range(6):
    total = loop(d, keys)
print("t", total == sum(keys))
import time
best = float("inf")
for _ in range(5):
    t0 = time.perf_counter()
    loop(d, keys)
    best = min(best, time.perf_counter() - t0)
print("best_s", round(best, 8))
