#!/usr/bin/env python3
"""fix_fmtx.py -- perf+correctness pin for the format-spec RADIX path for
bigints: format(big, 'x'/'X'/'o'/'b') (format.rs format_int ->
int_to_base_digits_local), the sibling of the hex()/oct()/bin() kernel
guarded by fix_hexint.py.

History: fix_hexint restored the one-pass int_to_base_digits kernel for
hex()/oct()/bin() (gh #198), but format(big, 'x') kept routing through
big_radix_digits + an unconditional decimal conversion in format_int
(gh #256, 0.015x vs CPython). Fixed 2026-12-06: the radix arms now use
the kernel and the decimal string is lazy; format 'x' measured 1.62x
CPython (M2 Ultra, 49152-byte magnitude) on the fixed tree.

  correctness -- byte-exact vs CPython 3.14 via rolling digest over
    format(v, 'x'/'X'/'#x'/'#X'/'o'/'#o'/'b'/'#b') across limb boundaries,
    partial top limbs (odd digit counts), signs, zero.
  perf -- RATIO floor vs CPython (gh #256 closed; the old absolute floor
    guarded the known-slow state and is retired):
      format(big, 'x') >= RATIO_FLOOR x CPython at 48KiB (best-of-5).
      Floor 1.5x: measured 1.62x; sibling kernel (fix_hexint) pins 1.86x.

NOTE: the ratio floor is machine-relative on the same host as CPython
(runs both binaries). Recalibrate by running this pin on a quiet machine
and updating RATIO_FLOOR (convention: floor = measured_good * 0.7).

Usage:
    python3.14 fix_fmtx.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys

CPYTHON = "/opt/homebrew/bin/python3.14"

# gh #256 fix measured 1.62x vs CPython (M2 Ultra, 2026-12-06).
# Floor = measured * 0.7 throughput convention, rounded to 1.5x.
RATIO_FLOOR = 1.5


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
# u128 boundary + >u128 magnitudes (gh #256 battery additions)
vals += [2**128 - 1, 2**128, 2**128 + 1, -(2**128 - 1), -(2**128)]
big = int.from_bytes(bytes(range(256)) * (49152 // 256), 'big')
vals += [big, -big, (1 << 384) - 1]
specs = ["x", "X", "#x", "#X", "o", "#o", "b", "#b", "016x", "#020b",
         "<24x", ">24X", "_x", "_X", "_o", "_b", "#_x", "#_b", "012_x",
         "^22o", "=+30x"]
for v in vals:
    for s in specs:
        try:
            r = format(v, s)
        except Exception as e:
            r = f"{type(e).__name__}|{e}"
        feed(str(r)); feed("\x00")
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

# ---- perf face (ratio floor vs CPython) --------------------------------------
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
    if ratio_vs_cpython < RATIO_FLOOR:
        failures.append({"case": "perf-ratio-floor",
                         "ratio_vs_cpython": ratio_vs_cpython,
                         "floor": RATIO_FLOOR,
                         "note": "format(big, 'x') fell below the gh #256 "
                                 "ratio floor; radix-kernel regression"})

summary = {
    "gate": "fix_fmtx (bigint format radix path)",
    "faces": ["format 'x'/'X'/'o'/'b' digest over ~60 values x 21 specs",
              "perf:ratio-vs-cpython"],
    "failures": failures,
    "ok": not failures,
    "perf_elapsed_s": None if a.returncode else float(a.stdout.strip()),
    "ratio_floor": RATIO_FLOOR,
    "ratio_vs_cpython": ratio_vs_cpython,
    "note": "gh #256 CLOSED: radix path on the int_to_base_digits kernel; "
            "ratio floor replaces the retired absolute floor",
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
