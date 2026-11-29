# G7 driver — error-state discipline at the C call boundary.
#
# RED (pre-fix): row A returned 42 and left the ValueError indicator SET; the
# next unrelated lookup then observed it and raised
#   E dict_lookup after stale -> SystemError: lookup failed
# (and row B / I reported an on-entry indicator of 1).
# GREEN (post-fix): row A raises CPython's boundary SystemError with the
# original error chained as __cause__, the indicator is CONSUMED, every later
# call enters clean, and the benign dict miss still answers None.
#
# Every row is printed as "type: str" so the stdout is byte-identical to
# CPython 3.14 (expected/g7_errstate_cpython314_stdout.txt).
import sys

import g7_errstate as m


def say(*row):
    print(*row, flush=True)


def row(label, fn):
    try:
        say(label, "->", repr(fn()))
    except Exception as e:  # noqa: BLE001 — the RED shape is the point
        say(label, "->", type(e).__name__ + ":", str(e))


d = {"a": 1}

row("A val_with_err", lambda: m.val_with_err())
row("B occurred_on_entry after", lambda: m.occurred_on_entry())
row("C dict_lookup fresh miss", lambda: m.dict_lookup(d, "zz"))
row("D val_with_err again", lambda: m.val_with_err())
row("E dict_lookup after stale", lambda: m.dict_lookup(d, "zz"))
row("F null_with_err", lambda: m.null_with_err())
row("G null_no_err", lambda: m.null_no_err())
row("H raise_then_clear", lambda: m.raise_then_clear())
row("I occurred_on_entry final", lambda: m.occurred_on_entry())
row("J hit", lambda: m.dict_lookup(d, "a"))
sys.stdout.flush()
