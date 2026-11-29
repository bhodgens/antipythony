# G3 driver — repeated conversion of ONE ce instance + argument marshalling.
#
# RED (pre-fix): the first conversion REMOVED the ce->runtime value-map entry
# (value_conv.rs `take_runtime_value`), so
#   - passing the instance to a Python callable after one conversion delivered
#     nargs=0 instead of nargs=1 ("a call passes 0 arguments"), and
#   - the next conversion of the same instance raised
#     "SystemError: PyObject_GetAttr: NULL object".
# GREEN (post-fix): identity holds, every conversion succeeds, argc is intact.
#
# Every row is guarded and flushed so a RED run still shows every later row
# (the pre-fix failure surfaced at the NEXT unrelated API call — the reported
# symptom shape).
#
# Byte-compared against CPython 3.14 (expected/g3_doubleconv_cpython314_stdout.txt).
import sys

from g3_doubleconv import Box


def say(*row):
    print(*row, flush=True)


def row(label, fn):
    try:
        say(label, fn())
    except Exception as e:  # noqa: BLE001 — the RED shape is the point
        say(label, "EXC", type(e).__name__, str(e))


def probe(*a):
    return ("nargs", len(a), type(a[0]).__name__ if a else None)


b = Box(5)

row("A weight", lambda: b.weight())
row("B weight again", lambda: b.weight())
row("C me is b", lambda: b.me() is b)
row("D call_fn after me", lambda: b.call_fn(probe))
row("E selfattr after me", lambda: b.selfattr()())
row("F weight after", lambda: b.weight())
row("G selfattr", lambda: b.selfattr()())

b2 = Box(6)
row("H two instances", lambda: (b.weight(), b2.weight()))
row("I call_fn twice", lambda: (b.call_fn(probe), b.call_fn(probe)))
row("J types", lambda: (type(b).__name__, type(b2).__name__))
sys.stdout.flush()
