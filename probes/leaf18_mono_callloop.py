#!/usr/bin/env python3
"""fused-loop leaf 18 e2e probes: the MONO-CALL admission + emitter on the
leaf-10 extended route. Byte-exactness contract: each probe's stdout must
equal CPython 3.14's (the runner compares; a diverging probe FAILS).

  callloop          the def-wrapped call-in-loop shape the extended route
                    serves; the call site's feedback admits Mono(Func, _)
                    and the emitter emits the mono lane;
  callloop_poly     the site drifts polymorphic MID-LOOP (g replaces f at
                    n/2) — the mono lane's per-call guard must bail the
                    drifted calls to the exact plain route (byte-exact);
  callloop_exc      the callee raises mid-loop — the raise propagates
                    through the mono lane with the identical frame chain
                    (caught + uncaught variants);
  callloop_deep     n = 2,000,000 — the no-per-back-edge-C-frame-re-entry
                    control (the mono call is a NORMAL nested call, one
                    frame per CALL, popped at return; the loop cycle itself
                    has zero host re-entry).

Usage: python3 probes/leaf18_mono_callloop.py [BIN] (default: the release
binary in this leaf's CARGO_TARGET_DIR).
"""
import os
import subprocess
import sys
from pathlib import Path

BIN = sys.argv[1] if len(sys.argv) > 1 else str(
    Path(os.environ.get(
        "CARGO_TARGET_DIR", "/Users/caimlas/tmp-target/fl-leaf18"))
    / "release" / "antipythony")
PY = "/opt/homebrew/bin/python3.14"

CALLLOOP = r"""
def f(a, b):
    t = (a + b) * 2
    t = t - (a - b) // 3
    t = t + (t // 7) - (t % 11)
    t = t * 3 - b
    t = t // 5 + a
    return t

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        acc = acc + f(123456789, k)
        k += 1
    return acc

print(bench_calls(N))
"""

POLY = r"""
def f(a, b):
    t = (a + b) * 2
    t = t - (a - b) // 3
    t = t + (t // 7) - (t % 11)
    t = t * 3 - b
    t = t // 5 + a
    return t

def g(a, b):
    return a - b

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        if k == (n // 2):
            acc = acc + (g(7, k) & 255)
        else:
            acc = acc + (f(123456789, k) & 255)
        k += 1
    return acc

print(bench_calls(N))
"""

EXC = r"""
def f(a, b):
    if b == 5:
        raise ValueError("boom")
    return a + b

def bench_calls(n):
    acc = 0
    k = 0
    try:
        while k < n:
            acc = acc + f(1, k)
            k += 1
    except ValueError as e:
        print("caught", e)
    print("after", acc)
    return acc

print(bench_calls(100))
"""

PROBES = [
    ("callloop_60k", CALLLOOP.replace("N", "60000")),
    ("callloop_600k", CALLLOOP.replace("N", "600000")),
    ("callloop_poly_60k", POLY.replace("N", "60000")),
    ("callloop_exc", EXC),
    ("callloop_deep_2m", CALLLOOP.replace("N", "2000000")),
]


def run(binpath, path, env_extra=None):
    env = dict(os.environ)
    env.pop("APX_SYNC_TIERUP", None)
    if env_extra:
        env.update(env_extra)
    return subprocess.run([binpath, "run", path], capture_output=True,
                          text=True, env=env, timeout=600)


def main():
    tmp = Path("/tmp/leaf18_probe.py")
    fails = 0
    for name, src in PROBES:
        tmp.write_text(src)
        a = run(BIN, tmp, {"APX_TIER": "adaptive"})
        b = subprocess.run([PY, "-S", str(tmp)], capture_output=True,
                           text=True, timeout=600)
        ok = (a.stdout == b.stdout and a.returncode == b.returncode)
        # kill-switch A/B: the OFF route must produce identical stdout too
        c = run(BIN, tmp, {"APX_TIER": "adaptive", "APX_OSR_MONO_CALL": "0"})
        ab = (c.stdout == a.stdout and c.returncode == a.returncode)
        status = "PASS" if (ok and ab) else "FAIL"
        if status == "FAIL":
            fails += 1
        print(f"{status} {name}: exact={ok} ab={ab} out={a.stdout.strip()[:40]!r}")
    print(f"{len(PROBES) - fails}/{len(PROBES)} PASS, {fails} FAIL")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
