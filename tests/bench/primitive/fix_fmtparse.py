#!/usr/bin/env python3
"""fix_fmtparse.py -- perf+correctness pin for the format-spec parser and
generic format() dispatch (format.rs parse_spec / format_value), the
single entry point behind str.format / f-strings / format() for every
type.

Sibling pin to fix_hexint.py (gh #198). parse_spec is a single-fn byte
parser with no dedicated pin; a merge-swap to an allocation-per-byte or
char-at-a-time variant would be invisible (gh #198 pattern).

  correctness -- byte-exact vs CPython 3.14 via rolling digest over
    format(v, spec) for str and float values across fill/align/width/
    precision/sign/zero/type specs incl. error classification.
    KNOWN DIVERGENCES EXCLUDED (do not pin until fixed):
      - str '=10'/'010' (align-zero for str: CPython raises ValueError,
        ours accepts; str zero-fill: CPython pads with '0', ours raises)
      - '.0e' mantissa zero-padding (CPython '0e+00', ours 'e+00')
      - F/E/G upper-case inf/nan casing (CPython 'INF', ours 'inf')
  perf -- ABSOLUTE floor (ours is known-slow vs CPython here: float
    '.6f' bulk ~0.32x, str padding ~0.03x - see the filed findings):
      format '.6f' over the 4096-float grid <= FLOOR_S.
      As of 2026-12-06 one pass measures ~2.9ms on M2 Ultra =>
      floor 4.1ms (measured * 1.4; the 0.7x throughput convention).

NOTE: the absolute floor is machine-relative. Recalibrate by running
this pin on a quiet machine and updating MEASURED_FLOAT_FMT_S.

Usage:
    python3.14 fix_fmtparse.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys

CPYTHON = "/opt/homebrew/bin/python3.14"

# One best-of-5 pass (format '.6f' over 4096 floats) took 2.94e-3 s here
# (M2 Ultra, release build, 2026-12-06). Floor = measured * 1.4.
MEASURED_FLOAT_FMT_S = 2.94e-3
FLOOR_S = MEASURED_FLOAT_FMT_S * 1.4


def other_binary():
    args = sys.argv[1:]
    if "--other" in args:
        return args[args.index("--other") + 1]
    print("usage: fix_fmtparse.py --other <antipythony-path>", file=sys.stderr)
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

strs = ["", "abc", "a'b\"c", "caf\u00e9 \U0001f600", "x" * 40]
sspecs = ["", "s", "<10", ">10", "^10", "*<10", "*>10", ".2", ".40",
          "<10.3", ">10.2"]
for s in strs:
    for sp in sspecs:
        try:
            feed(format(s, sp)); feed("\x00")
        except (ValueError, TypeError):
            feed("EXC"); feed("\x00")

floats = [0.0, 1.0, -1.0, 0.5, 1/3, 1e16, 1e-5, 123456789.123456789,
          float("inf"), float("-inf")]
fspecs = ["", "f", ".2f", ".6f", "e", ".6e", "g", ".6g", "%", ".3%",
          "+.2f", " .2f", "010.2f", "<12.2f", ">12.2f", ",.2f", ".10f",
          "F", "E", "G"]
for f in floats:
    for sp in fspecs:
        # upper-case inf/nan casing divergence: skip F/E/G on non-finite
        if (f != f or f == float("inf") or f == float("-inf")) and sp in ("F", "E", "G"):
            continue
        try:
            feed(format(f, sp)); feed("\x00")
        except (ValueError, OverflowError):
            feed("EXC"); feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixfmtparse_case.py")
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
                             "to bisect the divergent spec"})

# ---- perf face (absolute floor) ---------------------------------------------
PERF_SRC = (
    "import time\n"
    "xs = [i / 7 for i in range(4096)]\n"
    "def one():\n"
    "    for x in xs:\n"
    "        format(x, '.6f')\n"
    "one()\n"
    "best = float('inf')\n"
    "for _ in range(5):\n"
    "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
    "print(best)\n"
)
a, b = run_both(PERF_SRC, "/tmp/_pinsweep_fixfmtparse_perf.py")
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
                         "note": "format() float path slower than floor; "
                                 "possible parser/kernel regression"})

summary = {
    "gate": "fix_fmtparse (format-spec parser + dispatch)",
    "faces": ["str spec digest 5x11", "float spec digest 10x17",
              "perf:absolute-floor"],
    "failures": failures,
    "ok": not failures,
    "perf_elapsed_s": None if a.returncode else float(a.stdout.strip()),
    "perf_floor_s": FLOOR_S,
    "ratio_vs_cpython": ratio_vs_cpython,
    "note": "known-slow vs CPython (float bulk ~0.32x, str pad ~0.03x); "
            "absolute floor guards regressions",
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
