#!/usr/bin/env python3
"""fix_strrepr.py -- perf+correctness pin for the str repr/quoting kernel
(ap-obj/str_repr.rs: repr() quoting, escape minimization, ascii vs
non-ascii selection).

Sibling pin to fix_hexint.py (gh #198). str repr sits under print,
tracebacks, assert messages and any dict/list diagnostic; NO perf pin
existed before this sweep.

STATUS HONEST NOTE: ours is currently ~0.30-0.42x CPython on bulk repr
of a 48KiB string (measured 2026-12-06, M2 Ultra) - known-slow, not a
regression of record. Same posture as fix_floatrepr: an ABSOLUTE
THROUGHPUT floor (elapsed <= measured_good * 1.4) catches further
regressions; a vs-CPython ratio floor would pin today's slowness as
"the good state" forever.

  correctness -- byte-exact vs CPython 3.14 via rolling digest over
    repr() of: empty, quote-mixing (' vs " selection), tab/newline/
    backslash, C0 controls, DEL, \x80-\x9f, latin-1, astral emoji,
    \u2028\u2029, lone surrogates, 300-char and repeat-nl strings.
    repr(surrogate) parity INCLUDED (verified byte-exact).
  perf -- absolute floor, computed in-process (best-of-5):
      repr of a fixed 48KiB ascii string <= FLOOR_S. As of 2026-12-06
      one pass measures ~193us on M2 Ultra => floor at 270us
      (measured * 1.4; the 0.7x throughput convention).

NOTE: the absolute floor is machine-relative. Recalibrate by running
this pin on a quiet machine and updating MEASURED_REPR_S.

Usage:
    python3.14 fix_strrepr.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys

CPYTHON = "/opt/homebrew/bin/python3.14"

# One best-of-5 pass (repr of 'abc'*16384) took 1.93e-4 s here
# (M2 Ultra, release build, 2026-12-06). Floor = measured * 1.4.
MEASURED_REPR_S = 1.93e-4
FLOOR_S = MEASURED_REPR_S * 1.4


def other_binary():
    args = sys.argv[1:]
    if "--other" in args:
        return args[args.index("--other") + 1]
    print("usage: fix_strrepr.py --other <antipythony-path>", file=sys.stderr)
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

cases = ["", "abc", "a'b", 'a"b', "a'b\"c", "tab\there", "nl\nhere",
         "back\\slash", "\x00\x01\x1f\x7f", "caf\u00e9", "\U0001f600",
         "del\x7f", "\u0080\u009f", "a" * 300, "\r\t\v\f\a\b",
         "\u2028\u2029", "\ud800", "a\ud800b", "x" * 70, "\n" * 40,
         "both '\" quotes", "emoji \U0001f600 and 'quote'"]
for s in cases:
    feed(repr(s)); feed("\x00")
    feed(str(s) == s and "identity" or "nope"); feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixstrrepr_case.py")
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
    "s = 'abc' * 16384\n"
    "def one():\n"
    "    repr(s)\n"
    "one()\n"
    "best = float('inf')\n"
    "for _ in range(5):\n"
    "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
    "print(best)\n"
)
a, b = run_both(PERF_SRC, "/tmp/_pinsweep_fixstrrepr_perf.py")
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
                         "note": "str repr slower than floor; possible "
                                 "kernel regression"})

summary = {
    "gate": "fix_strrepr (str repr/quoting kernel)",
    "faces": ["repr digest over 22 quoting cases",
              "perf:absolute-floor"],
    "failures": failures,
    "ok": not failures,
    "perf_elapsed_s": None if a.returncode else float(a.stdout.strip()),
    "perf_floor_s": FLOOR_S,
    "ratio_vs_cpython": ratio_vs_cpython,
    "note": "known-slow vs CPython (~0.3-0.4x); absolute floor guards regressions",
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
