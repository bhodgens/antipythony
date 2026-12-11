#!/usr/bin/env python3
"""gh #367 kill-switch A/B on the TIP binary: APX_SORT_FASTPATH=0 vs
default ON, same binary (layout noise cancels; only the copy route
differs). P08 rows, best-of-5 in-process, 5 processes/leg, alternating."""
import json
import re
import statistics
import subprocess
import sys

TIP = "/Users/caimlas/git/wt-fixw6/target-w6/release/antipythony"
PROBE = "/Users/caimlas/git/wt-fixw6/tests/bench/primitive/probes/p08_sort.py"
LINE_RE = re.compile(r"^\{.*\}$")
ROUNDS = 5


def run(env_on):
    env = dict()
    if not env_on:
        env["APX_SORT_FASTPATH"] = "0"
    import os
    e = dict(os.environ)
    e.update(env)
    proc = subprocess.run([TIP, "run", PROBE], capture_output=True,
                          text=True, timeout=180, env=e)
    rows = {}
    for line in proc.stdout.splitlines():
        if LINE_RE.match(line.strip()):
            obj = json.loads(line)
            rows[(obj["probe"], obj["size"])] = obj["best_s"]
    return rows


legs = {"on": {}, "off": {}}
for r in range(ROUNDS):
    for leg in (("on", "off") if r % 2 == 0 else ("off", "on")):
        for k, v in run(leg == "on").items():
            legs[leg].setdefault(k, []).append(v)
    print(f"round {r}", file=sys.stderr)

for k in sorted(legs["on"]):
    on, off = sorted(legs["on"][k]), sorted(legs["off"][k])
    print(f"{str(k):34s} ON med={statistics.median(on):.4f} "
          f"(min {on[0]:.4f})  OFF med={statistics.median(off):.4f} "
          f"(min {off[0]:.4f})  speedup med={statistics.median(off)/statistics.median(on):.3f}")
json.dump({leg: {f"{k[0]}@{k[1]}": v for k, v in d.items()}
           for leg, d in legs.items()},
          open("/Users/caimlas/git/w6-profile/gh367_killswitch_ab.json", "w"), indent=1)
