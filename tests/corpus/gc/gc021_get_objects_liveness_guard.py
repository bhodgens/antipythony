# Cites: C-19, C-23, D1
# gh #623 guard: gc.get_objects() reflects collected instances BOTH ways.
# The pre-fix red was over-reporting (dropped instances stayed listed);
# this fence pins the full contract:
#   - instances genuinely alive (held by a live global) ARE listed;
#   - after dropping the holder + collect(), they are NOT;
#   - a fresh instance minted after the collect IS listed again
#     (the registry projection is not merely emptied once).
# Count-only projection (C-19/D3: no refcount or address leakage).
import gc

class Marker:
    pass

held = [Marker() for _ in range(3)]

def count_markers():
    return sum(1 for o in gc.get_objects() if type(o) is Marker)

print("held count:", count_markers())
del held
gc.collect()
print("after drop+collect:", count_markers())

fresh = Marker()
print("fresh instance visible:", count_markers())
del fresh
gc.collect()
print("after fresh dropped:", count_markers())
