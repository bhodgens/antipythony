"""json-alloc loads bench: median-of-3 paired same-session legs.

Legs: antipythony (given binary) vs /opt/homebrew/bin/python3.14, same
process sequence, p10 payloads (48K-class + 1MiB). One JSON line per row.
"""
import json
import subprocess
import sys
import time

BIN = sys.argv[1]
CP = "/opt/homebrew/bin/python3.14"

PROBE = r'''
import json, time
def make_struct(target):
    obj = {"records": [], "meta": {"kind": "bench", "v": 1}}
    i = 0
    while True:
        obj["records"].append({"id": i, "name": "item-%06d" % i,
            "tags": ["alpha", "beta", "gamma"], "score": i * 7919 % 100000,
            "blob": "x" * 40})
        i += 1
        if i % 256 == 0 and len(json.dumps(obj)) >= target:
            break
    return obj

for target in (49152, 1048576):
    payload = json.dumps(make_struct(target))
    json.loads(payload)
    best = float("inf")
    for _ in range(5):
        t0 = time.perf_counter()
        json.loads(payload)
        best = min(best, time.perf_counter() - t0)
    print(json.dumps({"size": len(payload), "best": best}))
'''

def leg(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True, input=PROBE)
    rows = {}
    for line in r.stdout.splitlines():
        try:
            d = json.loads(line)
        except Exception:
            continue
        rows.setdefault(d["size"], []).append(d["best"])
    return rows

def run_leg(binpath, is_cp):
    cmd = [binpath, "run", "-"] if not is_cp else [binpath, "-S", "-"]
    return leg(cmd)

def median(xs):
    xs = sorted(xs)
    return xs[len(xs)//2]

def bench_pair(tag, quiet_required=True):
    # interleaved: ap leg then cp leg, 3 rounds
    ap_all, cp_all = [], []
    for _ in range(3):
        a = run_leg(BIN, False)
        c = run_leg(CP, True)
        for size in a:
            ap_all.append((size, min(a[size])))
            cp_all.append((size, min(c[size])))
    out = {}
    for size in (49152, 1048576):
        ap_best = min(t for s, t in ap_all if s == size)
        cp_best = min(t for s, t in cp_all if s == size)
        ap_med = median([t for s, t in ap_all if s == size])
        cp_med = median([t for s, t in cp_all if s == size])
        out[size] = {"ap_best": ap_best, "cp_best": cp_best,
                     "ap_med": ap_med, "cp_med": cp_med,
                     "ratio_best": cp_best / ap_best,
                     "ratio_med": cp_med / ap_med}
    print(json.dumps({"leg": tag, **{str(k): v for k, v in out.items()}}))

# warm both binaries once (page cache, dyld) then measure
run_leg(BIN, False); run_leg(CP, True)
bench_pair("paired-x3")
