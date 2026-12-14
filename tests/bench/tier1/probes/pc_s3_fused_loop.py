import time


def loop(d, keys):
    hit = 0
    for k in keys:
        hit += d.get(k)
    return hit


keys = [(i * 2654435761 % (1 << 40)) for i in range(6144)]
d = {}
for k in keys:
    d[k] = k
total = loop(d, keys)
print("t", total == sum(keys))
best = float("inf")
for _ in range(5):
    t0 = time.perf_counter()
    loop(d, keys)
    best = min(best, time.perf_counter() - t0)
print("best_s", round(best, 8))
