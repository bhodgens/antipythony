# Probe 4: str-key guard side-exit — loop over str keys mixed with int keys.
# Contract: str keys must force the boxed fallback mid-region; loop completes
# with correct results in mixed order.
# Expected output under CPython 3.14.7 (truth table):
#   mixed-str-first total: 1000
#   mixed-int-first total: 1000
#   str-only total: 60
#   int-only total: 600

def main():
    d = {1: 100, 2: 200, "a": 300, "b": 400}
    # str key first, then int keys
    hit = 0
    for k in ["a", 1, 2, "b"]:
        hit += d[k]
    print("mixed-str-first total:", hit)

    # int keys first, then str keys
    hit = 0
    for k in [1, 2, "a", "b"]:
        hit += d[k]
    print("mixed-int-first total:", hit)

    # str-only dict, then int-only dict
    d2 = {"p": 10, "q": 20, "r": 30}
    hit = 0
    for k in d2:
        hit += d2[k]
    print("str-only total:", hit)

    d3 = {1: 100, 2: 200, 3: 300}
    hit = 0
    for k in d3:
        hit += d3[k]
    print("int-only total:", hit)


main()
