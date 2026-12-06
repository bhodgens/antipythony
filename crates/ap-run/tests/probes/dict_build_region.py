# D4 differential probes: dict.build typed region (dictcomp For-body).
#
# Each probe prints a truth table over dict-comp / dict-literal build
# shapes; the Rust differential suite byte-compares these against
# antipythony under tree + adaptive. Config travels via the D4_PROBE env
# var (NEVER sys.argv — not populated past argv[0] in this runtime).
#
# Shapes pinned against CPython 3.14.7:
#   basic            — dictcomp over int keys: order + values exact
#   str_keys         — dictcomp over str keys (non-smi keys: the region
#                      must side-exit, results byte-identical)
#   dup_keys         — duplicate keys: later key wins, single entry,
#                      insertion position = FIRST occurrence (CPython)
#   rehash           — growth past the 2/3 load resize boundary
#                      (order preserved across the resize)
#   mixed_types      — int + str + tuple keys interleaved
#   value_exprs      — key and value expressions with side effects
#                      (evaluation order: key before value)
#   dict_literal     — {k: v, ...} literal display (the same
#                      StoreSubscript seam)
#   filtered         — dictcomp with an `if` clause
#   nested_loops     — two for-clauses
#   non_dict_target  — StoreSubscript where obj is NOT a dict (a list
#                      target mid-loop): exact TypeError/out-of-range
#                      semantics, no region misfire
#   func_vs_module   — the same dictcomp inside a function vs at module
#                      level (region shapes apply to the function body
#                      only; both byte-exact)
#   unhashable_key   — a list key: exact TypeError text
#   none_values      — None as a stored value (the boxed sentinel shape)

import os

MODE = os.environ.get("D4_PROBE", "basic")


def run_probe():
    if MODE == "basic":
        keys = [3, 1, 2, 5, 4]
        d = {k: k * 10 for k in keys}
        print(len(d))
        print(list(d.items()))

    elif MODE == "str_keys":
        keys = ["alpha", "beta", "gamma"]
        d = {k: len(k) for k in keys}
        print(len(d))
        print(list(d.items()))

    elif MODE == "dup_keys":
        keys = [1, 2, 1, 3, 2, 1]
        d = {k: k for k in keys}
        print(len(d))
        print(list(d.items()))
        # value = LAST write, position = FIRST occurrence
        d2 = {k: "v%d" % i for i, k in enumerate([7, 8, 7, 9, 8])}
        print(list(d2.items()))

    elif MODE == "rehash":
        # 64 keys: crosses the 2/3-load resize boundary several times
        keys = list(range(64))
        d = {k: k * 2 for k in keys}
        print(len(d))
        print(list(d.items())[:8])
        print(list(d.items())[-8:])
        print(sum(d.values()))

    elif MODE == "mixed_types":
        keys = [1, "two", (3, 4), 5, "six"]
        d = {k: str(k) for k in keys}
        print(len(d))
        print(list(d.items()))

    elif MODE == "value_exprs":
        order = []

        def key_f(x):
            order.append("k%d" % x)
            return x

        def val_f(x):
            order.append("v%d" % x)
            return x * x

        d = {key_f(i): val_f(i) for i in range(3)}
        print(list(d.items()))
        print(order)

    elif MODE == "dict_literal":
        d = {1: "a", 2: "b", 3: "c"}
        print(len(d))
        print(list(d.items()))
        dup = {1: "x", 2: "y", 1: "z"}
        print(list(dup.items()))

    elif MODE == "filtered":
        d = {k: k * 3 for k in range(10) if k % 2 == 0}
        print(len(d))
        print(list(d.items()))

    elif MODE == "nested_loops":
        d = {a * 10 + b: (a, b) for a in range(3) for b in range(2)}
        print(len(d))
        print(list(d.items())[:4])

    elif MODE == "non_dict_target":
        # A LIST as the subscript-store target mid-loop: the fast path
        # must never misfire the dict seam on it.
        lst = [0, 1, 2]
        for k in [0, 1, 2]:
            lst[k] = k * 100
        print(lst)
        # Out-of-range store: exact IndexError
        try:
            lst[5] = 0
        except IndexError as e:
            print("IndexError:", e)
        # Tuple (immutable) target: exact TypeError
        t = (1, 2)
        try:
            t[0] = 9
        except TypeError as e:
            print("TypeError:", e)

    elif MODE == "func_vs_module":
        def build(keys):
            return {k: -k for k in keys}

        print(list(build([4, 5, 6]).items()))
        mod = {k: k + 1 for k in [10, 20]}
        print(list(mod.items()))

    elif MODE == "unhashable_key":
        try:
            d = {k: 1 for k in [[1], [2]]}
            print("no error", d)
        except TypeError as e:
            print("TypeError:", e)

    elif MODE == "none_values":
        d = {k: None for k in [1, 2, 3]}
        print(len(d))
        print(list(d.items()))
        # None KEY is hashable
        d2 = {None: 0, 1: 1}
        print(list(d2.items()))

    else:
        raise SystemExit("unknown D4_PROBE mode: " + MODE)


run_probe()
