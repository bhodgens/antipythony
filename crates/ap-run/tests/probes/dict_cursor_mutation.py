# D1 differential probes: dict.iter mutation boundary (CPython 3.14 exact).
#
# Each probe prints a truth table capturing WHERE the iteration dies and
# what was yielded before it. The Rust differential suite byte-compares
# these against antipythony under tree + adaptive (+ bytecode when wired).
#
# Boundary semantics pinned live on CPython 3.14.7 (see the D1 leaf):
#   set-existing mid-iter -> NO error (size unchanged)
#   insert / del / popitem / clear mid-iter -> RuntimeError at next pull
#   pop-absent mid-iter -> NO error
#   del+reinsert (net size 0) -> NO error, re-appended entry at the end
#   mutation after clean exhaustion -> re-pull is StopIteration (disarmed)
#   RuntimeError is STICKY: later pulls keep raising
#   empty dict -> zero iterations, no error

import os

MODE = os.environ.get("D1_PROBE", "set_new")

DICT = {"a": 1, "b": 2, "c": 3, "d": 4}


def pull3(it):
    """Pull up to 3 more keys, recording each verdict."""
    out = []
    for i in range(3):
        try:
            out.append("pull%d=%r" % (i, next(it)))
        except RuntimeError as e:
            out.append("pull%d=RuntimeError:%s" % (i, str(e)))
            break
        except StopIteration:
            out.append("pull%d=StopIteration" % i)
            break
    return out


def run_probe():
    d = dict(DICT)
    it = iter(d)
    lines = ["first=%r" % next(it)]

    if MODE == "set_new":
        d["e"] = 5
        lines += pull3(it)
    elif MODE == "set_existing":
        d["b"] = 99
        lines += pull3(it)
        lines.append("b_now=%r" % d["b"])
    elif MODE == "del":
        del d["c"]
        lines += pull3(it)
    elif MODE == "popitem":
        d.popitem()
        lines += pull3(it)
    elif MODE == "pop_absent":
        r = d.pop("zz", None)
        lines.append("pop_res=%r" % r)
        lines += pull3(it)
    elif MODE == "clear":
        d.clear()
        lines += pull3(it)
    elif MODE == "del_reinsert":
        del d["d"]
        d["e"] = 5
        lines += pull3(it)
    elif MODE == "sticky":
        d["e"] = 5
        # Consume the first rejection, keep pulling.
        for i in range(4):
            try:
                next(it)
                lines.append("pull%d=value" % i)
            except RuntimeError as e:
                lines.append("pull%d=RuntimeError:%s" % (i, str(e)))
        # Restore size: STILL poisoned.
        del d["e"]
        try:
            next(it)
            lines.append("after_restore=value")
        except RuntimeError as e:
            lines.append("after_restore=RuntimeError:%s" % str(e))
        except StopIteration:
            lines.append("after_restore=StopIteration")
    elif MODE == "before_first_pull":
        d["e"] = 5
        try:
            v = next(it)
            lines.append("pull0=%r" % v)
        except RuntimeError as e:
            lines.append("pull0=RuntimeError:%s" % str(e))
    elif MODE == "after_exhaustion":
        n = 0
        for k in d:
            n += 1
        lines.append("loop_count=%d" % n)
        d["e"] = 5
        try:
            next(it)
            lines.append("repull=value")
        except StopIteration:
            lines.append("repull=StopIteration")
        except RuntimeError as e:
            lines.append("repull=RuntimeError:%s" % str(e))
    elif MODE == "empty":
        e = {}
        n = 0
        for k in e:
            n += 1
        lines.append("empty_count=%d" % n)
        e["x"] = 1
        it2 = iter(e)
        got = []
        for k in it2:
            got.append(k)
        lines.append("after_grow=%r" % (sorted(got),))
    elif MODE == "reiter":
        seen1 = []
        for k in d:
            seen1.append(k)
        seen2 = []
        for k in d:
            seen2.append(k)
        lines.append("s1=%r" % (seen1,))
        lines.append("s2=%r" % (seen2,))
    elif MODE == "loop_set_existing":
        # Classic legal shape: overwrite each visited key mid-loop.
        vals = {}
        for k in d:
            d[k] = d[k] * 100
            vals[k] = d[k]
        lines.append("completed=%r" % (sorted(vals.items()),))
    elif MODE == "loop_del":
        seen = []
        err = None
        try:
            for k in d:
                seen.append(k)
                if k == "x":
                    del d["y"]
        except RuntimeError as e:
            err = str(e)
        d["x"] = 0
        lines.append("seen=%r" % (seen,))
        lines.append("err=%r" % (err,))
    else:
        raise SystemExit("unknown D1_PROBE mode: " + MODE)

    for ln in lines:
        print(ln)


run_probe()
