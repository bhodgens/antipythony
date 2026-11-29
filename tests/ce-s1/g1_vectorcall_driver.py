# G1 driver — PyObject_VectorcallMethod must not abort.
#
# RED (pre-fix): the first call carrying a real argument (nargsf >= 2) killed the
# process: "misaligned pointer dereference: address must be a multiple of 0x8 but
# is 0x2", rc 134 (SIGABRT). The shim had forwarded an argument TUPLE HANDLE to
# PyObject_Vectorcall, which read the tuple's ob_refcnt word as an object.
# GREEN (post-fix): every row prints.
#
# Byte-compared against CPython 3.14 (expected/g1_vectorcall_cpython314_stdout.txt).
# The exception row prints the exception TYPE only: the message text is a
# separate, pre-existing divergence ('object' vs the real class name — see the
# leaf report), and printing it would make the pin non-differential.
#
# Row F is the pydantic-shaped case: self is a ce INSTANCE (tp_new payload), so
# the vectorcall seam also crosses the handle -> Value conversion.
import g1_vectorcall
from g3_doubleconv import Box


class C:
    def hello(self):
        return "hi"

    def add(self, x):
        return ("add", x)


class Counter:
    def __init__(self):
        self.calls = 0

    def bump(self, n=1):
        self.calls += n
        return self.calls


def say(*row):
    print(*row, flush=True)


c = C()
say("A noarg", g1_vectorcall.vm_noarg(c, "hello"))
say("B onearg", g1_vectorcall.vm_onearg(c, "add", 5))
say("C offset", g1_vectorcall.vm_onearg_offset(c, "add", 7))

k = Counter()
say("D stateful", g1_vectorcall.vm_onearg(k, "bump", 3), "calls", k.calls)
say("E ce-instance", g1_vectorcall.vm_noarg(Box(9), "weight"))

try:
    g1_vectorcall.vm_noarg(c, "nope")
except AttributeError:
    say("F AttributeError raised")
