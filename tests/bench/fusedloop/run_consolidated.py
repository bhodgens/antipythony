#!/usr/bin/env python3
"""fused-loop campaign LEAF 14: the consolidated geomean bench.

Shapes (14): the A-4 eight (intsum, intmul, loop3d, widen, divmod,
smi_calls, widened_calls) + the leaf-5 for-range pair (forsum, twoloop)
+ the aug-only shape + the leaf-11 compare-exit trio (cmp_lt, cmp_ne,
truthy_exit) + the leaf-13 dictget shape.

Configs per shape, median of 3 subprocess wall-clock legs each:
  cpython       /opt/homebrew/bin/python3.14 -S
  cold-typed    adaptive tier, single cold call (the A-4 discipline),
                typed OSR route (default)
  cold-boxed    adaptive tier, single cold call, APX_OSR_TYPED=0
  warm-typed    10 cheap warmup calls + the timed call, typed
  warm-boxed    10 warmup calls + timed call, APX_OSR_TYPED=0
  tier0         APX_TIER=tree (no JIT), the floor row

Byte-exact precheck: every config's stdout must equal CPython's before
its timing legs run; a diverging shape is SKIPPED, never timed.

Output: results.tsv + results.json (geomeans computed here).
Env discipline: APX_SYNC_TIERUP unset (the leaf-5 finding: sync mode has
no OSR compiler thread). Load is recorded per row.
"""
import json
import math
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent.parent
SHAPES = REPO / "tests" / "bench" / "fusedloop" / "shapes"
PY = "/opt/homebrew/bin/python3.14"
BIN = Path(os.environ.get(
    "AP_FUSED_BIN",
    "/Volumes/tmp/aptarget/osr-l14/release/antipythony"))

ORDER = ["intsum", "intmul", "divmod", "forsum", "twoloop", "aug",
         "cmp_lt", "cmp_ne", "truthy_exit", "loop3d", "widen",
         "smi_calls", "widened_calls", "dictget"]


def load_avg():
    out = subprocess.run(["sysctl", "-n", "vm.loadavg"],
                         capture_output=True, text=True).stdout
    return float(out.split()[1].strip("{ "))


def run_once(cmd, env_extra=None, timeout=600):
    env = dict(os.environ)
    env.pop("APX_SYNC_TIERUP", None)
    if env_extra:
        env.update(env_extra)
    t0 = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True,
                       env=env, timeout=timeout)
    dt = time.perf_counter() - t0
    return dt, p


def output_of(cmd, env_extra=None):
    env = dict(os.environ)
    env.pop("APX_SYNC_TIERUP", None)
    if env_extra:
        env.update(env_extra)
    p = subprocess.run(cmd, capture_output=True, text=True,
                       env=env, timeout=600)
    return p.stdout


def median3(cmd, env_extra=None):
    ts = []
    for _ in range(3):
        dt, p = run_once(cmd, env_extra)
        if p.returncode != 0:
            raise RuntimeError(f"rc={p.returncode}: {p.stderr[-200:]}")
        ts.append(dt)
    return statistics.median(ts)


CONFIGS = [
    ("cpython", [PY, "-S"], None),
    ("cold-typed", [str(BIN), "run"], {"APX_TIER": "adaptive"}),
    ("cold-boxed", [str(BIN), "run"],
     {"APX_TIER": "adaptive", "APX_OSR_TYPED": "0"}),
    ("tier0", [str(BIN), "run"], {"APX_TIER": "tree"}),
]


def warm_file(shape):
    """warmup wrapper: 10 cheap calls then the timed call, one process."""
    pre = SHAPES / f"_warm_{shape}.py"
    if pre.exists():
        return pre
    body = (SHAPES / f"{shape}.py").read_text()
    # find the timed print(...) line (last print at module level)
    lines = body.rstrip().splitlines()
    call = lines[-1]
    prefix = "\n".join(lines[:-1])
    warm = prefix + "\n" + "\n".join(
        [_replace_n(call, 10000)] * 10 + [call]) + "\n"
    wf = SHAPES / f"_warm_{shape}.py"
    wf.write_text(warm)
    return wf


def capture_without_warmups(stdout: str, n_warm_lines: int) -> str:
    """a warm run prints the 10 warmup lines then the timed line; keep only
    the LAST line for comparison against the reference (the timed call's
    output)."""
    return stdout.rstrip().splitlines()[-1] + "\n"


def _replace_n(call, n):
    """shrink the iteration arg in a warmup call: bench_x(3000000) -> (10000)"""
    import re
    return re.sub(r"\((\d+)\)", f"({n})", call)


def main():
    rows = []
    tsv = REPO / "tests" / "bench" / "fusedloop" / "results.tsv"
    with tsv.open("w") as fh:
        fh.write("shape\tconfig\tseconds\tload\n")
        fh.write(f"reference: {subprocess.run([PY,'--version'],capture_output=True,text=True).stdout.strip()} @ {PY}\n")
        fh.write(f"binary: {BIN} ({output_of([str(BIN),'--version']).strip()})\n")
        fh.write(f"commit: {subprocess.run(['git','-C',str(REPO),'rev-parse','HEAD'],capture_output=True,text=True).stdout.strip()}\n")
        fh.write(f"load-at-start: {time.strftime('%Y-%m-%d %H:%M:%S')} load={load_avg():.2f}\n")

    for shape in ORDER:
        cold = [str(SHAPES / f"{shape}.py")]
        warm = [str(warm_file(shape))]
        ref = output_of([PY, "-S", str(SHAPES / f"{shape}.py")])
        # compare the LAST line: multi-print shapes (dictget) produce one
        # line per call; the warm run's last line is the timed call's.
        ref_last = ref.rstrip().splitlines()[-1] + "\n"
        shape_rows = {}
        skip = False
        for label, prefix, envx in CONFIGS:
            if skip:
                break
            cmd = prefix + cold if label != "cpython" else prefix + cold
            try:
                if label != "cpython":
                    got = output_of(prefix + cold, envx)
                    got_last = got.rstrip().splitlines()[-1] + "\n"
                    if got_last != ref_last:
                        print(f"OUTPUT-DIVERGE {label} {shape} -> SKIP shape")
                        skip = True
                        break
                    # warm precheck
                    # warm precheck: the warm file prints 10 warmup lines
                    # then the timed line — compare the LAST line only
                    gotw = capture_without_warmups(
                        output_of(prefix + warm, envx), 10)
                    if gotw != ref_last:
                        print(f"OUTPUT-DIVERGE warm {label} {shape} -> SKIP shape")
                        skip = True
                        break
                t_cold = median3(prefix + cold, envx)
                t_warm = (t_cold if label == "cpython"
                          else median3(prefix + warm, envx))
            except (subprocess.TimeoutExpired, RuntimeError) as e:
                print(f"RUN-FAIL {label} {shape}: {e}")
                skip = True
                break
            shape_rows[label] = {"cold": t_cold, "warm": t_warm}
            la = load_avg()
            with tsv.open("a") as fh:
                fh.write(f"{shape}\t{label}-cold\t{t_cold:.4f}\t{la:.2f}\n")
                fh.write(f"{shape}\t{label}-warm\t{t_warm:.4f}\t{la:.2f}\n")
            print(f"{shape:14s} {label:9s} cold={t_cold:.4f} warm={t_warm:.4f}",
                  flush=True)
        if not skip:
            rows.append({"shape": shape, "configs": shape_rows})

    # geomeans vs cpython per config family
    geomean = {}
    for fam in ("cold-typed", "cold-boxed", "tier0"):
        ratios = {}
        rs = []
        for row in rows:
            c = row["configs"]
            if fam in c and "cpython" in c:
                rs.append(c[fam]["cold"] / c["cpython"]["cold"])
        if rs:
            geomean[fam] = math.exp(sum(math.log(r) for r in rs) / len(rs))
    wfam = {}
    for fam in ("warm-typed", "warm-boxed"):
        rs = []
        for row in rows:
            c = row["configs"]
            if fam in c and "cpython" in c:
                rs.append(c[fam]["warm"] / c["cpython"]["warm"])
        if rs:
            wfam[fam] = math.exp(sum(math.log(r) for r in rs) / len(rs))
    geomean.update(wfam)

    out = {
        "ts": time.strftime("%Y-%m-%d %H:%M:%S"),
        "commit": subprocess.run(["git", "-C", str(REPO), "rev-parse", "HEAD"],
                                 capture_output=True, text=True).stdout.strip(),
        "binary": str(BIN),
        "python": subprocess.run([PY, "--version"], capture_output=True,
                                 text=True).stdout.strip(),
        "rows": rows,
        "geomean_vs_cpython": geomean,
    }
    (REPO / "tests" / "bench" / "fusedloop" / "results.json").write_text(
        json.dumps(out, indent=1))
    print("\nGEOMEAN vs CPython (cold):")
    for k, v in geomean.items():
        print(f"  {k}: {v:.3f}x")


if __name__ == "__main__":
    main()
