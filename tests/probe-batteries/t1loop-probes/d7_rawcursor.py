# D7 differential battery: the raw-smi dict-cursor pull path
# (unboxed per-element pull for smi-keyed dicts, boxed fallback) vs
# CPython 3.14. Env vars not sys.argv; stdout/rc compared separately.
#
# Shapes (each pinned CPython-exact; the raw path must be
# indistinguishable from the boxed path on EVERY pinned shape):
#
#   1. pure smi dict, plain iteration        (the raw claimed shape)
#   2. mutation mid-iteration (insert)       -> RuntimeError, sticky
#   3. mutation mid-iteration (del)          -> RuntimeError, sticky
#   4. set-existing-key mid-iteration        -> NOT a size change; continues
#   5. re-pull after RuntimeError            -> raises again (sticky)
#   6. clean exhaustion then mutate + re-pull -> NO error (disarmed)
#   7. mixed smi/str keys                    -> boxed fallback mid-loop
#   8. str-key dict                          -> boxed fallback from pull 1
#   9. empty dict                            -> zero iterations
#  10. big-int key (> smi range)             -> boxed fallback
#  11. bool key (True/False are hash-equal to 1/0) -> key-collapse shape
#  12. interleaved user next() + for-loop sharing one iterator
#  13. mutation between iter() and first pull (detected at pull 0)
#  14. iteration variable escaping the loop (last key boxed-out)
#
# Verified against /opt/homebrew/bin/python3.14 (2026-12-06) — the truth
# table is in the expected-output block below and was produced FROM
# CPython, not from antipythony.


def pure_smi(n):
    d = {}
    i = 0
    while i < n:
        d[i] = i * 2
        i += 1
    n_sum = 0
    last = None
    for k in d:
        n_sum += 1
        last = k
    return (n_sum, last)


def insert_mutation():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    try:
        for k in d:
            out.append(k)
            if k == 0:
                d[100] = "x"
    except RuntimeError as e:
        return ("RAISED", str(e), out)
    return ("NORaise", "", out)


def del_mutation():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    try:
        for k in d:
            out.append(k)
            if k == 0:
                del d[1]
    except RuntimeError as e:
        return ("RAISED", str(e), out)
    return ("NORaise", "", out)


def set_existing_mid():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    for k in d:
        out.append(k)
        if k == 0:
            d[0] = "OVERWRITE"
    return out


def sticky_repull():
    d = {0: "a", 1: "b"}
    it = iter(d)
    first = next(it)
    d[99] = "boom"
    try:
        next(it)
        return ("first-ok", first, "NORaise")
    except RuntimeError as e:
        msg1 = str(e)
    try:
        next(it)
        return ("first-ok", first, "second-NORaise")
    except RuntimeError as e:
        return ("first-ok", first, "second: " + str(e))


def disarm_after_exhaustion():
    d = {0: "a", 1: "b"}
    n = 0
    for _ in d:
        n += 1
    d[77] = "late"
    # iteration completed; a NEW loop over the same dict sees the new key
    n2 = 0
    for _ in d:
        n2 += 1
    # and the OLD (exhausted) loop's iterator, re-pulled, is silent
    return (n, n2)


def exhausted_it_silent_after_mutation():
    d = {0: "a"}
    it = iter(d)
    for _ in it:
        pass
    d[5] = "late"
    try:
        r = next(it)
        return ("silent", r)
    except StopIteration:
        return ("silent", "StopIteration")


def mixed_keys():
    d = {}
    d[0] = "a"
    d["s"] = "b"
    d[1] = "c"
    out = []
    for k in d:
        out.append(k)
    return out


def str_keys():
    d = {"x": 1, "y": 2}
    n = 0
    first = None
    for k in d:
        n += 1
        if first is None:
            first = k
    return (n, first)


def empty_dict():
    d = {}
    n = 0
    for _ in d:
        n += 1
    return n


def bigint_key():
    d = {}
    d[1152921504606846976] = "big"  # 2**60 > smi range -> Big
    d[1] = "smi"
    out = []
    for k in d:
        out.append(k)
    return out


def bool_key_collapse():
    d = {}
    d[1] = "int1"
    d[True] = "true"
    d[0] = "int0"
    d[False] = "false"
    out = []
    for k in d:
        out.append(k)
    return out


def interleaved_next():
    d = {0: "a", 1: "b", 2: "c", 3: "d"}
    it = iter(d)
    a = next(it)
    looped = []
    for k in it:
        looped.append(k)
        if len(looped) == 2:
            break
    b = next(it)
    return (a, looped, b)


def iter_to_first_pull_gap():
    d = {0: "a", 1: "b", 2: "c"}
    it = iter(d)
    d[3] = "gap"  # mutation BEFORE the first pull
    try:
        out = []
        for k in it:
            out.append(k)
        return ("NORaise", out)
    except RuntimeError as e:
        return ("RAISED", str(e))


def last_key_escape():
    d = {3: "c", 1: "a", 2: "b"}
    k = None
    for kk in d:
        k = kk
    return k


# ---------------------------------------------------------------------------
# gh #196: VALUES-iteration shapes (the raw pull extended to the entry
# VALUE column). Same boundary semantics as the keys view (CPython
# dictiter_iternext over the same di_used): sticky RuntimeError,
# overwrite continues, disarm at exhaustion, del+reinsert resumes.
# ---------------------------------------------------------------------------


def values_pure_smi(n):
    d = {}
    i = 0
    while i < n:
        d[i * 3] = i * 2
        i += 1
    total = 0
    last = None
    for v in d.values():
        total += v
        last = v
    return (total, last)


def values_insert_mutation():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    try:
        for v in d.values():
            out.append(v)
            if v == "a":
                d[100] = "x"
    except RuntimeError as e:
        return ("RAISED", str(e), out)
    return ("NORaise", "", out)


def values_del_mutation():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    try:
        for v in d.values():
            out.append(v)
            if v == "a":
                del d[1]
    except RuntimeError as e:
        return ("RAISED", str(e), out)
    return ("NORaise", "", out)


def values_set_existing_mid():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    for v in d.values():
        out.append(v)
        if v == "a":
            d[0] = "OVERWRITE"
    return out


def values_sticky_repull():
    d = {0: "a", 1: "b"}
    it = iter(d.values())
    first = next(it)
    d[99] = "boom"
    try:
        next(it)
        return ("first-ok", first, "NORaise")
    except RuntimeError as e:
        msg1 = str(e)
    try:
        next(it)
        return ("first-ok", first, "second-NORaise")
    except RuntimeError as e:
        return ("first-ok", first, "second: " + str(e))


def values_disarm_after_exhaustion():
    d = {0: "a", 1: "b"}
    n = 0
    for _ in d.values():
        n += 1
    d[77] = "late"
    n2 = 0
    for _ in d.values():
        n2 += 1
    return (n, n2)


def values_mixed_values():
    d = {}
    d[0] = "s"
    d[1] = 2
    d[2] = 3
    out = []
    for v in d.values():
        out.append(v)
    return out


def values_str_values():
    d = {"x": 1, "y": 2}
    n = 0
    first = None
    for v in d.values():
        n += 1
        if first is None:
            first = v
    return (n, first)


def values_empty_dict():
    d = {}
    n = 0
    for _ in d.values():
        n += 1
    return n


def values_bigint_value():
    d = {}
    d[1] = 1152921504606846976  # 2**60 > smi range -> Big
    d[2] = 7
    out = []
    for v in d.values():
        out.append(v)
    return out


def values_interleaved_next():
    d = {0: "a", 1: "b", 2: "c", 3: "d"}
    it = iter(d.values())
    a = next(it)
    looped = []
    for v in it:
        looped.append(v)
        if len(looped) == 2:
            break
    b = next(it)
    return (a, looped, b)


def values_del_reinsert_same_size():
    d = {0: "a", 1: "b", 2: "c"}
    out = []
    try:
        for v in d.values():
            out.append(v)
            if v == "a":
                del d[1]
                d[1] = "B"
    except RuntimeError as e:
        return ("RAISED", str(e), out)
    return ("NORaise", "", out)


def values_smis_sum_region():
    # the JIT-claimed shape: smi values, plain smi accumulator, function-
    # local — the exact shape h_iter_next_t's raw values arm claims.
    d = {}
    i = 0
    while i < 256:
        d[i] = i
        i += 1
    n = 0
    s = 0
    for v in d.values():
        n += 1
        s += v
    return (n, s)


def main():
    print("pure_smi:", pure_smi(64))
    print("insert_mutation:", insert_mutation())
    print("del_mutation:", del_mutation())
    print("set_existing_mid:", set_existing_mid())
    print("sticky_repull:", sticky_repull())
    print("disarm_after_exhaustion:", disarm_after_exhaustion())
    print("exhausted_it_silent:", exhausted_it_silent_after_mutation())
    print("mixed_keys:", mixed_keys())
    print("str_keys:", str_keys())
    print("empty_dict:", empty_dict())
    print("bigint_key:", bigint_key())
    print("bool_key_collapse:", bool_key_collapse())
    print("interleaved_next:", interleaved_next())
    print("iter_to_first_pull_gap:", iter_to_first_pull_gap())
    print("last_key_escape:", last_key_escape())
    print("values_pure_smi:", values_pure_smi(64))
    print("values_insert_mutation:", values_insert_mutation())
    print("values_del_mutation:", values_del_mutation())
    print("values_set_existing_mid:", values_set_existing_mid())
    print("values_sticky_repull:", values_sticky_repull())
    print("values_disarm_after_exhaustion:", values_disarm_after_exhaustion())
    print("values_mixed_values:", values_mixed_values())
    print("values_str_values:", values_str_values())
    print("values_empty_dict:", values_empty_dict())
    print("values_bigint_value:", values_bigint_value())
    print("values_interleaved_next:", values_interleaved_next())
    print("values_del_reinsert_same_size:", values_del_reinsert_same_size())
    print("values_smis_sum_region:", values_smis_sum_region())


main()
