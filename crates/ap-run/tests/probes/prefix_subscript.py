"""gh #268 wall 3 — prefix Subscript admission DIFFERENTIAL probe.

One file, N shapes selected via the PREFIXSUB_PROBE env var (sys.argv is
not populated past argv[0] in this runtime — the D4 convention). Each
shape PRINTS its result so the runner byte-compares stdout + rc across
engines: CPython 3.14 / ap tree tier / ap adaptive tier / ap adaptive +
APX_NO_RAW_GETITEM=1 (the kill switch).

The shape set is the leaf spec's T3 list — every shape's d[k] sits in a
PREFIX block ([0, E) of a typed region) or composes with one:
  prefix_read_loop   — prefix d[k] reads, then a typed region loop (E>0)
  prefix_miss        — a prefix d[k] that MISSES -> exact KeyError (the
                       miss-idempotence shape: twin continues at the
                       failing block, re-run-safe)
  prefix_del_mutate  — del d[k] between prefix executions (mutation the
                       re-run must answer from the CURRENT dict)
  global_receiver    — a prefix d[k] whose RECEIVER is a module global
                       (the wall-3 gap: not admitted at prefix level —
                       the DEMOTION must be byte-exact too)
  prefix_store_compose — prefix d[k] + a typed-region StoreSubscript
                       loop composed in one function (the leaf-01 seam)

The prefix shape is exercised by putting the d[k] reads in a helper
called from the hot dispatch loop: the adaptive tier-up compiles the
helper's body with its prefix, so the reads execute boxed-prefix on the
fast path.

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os

MODE = os.environ.get("PREFIXSUB_PROBE", "prefix_read_loop")


def shape_prefix_read_loop():
    def workload(keys):
        d = {1: 10, 2: 20, 3: 30, 4: 40}
        a = d[1]
        b = d[2]
        n = 0
        for k in keys:
            if d[k] is not None:
                n += 1
        return n + a + b

    ks = [3, 1, 4, 2, 3]
    out = []
    for _ in range(300):
        out.append(workload(ks))
    print("prefix_read_loop:", out[0], out[-1], len(set(out)))


def shape_prefix_miss():
    def workload(d):
        a = d[1]
        b = d[2]
        return a + b

    d_hit = {1: 10, 2: 20}
    out = []
    for _ in range(200):
        out.append(workload(d_hit))
    # Now the miss: d[1] absent -> KeyError from the PREFIX block.
    d_miss = {2: 20}
    caught = "<none>"
    try:
        workload(d_miss)
    except KeyError as e:
        caught = repr(str(e))
    print("prefix_miss:", out[0], out[-1], caught)


def shape_prefix_del_mutate():
    def workload(d):
        a = d[1]
        b = d[2]
        n = 0
        for k in (3, 1, 2):
            if d.get(k) is not None:
                n += 1
        return n + a + b

    d = {1: 10, 2: 20, 3: 30}
    out = []
    for _ in range(100):
        out.append(workload(d))
    del d[1]
    r2 = None
    try:
        workload(d)
    except KeyError:
        r2 = "KeyError"
    d[1] = 10
    r3 = workload(d)
    print("prefix_del_mutate:", out[0], out[-1], r2, r3)


_GLOBAL = {1: 5, 2: 7, 3: 9}


def shape_global_receiver():
    # The receiver is a MODULE GLOBAL: the wall-3 prefix admission does
    # NOT cover this shape (no prefix-level global dict-receiver check —
    # noted gap). The region stays DEMOTED; the demotion must be
    # byte-exact: identical output and identical KeyError bytes on miss.
    def workload():
        a = _GLOBAL[1]
        b = _GLOBAL[2]
        n = 0
        for k in (3, 1, 2):
            if _GLOBAL[k] is not None:
                n += 1
        return n + a + b

    out = []
    for _ in range(300):
        out.append(workload())
    miss = "<no-miss>"
    try:
        del _GLOBAL[2]
        workload()
    except KeyError as e:
        miss = str(e)
    finally:
        _GLOBAL[2] = 7
    print("global_receiver:", out[0], out[-1], repr(miss))


def shape_prefix_store_compose():
    # prefix d[k] read + typed-region StoreSubscript loop composed in one
    # function (the leaf-01 widened store seam serves the region body).
    def workload(keys):
        d = {1: 100, 2: 200}
        seed_a = d[1]
        seed_b = d[2]
        acc = {}
        for k in keys:
            acc[k] = k * 2 + seed_a + seed_b
        return len(acc), acc[3], acc[4]

    ks = [1, 2, 3, 4]
    out = []
    for _ in range(300):
        out.append(workload(ks))
    print("prefix_store_compose:", out[0], out[-1], len(set(out)))


SHAPES = {
    "prefix_read_loop": shape_prefix_read_loop,
    "prefix_miss": shape_prefix_miss,
    "prefix_del_mutate": shape_prefix_del_mutate,
    "global_receiver": shape_global_receiver,
    "prefix_store_compose": shape_prefix_store_compose,
}


def main():
    fn = SHAPES.get(MODE)
    if fn is None:
        print("unknown mode:", MODE)
        raise SystemExit(2)
    fn()


main()
