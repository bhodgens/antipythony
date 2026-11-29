# weakdict_driver.py — the Plan 10 S2 slice-3 differential driver: the
# weakref + dict-watcher + arena tier. Runs byte-identical under
# antipythony (weakdict extension via build-ext) and CPython 3.14 (same
# source compiled against Python.h).
#
# Half 1 (W): the weakref C-API probes (wr_new / wr_new_int /
# wr_getref_nonref / wr_new_cb / wr_cb_fired / wr_clear_live /
# wr_store / wr_probe_stored) + the deallocation lifecycle (del +
# gc.collect() flips GetRef to 0/NULL) + the Python-side callback path
# (a Python-created ref's callback fires through the same weakref
# machinery).
# Half 2 (D): the dict-watcher probes (dw_setup / dw_events /
# dw_unwatch / dw_bad_id / dw_unwatch_silent).
# Half 3 (A): the arena round-trip (arena_roundtrip).
import sys

sys.path.insert(0, ".")
import gc

import weakdict as w


class Target:
    pass


# ---- half 1: weakref C-API ----
t1 = Target()
print("W1", w.wr_new(t1))
print("W2", w.wr_new_int())
print("W3", w.wr_getref_nonref())
r4 = w.wr_new_cb(t1)
print("W4", type(r4).__name__ in ("ReferenceType", "_weakref_token", "_weakref_proxy", "weakref"))
print("W5", w.wr_cb_fired())
print("W6", w.wr_clear_live(t1))
print("W7a", w.wr_store(t1))
print("W7b", w.wr_probe_stored())
del t1
gc.collect()
print("W7c", w.wr_probe_stored())

# Python-side callback over the C-minted ref (the same machinery).
t2 = Target()
FIRED = []


def cb(wr):
    FIRED.append(1)


r = w.wr_new_cb(t2)
# attach a Python callback via weakref on the same target
import weakref

r2 = weakref.ref(t2, cb)
del t2
gc.collect()
print("P1", len(FIRED), r2() is None)

# ---- half 2: dict watchers ----
d = {"a": 1}
print("D1", w.dw_setup(d))
d["b"] = 2
d["b"] = 3
del d["a"]
d.clear()
gc.collect()
print("D2", w.dw_events())
print("D3", w.dw_unwatch(d))
print("D4", w.dw_bad_id(d))
print("D5", w.dw_unwatch_silent(d))

# ---- half 3: arena ----
print("A1", w.arena_roundtrip())
print("DONE")
