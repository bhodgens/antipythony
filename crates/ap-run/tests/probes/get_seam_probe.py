"""gh #196 Stage B-prime sibling — dict.get() typed-seam DIFFERENTIAL
battery probe. One file, N shapes selected via the GET_PROBE env var
(sys.argv is not populated past argv[0] in this runtime — the D4
convention). Each shape PRINTS its result so the runner byte-compares
stdout + rc across engines: CPython 3.14 / ap tree / ap adaptive /
ap adaptive + APX_NO_RAW_GET=1.

EXCLUDED rows (known divergences, NOT pinned here):
  - unhashable keys: d.get(list) must TypeError in CPython; ours
    returns None (PyDict::get swallows the hash error) — gh #266 owns
    the fix; a sibling leaf lands it.
  - arity 0 / arity 3 / kwarg rows: Class-S wrong-arity silently
    accepted (methods.rs composed route) — recorded, not pinned.

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os


def shape_hit_smi():
    d = {1: 2, 3: 4}
    out = []
    for k in [1, 2, 3]:
        v = d.get(k)
        out.append(v is not None)
    print("hit_smi:", out)


def shape_hit_big():
    big = 1 << 60
    d = {big: 7}
    print("hit_big:", d.get(big) is not None, d.get(big + 1) is not None)


def shape_miss_1arg():
    d = {1: 2}
    r = d.get(999)
    print("miss_1arg:", r is None, r)


def shape_miss_2arg():
    d = {1: 2}
    print("miss_2arg:", d.get(999, 5), d.get(1, 5))


def shape_none_value():
    d = {5: None, 6: 1}
    print("none_value:", d.get(5) is None, d.get(6) is None, d.get(5, "fb") is None)


def shape_default_object_identity():
    class O:
        pass

    o = O()
    d = {1: 2}
    got = d.get(999, o)
    print("default_object_identity:", got is o, d.get(1, o) is o, d.get(1, o) == 2)


def shape_default_none_explicit():
    d = {1: 2}
    print("default_none_explicit:", d.get(999, None) is None, d.get(1, None))


def shape_negative_keys():
    d = {-1: "neg1", -2: "neg2", -(1 << 59): "big"}
    print("negative_keys:", d.get(-1), d.get(-2), d.get(-(1 << 59)), d.get(-3))


def shape_key_2p62():
    k = 1 << 62
    d = {k: "huge", (1 << 61) + 123: "above-smi"}
    print("key_2p62:", d.get(k), d.get((1 << 61) + 123), d.get(k + 1))


def shape_loop_2arg_fused():
    d = {1: 10, 2: 20}
    hit = 0
    dv = 7
    for k in [1, 2, 3, 4]:
        if d.get(k, dv) is not None:
            hit += 1
    print("loop_2arg_fused:", hit)


def shape_loop_1arg_fused():
    d = {"a": None, "b": 10, "c": 20, "d": None}
    acc = 0
    for k in ["a", "b", "c", "d", "ghost"]:
        if d.get(k) is not None:
            acc += 1
    print("loop_1arg_fused:", acc)


def shape_rebound_receiver():
    hit = 0
    d = {1: 1, 2: 2, 3: 3}
    for k in [1, 2, 3, 1, 2, 3]:
        if d.get(k) is not None:
            hit += 1
        if k == 3:
            d = {4: 4, 5: 5}  # rebound mid-loop → seam must side-exit exactly
    print("rebound_receiver:", hit)


def shape_nondict_receiver():
    env_like = {"PATH": "x"}
    # os.environ.get-style: a non-dict RECEIVER with a real .get method
    class Holder:
        def get(self, k, dv=None):
            return dv if k == "nope" else "have:" + k

    h = Holder()
    print("nondict_receiver:", h.get("PATH"), h.get("nope", "dflt"), h.get("nope") is None)


def shape_default_is_none_value_stored():
    # miss-with-default where the DEFAULT is None and the dict STORES
    # None: both routes answer bit 0 — but for different reasons.
    d = {5: None}
    print("stored_vs_miss:", d.get(5) is None, d.get(999) is None, d.get(999, None) is None)


SHAPES = {
    "hit_smi": shape_hit_smi,
    "hit_big": shape_hit_big,
    "miss_1arg": shape_miss_1arg,
    "miss_2arg": shape_miss_2arg,
    "none_value": shape_none_value,
    "default_object_identity": shape_default_object_identity,
    "default_none_explicit": shape_default_none_explicit,
    "negative_keys": shape_negative_keys,
    "key_2p62": shape_key_2p62,
    "loop_2arg_fused": shape_loop_2arg_fused,
    "loop_1arg_fused": shape_loop_1arg_fused,
    "rebound_receiver": shape_rebound_receiver,
    "nondict_receiver": shape_nondict_receiver,
    "stored_vs_miss": shape_default_is_none_value_stored,
}


def main():
    mode = os.environ.get("GET_PROBE", "")
    fn = SHAPES.get(mode)
    if fn is None:
        print("unknown mode:", mode)
        raise SystemExit(2)
    # Repeat the fused-loop shapes so the adaptive tier actually tiers
    # up (the tier1 driver needs repeated dispatch through call_function
    # — one pass is never hot).
    for _ in range(200):
        fn()
    fn()


main()
