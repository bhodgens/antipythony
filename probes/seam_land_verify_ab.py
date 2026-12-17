#!/usr/bin/env python3
"""Verify-run A/B under the adaptive tier (where the seam is consulted).
Shapes: jit-routed callee (deep_locals, wrapped driver), module-level def
(no jit route). 9 interleaved legs each, median+min, us/call from the probe.
"""
import os, subprocess, tempfile, statistics

BIN = "/Volumes/tmp/aptarget/seam-land/release/antipythony"

DEEP_WRAPPED = r"""
def f(a, b):
    v1 = a + 1
    v2 = v1 + b
    v3 = v2 * 2
    v4 = v3 - a
    v5 = v4 + 1
    v6 = v5 * b
    return v6
def driver():
    import time
    s = 0
    t0 = time.perf_counter()
    for _ in range(500000):
        s = (s + f(s, 3)) % 1000003
    t1 = time.perf_counter()
    print(f"{(t1-t0)/500000*1e6:.4f} {s}")
driver()
"""
ONEARG_WRAPPED = r"""
def f(x):
    return x
def driver():
    import time
    t0 = time.perf_counter()
    for _ in range(500000):
        f(1)
    t1 = time.perf_counter()
    print(f"{(t1-t0)/500000*1e6:.4f}")
driver()
"""
MODULE_1ARG = r"""
def f(x):
    return x
import time
t0 = time.perf_counter()
for _ in range(500000):
    f(1)
t1 = time.perf_counter()
print(f"{(t1-t0)/500000*1e6:.4f}")
"""

def body_us(src, plan, tier=True):
    env = dict(os.environ)
    for k in ("APX_CALL_PLAN", "APX_TIER"): env.pop(k, None)
    if tier: env["APX_TIER"] = "adaptive"
    if plan: env["APX_CALL_PLAN"] = "1"
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False) as fh:
        fh.write(src); p = fh.name
    try:
        r = subprocess.run([BIN, "run", p], capture_output=True, text=True, env=env, timeout=300)
    finally:
        os.unlink(p)
    assert r.returncode == 0, r.stderr[-400:]
    toks = r.stdout.split()
    return float(toks[0]), toks[-1]

def measure(name, src, tier=True):
    off, on, tails = [], [], set()
    for _ in range(9):
        o, to = body_us(src, False, tier); off.append(o); tails.add(to)
        n, tn = body_us(src, True, tier);  on.append(n);  tails.add(tn)
    rm = statistics.median(on)/statistics.median(off)
    rn = min(on)/min(off)
    print(f"{name}: off_med={statistics.median(off):.3f} on_med={statistics.median(on):.3f} "
          f"off_min={min(off):.3f} on_min={min(on):.3f} ratio_med={rm:.4f} ratio_min={rn:.4f} "
          f"tails_identical={'yes' if len(tails)==1 else 'NO:'+str(tails)}")
    return rm, rn

measure("jit-routed deep-locals (adaptive)", DEEP_WRAPPED, tier=True)
measure("jit-routed def-1arg (adaptive)", ONEARG_WRAPPED, tier=True)
measure("module-level def-1arg (adaptive tier)", MODULE_1ARG, tier=True)
measure("module-level def-1arg (default tier)", MODULE_1ARG, tier=False)
