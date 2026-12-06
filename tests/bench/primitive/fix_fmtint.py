#!/usr/bin/env python3
"""fix_fmtint.py -- perf+correctness pin for the int format-spec kernel:
format(int, spec) decimal/grouping paths (format.rs format_int /
apply_grouping / big_radix_digits).

Sibling pin to fix_hexint.py (gh #198). format_int is the single-fn
implementation behind str.format / f-string / format() for ints and had
NO perf pin before this sweep; a silent merge-swap could land exactly the
way the hex kernel's did (invisible to every gate).

  correctness -- byte-exact vs CPython 3.14 via rolling digest over
    format(v, spec) outputs across limb boundaries, signs, zero-fill,
    align, sign, grouping ',' specs. EXCLUDED as known divergences (do not
    pin until fixed): '=N' sign-pad puts sign after the pad (CPython puts
    it before), format(n, 'n') groups (CPython does not in the C locale).
          EXCEPT ValueError message text for ',x' (ours: generic Invalid
    format specifier; CPython: "Cannot specify ',' with 'x'.") - excluded.
  perf -- best-of-5 in-process timing ratio vs CPython (fix_hexint shape):
      format(big, 'd')   floor 2.9x  (measured 4.16x, M2 Ultra,
                                      2026-12-06, 49152-digit magnitude)
      format(big, ',d')  floor 2.9x  (measured 4.17x, same machine/day)

NOTE: floors are machine-relative. Recalibrate by running this pin on a
quiet machine and multiplying the measured ratio by 0.7 (fix_hexint
convention: catches a 2.4x regression while tolerating machine variance).

Usage:
    python3.14 fix_fmtint.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys

CPYTHON = "/opt/homebrew/bin/python3.14"


def other_binary():
    args = sys.argv[1:]
    if "--other" in args:
        return args[args.index("--other") + 1]
    print("usage: fix_fmtint.py --other <antipythony-path>", file=sys.stderr)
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
rng = random.Random(2011)
h = 0
def feed(s):
    global h
    for ch in s.encode():
        h = (h * 31 + ch) % 999999937

vals = [0, 1, -1, 255, -255, 10**19, -(10**19)]
for bits in [4, 15, 16, 31, 32, 63, 64, 65, 127, 128, 129, 255, 256, 511,
             512, 1000, 4093, 12345]:
    v = rng.getrandbits(bits) | (1 << (bits - 1))
    vals += [v, -v]

# digit/alt/sign/fill/align specs (',n' grouping-on-n divergence excluded,
# '=N' sign-pad divergence excluded)
specs = ["d", "+d", " d", "-d", "08d", "016d", "<10d", ">10d", "*<8d", "*>8d",
         "x", "X", "#x", "#X", "#012x", "o", "#o", "b", "#b", "#020b",
         ",d", "20,d"]
for v in vals:
    for s in specs:
        feed(format(v, s)); feed("\x00")
# f-string + str.format route through the same kernel
feed(f"{vals[10]:,}"); feed("\x00")
feed(f"{-vals[10]:+010d}"); feed("\x00")
feed("{} {:x} {:#o}".format(vals[3], vals[5], vals[7])); feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixfmtint_case.py")
if cases_a.returncode != 0 or cases_b.returncode != 0:
    failures.append({"case": "correctness",
                     "ours_rc": cases_a.returncode, "ref_rc": cases_b.returncode,
                     "ours_err": cases_a.stderr[:200],
                     "ref_err": cases_b.stderr[:200]})
elif cases_a.stdout != cases_b.stdout:
    failures.append({"case": "correctness-digest",
                     "ours": cases_a.stdout.strip()[:120],
                     "ref": cases_b.stdout.strip()[:120]})

# ---- perf faces -------------------------------------------------------------
D_SETUP = ("data = bytes(range(256)) * (49152 // 256)\n"
           "big = int.from_bytes(data, 'big')\n")
ONE = ("one()\n"
       "best = float('inf')\n"
       "for _ in range(5):\n"
       "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
       "print(best)\n")

PERF = {
    # kernel: format_int plain decimal path
    "fmt_d_big": (2.9, "    format(big, 'd')\n"),
    # kernel: format_int + apply_grouping path
    "fmt_group_big": (2.9, "    format(big, ',d')\n"),
}
ratios = {}
for tag, (floor, body) in PERF.items():
    src = ("import sys, time\n"
           "sys.set_int_max_str_digits(2000000)\n"
           + D_SETUP +
           "def one():\n" + body + ONE)
    a, b = run_both(src, f"/tmp/_pinsweep_fixfmtint_perf_{tag}.py")
    if a.returncode != 0 or b.returncode != 0:
        failures.append({"case": f"perf-{tag}",
                         "err": (a.stderr + b.stderr)[:200]})
        continue
    ours = float(a.stdout.strip())
    ref = float(b.stdout.strip())
    ratio = ref / ours if ours > 0 else 0.0
    ratios[tag] = round(ratio, 3)
    if ratio < floor:
        failures.append({"case": f"perf-{tag}", "ratio": round(ratio, 3),
                         "floor": floor})

summary = {
    "gate": "fix_fmtint (int format-spec kernel)",
    "faces": ["format(int, spec) digest across 24 specs x 42 values",
              "f-string/str.format routing"] + [f"perf:{k}" for k in PERF],
    "failures": failures,
    "ok": not failures,
    "perf_ratios": ratios,
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
