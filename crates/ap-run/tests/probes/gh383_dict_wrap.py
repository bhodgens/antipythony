# gh #383 repro: strict-mode silent-wrap hazard on widened dict loads.
# d['x'] = 2**62 routed through a typed subscript+Add region must answer
# CPython-exact (a Big), never silently wrap.
import os

MODE = os.environ.get("W383_PROBE", "wrap")

MODES = ("wrap", "wrap_sub", "wrap_bigkey", "smi_ok", "wrap_aug")


def run_probe():
    m = MODE

    if m == "wrap":
        d = {"x": 2 ** 62}
        v = 0
        n = 0
        while n < 6:
            v = d["x"] + 1
            n = n + 1
        print(v)

    elif m == "wrap_sub":
        d = {7: 2 ** 62, 8: 2 ** 62 + 5}
        keys = [7, 8]
        total = 0
        for k in keys:
            total = d[k] + 1
            print(total)
        print(total)

    elif m == "wrap_bigkey":
        d = {2 ** 62: 2 ** 62 + 9}
        v = 0
        n = 0
        while n < 4:
            v = d[2 ** 62] + 1
            n = n + 1
        print(v)

    elif m == "smi_ok":
        d = {"x": 10}
        v = 0
        n = 0
        while n < 5:
            v = d["x"] + 1
            n = n + 1
        print(v)

    elif m == "wrap_aug":
        d = {"x": 2 ** 62}
        keys = [1, 1, 1, 1]
        acc = 0
        for _ in keys:
            acc = d["x"] + 3
        print(acc)


run_probe()
