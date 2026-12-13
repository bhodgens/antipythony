"""gh #268 wall 1 — the WIDENED guarded dict STORE seam DIFFERENTIAL
battery probe. One file, N shapes selected via the STORE_PROBE env var
(sys.argv is not populated past argv[0] in this runtime — the D4
convention). Each shape PRINTS its result so the runner byte-compares
stdout + rc across engines: CPython 3.14 / ap tree / ap adaptive / ap
adaptive + APX_NO_RAW_SETITEM=1 (the kill switch — the guaranteed-boxed
pre-widening binary).

Shapes (dict_store_raw_differential.rs is the driver):
  smi_keys          — smi-domain store loop (the seam benefits from the
                      set_hashed smi terminal for these)
  big_keys          — i * 2654435761 % 2^62 keys (the p09 make_keys
                      domain: ~7/8 outside the old smi gate — THE shape
                      the widening unblocks)
  negative_keys     — negative i64 keys incl. -1 (hash -1 -> -2 rule)
  overwrite_loop    — same key stored repeatedly (later value wins,
                      first position)
  big_build_32k     — the committed p09 build row shape at 32k keys
                      (growth/rehash across the 2/3-load boundary inside
                      set_hashed; the seam adds nothing)
  unhashable_key    — a boxed list key reaching the store mid-loop:
                      exact TypeError text, rc 0 (caught), the twin owns
                      the rendering
  del_mid_loop      — del d[k] mid-loop then continue storing (mutation
                      epoch)
  nondict_flip      — receiver rebound to a non-dict mid-loop (exact
                      TypeError, region side-exits)
  reloop_after_exit — loop again after a side-exit (the region must
                      re-serve, no thrash Disabled divergence)
  value_shapes      — stored values: None, str, negative smi, big value

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os

MODE = os.environ.get("STORE_PROBE", "smi_keys")


def shape_smi_keys():
    d = {}
    for k in range(64):
        d[k] = k * 3
    print(len(d), sum(d.values()))
    print(list(d.items())[:4])


def shape_big_keys():
    keys = [i * 2654435761 % (1 << 62) for i in range(128)]
    d = {}
    for k in keys:
        d[k] = k
    print(len(d))
    print(d[keys[0]], d[keys[64]], d[keys[127]])
    print(sum(d.values()) % (1 << 40))


def shape_negative_keys():
    d = {}
    for k in [-1, -2, -3, -(1 << 62), 1 << 62]:
        d[k] = k * 2
    print(len(d), d[-1], d[-(1 << 62)], d[1 << 62])


def shape_overwrite_loop():
    d = {}
    for i in range(16):
        d[7] = i
    print(len(d), d[7])
    d2 = {}
    for k in [1, 2, 1, 3, 2, 1]:
        d2[k] = k
    print(len(d2), list(d2.items()))


def shape_big_build_32k():
    keys = [i * 2654435761 % (1 << 62) for i in range(32768)]
    d = {}
    for k in keys:
        d[k] = k
    print(len(d), sum(1 for _ in d))


def shape_unhashable_key():
    # str(e) (not "%s" % e / f-string): a pre-existing tree-interp
    # divergence renders <TypeError object at 0x…> for %s-format of a
    # CAUGHT builtin exception (str(e) is exact) — unrelated to the store
    # seam, recorded here not pinned. The unhashable-STORE raise text
    # itself is pinned byte-exact.
    d = {}
    out = []
    for k in [1, 2, 3]:
        try:
            d[k] = k
            out.append("ok")
        except TypeError as e:
            out.append("TypeError: " + str(e))
    try:
        d[[9]] = 9
        out.append("bad: no raise")
    except TypeError as e:
        out.append("TypeError: " + str(e))
    print(len(d), out)


def shape_del_mid_loop():
    d = {1: 1, 2: 2, 3: 3}
    for k in [1, 2, 3]:
        if k == 2:
            del d[3]
        d[k] = k * 10
    print(len(d), sorted(d.items()))


def shape_nondict_flip():
    # list targets raise IndexError (not TypeError) once out of range —
    # the D4 suite's non_dict_target precedent; catch both exact classes.
    d = {}
    out = []
    for i in range(4):
        if i == 2:
            d = [9, 9]
        try:
            d[i] = i
            out.append("ok")
        except IndexError as e:
            out.append("IndexError: " + str(e))
        except TypeError as e:
            out.append("TypeError: " + str(e))
    print(out)


def shape_reloop_after_exit():
    def build(keys):
        d = {}
        for k in keys:
            d[k] = k
        return d

    ks = [i * 2654435761 % (1 << 62) for i in range(3000)]
    a = build(ks)
    b = build(ks)
    print(len(a), len(b), a[ks[100]] == b[ks[100]])


def shape_value_shapes():
    d = {}
    for k, v in [(1, None), (2, "s"), (3, -7), (4, 1 << 62)]:
        d[k] = v
    print(d[1] is None, d[2], d[3], d[4] == 1 << 62)


SHAPES = {
    "smi_keys": shape_smi_keys,
    "big_keys": shape_big_keys,
    "negative_keys": shape_negative_keys,
    "overwrite_loop": shape_overwrite_loop,
    "big_build_32k": shape_big_build_32k,
    "unhashable_key": shape_unhashable_key,
    "del_mid_loop": shape_del_mid_loop,
    "nondict_flip": shape_nondict_flip,
    "reloop_after_exit": shape_reloop_after_exit,
    "value_shapes": shape_value_shapes,
}

if __name__ == "__main__":
    SHAPES[MODE]()
