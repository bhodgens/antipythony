#!/usr/bin/env python3
"""fix_fmtx.py -- perf+correctness pin for the format-spec RADIX path for
bigints: format(big, 'x'/'X'/'o'/'b') (format.rs format_int ->
big_radix_digits), the sibling of the hex()/oct()/bin() kernel guarded by
fix_hexint.py.

ROOT-CAUSE WATCH: fix_hexint restored the one-pass int_to_base_digits
kernel for hex()/oct()/bin() (gh #198), but format(big, 'x') still routes
through big_radix_digits. This pin's perf face documents today's state
and will FAIL LOUDLY if the radix path regresses further; the known
0.015x vs-CPython gap (format 'x' is ~65x slower than hex() on a 48KiB
magnitude, measured 2026-12-06 M2 Ultra) is FILED, not pinned as good.

  correctness -- byte-exact vs CPython 3.14 via rolling digest over
    format(v, 'x'/'X'/'#x'/'#X'/'o'/'#o'/'b'/'#b') across limb boundaries,
    partial top limbs (odd digit counts), signs, zero.
  perf -- ABSOLUTE floor (today's state is known-slow):
      format(big, 'x') on 49152-byte magnitude <= FLOOR_S.
      As of 2026-12-06 one pass measures ~10.3ms on M2 Ultra =>
      floor 14.4ms (measured * 1.4; the 0.7x throughput convention).

NOTE: the absolute floor is machine-relative. Recalibrate by running
this pin on a quiet machine and updating MEASURED_FMT_X_S. If the radix
kernel is ever unified with int_to_base_digits, the floor should be
re-set to measured*1.4 of the NEW number (expected ~2 orders faster).

Usage:
    python3.14 fix_fmtx.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys

CPYTHON = "/opt/homebrew/bin/python3.14"

# One best-of-5 pass (format(big, 'x'), 49152-byte magnitude) took
# 1.03e-2 s here (M2 Ultra, release build, 2026-12-06). Floor = *1.4.
MEASURED_FMT_X_S = 1.03e-2
FLOOR_S = MEASURED_FMT_X_S * 1.4


def other_binary():
    args = sys.argv[1:]
    if "--other" in args:
        return args[args.index("--other") + 1]
    print("usage: fix_fmtx.py --other <antipythony-path>", file=sys.stderr)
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
import sys
sys.set_int_max_str_digits(2000000)
import random
rng = random.Random(41)
h = 0
def feed(s):
    global h
    for ch in s.encode():
        h = (h * 31 + ch) % 999999937

vals = [0, 1, -1, 255, -255, 15, 16, 17]
for bits in [3, 4, 5, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129,
             255, 256, 511, 512, 1023, 1024, 4093, 12345]:
    v = rng.getrandbits(bits) | (1 << (bits - 1))
    vals += [v, -v]
specs = ["x", "X", "#x", "#X", "o", "#o", "b", "#b", "016x", "#020b",
         "<24x", ">24X"]
for v in vals:
    for s in specs:
        feed(format(v, s)); feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixfmtx_case.py")
if cases_a.returncode != 0 or cases_b.returncode != 0:
    failures.append({"case": "correctness",
                     "ours_rc": cases_a.returncode, "ref_rc": cases_b.returncode,
                     "ours_err": cases_a.stderr[:200],
                     "ref_err": cases_b.stderr[:200]})
elif cases_a.stdout != cases_b.stdout:
    failures.append({"case": "correctness-digest",
                     "ours": cases_a.stdout.strip()[:120],
                     "ref": cases_b.stdout.strip()[:120],
                     "note": "rerun the embedded PROBE with rows printed "
                             "to bisect the divergent spec/value"})

# ---- perf face (absolute floor) ---------------------------------------------
PERF_SRC = (
    "import sys, time\n"
    "sys.set_int_max_str_digits(2000000)\n"
    "data = bytes(range(256)) * (49152 // 256)\n"
    "big = int.from_bytes(data, 'big')\n"
    "def one():\n"
    "    format(big, 'x')\n"
    "one()\n"
    "best = float('inf')\n"
    "for _ in range(5):\n"
    "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
    "print(best)\n"
)
a, b = run_both(PERF_SRC, "/tmp/_pinsweep_fixfmtx_perf.py")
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
                         "note": "format(big, 'x') slower than floor; "
                                 "possible radix-kernel regression"})

summary = {
    "gate": "fix_fmtx (bigint format radix path)",
    "faces": ["format 'x'/'X'/'o'/'b' digest over ~54 values x 12 specs",
              "perf:absolute-floor"],
    "failures": failures,
    "ok": not failures,
    "perf_elapsed_s": None if a.returncode else float(a.stdout.strip()),
    "perf_floor_s": FLOOR_S,
    "ratio_vs_cpython": ratio_vs_cpython,
    "note": "FILED: format 'x' radix path ~0.015x CPython (big_radix_digits "
            "vs int_to_base_digits); floor guards today's state only",
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
