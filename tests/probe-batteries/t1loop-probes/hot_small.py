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


def main():
    global _KEYS, _DICT
    _KEYS = list(range(4096))
    _DICT = {k: k for k in _KEYS}
    for _ in range(200):
        workload_getitem()
        workload_get()
    print("getitem:", workload_getitem())
    print("get:", workload_get())


main()
