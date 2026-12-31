#!/usr/bin/env python3
"""Dict-heavy microbench: measures dict operation wall-clock per phase.

Phases:
  insert : 100,000 int-key inserts
  lookup : 100,000 hits   (d[k] in try/except-free .get path measured via d[k] hits)
  miss   : 100,000 misses (d.get(k) on absent keys)
  iterate: sum() over 100,000 keys
  delete : 50,000 deletions

Usage: bench-dict.py <interp-cmd...>
Prints one JSON line per phase group at the end.
"""
import json
import sys
import time

N = 100_000
DEL_N = 50_000
MISS_N = 100_000
ITERS = 5


def bench_once():
    results = {}

    # insert
    d = {}
    ks = list(range(N))
    t0 = time.perf_counter()
    for k in ks:
        d[k] = k
    t1 = time.perf_counter()
    results["insert"] = (t1 - t0, len(d))

    # lookup hits (d[k])
    s = 0
    t0 = time.perf_counter()
    for k in ks:
        s += d[k]
    t1 = time.perf_counter()
    results["lookup_hit"] = (t1 - t0, s)

    # lookup misses (d.get on absent keys)
    c = 0
    t0 = time.perf_counter()
    for k in range(N, N + MISS_N):
        if d.get(k) is None:
            c += 1
    t1 = time.perf_counter()
    results["lookup_miss"] = (t1 - t0, c)

    # iterate
    t0 = time.perf_counter()
    total = 0
    for k in d:
        total += 1
    t1 = time.perf_counter()
    results["iterate"] = (t1 - t0, total)

    # delete
    t0 = time.perf_counter()
    for k in ks[:DEL_N]:
        del d[k]
    t1 = time.perf_counter()
    results["delete"] = (t1 - t0, len(d))

    return results


def main():
    # warmup (JIT tier caches, allocator pools)
    bench_once()

    agg = {}
    for i in range(ITERS):
        r = bench_once()
        for phase, (secs, check) in r.items():
            agg.setdefault(phase, []).append((secs, check))

    lines = []
    for phase, runs in agg.items():
        secs_sorted = sorted(s for s, _ in runs)
        med = secs_sorted[len(secs_sorted) // 2]
        checks = {c for _, c in runs}
        lines.append(json.dumps({
            "phase": phase,
            "median_secs": med,
            "ns_per_op": med / (N if phase != "delete" else DEL_N) * 1e9,
            "runs": [round(s, 6) for s, _ in runs],
            "checks_ok": len(checks) == 1,
        }))
    out = "{" + ", ".join('"%s": %s' % (json.loads(l)["phase"], l) for l in lines) + "}"
    print(out)


if __name__ == "__main__":
    main()
