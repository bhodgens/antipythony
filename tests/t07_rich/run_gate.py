#!/usr/bin/env python3
"""gh #602: the T7 rich byte-exact console-render gate (runner).

GREEN definition (gh #602): every case in cases/ renders byte-identical
stdout + return code under two arms:

  A. the CPython 3.14 reference (tests/tools/_ref_python.py resolution
     seam; AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14 -> homebrew
     fallback per the non-strict posture; AP_REQUIRE_REFERENCE=1 makes a
     missing reference FAIL, never skip).
  B. the antipythony release binary (tests/tools/_target_dir.py seam;
     ANTIPYTHONY_BIN overrides).

Both arms import the SAME pinned rich copy: the staging dir named by
RICH_STAGING (the pin: tests/t07_rich/RICH_PIN.md — rich 14.2.0 +
markdown-it-py 4.4.0 + mdurl 0.1.2 + pygments 2.21.1, one extracted tree
both engines import). Every case pins the console via
Console(width=80, force_terminal=False, legacy_windows=False,
_environ={}) so renders are deterministic (no tty probes, no env reads).

Determinism contract for the corpus (C-33: mask, never weaken): a case
must not print raw object addresses (id()-derived bytes differ between
two CPython processes — ASLR), wall-clock, or pids. Cases whose rich
shape forces an address through repr() are pinned OUT and the face is
filed instead.

Usage:
  python3 tests/t07_rich/run_gate.py          # matrix; exit 0 iff all pass
  python3 tests/t07_rich/run_gate.py -v       # first-diff bytes + stderr tails
"""
import argparse
import os
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tests" / "tools"))
from _ref_python import reference_or_skip  # noqa: E402
from _target_dir import build_dir  # noqa: E402

CASES_DIR = Path(__file__).resolve().parent / "cases"


def find_apt_bin() -> Path | None:
    env = os.environ.get("ANTIPYTHONY_BIN", "").strip()
    if env:
        p = Path(env)
        if p.exists():
            return p
    bd = build_dir(REPO)
    for sub in ("release", "debug"):
        cand = bd / sub / "antipythony"
        if cand.exists():
            return cand
    return None


def run_case(binary: str, case: Path, env: dict, *, via_ap_run: bool) -> tuple[int, bytes, bytes]:
    argv = [binary, "run", str(case)] if via_ap_run else [binary, str(case)]
    p = subprocess.run(argv, capture_output=True, timeout=180, env=env)
    return p.returncode, p.stdout, p.stderr


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args()

    ref = reference_or_skip()
    apt = find_apt_bin()
    if apt is None:
        print("FAIL: no antipythony binary found (set ANTIPYTHONY_BIN)")
        return 2

    staging = os.environ.get("RICH_STAGING", "").strip()
    if not staging or not Path(staging).is_dir():
        print(
            "FAIL: RICH_STAGING must name the pinned rich staging dir "
            "(see tests/t07_rich/RICH_PIN.md)"
        )
        return 2

    env = dict(os.environ)
    env.pop("APX_SFCDBG", None)  # diagnostic side-channels off (default posture)

    cases = sorted(CASES_DIR.glob("*.py"))
    if not cases:
        print("FAIL: no cases under", CASES_DIR)
        return 2

    matrix = []
    npass = 0
    for case in cases:
        rc_r, out_r, err_r = run_case(ref, case, env, via_ap_run=False)
        rc_a, out_a, err_a = run_case(str(apt), case, env, via_ap_run=True)
        ok = rc_r == rc_a and out_r == out_a
        matrix.append((case.name, rc_r, rc_a, len(out_r), len(out_a), ok))
        if ok:
            npass += 1
        else:
            tag = "FAIL"
            if rc_r != rc_a:
                print(f"[{tag}] {case.name}: rc {rc_r} vs {rc_a}")
            if out_r != out_a:
                i = next(
                    (k for k in range(min(len(out_r), len(out_a))) if out_r[k] != out_a[k]),
                    min(len(out_r), len(out_a)),
                )
                print(f"[{tag}] {case.name}: stdout diverges at byte {i}")
                if args.verbose:
                    print("   ref:", out_r[max(0, i - 40):i + 60])
                    print("   apt:", out_a[max(0, i - 40):i + 60])
        if err_a and rc_a != 0 and args.verbose:
            print(f"   apt stderr tail: {err_a[-300:]!r}")

    print()
    print(f"T7 rich render gate (gh #602): {npass}/{len(cases)} PASS")
    for name, rc_r, rc_a, nr, na, ok in matrix:
        print(f"  {'PASS' if ok else 'FAIL'}  {name:36s} rc={rc_r}/{rc_a} out={nr}B/{na}B")
    return 0 if npass == len(cases) else 1


if __name__ == "__main__":
    sys.exit(main())
