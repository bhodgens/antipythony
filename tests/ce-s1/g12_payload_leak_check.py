# G12 deterministic leak pin — RSS is allocator-noisy in this runtime (it frees
# at GC-sweep time, not at refcount zero, and the allocator refaults freed
# pages), so the LEAK itself is pinned by the two counts that must not grow:
#
#   after-loop     tracked objects while the loop's young set is still live
#   after-collect  tracked objects once the sweep has run
#
# RED (pre-fix, N=20000): after-loop 20187, after-collect 20186  <- every
#   instance is retained forever (value_map parked the runtime Value strongly
#   and no payload block was ever freed).
# GREEN (post-fix): after-collect returns to the baseline (~1xx), i.e. the
#   instances die and their C blocks + parked Values go with them.
#
# The block half is proven by the alloc/free parity trace:
#   APX_CE_FREE_TRACE=1 ... | grep -c payload_alloc   -> N
#   APX_CE_FREE_TRACE=1 ... | grep -c payload_take    -> N
import gc
import os

import g12_payload_leak

N = int(os.environ.get("N", "20000"))
kind = os.environ.get("KIND", "Big")
Big = getattr(g12_payload_leak, kind)

n0 = len(gc.get_objects())
for i in range(N):
    o = Big()
    o = None
n1 = len(gc.get_objects())
gc.collect()
n2 = len(gc.get_objects())
print("kind", kind, "N", N, "before", n0, "after-loop", n1, "after-collect", n2, flush=True)
print("retained-per-1000", (n2 - n0) * 1000 // max(N, 1), flush=True)
