"""gh #268 wall 3 — prefix Subscript admission bench/E2E probe (T4).

Same discipline as gh268_iteri64_e2e.py: a NAMED MODULE-LEVEL function
whose body contains the hot loop (dispatched through call_function so
the adaptive tier actually tiers up).

Shape (gh #268's revisit-condition row): `a = d[1]` / `b = d[2]` sit in
the PREFIX block [0, E) of the typed region — before this leaf the
dict-display receiver (`d = {...}` INSIDE the workload) kept the whole
region demoted every compile (region_prefix_admissible -> false -> tier1
disabled); post-leaf the prefix-admissible shape (dict passed as a
parameter — the local-slot receiver the wall-3 admission covers)
installs regions=1 with the prefix executed boxed, and the loop body
serves the typed subscript seam.

PREFIXSUB_MODE selects the workload: main (prefix d[k]) / control (the
same loop WITHOUT prefix subscripts — the pre-leaf-admissible baseline).

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os

_KEYS = [3, 1, 4, 1, 5] * 200  # 1000 smi keys, all present in d


def workload_main(d, keys):
    """The wall-3 shape: prefix d[k] reads + typed loop (E > 0)."""
    a = d[1]
    b = d[2]
    n = 0
    for k in keys:
        if d[k] is not None:
            n += 1
    return n + a + b


def workload_control(d, keys):
    """Control: the same loop WITHOUT prefix subscripts."""
    n = 0
    for k in keys:
        if d[k] is not None:
            n += 1
    return n


MODES = {
    "main": workload_main,
    "control": workload_control,
}


def main():
    mode = os.environ.get("PREFIXSUB_MODE", "main")
    fn = MODES.get(mode)
    if fn is None:
        print("unknown mode:", mode)
        raise SystemExit(2)
    d = {1: 10, 2: 20, 3: 30, 4: 40, 5: 50, 6: 60, 9: 90}
    r = None
    for _ in range(40):
        r = fn(d, _KEYS)
    print(mode, r)


main()
