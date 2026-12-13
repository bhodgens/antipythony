"""gh #268 wall 2 — the composed big-key bench/E2E shape (T4 + the leaf's
end-to-end counter proof). Same discipline as p09_dict.py: every measured
workload is a NAMED MODULE-LEVEL function whose body contains the hot
loop (dispatched through call_function so the adaptive tier actually
tiers up), and module globals carry the per-size inputs so the SAME
source runs under CPython and antipythony with identical semantics.

Shape: build d with keys > 2^59 via a for-loop (the loop variable itself
is i64-magnitude — the ITER seam's widened classification is exercised),
then a SECOND loop reading d[k] (the Stage B' get seam serves it —
[TIER1-SUBSCRIPT-STEPS] == nkeys). The E2E counter proof: both loops keep
the whole iteration fast-edge, [TIER1-ELEM-STEPS] == nkeys per loop pass,
zero per-element sentinels.

Selected via ITERI64_MODE (build / read / buildread); ITERI64_NKEYS sizes
the input (default 4096). stdout is one stable line so the differential
+ counter legs byte-compare against CPython 3.14.

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os

_NKEYS = int(os.environ.get("ITERI64_NKEYS", "4096"))
_KEYS = None
_DICT = None


def _make_keys(n):
    # All keys outside the smi domain (|k| > 2^59), all i64-domain: the
    # widened classification's exact input set.
    ks = []
    k = 1 << 62
    for _ in range(n):
        ks.append(k)
        k += 2
    return ks


def workload_build():
    """Loop 1: build — the loop var rides the widened ITER classification."""
    d = {}
    for k in _KEYS:
        d[k] = k - 1
    return len(d)


def workload_read():
    """Loop 2: read — d[k] rides the Stage B' get seam (SUBSCRIPT-STEPS)."""
    total = 0
    for k in _KEYS:
        total += _DICT[k]
    return total


def workload_buildread():
    """The composed E2E shape: BOTH loops in one function call."""
    d = {}
    for k in _KEYS:
        d[k] = k - 1
    total = 0
    for k in _KEYS:
        total += d[k]
    return total % (1 << 62)


def _setup():
    global _KEYS, _DICT
    _KEYS = _make_keys(_NKEYS)
    _DICT = None


MODES = {
    "build": workload_build,
    "read": workload_read,
    "buildread": workload_buildread,
}


def main():
    mode = os.environ.get("ITERI64_MODE", "buildread")
    fn = MODES.get(mode)
    if fn is None:
        print("unknown mode:", mode)
        raise SystemExit(2)
    _setup()
    if mode == "read":
        global _DICT
        _DICT = {}
        for k in _KEYS:
            _DICT[k] = k - 1
    # Warm the adaptive tier, then one final pass for the counter line.
    for _ in range(30):
        r = fn()
    print(mode, _NKEYS, r)


main()
