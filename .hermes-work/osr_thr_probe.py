#!/usr/bin/env python3
"""OSR pin-threshold pricing probe: tiny-n repeated-call shapes.

Per-process: call bench fn CALLS times at size N, under
APX_TIER1_STATS=1 (pin lines) + APX_TIER_STATS=1 (compiles/execs).
Prints wall time of the whole call loop + the value of the last call.
Env: SHAPE (intsum|aug), N (per-call size), CALLS (number of calls).
"""
import os, sys, time

SHAPE = os.environ.get("SHAPE", "intsum")
N = int(os.environ.get("N", "50"))
CALLS = int(os.environ.get("CALLS", "2000"))

def bench_intsum(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total

def bench_aug(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total

fn = {"intsum": bench_intsum, "aug": bench_aug}[SHAPE]
expected = fn(N)
t0 = time.perf_counter()
r = 0
for _ in range(CALLS):
    r = fn(N)
dt = time.perf_counter() - t0
assert r == expected, f"diverge {r} != {expected}"
print(f"RESULT shape={SHAPE} n={N} calls={CALLS} wall={dt:.4f} last={r}")
