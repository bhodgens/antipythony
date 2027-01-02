"""PERF-R2C-B Part B: standalone P09 probe kit.

Reproduces every P09 bench shape from
tests/bench/primitive/probes/p09_dict.py byte-exactly (same emit()
protocol, same key generator, same sizes, same workload bodies) as a
single self-contained file so any agent can run the dict band
identically under the oracle (python3.14) or antipythony:

    probes/p09_kit/run_p09_kit.sh python3.14 probe_p09_shapes.py
    probes/p09_kit/run_p09_kit.sh /path/to/antipythony run probe_p09_shapes.py

The runner script scrubs APX_CE_* (mandatory memory discipline) and
fences every antipythony launch through fence-run.sh.

Output contract: one JSON line per workload emit, identical field order
and rounding as the committed p09_dict.py (the bench_report.json row
labels dict.build/get/getitem/iter at 6144/32768/32000 elements come
from these exact shapes).
"""
import json
import time


def emit(probe, nbytes, fn):
    fn()
    best = float("inf")
    for _ in range(5):
        t0 = time.perf_counter()
        fn()
        best = min(best, time.perf_counter() - t0)
    gbs = nbytes / best / 1e9 if best > 0 else 0.0
    print(json.dumps({"probe": probe, "size": nbytes,
                      "best_s": round(best, 8), "gbs": round(gbs, 4)}))


def make_keys(count):
    return [i * 2654435761 % (1 << 62) for i in range(count)]


# Per-size inputs; set by run_size()/run_size_named() before the emits.
_KEYS = None
_DICT = None


def workload_build():
    """dictcomp hot loop, dispatched through call_function."""
    return {k: k for k in _KEYS}


def workload_get():
    """dict.get hot loop, dispatched through call_function."""
    hit = 0
    for k in _KEYS:
        if _DICT.get(k) is not None:
            hit += 1
    return hit


def workload_getitem():
    """dict.getitem hot loop, dispatched through call_function."""
    hit = 0
    for k in _KEYS:
        if _DICT[k] is not None:
            hit += 1
    return hit


def workload_iter():
    """dict insertion-order iteration hot loop, dispatched via call_function."""
    n = 0
    for k in _DICT:
        n += 1
    return n


def run_size(count):
    global _KEYS, _DICT
    keys = make_keys(count)
    nbytes = count * 8
    _KEYS = keys
    _DICT = {k: k for k in keys}
    emit("dict.build", nbytes, workload_build)
    emit("dict.get", nbytes, workload_get)
    emit("dict.getitem", nbytes, workload_getitem)
    emit("dict.iter", nbytes, workload_iter)


def run_size_named():
    global _KEYS, _DICT
    keys = make_keys(32_000)
    nbytes = 32_000 * 8
    _KEYS = keys
    _DICT = {k: k for k in keys}
    emit("dict.build_32k", nbytes, workload_build)
    emit("dict.get_32k", nbytes, workload_get)
    emit("dict.getitem_32k", nbytes, workload_getitem)
    emit("dict.iter_32k", nbytes, workload_iter)


def main():
    # element counts scaled from 48KiB / 1MiB (8 bytes per int payload);
    # identical to the committed p09_dict.py sizing (see its docstring
    # for why the 1M-entry original workload became 32k)
    run_size(6144)
    run_size(32768)
    # fixed workload, downgraded 1M -> 32k (same rationale)
    run_size_named()


if __name__ == "__main__":
    main()
