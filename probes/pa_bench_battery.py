#!/usr/bin/env python3
"""gh #358 PA-lite P09/P06 row battery: base binary (f8c6715a) vs head
binary (perf-autopromote-pa), best-of-3 per binary per probe, ratios vs
CPython. Records spreads. Sequential; expects a quiet window (<8 load).
"""
import json
import subprocess
import sys
import time

BASE = "/Users/caimlas/git/wt-pa-base/target-base/release/antipythony"
HEAD = "/Users/caimlas/git/wt-pa/target-pa/release/antipythony"
PROBES = ["p09_dict.py", "p06_str.py"]
PY = "python3.14"  # the campaign reference interpreter (plan §0)


def run_rows(binary, probe, env=None):
    cmd = [binary, "run", f"tests/bench/primitive/probes/{probe}"]
    if binary.endswith(".py") or binary in (PY, "python3", "python3.14"):
        cmd = [binary, f"tests/bench/primitive/probes/{probe}"]
    p = subprocess.run(cmd,
                       capture_output=True, text=True, timeout=900,
                       env=env)
    rows = {}
    for line in p.stdout.splitlines():
        try:
            d = json.loads(line)
        except ValueError:
            continue
        if "probe" in d and "size" in d:
            rows[(d["probe"], d["size"])] = d["best_s"]
    if not rows:
        raise RuntimeError(f"no rows from {binary} {probe}: {p.stderr[-300:]}")
    return rows


def main():
    # load check
    la = subprocess.run(["sysctl", "-n", "vm.loadavg"],
                        capture_output=True, text=True).stdout
    load = float(la.split()[1].strip("{ "))
    print(f"host load at start: {load:.1f}", flush=True)
    out = {"ts": time.strftime("%Y-%m-%d %H:%M:%S"), "load_start": load,
           "runs": []}
    for probe in PROBES:
        # CPython reference rows
        pyrows = run_rows(PY, probe)
        for label, binary in (("base", BASE), ("head", HEAD)):
            times = []
            for i in range(3):
                times.append(run_rows(binary, probe))
            spreads = {}
            for key in pyrows:
                vals = [t.get(key) for t in times if key in t]
                if vals:
                    spreads[key] = (min(vals), max(vals))
            best = {k: v[0] for k, v in spreads.items()}
            rec = {"probe": probe, "impl": label, "rows": {}}
            for key, v in best.items():
                pv = pyrows.get(key)
                rec["rows"][f"{key[0]}@{key[1]}"] = {
                    "ap_best_s": v,
                    "cp_best_s": pv,
                    "ratio": (pv / v) if pv else None,
                    "spread_min": spreads[key][0],
                    "spread_max": spreads[key][1],
                }
            out["runs"].append(rec)
            print(f"{probe} {label}: done", flush=True)
        out.setdefault("cpython", {})[probe] = {
            f"{k[0]}@{k[1]}": v for k, v in pyrows.items()}
    with open("/Users/caimlas/git/wt-pa/probes/pa_bench_battery.json", "w") as f:
        json.dump(out, f, indent=1)
    print("WROTE probes/pa_bench_battery.json")


if __name__ == "__main__":
    main()
