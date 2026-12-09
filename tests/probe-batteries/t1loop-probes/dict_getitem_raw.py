# Stage B' differential battery: the WIDENED guarded dict-subscript seam
# (full i64 key/value domain) vs CPython 3.14. Env vars not sys.argv;
# stdout/rc compared separately (the run_probes.sh / tier_seam convention).
#
# Shapes (each pinned CPython-exact; the raw widened seam must be
# indistinguishable from the boxed path on EVERY pinned shape):
#
#   1. smi-domain key loop (keys < 2^59)            (the Stage-B core shape)
#   2. IntI64-domain key loop (keys ~2^62)          (THE widened shape —
#      the p09 make_keys domain: i * 2654435761 % 2^62)
#   3. miss → KeyError mid-loop (IntI64 keys)       (the twin raises; the
#      fast path never does)
#   4. miss → KeyError mid-loop (smi keys)          (pre-widening behavior
#      preserved)
#   5. non-dict receiver flip mid-loop              (per-access Dict
#      re-check side-exit)
#   6. del mid-loop → mutation_epoch bump → probe row invalidation → the
#      locked path / RuntimeError semantics (the issue179 shape)
#   7. re-entry after mid-loop side-exit            (the dict_getitem_loop
#      "double-accumulate re-loop" shape)
#   8. None-valued hit (`is not None` fold)         (None MUST deopt)
#   9. str-key loop mixed with int-key loop         (boxed fallback both ways)
#  10. beyond-i64 key (IntBig) lookup               (boxed: the register
#      cannot carry it — exact hit via the twin)
#
# Run under: APX_TIER=0 / APX_TIER=adaptive / APX_TIER=adaptive +
# APX_NO_RAW_GETITEM=1 (the kill-switch = the guaranteed-boxed mode), each
# byte-exact vs the reference interpreter.


def smi_loop(n):
    d = {}
    i = 0
    while i < n:
        d[i] = i * 3
        i += 1
    hit = 0
    for k in d:
        if d[k] is not None:
            hit += 1
    return hit


def make_keys(count):
    return [i * 2654435761 % (1 << 62) for i in range(count)]


def big_loop(keys):
    d = {}
    for k in keys:
        d[k] = k
    hit = 0
    for k in keys:
        if d[k] is not None:
            hit += 1
    return hit


def big_loop_values_match(keys):
    d = {}
    for k in keys:
        d[k] = k + 5
    acc = 0
    for k in keys:
        acc += d[k]
    return acc % (1 << 40)


def miss_midloop_big(keys):
    d = {}
    for k in keys:
        d[k] = k
    hit = 0
    fired = None
    probe = list(keys)
    probe.insert(len(probe) // 2, 1234567890123456789)
    try:
        for k in probe:
            hit += 1
            if d[k] is not None:
                pass
    except KeyError as e:
        fired = e.args[0]
    return (hit, type(fired).__name__ if fired is not None else "none",
            fired is not None)


def miss_midloop_smi():
    d = {0: 10, 1: 20, 2: 30}
    hit = 0
    fired = None
    try:
        for k in [0, 1, 7, 2]:
            hit += 1
            if d[k] is not None:
                pass
    except KeyError as e:
        fired = e.args[0]
    return (hit, type(fired).__name__ if fired is not None else "none",
            fired)


def receiver_flip_midloop():
    d = {0: 1, 1: 2, 2: 3}
    hit = 0
    flip = [{0: 5, 1: 6, 2: 7}, "not-a-dict"]
    fired = None
    try:
        for i in [0, 1, 2, 0, 1, 2]:
            tgt = flip[1] if i == 2 else flip[0]
            if tgt[i] is not None:
                hit += 1
    except TypeError as e:
        fired = type(e).__name__
    return (hit, fired)


def del_midloop():
    d = {0: 10, 1: 20, 2: 30, 3: 40}
    out = []
    try:
        for k in d:
            out.append(k)
            if k == 1:
                del d[2]
    except RuntimeError as e:
        out.append(type(e).__name__)
    # Post-loop reads: the deleted key misses, the rest hit (the mutation
    # epoch invalidates any committed probe row — locked path exact).
    post = []
    for k in [0, 2, 3]:
        try:
            post.append(d[k])
        except KeyError:
            post.append("KeyError")
    return (out, post)


def reentry_after_sideexit():
    d = {0: 1, 1: 2, 2: 3}
    hit = 0
    # First pass fires the miss side-exit mid-loop; second pass runs clean
    # (the fast path must re-enter after the twin finished the loop).
    try:
        for k in [0, 9, 2]:
            if d[k] is not None:
                hit += 1
    except KeyError:
        pass
    hit2 = 0
    for k in [0, 1, 2]:
        if d[k] is not None:
            hit2 += 1
        if d[k] is not None:
            hit2 += 1
    return (hit, hit2)


def none_valued_hits():
    d = {0: None, 1: 5, 2: None}
    hit = 0
    for k in [0, 1, 2]:
        if d[k] is not None:
            hit += 1
    return hit


def str_key_mixed():
    d = {"a": 1, "b": 2, 3: 3}
    out = []
    for k in ["a", "b", 3]:
        out.append(d[k])
    for k in [3, "b"]:
        out.append(d[k])
    return out


def bigint_beyond_i64():
    # NOTE: beyond-i64 dict KEYS are a pre-existing base divergence
    # (subscript_key's A3 ssize_t clamp fires before the Dict arm; CPython
    # does not clamp dict subscripts). NOT this leaf's scope — this shape
    # pins the >smi-range, WITHIN-i64 domain (the widened seam's new serve
    # class) and the get()-path beyond-i64 behavior (exact on base).
    d = {}
    huge = 1 << 100
    d[huge] = 42
    mid = 6755399441055744  # > smi range, within i64: the IntI64 tag domain
    d[mid] = 7
    out = [d.get(huge), d.get(mid), d[mid], d.get(12345678901234567890)]
    return out


def main():
    print("smi_loop:", smi_loop(200))
    keys = make_keys(300)
    print("big_loop:", big_loop(keys))
    print("big_loop_values_match:", big_loop_values_match(keys[:200]))
    print("miss_midloop_big:", miss_midloop_big(keys[:100]))
    print("miss_midloop_smi:", miss_midloop_smi())
    print("receiver_flip_midloop:", receiver_flip_midloop())
    print("del_midloop:", del_midloop())
    print("reentry_after_sideexit:", reentry_after_sideexit())
    print("none_valued_hits:", none_valued_hits())
    print("str_key_mixed:", str_key_mixed())
    print("bigint_beyond_i64:", bigint_beyond_i64())


main()
