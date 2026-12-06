_KEYS = None
_DICT = None


def workload_getitem():
    hit = 0
    for k in _KEYS:
        if _DICT[k] is not None:
            hit += 1
    return hit


def workload_get():
    hit = 0
    for k in _KEYS:
        if _DICT.get(k) is not None:
            hit += 1
    return hit


def workload_iter():
    n = 0
    for k in _DICT:
        n += 1
    return n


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


import json
import time


def main():
    global _KEYS, _DICT
    # smi-domain keys (all < 2^59) — the shape the typed region covers.
    _KEYS = list(range(32768))
    _DICT = {k: k for k in _KEYS}
    nbytes = 32768 * 8
    emit("dict.getitem_smi", nbytes, workload_getitem)
    emit("dict.get_smi", nbytes, workload_get)
    emit("dict.iter_smi", nbytes, workload_iter)


main()
