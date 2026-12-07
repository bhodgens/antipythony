#!/usr/bin/env python3
"""fix_strint.py -- perf+correctness pin for the bigint decimal kernels:
str(int)/repr(int) digit rendering (Int::to_string_raw) and
int(str) parsing (parse_int_str / dc_parse_base10).

Sibling pin to fix_hexint.py (gh #198): guards BOTH faces of the two
decimal int<->str kernels in ap-obj/int.rs + builtins.rs parse_int_str.

  correctness -- byte-exact vs CPython 3.14 across u64-limb boundaries,
    partial top limbs, random multi-limb magnitudes, signs, smi edges,
    round-trip str->int->str, and base 0/2..36 parsing incl. 0x/0o/0b
    prefixes and underscore rules (the gh #257 divergences -- whitespace-only
    echo and int("10", 0) prefix inference -- are FIXED; face 3 now pins
    the exact error-TEXT digests, not just the classification);
  perf -- best-of-5 in-process timing ratio vs CPython (fix_hexint shape):
      str(big)  floor 1.4x   (measured 2.04x, M2 Ultra, 2026-12-06,
                              49152-digit magnitude)
      int(dec)  floor 2.1x   (measured 3.11x, same machine/day)

NOTE: floors are machine-relative. Recalibrate by running this pin on a
quiet machine and multiplying the measured ratio by 0.7 (fix_hexint
convention: catches a 2.4x regression while tolerating machine variance).

Usage:
    python3.14 fix_strint.py --other /path/to/antipythony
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
    print("usage: fix_strint.py --other <antipythony-path>", file=sys.stderr)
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
# One probe program prints one stable digest line per face; the digest is a
# rolling arithmetic hash over output bytes (identical computation in both
# runtimes), so byte-exactness is checked without moving megabytes.
PROBE = r'''
import sys
sys.set_int_max_str_digits(2000000)
import random
rng = random.Random(1981)
h = 0
def feed(s):
    global h
    for ch in s.encode():
        h = (h * 31 + ch) % 999999937

bit_sizes = [0, 1, 4, 15, 16, 31, 32, 33, 63, 64, 65, 127, 128, 129, 191,
             192, 255, 256, 511, 512, 1023, 1024, 4093, 12345]
vals = []
for bits in bit_sizes:
    v = (rng.getrandbits(bits) | (1 << (bits - 1))) if bits else 0
    vals += [v, -v]
vals += [0, 1, -1, 10, -10, 10**19, -(10**19), 10**64, -(10**65)]

# face 1: str()/repr() digit rendering
for v in vals:
    feed(str(v)); feed("\x00"); feed(repr(v)); feed("\x00")
print(h)
h = 0

# face 2: int(str) parse + round-trip, bases 0 and 2..36
strs = ["0", "1", "-1", "9" * 64, "-" + "9" * 65, "9" * 128, "-" + "9" * 129,
        "0x" + "f" * 40, "0o" + "7" * 40, "0b" + "1" * 40, "0X10", "0O17",
        "0B11", "  42  ", "1_000_000", "_1", "1_", "1__0", "0_x10"]
for bits in [16, 63, 64, 65, 128, 1000, 4093]:
    v = rng.getrandbits(bits) | (1 << (bits - 1))
    strs.append(str(v)); strs.append("-" + str(v))
for base in [0, 2, 8, 10, 16, 36]:
    for s in strs:
        try:
            v = int(s, base) if base else int(s)
            feed(str(v)); feed("\x00"); feed(str(v.bit_length())); feed("\x00")
        except ValueError:
            feed("VE"); feed("\x00")
print(h)
h = 0

# face 3: error classification AND exact error TEXT (gh #257 fixed the
# whitespace echo and base-0/base-range texts, so the digest now covers the
# full messages, including the repr-quoted raw input).
for s in ["", "abc", "1_2_3", "1__2", "_1", "1_", "0x10", "12.5", "+-1",
          " ", "\t", "010", "0_10", "00x10", "0x_f", "0b_11", "10"]:
    try:
        v = int(s)
        feed(str(v))
    except ValueError as e:
        feed("VE:" + str(e))
    feed("\x00")
for args in [("zz", 36), ("10", 1), ("10", 37), ("0x10", 16), ("10", 0),
             ("0x10", 0), ("0b11", 0), ("0o17", 0), ("ff", 0), ("-0x10", 0),
             ("gg", 16), ("  x  ", 16)]:
    try:
        v = int(*args)
        feed(str(v))
    except ValueError as e:
        feed("VE:" + str(e))
    feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixstrint_case.py")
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
           "big = int.from_bytes(data, 'big')\n"
           "dec = str(big)\n")
ONE = ("one()\n"
       "best = float('inf')\n"
       "for _ in range(5):\n"
       "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
       "print(best)\n")

PERF = {
    # kernel: Int::to_string_raw decimal rendering (ap-obj/int.rs)
    "str_big": (1.4, "    str(big)\n"),
    # kernel: parse_int_str base-10 bulk parse (builtins.rs + dc_parse_base10)
    "int_parse": (2.1, "    int(dec)\n"),
}
ratios = {}
for tag, (floor, body) in PERF.items():
    src = ("import sys, time\n"
           "sys.set_int_max_str_digits(2000000)\n"
           + D_SETUP +
           "def one():\n" + body + ONE)
    a, b = run_both(src, f"/tmp/_pinsweep_fixstrint_perf_{tag}.py")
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
    "gate": "fix_strint (decimal int<->str kernels)",
    "faces": ["str/repr(bigint) rendering", "int(str) parse + roundtrip",
              "int() error classification"] + [f"perf:{k}" for k in PERF],
    "failures": failures,
    "ok": not failures,
    "perf_ratios": ratios,
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
