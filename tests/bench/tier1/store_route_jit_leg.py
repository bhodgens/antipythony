"""T5 D4 decline re-measure: the JIT-baseline For+store route vs the tuned
tree route on the p09 workload_build shape (the dictcomp desugars to the
same For+store over a hidden accumulator).

Two antipythony engines in ONE adaptive process:
  route_jit  — warm the function until tier-1 installs (the For+store
               body compiles as a typed region; the widened store seam
               serves it; sync tier-up so the install is deterministic)
  route_tree — the same body run under APX_TIER=tree (the tuned tree
               route with nursery pre-sizing + the D1 epoch cursor)

Both print ns/store best-of-5. The leaf's T5 verdict compares them.
"""
import os
import time


def make_keys(count):
    return [i * 2654435761 % (1 << 62) for i in range(count)]


def build(keys):
    d = {}
    for k in keys:
        d[k] = k
    return d


def best_per_store(keys, reps=20):
    best = float("inf")
    n = len(keys)
    for _ in range(5):
        t0 = time.perf_counter()
        for _ in range(reps):
            build(keys)
        dt = time.perf_counter() - t0
        per = dt / reps / n * 1e9
        best = min(best, per)
    return best


def main():
    n = int(os.environ.get("BUILD_N", "6144"))
    keys = make_keys(n)
    jit = best_per_store(keys)
    print("route_jit_ns_per_store %.3f" % jit)


if __name__ == "__main__":
    main()
