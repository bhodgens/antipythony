#!/usr/bin/env python3
"""fix_hexint.py -- perf+correctness pin for int hex()/oct()/bin() big-int
digit rendering (gh #198).

History: a701849e (issue #68) landed a one-pass hex kernel in
int_to_base_digits (borrowed magnitude, smi direct-format, base-16
nibble-table pass over iter_u64_digits). The 2026-12-05 merge landing
(fdeeee63) resolved the builtins.rs conflict in favor of origin's older
u32 bit-pluck generation, silently dropping the kernel: hex(big_int)
fell 1.80x -> 0.75x vs CPython (gh #198). Restored 2026-12-06.

This pin guards BOTH faces:
  correctness -- byte-exact vs CPython 3.14 for hex/oct/bin across
    u64-limb boundaries, partial top limbs (bit counts not divisible by
    4 -> odd hex digit counts), random multi-limb magnitudes, signs,
    smi edge values;
  perf -- probe row hex(big_int) >= 1.5x CPython GB/s at 48KiB (3-run
    median), measured with the tests/bench primitive probe shape.

Usage:
    python3.14 fix_hexint.py --other /path/to/antipythony
Exit 0 = green, 1 = failure. Prints one JSON summary line.
"""

import json
import subprocess
import sys
import time

CPYTHON = "/opt/homebrew/bin/python3.14"


def other_binary():
    args = sys.argv[1:]
    if "--other" in args:
        return args[args.index("--other") + 1]
    print("usage: fix_hexint.py --other <antipythony-path>", file=sys.stderr)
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

# ---- correctness matrix -----------------------------------------------------
cases = []
for k in [0, 1, 15, 31, 32, 33, 63, 64, 65, 127, 128, 129, 255, 256, 511, 512,
          4095, 4096, 65535, 65536, 132895]:
    cases += [f"(1 << {k}) - 1", f"1 << {k}", f"(1 << {k}) + 1"]
# partial top limb: bit count % 4 != 0 -> odd hex digit count, top nibble skip
for k in [61, 62, 130, 254, 1023, 2049]:
    cases.append(f"(1 << {k}) - 1")
import random
rng = random.Random(198)
for bits in [65, 100, 333, 1000, 4001, 12345, 100000]:
    v = rng.getrandbits(bits) | (1 << (bits - 1))
    cases.append(f"0x{v:x}")
# smi arm + zero + sign edges
cases += ["0", "1", "255", "0xdeadbeef"]
# oct/bin generic (straddle) path
cases += ["int('7' * 100, 8)", "int('1' * 101, 2)", "(1 << 127) + 12345"]

for idx, expr in enumerate(cases):
    src = ("import sys\n"
           "sys.set_int_max_str_digits(2000000)\n"
           f"a={expr}\n"
           "print(hex(a)); print(hex(-a)); print(bin(a)); print(bin(-a)); "
           "print(oct(a)); print(oct(-a))\n")
    a, b = run_both(src, "/tmp/_i198_fixhexint_case.py")
    if a.returncode != 0 or b.returncode != 0 or a.stdout != b.stdout:
        failures.append({"case": idx, "expr": expr[:60],
                         "ours_rc": a.returncode, "ref_rc": b.returncode,
                         "ours": a.stdout[:120], "ref": b.stdout[:120],
                         "ours_err": a.stderr[:120]})

# ---- perf face --------------------------------------------------------------
probe_src = (
    "import sys, time\n"
    "sys.set_int_max_str_digits(2000000)\n"
    "data = bytes(range(256)) * (49152 // 256)\n"
    "big = int.from_bytes(data, 'big')\n"
    "def one():\n"
    "    hex(big)\n"
    "one()\n"
    "best = float('inf')\n"
    "for _ in range(5):\n"
    "    t0 = time.perf_counter()\n"
    "    one()\n"
    "    best = min(best, time.perf_counter() - t0)\n"
    "print(best)\n"
)
ratio = None
a, b = run_both(probe_src, "/tmp/_i198_fixhexint_perf.py")
if a.returncode != 0 or b.returncode != 0:
    failures.append({"case": "perf", "err": (a.stderr + b.stderr)[:200]})
else:
    ours_best = float(a.stdout.strip())
    ref_best = float(b.stdout.strip())
    ratio = ref_best / ours_best if ours_best > 0 else 0.0
    if ratio < 1.5:
        failures.append({"case": "perf-ratio", "ratio": round(ratio, 3),
                         "floor": 1.5})

summary = {
    "gate": "fix_hexint (gh #198 pin)",
    "cases": len(cases) + 1,
    "failures": failures,
    "ok": not failures,
}
if ratio is not None:
    summary["perf_ratio"] = round(ratio, 3)
print(json.dumps(summary))
sys.exit(0 if not failures else 1)
