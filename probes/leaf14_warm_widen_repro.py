#!/usr/bin/env python3
"""fused-loop leaf-14 regression probe: the WARM WIDEN byte-exactness break.

Repro (deterministic, found by the leaf-14 consolidated bench's warm config,
NOT covered by any prior leaf's cold-single-call battery):

  2 warmup calls of bench_widen(10000), then the timed bench_widen(3000000),
  under APX_TIER=adaptive, STRICT mode (APX_PERF_MODE unset), on any binary
  carrying the leaf-9 augop-hotness commit (18c66440) or later.

Expected (CPython 3.14, tree, bytecode, and pre-leaf-9 adaptive binaries):
  576460762303423488   (warmup 1)
  576460762303423488   (warmup 2)
  576463752303423488   (timed call)

Observed on the campaign tip: the timed call prints 3000000 (the loop
bound) - the accumulator slot returns the wrong register content.

Characterization (leaf-14 bisect):
- Bisect: osr-l6910 tip eafc0077 EXACT -> osr-l78 tip 5372b869 WRONG; the
  delta commits are 18c66440 (leaf 9: augop hotness tags) + 488f4950
  (leaf 8: OSR_MAX_LIVE 16->64). Leaf 9 is the mechanism: its (cur,rhs)
  tag pairs let the augop-only widen body reach has_int_hotness, so the
  fn compiles a TIER-1 fast path at the call boundary for the first time.
- NOT an OSR bug: APX_OSR_OFF=1 still wrong (transfers=0, tier1=1).
  APX_TIER=tree / bytecode exact. PERF MODE EXACT (i64 domain, no smi
  gate) - the strict-mode smi-range side-exit path is the corrupt one.
- 2^59-boundary-shaped: sub-boundary warm shapes are exact.
- Pre-leaf-9 adaptive binaries are exact (widen never reached tier-1
  before the augop tags existed).
- Root-cause pointer for the fix leaf: strict-mode tier-1 fast path
  (emit_fastpath_body) + h_store_smi "value IS in smi domain by
  construction" contract + the leaf-3 design row ("strict OSR bodies
  adopt the perf P1 overflow ops, or the shape deopts ONCE to baseline")
  which was scoped to OSR bodies and never applied to the tier-1 route
  that leaf 9 unlocked for augop bodies.

Exit 0 = exact (pass). Exit 1 = the divergence reproduced.
"""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PY = "/opt/homebrew/bin/python3.14"
BIN = Path(os.environ.get(
    "AP_FUSED_BIN",
    "/Volumes/tmp/aptarget/widen-fix/release/antipythony"))

WIDEN = """\
def bench_widen(n):
    acc = 576460752303423488  # 2^59: outside the smi band, inside i64
    j = 0
    while j < n:
        acc += 1000000
        j += 1
    return acc

print(bench_widen(10000))
print(bench_widen(10000))
print(bench_widen(3000000))
"""

EXPECTED = "576460762303423488\n576460762303423488\n576463752303423488\n"


def main():
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False) as f:
        f.write(WIDEN)
        probe = f.name
    ref = subprocess.run([PY, "-S", probe], capture_output=True,
                         text=True, timeout=300).stdout
    ok = True
    if ref != EXPECTED:
        print(f"ORACLE-SHIFT: CPython now prints {ref!r}")
        ok = False
    env = dict(os.environ)
    env.pop("APX_SYNC_TIERUP", None)
    env["APX_TIER"] = "adaptive"
    got = subprocess.run([str(BIN), "run", probe], capture_output=True,
                         text=True, env=env, timeout=300).stdout
    if got != EXPECTED:
        print(f"DIVERGE (warm widen, strict adaptive): {got!r}")
        ok = False
    # perf mode must stay exact
    env["APX_PERF_MODE"] = "1"
    got_perf = subprocess.run([str(BIN), "run", probe], capture_output=True,
                              text=True, env=env, timeout=300).stdout
    if got_perf != EXPECTED:
        print(f"DIVERGE (warm widen, PERF adaptive): {got_perf!r}")
        ok = False
    os.unlink(probe)
    print("warm-widen probe:", "EXACT" if ok else "DIVERGED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
