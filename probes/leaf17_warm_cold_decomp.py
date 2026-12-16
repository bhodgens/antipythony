#!/usr/bin/env python3
"""fused-loop LEAF 17 (measurement-only): warm-vs-cold OSR install cost
decomposition.

Question (VERDICT remaining-work item 5): where does the warm-discipline
deficit live — OSR/tier-1 install (compile) cost, the transfer-buffer fill,
or steady-state typed-body throughput — per shape?

Method (external A/B, zero product commits):
  cold        single cold call in a fresh process (the A-4 discipline).
              Cost model: startup + baseline-exec + install + body.
  warm        10 cheap warmup calls (n=10000) + the timed call, ONE
              process. The timed call pays body only — install happened
              during warmup (async tier-up has ~10 warmup legs to land).
  warm-noinst warm file run with APX_OSR_OFF=1: warmup still warms the
              interpreter caches but NO OSR/tier-1 compile ever happens,
              so the timed call is baseline body. warm minus warm-noinst
              isolates the timed call's typed-body benefit/drag; the
              difference between cold and (warm - warm-noinst) is the
              install+transfer share.
  A/B knobs per config: APX_OSR_TYPED (typed vs boxed route),
  APX_TIER=tree (tier0 floor), APX_OSR_STATS/TIER1_STATS counters.

Timing discipline: median of 3 subprocess legs per config (best-of-3 max,
no load-wait polling; load recorded per row). One optional settle sleep
before the battery starts.

Output: leaf17_results.json + leaf17_results.tsv next to this script.
Env: AP_FUSED_BIN overrides the binary path.
"""
import json
import math
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SHAPES = REPO / "tests" / "bench" / "fusedloop" / "shapes"
OUTDIR = REPO / "probes"
PY = "/opt/homebrew/bin/python3.14"
BIN = Path(os.environ.get(
    "AP_FUSED_BIN",
    "/Users/caimlas/tmp-target/fl-leaf17/release/antipythony"))

ORDER = ["intsum", "intmul", "divmod", "forsum", "twoloop", "aug",
         "cmp_lt", "cmp_ne", "truthy_exit", "loop3d", "widen",
         "smi_calls", "widened_calls", "dictget"]

# (label, env) — cold runs the shape file; warm/warm-noinst run the warm
# wrapper file (10 cheap warmups + timed call). cpython rows anchor both.
CONFIGS = [
    ("cold-typed",   {"APX_TIER": "adaptive"}),
    ("cold-boxed",   {"APX_TIER": "adaptive", "APX_OSR_TYPED": "0"}),
    ("cold-noosr",   {"APX_TIER": "adaptive", "APX_OSR_OFF": "1"}),
    ("warm-typed",   {"APX_TIER": "adaptive"}),
    ("warm-boxed",   {"APX_TIER": "adaptive", "APX_OSR_TYPED": "0"}),
    ("warm-noinst",  {"APX_TIER": "adaptive", "APX_OSR_OFF": "1"}),
    ("tier0",        {"APX_TIER": "tree"}),
]


def load_avg():
    out = subprocess.run(["sysctl", "-n", "vm.loadavg"],
                         capture_output=True, text=True).stdout
    return float(out.split()[1].strip("{ "))


def env_for(extra):
    env = dict(os.environ)
    env.pop("APX_SYNC_TIERUP", None)
    env.update(extra)
    return env


def run_once(cmd, env_extra, timeout=600):
    t0 = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True,
                       env=env_for(env_extra), timeout=timeout)
    dt = time.perf_counter() - t0
    return dt, p


def output_of(cmd, env_extra):
    p = subprocess.run(cmd, capture_output=True, text=True,
                       env=env_for(env_extra), timeout=600)
    return p.stdout


def median3(cmd, env_extra):
    ts = []
    for _ in range(3):
        dt, p = run_once(cmd, env_extra)
        if p.returncode != 0:
            raise RuntimeError(f"rc={p.returncode}: {p.stderr[-200:]}")
        ts.append(dt)
    return statistics.median(ts)


def warm_file(shape):
    """warm wrapper: 10 CHEAP warmup calls then the timed call, one process.

    leaf-17 fix: the leaf-14 generator shrank only a single bare-int arg
    `re.sub(r"\\((\\d+)\\)", ...)` — multi-arg calls (`bench_mandel(0, 0,
    120)`) and identifier-led calls (`op_getitem(D, 200000)`) matched
    NOTHING, so those warm rows timed 11 full-size executions (the loop3d
    30.9x warm row). Here every integer literal in the call shrinks to 10
    for the warmups; the timed call keeps the shape's real n.
    """
    import re
    pre = SHAPES / f"_warm_{shape}.py"
    body = (SHAPES / f"{shape}.py").read_text()
    lines = body.rstrip().splitlines()
    call = lines[-1]
    prefix = "\n".join(lines[:-1])
    warm_call = re.sub(r"\b\d+\b", "10", call)
    warm = prefix + "\n\n" + "\n".join([warm_call] * 10 + [call]) + "\n"
    wf = SHAPES / f"_warm_{shape}.py"
    wf.write_text(warm)
    return wf


def last_line(s):
    return s.rstrip().splitlines()[-1] + "\n"


def main():
    tsv = OUTDIR / "leaf17_results.tsv"
    rows = []
    with tsv.open("w") as fh:
        fh.write(f"commit: {subprocess.run(['git','-C',str(REPO),'rev-parse','HEAD'],capture_output=True,text=True).stdout.strip()}\n")
        fh.write(f"binary: {BIN}\n")
        fh.write(f"start: {time.strftime('%Y-%m-%d %H:%M:%S')} load={load_avg():.2f}\n")
        fh.write("shape\tconfig\tseconds\tload\n")

    for shape in ORDER:
        cold = [str(BIN), "run", str(SHAPES / f"{shape}.py")]
        warm = [str(BIN), "run", str(warm_file(shape))]
        ref = subprocess.run([PY, "-S", str(SHAPES / f"{shape}.py")],
                             capture_output=True, text=True).stdout
        ref_last = last_line(ref)
        shape_rows = {}
        stats = {}
        skip = False
        for label, envx in CONFIGS:
            cmd = warm if label.startswith("warm") else cold
            try:
                # byte-exact precheck (warm wrapper: last line = timed call)
                got = last_line(output_of(cmd, envx))
                if got != ref_last:
                    print(f"OUTPUT-DIVERGE {label} {shape} -> SKIP", flush=True)
                    skip = True
                    break
                t = median3(cmd, envx)
            except (subprocess.TimeoutExpired, RuntimeError) as e:
                print(f"RUN-FAIL {label} {shape}: {e}", flush=True)
                skip = True
                break
            shape_rows[label] = t
            # counters from one untaimed leg (stats lines on stderr)
            cnt = dict(envx)
            cnt["APX_OSR_STATS"] = "1"
            cnt["APX_TIER1_STATS"] = "1"
            cnt["APX_TIER_STATS"] = "1"
            p = subprocess.run(cmd, capture_output=True, text=True,
                               env=env_for(cnt), timeout=600)
            stats[label] = [ln for ln in p.stderr.splitlines()
                            if ln.startswith(("[OSR-STATS]", "[TIER1-STATS]",
                                              "[TIER-STATS]"))]
            la = load_avg()
            with tsv.open("a") as fh:
                fh.write(f"{shape}\t{label}\t{t:.4f}\t{la:.2f}\n")
            print(f"{shape:14s} {label:12s} {t:.4f}", flush=True)
        if not skip:
            rows.append({"shape": shape, "times": shape_rows,
                         "stats": stats})
        (OUTDIR / "leaf17_results.json").write_text(
            json.dumps({"ts": time.strftime("%Y-%m-%d %H:%M:%S"),
                        "commit": subprocess.run(
                            ["git", "-C", str(REPO), "rev-parse", "HEAD"],
                            capture_output=True, text=True).stdout.strip(),
                        "binary": str(BIN), "rows": rows}, indent=1))

    print("done", len(rows), "shapes measured")


if __name__ == "__main__":
    main()
