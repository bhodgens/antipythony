#!/usr/bin/env python3
"""fix_intbytes.py -- perf+correctness pin for the int<->bytes kernels:
int.to_bytes (to_bytes_raw limbs -> BE/LE byte order) and
int.from_bytes (limb-wise bulk assembly).

Sibling pin to fix_hexint.py (gh #198). fix_int.py covers to_bytes/
from_bytes CORRECTNESS differentially but has NO perf floor; the P07
bench rows (to_bytes 2.58-3.66x, from_bytes 1.55-2.40x vs CPython) ride
unpinned, so a merge-swap to a byte-at-a-time loop would be invisible.

  correctness -- byte-exact vs CPython 3.14 across limb boundaries
    (bits 0/1/7/8/15/16/31/32/63/64/65/127/128/129/255/256/511/512/1024),
    +/-1 deltas at powers of two, random multi-limb magnitudes, both
    orders, signed/unsigned, length padding, exact-length round-trips;
  perf -- best-of-5 in-process timing ratio vs CPython (fix_hexint shape):
      to_bytes(49152)    floor 1.9x  (measured 2.73x, M2 Ultra, 2026-12-06)
      from_bytes(49152)  floor 1.1x  (measured 1.64x, same machine/day;
                                     thin margin: CPython 3.14 from_bytes
                                     is itself fast; floor still catches
                                     an O(n^2) rebuild like the one the
                                     from_bytes hotfix removed)

NOTE: floors are machine-relative. Recalibrate by running this pin on a
quiet machine and multiplying the measured ratio by 0.7 (fix_hexint
convention: catches a 2.4x regression while tolerating machine variance).

Usage:
    python3.14 fix_intbytes.py --other /path/to/antipythony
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
    print("usage: fix_intbytes.py --other <antipythony-path>", file=sys.stderr)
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
import random
rng = random.Random(3)
h = 0
def feed(s):
    global h
    for ch in s.encode():
        h = (h * 31 + ch) % 999999937

cases = []
for bits in [0, 1, 7, 8, 15, 16, 31, 32, 63, 64, 65, 127, 128, 129, 255,
             256, 511, 512, 1024]:
    for delta in [-1, 0, 1]:
        v = (1 << bits) + delta
        if v >= 0:
            cases.append(v)
for bits in [16, 64, 128, 333, 1000, 4093]:
    cases.append(rng.getrandbits(bits) | (1 << (bits - 1)))

for v in cases:
    for ln in [v.bit_length() // 8, (v.bit_length() + 7) // 8,
               (v.bit_length() + 7) // 8 + 2, (v.bit_length() + 15) // 16]:
        for order in ["big", "little"]:
            for signed in [False, True]:
                try:
                    b = v.to_bytes(ln, order, signed=signed)
                    feed(b.hex()); feed("\x00")
                    w = int.from_bytes(b, order, signed=signed)
                    feed(str(w == v)); feed("\x00")
                except OverflowError:
                    feed("OF"); feed("\x00")
# from_bytes negative / byteorder variants
feed(str(int.from_bytes(b"\xff", "big", signed=True))); feed("\x00")
feed(str(int.from_bytes(b"\xff\xff\xff\xff\xff\xff\xff\xff\x80", "big",
                        signed=True))); feed("\x00")
feed(str(int.from_bytes(b"\x00" * 49152, "big"))); feed("\x00")
feed(str(int.from_bytes(bytes(range(256)), "little"))); feed("\x00")
print(h)
'''

cases_a, cases_b = run_both(PROBE, "/tmp/_pinsweep_fixintbytes_case.py")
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
D_SETUP = "data = bytes(range(256)) * (49152 // 256)\nbig = int.from_bytes(data, 'big')\n"
ONE = ("one()\n"
       "best = float('inf')\n"
       "for _ in range(5):\n"
       "    t0 = time.perf_counter(); one(); best = min(best, time.perf_counter() - t0)\n"
       "print(best)\n")

PERF = {
    # kernel: Int::to_bytes BE limb export (ap-obj/int.rs)
    "to_bytes": (1.9, "    big.to_bytes(49152, 'big')\n"),
    # kernel: from_bytes limb-wise assembly
    "from_bytes": (1.1, "    int.from_bytes(data, 'big')\n"),
}
ratios = {}
for tag, (floor, body) in PERF.items():
    src = ("import sys, time\n"
           "sys.set_int_max_str_digits(2000000)\n"
           + D_SETUP +
           "def one():\n" + body + ONE)
    a, b = run_both(src, f"/tmp/_pinsweep_fixintbytes_perf_{tag}.py")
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
    "gate": "fix_intbytes (int<->bytes kernels)",
    "faces": ["to_bytes/from_bytes digest across 62 values x 4 lengths x "
              "2 orders x 2 signedness + edge variants",
              "exact round-trip"] + [f"perf:{k}" for k in PERF],
    "failures": failures,
    "ok": not failures,
    "perf_ratios": ratios,
}
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
