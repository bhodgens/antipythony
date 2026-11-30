# i47 driver — PyObject_Vectorcall / VectorcallDict must mask
# PY_VECTORCALL_ARGUMENTS_OFFSET out of nargsf (issue #47).
#
# Every row calls the same callable twice from C: unflagged (`vec`, n) and
# flagged (`vec + 1`, n | OFFSET). The C side returns
# (unflagged_result, flagged_result, backup_slot_untouched); the two results
# must be identical and the slot must survive — on both runtimes.
#
# RED (pre-fix): the flagged call was read as a ~2^63-element argument vector.
#   antipythony aborted the process (unsafe slice::from_raw_parts precondition /
#   capacity overflow, rc 134) on the first flagged row.
# GREEN (post-fix): every row prints.
#
# Byte-compared against CPython 3.14 (expected/i47_nargsoffset_cpython314_stdout.txt).
import i47_nargsoffset as ext


class Callable:
    def __init__(self, base):
        self.base = base

    def __call__(self, a, b):
        return ("call", self.base + a, b)


def f(a, b, c=0):
    return ("f", a + b, c)


def g0():
    return "zero"


def g1(a):
    return ("one", a)


def say(*row):
    print(*row, flush=True)


say("A vc n=2 fn", ext.vc_pair(f, 3, 4))
say("B vc n=2 callable", ext.vc_pair(Callable(10), 1, 2))
say("C vc n=1", ext.vc_one(g1, 7))
say("D vc n=0", ext.vc_zero(g0))
say("E vcd n=2 no kw", ext.vcd_pair(f, 3, 4, None))
say("F vcd n=2 kw", ext.vcd_pair(f, 3, 4, {"c": 100}))
