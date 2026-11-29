# G7b driver — the import boundary: PyInit returns a module WITH an error set.
#
# RED (pre-fix): the import succeeds and the ValueError indicator stays set
#   import: OK g7_init_stale
# GREEN (post-fix): the import raises CPython's boundary error
#   import: SystemError: initialization of g7_init_stale raised unreported exception
# Byte-identical to CPython 3.14 (expected/g7_init_stale_cpython314_stdout.txt).
import sys

try:
    import g7_init_stale  # noqa: F401

    print("import:", "OK", "g7_init_stale")
except Exception as e:  # noqa: BLE001 — the RED shape is the point
    print("import:", type(e).__name__ + ":", str(e))
print("sanity:", 1 + 1)
sys.stdout.flush()
