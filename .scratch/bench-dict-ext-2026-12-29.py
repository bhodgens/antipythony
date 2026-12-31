#!/usr/bin/env python3
"""Extended microbench: dict phases + global-name + attribute access.

Phases (dict, same as bench-dict-2026-12-28.py):
  insert / lookup_hit / lookup_miss / iterate / delete

New phases:
  global_name_read : LOAD_NAME loop in a module-level function (100k reads of a module global)
  global_name_write: STORE_NAME loop in a module-level function (100k stores to a module global)
  attr_read        : 100k obj.attr reads on a plain instance
  attr_write       : 100k obj.attr writes on a plain instance

Usage: bench-dict-ext-2026-12-29.py <interp-cmd...>
Prints one JSON object with per-phase median/checksum info.
"""
import json
import sys
import time

N = 100_000
DEL_N = 50_000
ITERS = 5

G_ACC = 123456789
_counter = 0


def global_read_loop():
    s = 0
    for i in range(50_000):
        s += G_ACC
        s += G_ACC
    return s


def global_write_loop():
    global _counter
    c = _counter
    for i in range(50_000):
        c = i
        _counter = i
    return _counter


class C:
    pass


def attr_read_loop():
    o = C()
    o.a = 7
    s = 0
    for i in range(50_000):
        s += o.a
        s += o.a
    return s


def attr_write_loop():
    o = C()
    for i in range(50_000):
        o.a = i
        o.a = i
    return o.a


def dict_phases():
    results = {}
    d = {}
    ks = list(range(N))
    t0 = time.perf_counter()
    for k in ks:
        d[k] = k
    t1 = time.perf_counter()
    results["insert"] = (t1 - t0, len(d))

    s = 0
    t0 = time.perf_counter()
    for k in ks:
        s += d[k]
    t1 = time.perf_counter()
    results["lookup_hit"] = (t1 - t0, s)

    c = 0
    t0 = time.perf_counter()
    for k in range(N, N + N):
        if d.get(k) is None:
            c += 1
    t1 = time.perf_counter()
    results["lookup_miss"] = (t1 - t0, c)

    t0 = time.perf_counter()
    total = 0
    for k in d:
        total += 1
    t1 = time.perf_counter()
    results["iterate"] = (t1 - t0, total)

    t0 = time.perf_counter()
    for k in ks[:DEL_N]:
        del d[k]
    t1 = time.perf_counter()
    results["delete"] = (t1 - t0, len(d))
    return results


def bench_once():
    r = {}
    r.update(dict_phases())
    r["global_name_read"] = (None, global_read_loop())  # patched below
    return r


def main():
    phases = [
        ("insert", N, dict_phases, "insert"),
        ("lookup_hit", N, dict_phases, "lookup_hit"),
        ("lookup_miss", N, dict_phases, "lookup_miss"),
        ("iterate", N, dict_phases, "iterate"),
        ("delete", DEL_N, dict_phases, "delete"),
        ("global_name_read", 2 * 50_000, lambda: ("", global_read_loop()), None),
        ("global_name_write", 2 * 50_000, lambda: ("", global_write_loop()), None),
        ("attr_read", 2 * 50_000, lambda: ("", attr_read_loop()), None),
        ("attr_write", 2 * 50_000, lambda: ("", attr_write_loop()), None),
    ]

    # per-phase independent measurement: run each phase's timed body separately
    def run_phase(name):
        if name == "insert":
            def body():
                d = {}
                t0 = time.perf_counter()
                for k in range(N):
                    d[k] = k
                t1 = time.perf_counter()
                return (t1 - t0, len(d))
            n = N
        elif name == "lookup_hit":
            def body():
                d = {}
                for k in range(N):
                    d[k] = k
                t0 = time.perf_counter()
                s = 0
                for k in range(N):
                    s += d[k]
                t1 = time.perf_counter()
                return (t1 - t0, s)
            n = N
        elif name == "lookup_miss":
            def body():
                d = {}
                for k in range(N):
                    d[k] = k
                t0 = time.perf_counter()
                c = 0
                for k in range(N, 2 * N):
                    if d.get(k) is None:
                        c += 1
                t1 = time.perf_counter()
                return (t1 - t0, c)
            n = N
        elif name == "iterate":
            def body():
                d = {}
                for k in range(N):
                    d[k] = k
                t0 = time.perf_counter()
                total = 0
                for k in d:
                    total += 1
                t1 = time.perf_counter()
                return (t1 - t0, total)
            n = N
        elif name == "delete":
            def body():
                d = {}
                for k in range(N):
                    d[k] = k
                t0 = time.perf_counter()
                for k in range(DEL_N):
                    del d[k]
                t1 = time.perf_counter()
                return (t1 - t0, len(d))
            n = DEL_N
        elif name == "global_name_read":
            def body():
                t0 = time.perf_counter()
                s = global_read_loop()
                t1 = time.perf_counter()
                return (t1 - t0, s)
            n = 2 * 50_000
        elif name == "global_name_write":
            def body():
                t0 = time.perf_counter()
                v = global_write_loop()
                t1 = time.perf_counter()
                return (t1 - t0, v)
            n = 2 * 50_000
        elif name == "attr_read":
            def body():
                t0 = time.perf_counter()
                s = attr_read_loop()
                t1 = time.perf_counter()
                return (t1 - t0, s)
            n = 2 * 50_000
        elif name == "attr_write":
            def body():
                t0 = time.perf_counter()
                v = attr_write_loop()
                t1 = time.perf_counter()
                return (t1 - t0, v)
            n = 2 * 50_000
        else:
            raise AssertionError(name)

        body()  # warmup
        runs = []
        for _ in range(ITERS):
            secs, check = body()
            runs.append((secs, check))
        secs_sorted = sorted(s for s, _ in runs)
        med = secs_sorted[len(secs_sorted) // 2]
        checks = {c for _, c in runs}
        return {
            "phase": name,
            "median_secs": med,
            "ns_per_op": med / n * 1e9,
            "runs": [round(s, 9) for s, _ in runs],
            "checks_ok": len(checks) == 1,
            "check": sorted(checks, key=repr)[0] if len(checks) == 1 else None,
        }

    out = {name: run_phase(name) for name, _, _, _ in phases}
    print("EXT_JSON_BEGIN")
    print(json.dumps(out))
    print("EXT_JSON_END")


if __name__ == "__main__":
    main()
