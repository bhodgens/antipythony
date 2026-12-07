#!/usr/bin/env python3
"""fix_floatrepr.py -- perf+correctness pin for the float repr kernel
(ap-obj/float_repr.rs shortest-round-trip Ryu-style rendering, exercised
via repr(float)/str(float)).

Sibling pin to fix_hexint.py (gh #198). float repr is on the hot
call-frequency chart (f'{x}' in numeric loops, json-ish dumps paths) and
has NO perf pin before this sweep.

STATUS HONEST NOTE: ours is currently ~0.50x CPython on bulk repr of
4096 floats (measured 2026-12-06, M2 Ultra) - a known-slow kernel, not a
regression of record. The perf face therefore pins an ABSOLUTE THROUGHPUT
FLOOR (ops/sec >= measured_good * 0.7) rather than a vs-CPython ratio
floor: it cannot catch "CPython got faster" but it catches a further
2.4x-style merge-swap regression exactly like fix_hexint's floor did.

  correctness -- byte-exact vs CPython 3.14 via rolling digest over
    repr()+str() of: curated edge table (0.0/-0.0, 1/3, 2/3, e+-limits,
    5e-324 denormal, 1e16/1e17 switchover, inf/nan, -1e-300), i/7 and i/3
    grids, powers 10^e / 2^e, mantissa x exponent cross product. EXCLUDED
    as known divergences (do not pin until fixed): format(x, '.0e')
    zero-padded mantissa, format(x, 'F'/'E'/'G') upper inf/nan casing,
    format(nan) renders NaN not nan, struct.unpack('>d', ...) returns int.
  perf -- absolute floor, computed in-process (best-of-5):
      repr over a fixed 4096-float grid >= FLOOR_S (seconds; see
      MEASURED_REPR_S below). As of 2026-12-06 one full pass measures
      ~2.4ms on M2 Ultra => floor set at 3.4ms (measured * 1.4; the
      equivalent of the 0.7x throughput convention).

NOTE: the absolute floor is machine-relative. Recalibrate by running
this pin on a quiet machine, halving the printed elapsed, and updating
MEASURED_REPR_S.

Usage:
    python3.14 fix_floatrepr.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys

CPYTHON = "/opt/homebrew/bin/python3.14"

# One best-of-5 pass over the 4096-float grid took 2.4e-3 s here
# (M2 Ultra, release build, 2026-12-06). Floor = measured * 1.4.
MEASURED_REPR_S = 2.4e-3
FLOOR_S = MEASURED_REPR_S * 1.4


def other_binary():
    args = sys.argv[1:]
    if "--other" in args:
        return args[args.index("--other") + 1]
    print("usage: fix_floatrepr.py --other <antipythony-path>", file=sys.stderr)
    sys.exit(2)


def run_both(src, tmpfile):
    with open(tmpfile, "w") as f:
        f.write(src)
    a = subprocess.run([OTHER, tmpfile], capture_output=True, text=True,
                       timeout=300)
    b = subprocess.run([CPYTHON, tmpfile], capture_output=True, text=True,
                       timeout=300)
    return a, b


OTHER = other_binary()
failures = []

# ---- correctness battery ----------------------------------------------------
PROBE = r'''
h = 0
def feed(s):
    global h
    for ch in s.encode():
        h = (h * 31 + ch) % 999999937

vals = [0.0, -0.0, 1.0, -1.0, 0.1, 0.2, 0.3, 1/3, 2/3, 1e16, 1e17, 1e308,
        5e-324, 1.7976931348623157e308, 3.141592653589793, 2.718281828459045,
        1e-5, 1e-4, 123456789.123456789, 1/7, 100.0, 1e100,
        9.999999999999999e22, float("inf"), float("-inf"), float("nan"),
        -1e-300, 0.5, 0.05, 1.5, 2.5]
vals += [i / 7 for i in range(1, 200)]
vals += [i / 3 for i in range(1, 100)]
vals += [10.0 ** e for e in range(-8, 9)]
vals += [2.0 ** e for e in range(-30, 31, 3)]
vals += [(1 + i/16) * 10.0**e for i in range(16) for e in (-3, 0, 3, 6, 9)]
for v in vals:
    feed(repr(v)); feed("\x00")
    feed(str(v)); feed("\x00")
# f-string route
for v in vals[:20]:
    feed(f"{v}"); feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixfloatrepr_case.py")
if cases_a.returncode != 0 or cases_b.returncode != 0:
    failures.append({"case": "correctness",
                     "ours_rc": cases_a.returncode, "ref_rc": cases_b.returncode,
                     "ours_err": cases_a.stderr[:200],
                     "ref_err": cases_b.stderr[:200]})
elif cases_a.stdout != cases_b.stdout:
    failures.append({"case": "correctness-digest",
                     "ours": cases_a.stdout.strip()[:120],
                     "ref": cases_b.stdout.strip()[:120]})

# ---- perf face (absolute floor) ---------------------------------------------
PERF_SRC = (
    "import time\n"
    "xs = [i / 7 for i in range(4096)]\n"
    "def one():\n"
    "    for x in xs: repr(x)\n"
    "one()\n"
    "best = float('inf')\n"
    "for _ in range(5):\n"
    "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
    "print(best)\n"
)
a, b = run_both(PERF_SRC, "/tmp/_pinsweep_fixfloatrepr_perf.py")
ratio_vs_cpython = None
if a.returncode != 0 or b.returncode != 0:
    failures.append({"case": "perf",
                     "err": (a.stderr + b.stderr)[:200]})
else:
    ours_best = float(a.stdout.strip())
    ref_best = float(b.stdout.strip())
    ratio_vs_cpython = round(ref_best / ours_best, 3) if ours_best > 0 else 0.0
    if ours_best > FLOOR_S:
        failures.append({"case": "perf-absolute-floor",
                         "elapsed_s": ours_best, "floor_s": FLOOR_S,
                         "note": "float repr slower than floor; possible "
                                 "kernel regression"})

summary = {
    "gate": "fix_floatrepr (float repr kernel)",
    "faces": ["repr/str/f-string digest over ~600 floats",
              "perf:absolute-floor"],
    "failures": failures,
    "ok": not failures,
    "perf_elapsed_s": None if a.returncode else float(a.stdout.strip()),
    "perf_floor_s": FLOOR_S,
    "ratio_vs_cpython": ratio_vs_cpython,
    "note": "known-slow vs CPython (~0.5x); absolute floor guards regressions",
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
