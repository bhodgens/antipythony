# G4 driver — extension-controlled lengths must be Python exceptions, never
# aborts, panics, or silent empty objects.
#
# RED (pre-fix): the huge rows abort the process (Rust "capacity overflow"
# panic / SIGSEGV) and the negative rows return an EMPTY object with no error.
# Each row runs in its own process, so pick one row at a time:
#     G4_ROW=tuple_neg antipythony run g4_bounds_driver.py
#
# GREEN (post-fix): every row returns the CPython 3.14.7 error (SystemError /
# MemoryError / ValueError / OverflowError) and rc stays 0.
#
# CPython differential: the negative and the 1<<62-shaped rows pin CPython's
# own messages (see expected/g4_bounds_cpython314_stdout.txt); Pin 1<<61 rows
# are antipythony-only — CPython allocates 2^61 bytes lazily for PyTuple_New and
# gets OOM-killed by the OS before it can raise.
import os
import sys

import g4_bounds

ROWS = [
    ("uni_neg", "uni_neg"),
    ("uni_huge", "uni_huge"),
    ("tuple_neg", "tuple_neg"),
    ("tuple_huge", "tuple_huge"),
    ("list_neg", "list_neg"),
    ("list_huge", "list_huge"),
    ("pack_neg", "pack_neg"),
    ("pack_huge", "pack_huge"),
    ("lw_neg", "lw_neg"),
    ("lw_huge", "lw_huge"),
    # Cross-cluster hand-off (exports_pydantic.rs belongs to cluster 03):
    # run with G4_ROW=bytes_neg to see the current silent-clamp behaviour.
    ("bytes_neg", "bytes_neg"),
]


def show(v):
    t = type(v).__name__
    if t in ("tuple", "list"):
        return "%s len=%d" % (t, len(v))
    if t == "str":
        return "str len=%d %r" % (len(v), v)
    if t == "bytes":
        return "bytes len=%d %r" % (len(v), v)
    return "%s %r" % (t, v)


only = os.environ.get("G4_ROW") or (sys.argv[1] if len(sys.argv) > 1 else None)

for label, name in ROWS:
    if only is not None and only != name:
        continue
    fn = getattr(g4_bounds, name)
    try:
        r = fn()
    except BaseException as e:
        # print(..., str(e)) — NOT "%s" % e: the runtime's %-formatting of an
        # exception instance still falls back to the object repr.
        print(label, "->", type(e).__name__ + ":", str(e), flush=True)
    else:
        print(label, "-> ok", show(r), flush=True)
print("G4 SURVIVED", flush=True)
