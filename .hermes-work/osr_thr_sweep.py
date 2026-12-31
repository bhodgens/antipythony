#!/usr/bin/env python3
"""OSR pin-threshold pricing sweep (leaf: tiny-n pin threshold).

For each (shape, n, calls): median-of-3 wall time per config:
  typed    APX_TIER=adaptive (typed OSR route, deopt backoff active)
  boxed    APX_TIER=adaptive APX_OSR_TYPED=0 (baseline twin route)
Plus pin counts from the [TIER1-STATS] pin lines in stderr.
Byte-exactness: the probe self-asserts each call's value == CPython's
computation (the probe computes expected BEFORE timing and asserts at end).
Writes results.tsv in this directory.
"""
import os, re, statistics, subprocess, sys, time

BIN = os.environ.get("AP_FUSED_BIN",
                     "/Volumes/tmp/aptarget/osr-thr/release/antipythony")
PROBE = "/Users/caimlas/git/antipythony/.hermes-work/osr_thr_probe.py"
OUT = "/Users/caimlas/git/antipythony/.hermes-work/osr_thr_results.tsv"

SHAPES = ["intsum", "aug"]
NS = [10, 50, 200, 1000, 4000]
CALLS = 2000

def load_avg():
    out = subprocess.run(["sysctl", "-n", "vm.loadavg"],
                         capture_output=True, text=True).stdout
    return float(out.split()[1].strip("{ "))

def run(cfg_env, med=3):
    ts, pins = [], 0
    for _ in range(med):
        env = dict(os.environ)
        env.pop("APX_SYNC_TIERUP", None)
        env.update(cfg_env)
        env["APX_TIER1_STATS"] = "1"
        env["APX_TIER_STATS"] = "1"
        t0 = time.perf_counter()
        p = subprocess.run([BIN, "run", PROBE], capture_output=True,
                           text=True, env=env, timeout=300)
        dt = time.perf_counter() - t0
        if p.returncode != 0:
            raise RuntimeError(f"rc={p.returncode}: {p.stderr[-300:]}")
        assert p.stdout.startswith("RESULT "), p.stdout
        ts.append(dt)
        pins = max(pins, len(re.findall(r"\[TIER1-STATS\] pin ", p.stderr)))
    return statistics.median(ts), pins

with open(OUT, "w") as fh:
    fh.write(f"# commit: {subprocess.run(['git','-C','/Volumes/tmp/apwt/osr-thr','rev-parse','HEAD'],capture_output=True,text=True).stdout.strip()}\n")
    fh.write(f"# load-at-start: {load_avg():.2f}  binary: {BIN}\n")
    fh.write("shape\tn\tcalls\tconfig\twall\tpins\n")
    for shape in SHAPES:
        for n in NS:
            for label, envx in (
                ("typed", {"APX_TIER": "adaptive"}),
                ("boxed", {"APX_TIER": "adaptive", "APX_OSR_TYPED": "0"}),
            ):
                wall, pins = run({"SHAPE": shape, "N": str(n),
                                  "CALLS": str(CALLS), **envx})
                fh.write(f"{shape}\t{n}\t{CALLS}\t{label}\t{wall:.4f}\t{pins}\n")
                fh.flush()
                print(f"{shape:8s} n={n:5d} {label:5s} wall={wall:.4f} pins={pins}",
                      flush=True)
print("DONE ->", OUT)
