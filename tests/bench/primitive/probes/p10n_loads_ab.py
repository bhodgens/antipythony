"""perf-p10-nursery loads A/B probe: emits one JSON line per leg.

Runs the SAME p10_json.json_loads workload under a fixed payload:
  {"probe": ..., "size": N, "gbs": X}  -- best-of-5, identical to run_bench.
Usage: probe script is driven by a small python3 driver; the antipythony
leg runs it via `antipythony run`, the CPython leg via python3.14.
"""
import json
import sys
import time

sys.path.insert(0, "tests/bench/primitive/probes")
import json as _json  # noqa: F401  (probe uses json.dumps internally)


# Inline the exact p10_json structure builder + loads workload so the
# payload byte-length and call shape match the bench row exactly.
SIZES = [49152, 1048576]


def make_struct(target_bytes):
    import json
    obj = {"records": [], "meta": {"kind": "bench", "v": 1}}
    i = 0
    while True:
        obj["records"].append({
            "id": i,
            "name": "item-%06d" % i,
            "tags": ["alpha", "beta", "gamma"],
            "score": i * 7919 % 100000,
            "blob": "x" * 40,
        })
        i += 1
        if i % 256 == 0 and len(json.dumps(obj)) >= target_bytes:
            break
    return obj


def main():
    import json
    for target in SIZES:
        obj = make_struct(target)
        payload = json.dumps(obj)
        nbytes = len(payload)
        # set the module-level input the way p10_json.main does
        globals()["_PAYLOAD"] = payload
        json.loads(payload)  # warmup
        best = float("inf")
        for _ in range(5):
            t0 = time.perf_counter()
            json.loads(payload)
            best = min(best, time.perf_counter() - t0)
        gbs = nbytes / best / 1e9 if best > 0 else 0.0
        print(json.dumps({"probe": "json.loads", "size": target,
                          "bytes": nbytes, "gbs": round(gbs, 4)}))


main()
