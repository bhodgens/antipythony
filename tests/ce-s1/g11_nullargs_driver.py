# G11 driver — NULL arguments must be Python exceptions, never process aborts.
#
# RED (pre-fix): each NULL call aborted ("null pointer dereference", rc 134 /
# SIGSEGV) — one unprotected deref per C entry point. Run ONE row at a time to
# see which entry point dies (`antipythony run` takes no script arguments, so
# the selector is the environment):
#     G11_ROW=n_float antipythony run g11_nullargs_driver.py
# (with no selector the driver runs every row; pre-fix the FIRST row aborts the
# process, so the per-entry evidence comes from the single-row runs).
#
# GREEN (post-fix): each call returns the API's error value with the error state
# set, and n_propagate surfaces a typed SystemError in Python.
#
# NO CPython differential arm: CPython 3.14 dereferences all of these and dies.
# Our pinned behaviour (clean exception) is a deliberate, recorded divergence —
# see expected/g11_nullargs_antipythony_stdout.txt.
import os
import sys

import g11_nullargs

ROWS = [
    ("A", "n_float"),
    ("B", "n_utf8"),
    ("C", "n_tuple_size"),
    ("D", "n_dictset"),
    ("E", "n_modadd"),
    ("F", "n_typename"),
    ("G", "n_long"),
    ("H", "n_propagate"),
]

only = os.environ.get("G11_ROW") or (sys.argv[1] if len(sys.argv) > 1 else None)

for label, name in ROWS:
    if only is not None and only != name:
        continue
    fn = getattr(g11_nullargs, name)
    if name == "n_propagate":
        try:
            fn()
            print(label, "no exception", flush=True)
        except SystemError as e:
            print(label, "SystemError", e, flush=True)
    else:
        print(label, fn(), flush=True)
sys.stdout.flush()
