"""gh #602: the T7 rich byte-exact console-render band as a pytest gate.

GREEN (gh #602): a fixed render corpus renders byte-identical vs CPython 3.14
at pinned console size, gated in CI on every merge. This module wraps
tests/t07_rich/run_gate.py's differential (same two arms, same staging pin)
as collectible rows — one test per case so a divergence names its case.

Exit criterion (issue body): pytest differential suite green in CI on two
consecutive main runs.

Staging: RICH_STAGING must name the pinned rich tree (tests/t07_rich/
RICH_PIN.md — rich 14.2.0 + markdown-it-py + mdurl + pygments, one extracted
copy both arms import). Missing staging skips HONESTLY naming the package —
the tests/t04_fastapi_reach contract. AP_REQUIRE_REFERENCE=1 promotes a
missing reference interpreter to FAIL via tests/tools/_ref_python.py.
"""
from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

_WT = Path(__file__).resolve().parents[2]
_SUITE = _WT / "tests" / "t07_rich"
_CASES = _SUITE / "cases"

sys.path.insert(0, str(_WT / "tests" / "tools"))
from _ref_python import reference_or_skip  # noqa: E402
from _target_dir import build_dir  # noqa: E402


def _apt_bin() -> Path | None:
    env = os.environ.get("ANTIPYTHONY_BIN", "").strip()
    if env:
        p = Path(env)
        if p.exists():
            return p
    bd = build_dir(_WT)
    for sub in ("release", "debug"):
        cand = bd / sub / "antipythony"
        if cand.exists():
            return cand
    return None


def _staging_skip() -> str | None:
    staging = os.environ.get("RICH_STAGING", "").strip()
    if not staging or not Path(staging).is_dir():
        return (
            "T7 rich staging tree absent: set RICH_STAGING to the pinned copy "
            "(tests/t07_rich/RICH_PIN.md; needs rich==14.2.0 + deps)"
        )
    return None


@pytest.fixture(scope="module")
def gate_arms() -> tuple[str, str, dict]:
    ref = reference_or_skip()
    apt = _apt_bin()
    if apt is None:
        pytest.fail("no antipythony binary found (set ANTIPYTHONY_BIN)")
    env = dict(os.environ)
    env.pop("APX_SFCDBG", None)
    return ref, str(apt), env


def _case_ids() -> list[str]:
    return sorted(p.name for p in _CASES.glob("*.py"))


@pytest.mark.parametrize("case_name", _case_ids())
def test_t7_rich_render_byteexact(case_name: str, gate_arms: tuple[str, str, dict]) -> None:
    skip = _staging_skip()
    if skip:
        pytest.skip(skip)
    ref, apt, env = gate_arms
    case = _CASES / case_name
    r1 = subprocess.run([ref, str(case)], capture_output=True, timeout=180, env=env)
    r2 = subprocess.run([apt, "run", str(case)], capture_output=True, timeout=180, env=env)
    assert r1.returncode == r2.returncode, (
        f"{case_name}: rc diverged {r1.returncode} vs {r2.returncode}\n"
        f"apt stderr tail: {r2.stderr[-400:]!r}"
    )
    assert r1.stdout == r2.stdout, (
        f"{case_name}: stdout not byte-identical "
        f"(ref {len(r1.stdout)}B / apt {len(r2.stdout)}B; "
        f"first diff at byte "
        f"{next((k for k in range(min(len(r1.stdout), len(r2.stdout))) if r1.stdout[k] != r2.stdout[k]), min(len(r1.stdout), len(r2.stdout)))})"
    )
