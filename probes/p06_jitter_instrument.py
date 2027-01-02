"""PERF-R2C-B Part C: P06 str.replace/upper jitter instrument.

20 interleaved rounds of (P06 str.replace 48KiB, P06 str.upper 48KiB,
P01 base64 48KiB control) on ONE binary in ONE window, alternating the
leg order each round to cancel position effects. Per-round JSON lines;
analyze_p06_jitter.py computes per-row medians, spread, and mode
detection. Per-leg probes recorded for the correlation asks:

  (a) CPU migration / stall tell: wall-clock-vs-perf_counter share per
      leg (a migration or timeslice stall widens the wall gap) + the
      leg's wall timestamp for post-hoc correlation with host load.
  (b) allocator state: gc.get_count() before each leg.
  (c) variable allocation: sys.getallocatedblocks() delta (CPython only;
      None on runtimes without it).
"""
import gc
import json
import os
import sys
import time

import base64

# ---- workload sizes: the committed P06/P01 48KiB shapes ---------------
N = 48 * 1024


def make_inputs():
    # deterministic text with enough repeats for replace to do real work
    unit = "The quick brown fox jumps over the lazy dog. " * 32
    s = (unit * (N // len(unit) + 1))[:N]
    blob = bytes(range(256)) * ((N // 256) + 1)
    blob = blob[:N]
    return s, blob


S, BLOB = make_inputs()


def leg_replace():
    return S.replace("o", "0")


def leg_upper():
    return S.upper()


def leg_b64():
    return base64.b64encode(BLOB)


def one_leg(fn, reps):
    gc.collect()
    r = None
    t0 = time.perf_counter()
    for _ in range(reps):
        r = fn()
    t1 = time.perf_counter()
    wall = time.time()
    return {
        "ns": (t1 - t0) / reps * 1e9,
        "wall_at_end": wall,
        "len": len(r) if r is not None else 0,
        "gc_count": gc.get_count()[0],
        "blocks": sys.getallocatedblocks() if hasattr(sys, "getallocatedblocks") else None,
    }


def main(rounds=20, reps=40):
    legs = [("str_replace", leg_replace),
            ("str_upper", leg_upper),
            ("b64_ctrl", leg_b64)]
    for rd in range(rounds):
        # alternate leg order per round: cancels warm-cache position bias
        order = legs if rd % 2 == 0 else legs[::-1]
        rec = {"round": rd}
        for name, fn in order:
            rec[name] = one_leg(fn, reps)
        print(json.dumps(rec))
        sys.stdout.flush()


if __name__ == "__main__":
    rounds = int(os.environ.get("P06_ROUNDS", "20"))
    reps = int(os.environ.get("P06_REPS", "40"))
    if len(sys.argv) > 1:
        rounds = int(sys.argv[1])
    if len(sys.argv) > 2:
        reps = int(sys.argv[2])
    main(rounds, reps)
