"""dict.build committed-row re-measure (gh #268 wall 1, T6).

CPython reference leg: best-of-5 timing of the p09 workload_build shape
at the committed probe's element counts (6144 / 32768 / 32000).

Antipythony leg rides the committed probe's own JSON rows
(p09_dict.py already emits dict.build / dict.build_32k best-of-5 lines);
the driver collects 3 runs of both and medians them.
"""
import json
import time


def make_keys(count):
    return [i * 2654435761 % (1 << 62) for i in range(count)]


def best_of_5(fn):
    fn()
    best = float("inf")
    for _ in range(5):
        t0 = time.perf_counter()
        fn()
        best = min(best, time.perf_counter() - t0)
    return best


def main():
    rows = []
    for count in (6144, 32768, 32000):
        keys = make_keys(count)
        nbytes = count * 8
        b = best_of_5(lambda: {k: k for k in keys})
        rows.append({"count": count, "nbytes": nbytes, "best_s": b})
    print(json.dumps({"leg": "cpython", "rows": rows}))


if __name__ == "__main__":
    main()
