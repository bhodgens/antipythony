#!/usr/bin/env python3
"""gh #367 SB1 P08 A/B: interleaved base-vs-tip binary runs, best-of-3
processes per leg, reporting medians AND spreads honestly.

Protocol: for each of 3 rounds, run the P08 probe once under the base
binary and once under the tip binary (alternating order to decorrelate
from host drift). best-of-3 per leg = min over the 3 process samples of
the probe's own best-of-5 in-process figure (matching the waterfall's
best-of-N-processes posture). Report per-row AP seconds for both legs,
the ratio base/tip (speedup), and min-max spread.
"""
import json
import re
import statistics
import subprocess
import sys

BASE = "/Users/caimlas/git/wt-fixw6-base/target-base/release/antipythony"
TIP = "/Users/caimlas/git/wt-fixw6/target-w6/release/antipythony"
PROBE = "/Users/caimlas/git/wt-fixw6/tests/bench/primitive/probes/p08_sort.py"
LINE_RE = re.compile(r"^\{.*\}$")
ROUNDS = 3


def run(binary):
    proc = subprocess.run([binary, "run", PROBE], capture_output=True,
                          text=True, timeout=180)
    if proc.returncode != 0:
        raise RuntimeError(f"{binary} rc={proc.returncode}: "
                           f"{proc.stderr[-300:]}")
    rows = {}
    for line in proc.stdout.splitlines():
        if LINE_RE.match(line.strip()):
            obj = json.loads(line)
            rows[(obj["probe"], obj["size"])] = obj["best_s"]
    return rows


def main():
    legs = {"base": {}, "tip": {}}
    for r in range(ROUNDS):
        order = [("base", BASE), ("tip", TIP)] if r % 2 == 0 \
            else [("tip", TIP), ("base", BASE)]
        for leg, binary in order:
            rows = run(binary)
            for k, v in rows.items():
                legs[leg].setdefault(k, []).append(v)
        print(f"round {r} done", file=sys.stderr)

    print(f"{'row':<28} {'base med':>10} {'tip med':>10} {'base spread':>18} "
          f"{'tip spread':>18} {'speedup':>8}")
    out = {}
    for k in sorted(legs["base"]):
        b, t = sorted(legs["base"][k]), sorted(legs["tip"][k])
        bm, tm = statistics.median(b), statistics.median(t)
        bs = f"{b[0]:.4f}-{b[-1]:.4f}"
        ts = f"{t[0]:.4f}-{t[-1]:.4f}"
        sp = bm / tm
        name = f"{k[0]}_{k[1]}"
        out[name] = {"base": b, "tip": t, "base_med": bm, "tip_med": tm,
                     "speedup": round(sp, 4)}
        print(f"{name:<28} {bm:>10.4f} {tm:>10.4f} {bs:>18} {ts:>18} {sp:>8.3f}")
    with open("/Users/caimlas/git/w6-profile/gh367_ab.json", "w") as f:
        json.dump(out, f, indent=1)
    print("wrote /Users/caimlas/git/w6-profile/gh367_ab.json", file=sys.stderr)


if __name__ == "__main__":
    main()
