# Attribution probe: the getitem loop shape with INT keys so the dict
# site + receiver go hot, dispatched through call_function — plus a
# stderr TIER1-STATS readout under APX_TIER_STATS.
# The workload mirrors p09_dict.py's workload_getitem but with int keys.

_KEYS = None
_DICT = None


def workload_getitem():
    hit = 0
    for k in _KEYS:
        if _DICT[k] is not None:
            hit += 1
    return hit


def workload_get():
    hit = 0
    for k in _KEYS:
        if _DICT.get(k) is not None:
            hit += 1
    return hit


def workload_iter():
    n = 0
    for k in _DICT:
        n += 1
    return n


def main():
    global _KEYS, _DICT
    _KEYS = [i * 2654435761 % (1 << 62) for i in range(4096)]
    _DICT = {k: k for k in _KEYS}
    # Warm many calls so the feedback cells go mono and tier-up fires.
    for _ in range(3000):
        workload_getitem()
        workload_get()
        workload_iter()
    print("getitem:", workload_getitem())
    print("get:", workload_get())
    print("iter:", workload_iter())


main()
