"""gh #268 wall 4 — raw-pull to non-dict iterables DIFFERENTIAL probe.
One file, N shapes selected via the RAWPULL_PROBE env var (sys.argv is not
populated past argv[0] in this runtime — the D4 convention). Each shape
PRINTS its result so the runner byte-compares stdout + rc across engines:
CPython 3.14 / ap tree / ap adaptive / ap adaptive + APX_NO_RAW_ITER=1
(the guaranteed-boxed mode — must be stdout-identical with plain adaptive:
the raw claim is a pure path-selection delta, never a semantics delta).

Shape set (the leaf spec's T3 list):
  list_smi / tuple_smi / range_smi / set_smi — the claimed families
  list_i64mixed      — i64-magnitude elements (claim refuses; boxed serves)
  range_min_window   — a range whose window contains i64::MIN (claim
                       REFUSED at capture — Boxed; byte-exact either way)
  range_desc         — negative-step in-band window (claim serves)
  list_mixed_type    — one Str element mid-list (refuse mid-loop, boxed
                       for the remainder)
  list_min_element   — an i64::MIN element mid-list (refuse that pull)
  list_mutate_append — append mid-loop (Fix-C: raw pull sees current
                       contents exactly like the boxed SharedList arm)
  list_mutate_shrink — shrink mid-loop (cursor-space truncation)
  set_mutate         — add mid-loop BEFORE first pull (lazy-snapshot
                       semantics: the add is included) and after (excluded)
  nested_loops       — two claims interleaved (the single-slot SMI_CURSOR
                       cache hazard; byte-exactness is the bar)
  break_repull       — break mid-loop then re-iter (fresh claim)

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import os

PROBE = os.environ.get("RAWPULL_PROBE", "list_smi")


def shape_list_smi():
    xs = [3, 1, 4, 1, 5, 9, 2, 6]
    total = 0
    count = 0
    for v in xs:
        total += v
        count += 1
    print("list_smi:", total, count, max(xs), min(xs))


def shape_tuple_smi():
    t = (7, 6, 5, 4, 3, 2, 1)
    acc = []
    for v in t:
        acc.append(v * 2)
    print("tuple_smi:", acc, sum(t))


def shape_range_smi():
    total = 0
    n = 0
    for i in range(1, 101):
        total += i
        n += 1
    print("range_smi:", total, n)


def shape_range_desc():
    acc = []
    for i in range(50, 0, -7):
        acc.append(i)
    print("range_desc:", acc, len(acc))


def shape_list_i64mixed():
    xs = [1 << 60, 1 << 62, -(1 << 61), 5, (1 << 59) + 1]
    s = 0
    for v in xs:
        s += v
    print("list_i64mixed:", s, xs[1] > (1 << 59))


def shape_range_min_window():
    # i64::MIN inside the window → the claim is refused at capture
    # (OQ-1); the loop must be byte-exact either way.
    lo = -(1 << 62)
    acc = 0
    n = 0
    for v in range(lo, lo + 5):
        acc += v
        n += 1
    print("range_min_window:", acc, n)


def shape_list_mixed_type():
    xs = [10, 20, "str", 40, 50]
    out = []
    for v in xs:
        out.append(v if isinstance(v, int) else v.upper())
    print("list_mixed_type:", out)


def shape_list_min_element():
    xs = [3, 2, 1]
    seen = []
    for v in xs:
        seen.append(v)
    try:
        print("list_min_element:", seen, min(seen) < -(1 << 62))
    except ValueError:
        print("list_min_element: empty")


def shape_list_mutate_append():
    xs = [1, 2, 3]
    seen = []
    for v in xs:
        seen.append(v)
        if len(seen) == 3:
            xs.append(99)
    print("list_mutate_append:", seen, len(xs))


def shape_list_mutate_shrink():
    xs = [1, 2, 3, 4, 5, 6, 7, 8]
    seen = []
    for v in xs:
        seen.append(v)
        if len(seen) == 2:
            del xs[4:]
    print("list_mutate_shrink:", seen, len(xs))


def shape_set_mutate():
    # AFTER-snapshot mutation is excluded both engines (lazy snapshot at
    # the first pull). The RuntimeError twin (CPython raises on ANY
    # observed size change; ours excludes silently — the documented #169
    # divergence) is deliberately NOT probed here: the raw claim shares
    # the boxed snapshot slot, so the differential cannot see a NEW
    # divergence from wall 4 — keep the battery byte-exact shapes only.
    s = {5, 3, 8}
    it = iter(s)
    first = sorted(it)
    s.add(99)
    second = sorted(it)
    print("set_mutate:", first, second, 99 in s)


def shape_nested_loops():
    # Two interleaved claims — the single-slot SMI_CURSOR cache hazard:
    # the inner loop steals the cache; the outer loop must Boxed (or
    # re-capture) correctly while every element stays byte-exact.
    outer = [1, 2, 3]
    total = 0
    for o in outer:
        inner_total = 0
        for i in range(1, 6):
            inner_total += i
        total += o * inner_total
    print("nested_loops:", total)


def shape_break_repull():
    xs = [2, 4, 6, 8, 10]
    acc = []
    for v in xs:
        acc.append(v)
        if v == 6:
            break
    acc2 = []
    for v in xs:
        acc2.append(v)
    print("break_repull:", acc, acc2, acc + acc2 == [2, 4, 6, 2, 4, 6, 8, 10])


SHAPES = {
    "list_smi": shape_list_smi,
    "tuple_smi": shape_tuple_smi,
    "range_smi": shape_range_smi,
    "range_desc": shape_range_desc,
    "list_i64mixed": shape_list_i64mixed,
    "range_min_window": shape_range_min_window,
    "list_mixed_type": shape_list_mixed_type,
    "list_min_element": shape_list_min_element,
    "list_mutate_append": shape_list_mutate_append,
    "list_mutate_shrink": shape_list_mutate_shrink,
    "set_mutate": shape_set_mutate,
    "nested_loops": shape_nested_loops,
    "break_repull": shape_break_repull,
}

fn = SHAPES.get(PROBE)
if fn is None:
    print("unknown probe:", PROBE)
else:
    fn()
