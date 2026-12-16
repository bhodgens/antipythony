#!/usr/bin/env python3
"""leaf-16 verified-negative measurement: loop3d on current main (c95863cb landed).
Median of 3 subprocess legs per config, byte-exact precheck, load recorded."""
import subprocess, time, statistics, os

PY = "/opt/homebrew/bin/python3.14"
BIN = "/Users/caimlas/tmp-target/fl-leaf16/release/antipythony"
SH = "tests/bench/fusedloop/shapes/loop3d.py"

def env_of(envx):
    env = dict(os.environ)
    env.pop("APX_SYNC_TIERUP", None)
    if envx:
        env.update(envx)
    return env

def run_once(cmd, envx=None):
    p = subprocess.run(cmd, capture_output=True, text=True,
                       env=env_of(envx), timeout=300)
    assert p.returncode == 0, p.stderr[-300:]
    return p.stdout.strip()

def leg(cmd, envx=None):
    t0 = time.perf_counter()
    run_once(cmd, envx)
    return time.perf_counter() - t0

configs = [
    ("cpython", [PY, "-S"], None),
    ("typed-cold", [BIN, "run"], {"APX_TIER": "adaptive"}),
    ("boxed-cold", [BIN, "run"],
     {"APX_TIER": "adaptive", "APX_OSR_TYPED": "0"}),
]

ref = run_once([PY, "-S", SH])
for name, cmd, envx in configs:
    got = run_once(cmd + [SH], envx)
    print(f"precheck {name}: {got} {'OK' if got == ref else 'DIVERGE'}")
print()

res = {}
for name, cmd, envx in configs:
    ts = [leg(cmd + [SH], envx) for _ in range(3)]
    res[name] = statistics.median(ts)
    print(f"{name}: median={res[name]:.4f}s  legs={[f'{t:.4f}' for t in ts]}")

la = subprocess.run(["sysctl", "-n", "vm.loadavg"],
                    capture_output=True, text=True).stdout.strip()
print("load:", la)
print(f"loop3d typed vs CPython: {res['typed-cold']/res['cpython']:.3f}x")
print(f"loop3d boxed vs CPython: {res['boxed-cold']/res['cpython']:.3f}x")
