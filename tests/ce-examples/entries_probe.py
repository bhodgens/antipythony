# entries_probe.py — the entries.c differential probe (both arms).
# Python-level re-reads of the C-seeded class-dict attrs (gh #84 face).
import entriesmod

EO = entriesmod.EO
try:
    d = EO.__entries
    print("PY __entries", len(d))
except AttributeError as e:
    print("PY __entries FAIL", e)
try:
    print("PY member", EO.RED)
except AttributeError as e:
    print("PY member FAIL", e)
EO.extra = {"k": 1}
print("PY extra", EO.extra)
print("DONE")
