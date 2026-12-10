"""gh #268 wall 2 — iter YIELD i64-domain classification DIFFERENTIAL
probe. One file, N shapes selected via the ITERI64_PROBE env var (sys.argv
is not populated past argv[0] in this runtime — the D4 convention). Each
shape PRINTS its result so the runner byte-compares stdout + rc across
engines: CPython 3.14 / ap tree / ap adaptive / ap adaptive +
APX_NO_RAW_ITER=1 / ap adaptive + APX_NO_RAW_ITER=1 + APX_NO_RAW_GETITEM=1
(the guaranteed-boxed pair — must be stdout-identical with plain adaptive).

The battery shape set is the leaf spec's T3 list: dict big-keys post-build
(the leaf-01 2^62 shape — the Stage B' composed proof), a list of i64
ints, a range with big bounds, a mixed smi/i64 dict, a Big-beyond-i64
element mid-loop (exact twin), and mutation mid-loop on a dict.

The E2E shape (loop var > 2^59 feeding d[k]) lives in the d[k]-read
shapes: the loop variable itself is i64-magnitude AND feeds a dict
subscript — the ITER seam must keep the whole loop fast-edge for the
SUBSCRIPT-STEPS counter proof (the driver's counter leg checks it).

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os


def shape_dict_bigkeys_build_and_read():
    # The composed E2E shape: build d with keys ~2^62, then a SECOND loop
    # whose variable (i64-magnitude, from the list) feeds d[k].
    ks = [1 << 62, (1 << 61) + 123, -(1 << 62), (1 << 60) + 7]
    d = {}
    for k in ks:
        d[k] = k * 3
    hits = 0
    total = 0
    for k in ks:
        v = d[k]
        total += v
        if v is not None:
            hits += 1
    print("dict_bigkeys:", hits, total, len(d))


def shape_dict_bigkeys_missing_key_twin():
    # The E2E shape with a miss mid-loop (KeyError twin, exact text).
    ks = [1 << 62, 1 << 63]
    d = {1 << 62: "huge"}
    acc = []
    for k in ks:
        if k in d:
            acc.append(d[k])
        else:
            acc.append("miss")
    print("bigkeys_miss:", acc)


def shape_list_i64_ints():
    xs = [1 << 60, 1 << 62, -(1 << 61), (1 << 59) + 1, 5]
    s = 0
    for v in xs:
        s += v
    print("list_i64:", s, xs[1] > (1 << 59))


def shape_range_big_bounds():
    lo = 1 << 62
    r = range(lo, lo + 5)
    acc = []
    for v in r:
        acc.append(v - lo)
    print("range_big:", acc)


def shape_mixed_smi_i64_dict():
    d = {1: "smi", 1 << 62: "big", 3: "smi2", (1 << 61) + 9: "big2"}
    out = []
    for k in d:
        out.append(d[k])
    print("mixed:", out, len(out))


def shape_big_beyond_mid_loop():
    # Big-beyond-i64 element mid-loop: the widened arm must hand EXACTLY
    # that element to the twin (sentinel) and keep serving the rest.
    from decimal import Decimal  # noqa: F401  (keep the import local)
    xs = [1 << 62, 2 ** 100, 1 << 61, 7]
    s = 0
    for v in xs:
        s += v
    print("beyond:", s)


def shape_dict_mutation_mid_loop():
    # The mutation twin: RuntimeError at the next pull, exact text.
    d = {1 << 62: 1, (1 << 61) + 5: 2, 3: 3}
    acc = []
    try:
        for k in d:
            if k == (1 << 61) + 5:
                d[99] = 99
            acc.append(k)
    except RuntimeError as e:
        print("mutation:", len(acc), "RuntimeError:", e)


def shape_str_values_dict():
    # Non-int values keep the sentinel arm — byte-exact either way.
    d = {1 << 62: "a", (1 << 61) + 1: "b"}
    out = []
    for k in d:
        out.append(d[k])
    print("strvals:", out)


def shape_band_compose_build_read():
    # THE COMPOSED MULTI-REGION REPRO (gh #268 wall 2's blocked widening):
    # two typed loops over gate-band keys (2^59 < |k| < 2^60) in ONE
    # function — build then read. With the unsound raw return this
    # corrupted from the first tier1 execution (work() returned None from
    # call 3); with the sentinel gate it must stay byte-exact vs CPython.
    def compose():
        ks = []
        k = (1 << 59) + 1
        for _ in range(96):
            ks.append(k)
            k += 2
        d = {}
        for k in ks:
            d[k] = k - 1
        total = 0
        for k in ks:
            total += d[k]
        return total

    out = []
    for _ in range(30):
        out.append(compose())
    print("band_compose:", out[0], out[-1], len(set(out)))


def shape_gate_band_single_loop():
    # Single-loop gate-band shape: the widened-arm-adjacent band the
    # differential must keep exact.
    ks = []
    k = (1 << 59) + 1
    for _ in range(50):
        ks.append(k)
        k += 2
    d = {}
    for k in ks:
        d[k] = k
    s = 0
    for k in ks:
        s += d[k]
    print("gate_band:", s, len(d))


SHAPES = {
    "dict_bigkeys": shape_dict_bigkeys_build_and_read,
    "dict_bigkeys_miss": shape_dict_bigkeys_missing_key_twin,
    "list_i64": shape_list_i64_ints,
    "range_big": shape_range_big_bounds,
    "mixed": shape_mixed_smi_i64_dict,
    "beyond": shape_big_beyond_mid_loop,
    "mutation": shape_dict_mutation_mid_loop,
    "strvals": shape_str_values_dict,
    "band_compose": shape_band_compose_build_read,
    "gate_band": shape_gate_band_single_loop,
}


def main():
    mode = os.environ.get("ITERI64_PROBE", "")
    fn = SHAPES.get(mode)
    if fn is None:
        print("unknown mode:", mode)
        raise SystemExit(2)
    # Repeat so the adaptive tier actually tiers up (the tier1 driver needs
    # repeated dispatch through call_function — one pass is never hot).
    for _ in range(200):
        fn()
    fn()


main()
