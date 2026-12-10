# D2/D3 differential probes: smi-key dict get/set/build (CPython 3.14 exact).
#
# Each probe prints a deterministic truth table over smi-keyed dict
# operations; the Rust differential suite byte-compares stdout AND rc
# SEPARATELY against live CPython 3.14 and against antipythony under
# tree + adaptive, with the smi terminal ON (default) and OFF
# (APX_DICT_SMI_TERMINAL=0 — the kill-switch must be behavior-invisible).
#
# Probe config travels through ENV ONLY (D2_PROBE): sys.argv is not
# populated past argv[0] in this runtime.

import os

MODE = os.environ.get("D2_PROBE", "hit_miss")


def esc(v):
    return repr(v)


def run_probe():
    m = MODE

    if m == "hit_miss":
        d = {42: "a", -1: "b", 0: "c"}
        print(esc(d[42]), esc(d[-1]), esc(d[0]))
        print(esc(d.get(43, "MISS")), esc(d.get(-42, "MISS")))
        print(esc(len(d)))

    elif m == "overwrite_first_key":
        d = {7: "one"}
        d[7] = "two"
        print(esc(d), esc(len(d)))
        # first key object identity survives: int(7) is not observable
        # identity-wise, but the ORDER stays and len stays 1.
        print(esc(list(d.keys())))

    elif m == "neg_hash_remap":
        d = {}
        d[-1] = "neg"
        print(esc(d[-1]), esc(d.get(1, "MISS")))
        d[1] = "pos"
        print(esc(d), esc(len(d)))

    elif m == "collapse_bool_float":
        d = {1: "a"}
        d[True] = "b"
        d[1.0] = "c"
        print(esc(d), esc(len(d)))
        d2 = {2: "x"}
        d2[2.0] = "y"
        print(esc(d2), esc(len(d2)))
        d3 = {}
        d3[-0.0] = "z1"
        d3[0.0] = "z2"
        print(esc(d3), esc(len(d3)))

    elif m == "mixed_smi_str":
        d = {7: "seven", "7": "str7", "alpha": "a"}
        print(esc(d[7]), esc(d["7"]), esc(d["alpha"]))
        print(esc(d.get(8, "MISS")), esc(d.get("beta", "MISS")))
        print(esc(len(d)), esc(list(d.keys())))

    elif m == "collisions":
        d = {}
        for k in range(400):
            d[k * 8 + 3] = k * 2
        print(esc(len(d)), esc(d[1603]), esc(d[3]))
        print(esc(d.get(3203, "MISS")))
        hit = 0
        for k in range(400):
            if d[k * 8 + 3] == k * 2:
                hit += 1
        print(esc(hit))

    elif m == "del_reinsert":
        d = {11: 1, 19: 2, 27: 3}
        del d[11]
        print(esc(d), esc(d.get(11, "MISS")))
        d[11] = 4
        print(esc(d), esc(len(d)), esc(list(d.keys())))

    elif m == "build_dictcomp":
        keys = [k * 2654435761 % (1 << 40) for k in range(2000)]
        d = {k: k for k in keys}
        print(esc(len(d)))
        print(esc((d[keys[0]], d[keys[999]], d[keys[1999]])))
        ok = all(d[k] == k for k in keys)
        print(esc(ok))
        # str interleave
        d2 = {k: k for k in keys}
        d2["tail"] = "t"
        print(esc((d2["tail"], d2[keys[0]], len(d2))))

    elif m == "build_literal_dupes":
        d = {1: "a", 2: "b", 1: "c"}
        print(esc(d), esc(len(d)))

    elif m == "unhashable_keyerr":
        d = {1: "a"}
        try:
            d[[1]] = "x"
        except TypeError as e:
            print("TypeError:", e)
        print(esc(d))

    elif m == "keyerror_text":
        d = {42: "a"}
        try:
            print(d[7])
        except KeyError as e:
            print("KeyError:", e)
        print(esc(d.get(7)))

    elif m == "big_int_keys":
        # OUT of smi range (2^59): bigint keys must stay exact (generic path).
        big = 2 ** 59 + 12345
        d = {big: "big", 5: "smi"}
        print(esc(d[big]), esc(d[5]), esc(len(d)))
        d[2 ** 59 + 12345] = "big2"
        print(esc(d[big]), esc(len(d)))

    else:
        raise SystemExit("unknown mode " + m)


run_probe()
