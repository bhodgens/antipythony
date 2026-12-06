# Probe 1: dict __getitem__ loop — hit path, then KeyError mid-loop.
# Engine differential: boxed-prefix fast-path entry for dict-loop regions.
# Expected output under CPython 3.14.7 (truth table):
#   hit total (all present): 60
#   getitem loop with miss: KeyError on key 'ghost'
#   hit value when KeyError fired: 30
#   double-accumulate re-loop: 120

def main():
    d = {"a": 10, "b": 20, "c": 30}
    keys = ["a", "b", "c"]
    hit = 0
    for k in keys:
        hit += d[k]
    print("hit total (all present):", hit)

    keys2 = ["a", "b", "ghost", "c"]
    hit = 0
    fired_key = None
    try:
        for k in keys2:
            hit += d[k]
    except KeyError as e:
        fired_key = e.args[0]
        print("getitem loop with miss: KeyError on key", repr(fired_key))
        print("hit value when KeyError fired:", hit)
    else:
        print("getitem loop with miss: NO ERROR (hit =", hit, ")")

    # Second pass to completion over the same dict: fast path must re-enter
    # cleanly after the mid-loop side exit above.
    hit = 0
    for k in keys:
        hit += d[k]
        hit += d[k]
    print("double-accumulate re-loop:", hit)


main()
