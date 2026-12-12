import time


def emit(probe, nbytes, fn):
    fn()
    best = float("inf")
    for _ in range(5):
        t0 = time.perf_counter()
        fn()
        best = min(best, time.perf_counter() - t0)
    gbs = nbytes / best / 1e9 if best > 0 else 0.0
    print(round(best * 1e9 / 6144, 1), gbs)


def make_keys(count):
    return [i * 2654435761 % (1 << 62) for i in range(count)]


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


def main():
    global _KEYS, _DICT
    keys = make_keys(6144)
    _KEYS = keys
    _DICT = {k: k for k in keys}
    emit("dict.getitem", 49152, workload_getitem)
    emit("dict.get", 49152, workload_get)
    emit("dict.iter", 49152, workload_iter)


if __name__ == "__main__":
    main()
