# G12 driver — create N instances, drop each, collect, and hold the process
# open long enough for the RSS sampler. KIND=Big (tp_basicsize 4096) or
# KIND=Small (tp_basicsize 0). N from the environment (default 5000).
#
# RED (pre-fix): RSS grows ~ (basicsize + runtime object) per instance —
# 355.5 MB at N=20000 for Big vs 40.0 MB for the pure-Python control.
# GREEN (post-fix): Big within ~1 MB of Small, Small within ~5 MB of control,
# and no growth between N=5000 and N=20000.
import gc
import os

import g12_payload_leak

N = int(os.environ.get("N", "5000"))
kind = os.environ.get("KIND", "Big")
Big = getattr(g12_payload_leak, kind)

# Sanity: the C block is really attached (instances with a methods slot).
probe = Big()
attached = 0 if kind == "Small" else probe.attached()
del probe
gc.collect()

for i in range(N):
    o = Big()
    o = None
gc.collect()
print("N", N, "kind", kind, "payload", attached, flush=True)

# Optional hold phase: lets an external sampler read the post-collect RSS
# (peak vs settled is the difference between allocator churn and a leak).
hold = os.environ.get("G12_HOLD")
if hold:
    import time

    print("PID", os.getpid(), flush=True)
    time.sleep(float(hold))
