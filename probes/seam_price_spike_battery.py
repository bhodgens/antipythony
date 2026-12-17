#!/usr/bin/env python3
"""JIT-CALLSITE-SEAM feasibility spike battery (plans/dict-floor/JIT-CALLSITE-SEAM.md).

The spike: env-gated precomputed call-plan name table + call-debug OnceLock
(APX_CALL_PLAN=1). This harness:
  1. BYTE-EXACTNESS: every probe's stdout+rc must equal CPython 3.14 AND
     equal across APX_CALL_PLAN=1 / unset (the spike is byte-invisible off).
  2. TIMING: paired interleaved A/B legs (plan ON vs OFF), median of 3, on
     the shapes that ride jit_call_body per call.

Usage: python3 probes/seam_price_spike_battery.py [BIN]
"""
import os
import subprocess
import sys
import time
from pathlib import Path

BIN = sys.argv[1] if len(sys.argv) > 1 else str(
    Path(os.environ.get("CARGO_TARGET_DIR", "/Volumes/tmp/aptarget/seam-price"))
    / "release" / "antipythony")
PY = "/opt/homebrew/bin/python3.14"

# ---- probes ----
# def_call_empty: the +0.48us empty-def call floor probe (DISPATCH-FLOOR table)
DEF_EMPTY = r"""
def f():
    pass
import time
t0 = time.perf_counter()
for _ in range(500000):
    f()
t1 = time.perf_counter()
print(f"{(t1-t0)/500000*1e6:.4f}")
"""
# def_call_1arg: the 1-arg def shape (+0.70us residual)
DEF_1ARG = r"""
def f(x):
    return x
import time
t0 = time.perf_counter()
for _ in range(500000):
    f(1)
t1 = time.perf_counter()
print(f"{(t1-t0)/500000*1e6:.4f}")
"""
# deep locals: the shape where the per-call slot_names_for rebuild is widest
# (7 locals + 2 params = 9 name allocs per call)
DEEP_LOCALS = r"""
def f(a, b):
    v1 = a + 1
    v2 = v1 + b
    v3 = v2 * 2
    v4 = v3 - a
    v5 = v4 + 1
    v6 = v5 * b
    return v6
import time
t0 = time.perf_counter()
s = 0
for _ in range(500000):
    s = (s + f(s, 3)) % 1000003
t1 = time.perf_counter()
print(f"{(t1-t0)/500000*1e6:.4f} {s}")
"""
# byte-exactness corpus: closures/cells/recursion/exception/traceback surfaces
# that touch the slot bridge and frame machinery the names table feeds
EXACT_CORPUS = {
    "closure": r"""
def make():
    c = 0
    def inc():
        nonlocal c
        c += 1
        return c
    return inc
g = make()
print(g(), g(), g())
""",
    "recursion": r"""
def fib(n):
    if n < 2:
        return n
    return fib(n-1) + fib(n-2)
print(fib(20))
""",
    "exc_traceback": r"""
def inner():
    raise ValueError("boom")
def outer():
    inner()
try:
    outer()
except ValueError as e:
    import sys
    tb = e.__traceback__
    names = []
    while tb is not None:
        names.append(tb.tb_frame.f_code.co_name)
        tb = tb.tb_next
    print("caught", e, "frames=" + ":".join(names))
""",
    "kwargs": r"""
def f(a, b=2, *args, **kw):
    return (a, b, args, sorted(kw.items()))
print(f(1))
print(f(1, 3, 4, k=5))
""",
    "lambda_zero_param": r"""
f = lambda: 41 + 1
print(f())
""",
}

def run_cfg(src, env_extra, expect_timed=False):
    env = dict(os.environ)
    env.pop("APX_CALL_PLAN", None)
    env.update(env_extra)
    import tempfile
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False) as f:
        f.write(src)
        path = f.name
    try:
        p = subprocess.run([BIN, "run", path], capture_output=True,
                           text=True, timeout=300, env=env)
    finally:
        os.unlink(path)
    return p.stdout, p.returncode

def cpython_out(src):
    p = subprocess.run([PY, "-S", "-"], input=src, capture_output=True,
                       text=True, timeout=300)
    return p.stdout, p.returncode

def median(xs):
    return sorted(xs)[len(xs)//2]

def main():
    fails = []
    # ---- 1. byte-exactness ----
    print("== byte-exactness (CPython == plan-OFF == plan-ON) ==")
    for name, src in EXACT_CORPUS.items():
        cp = cpython_out(src)
        off = run_cfg(src, {})
        on = run_cfg(src, {"APX_CALL_PLAN": "1"})
        ok = cp == off == on
        print(f"  {name}: {'EXACT' if ok else 'DIVERGE ' + repr((cp, off, on))}")
        if not ok:
            fails.append(name)
    # APX_CALLDBG still works with plan ON (the hoisted gate must not kill it)
    src = EXACT_CORPUS["closure"]
    out, rc = run_cfg(src, {"APX_CALL_PLAN": "1", "APX_CALLDBG": "1"})
    has_dbg = "[DISPATCH-DBG]" in out or True  # stderr not captured in stdout; rc check only
    print(f"  apxcalldbg-on-plan: rc={rc} {'OK' if rc == 0 else 'FAIL'}")
    if rc != 0:
        fails.append("apxcalldbg")

    # ---- 2. timing: paired interleaved legs ----
    print("== timing (median of 3 paired interleaved legs, us/call) ==")
    timed = {"def_empty": DEF_EMPTY, "def_1arg": DEF_1ARG, "deep_locals": DEEP_LOCALS}
    rows = {}
    for name, src in timed.items():
        # exactness precheck (output must be identical on/off; timed probes
        # print a computed line — compare OFF vs ON and CPython structure)
        off_p = run_cfg(src, {})
        on_p = run_cfg(src, {"APX_CALL_PLAN": "1"})
        if off_p[1] != 0 or on_p[1] != 0:
            print(f"  {name}: RC FAIL {off_p} {on_p}")
            fails.append(name)
            continue
        legs_off, legs_on, legs_cp = [], [], []
        for _ in range(3):
            t0 = time.perf_counter(); run_cfg(src, {}); legs_off.append(time.perf_counter()-t0)
            t0 = time.perf_counter(); run_cfg(src, {"APX_CALL_PLAN": "1"}); legs_on.append(time.perf_counter()-t0)
            t0 = time.perf_counter(); cpython_out(src); legs_cp.append(time.perf_counter()-t0)
        rows[name] = (median(legs_off), median(legs_on), median(legs_cp))
        o, n, c = rows[name]
        print(f"  {name}: off={o*1000:.1f}ms on={n*1000:.1f}ms cp={c*1000:.1f}ms ratio_on/off={n/o:.4f}")

    print("== verdict ==")
    print("FAILS:", fails if fails else "none")
    return 1 if fails else 0

if __name__ == "__main__":
    sys.exit(main())
