"""gh #268 wall 4 — the counter/bench E2E probe. Same discipline as
gh268_iteri64_e2e.py: every measured workload is a NAMED MODULE-LEVEL
function whose body contains the hot loop; module globals carry the
inputs. Selected via RAWPULL_MODE (list/range/tuple/set); RAWPULL_N
sizes the input. stdout is one stable line so the differential +
counter legs byte-compare against CPython 3.14.

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os

_N = int(os.environ.get("RAWPULL_N", "4096"))
_LIST = None
_TUPLE = None
_SET = None


def _setup():
    global _LIST, _TUPLE, _SET
    _LIST = [i % 97 + 1 for i in range(_N)]
    _TUPLE = tuple(_LIST)
    _SET = set(range(1, _N + 1))


def work_list():
    t = 0
    for v in _LIST:
        t += v
    return t


def work_range():
    t = 0
    for i in range(1, _N + 1):
        t += i
    return t


def work_tuple():
    t = 0
    for v in _TUPLE:
        t += v
    return t


def work_set():
    t = 0
    for v in _SET:
        t += v
    return t


MODES = {
    "list": work_list,
    "range": work_range,
    "tuple": work_tuple,
    "set": work_set,
}


def main():
    mode = os.environ.get("RAWPULL_MODE", "list")
    fn = MODES.get(mode)
    if fn is None:
        print("unknown mode:", mode)
        raise SystemExit(2)
    _setup()
    r = 0
    for _ in range(40):
        r += fn()
    print(mode, _N, r)


main()
