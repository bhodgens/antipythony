# Probe 3: fused `if d.get(k) is not None:` inside a loop.
# Contract: a STORED None must behave identically to a miss in the
# is-not-None test, but must NOT take the get-default path (no default arg
# involved). A stored None contributes 0; a miss contributes 0; a real
# value contributes its value.
# Expected output under CPython 3.14.7 (truth table):
#   stored-None dict acc: 2
#   stored-None dict acc (re-loop): 2
#   missing-only dict acc: 0
#   missing-only dict acc (re-loop): 0
# NOTE (shape adjust): acc is a COUNT of keys passing the is-not-None test
# (prints 2: keys b and c), not a value sum.

def main():
    # dict that STORES None values
    d = {"a": None, "b": 10, "c": 20, "d": None}
    acc = 0
    for k in d:
        if d.get(k) is not None:
            acc += 1
    print("stored-None dict acc:", acc)

    # run the same shape again: fast path re-entry after stored-None exits
    acc = 0
    for k in d:
        if d.get(k) is not None:
            acc += 1
    print("stored-None dict acc (re-loop):", acc)

    # dict where every tested key is missing (no stored Nones at all)
    d2 = {"x": 1, "y": 2}
    acc = 0
    for k in ["ghost1", "ghost2", "ghost3"]:
        if d2.get(k) is not None:
            acc += 1
    print("missing-only dict acc:", acc)

    acc = 0
    for k in ["ghost1", "ghost2"]:
        if d2.get(k) is not None:
            acc += 1
    print("missing-only dict acc (re-loop):", acc)


main()
