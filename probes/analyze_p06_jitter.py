"""PERF-R2C-B Part C analyzer: reads a p06_jitter_instrument.py JSONL run
and prints the verdict table: per-leg median/min/max/swing, bimodality
check (lowest-mode vs highest-mode gap, and a 2-cluster split test),
control co-movement (environmental tell), and allocator deltas.

Usage: python3.14 analyze_p06_jitter.py <jsonl> [<jsonl> ...]
"""
import json
import statistics
import sys


def pearson(a, b):
    ma, mb = statistics.mean(a), statistics.mean(b)
    num = sum((x - ma) * (y - mb) for x, y in zip(a, b))
    da = (sum((x - ma) ** 2 for x in a)) ** 0.5
    db = (sum((y - mb) ** 2 for y in b)) ** 0.5
    return num / (da * db) if da and db else float("nan")


def analyze(path):
    lines = [json.loads(l) for l in open(path) if l.strip().startswith("{")]
    print(f"== {path}: {len(lines)} rounds")
    legs = [k for k in lines[0] if k != "round"]
    data = {k: [rec[k]["ns"] for rec in lines] for k in legs}
    for k, v in data.items():
        med = statistics.median(v)
        lo, hi = min(v), max(v)
        print(f"  {k:12s} median {med:9.1f} ns  min {lo:9.1f}  max {hi:9.1f}  swing {(hi-lo)/med*100:5.1f}%")
        sv = sorted(v)
        # crude bimodality: biggest gap between consecutive sorted samples,
        # relative to the median
        gaps = [(sv[i+1] - sv[i], i) for i in range(len(sv) - 1)]
        g, i = max(gaps)
        print(f"      largest sorted-sample gap: {g:.1f} ns ({g/med*100:.1f}% of median) after rank {i} "
              f"-> modes ~{statistics.mean(sv[:i+1]):.0f} / ~{statistics.mean(sv[i+1:]):.0f}")
    ctrl = "b64_ctrl"
    if ctrl in data:
        cmed = statistics.median(data[ctrl])
        fast = [i for i, x in enumerate(data[ctrl]) if x < cmed]
        slow = [i for i, x in enumerate(data[ctrl]) if x >= cmed]
        for k in legs:
            if k == ctrl:
                continue
            v = data[k]
            print(f"  co-movement {k}: ctrl-fast rounds avg {statistics.mean([v[i] for i in fast]):.0f} "
                  f"vs ctrl-slow rounds avg {statistics.mean([v[i] for i in slow]):.0f} "
                  f"(corr with ctrl {pearson(data[ctrl], v):.3f})")
    for k in legs:
        blocks = [rec[k]["blocks"] for rec in lines if rec[k]["blocks"] is not None]
        if blocks:
            print(f"  allocator {k}: blocks {min(blocks)}..{max(blocks)} (delta {max(blocks)-min(blocks)})")


if __name__ == "__main__":
    for p in sys.argv[1:]:
        analyze(p)
