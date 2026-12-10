# T-137 — closures corpus family: def-time defaults + comprehension cells.
#
# This file wires tests/corpus/closures/ (SD01-03 def-default pins, SC01-03
# comp-lambda pins, all byte-pinned against CPython 3.14.7 via
# tests/tools/_gen_meta.py provenance) into an EXECUTED gate. Before this,
# the family was registered in NOTHING: the pins existed but no suite ran
# them, so parked-WIP commit 755863d0 could silently delete the issue #35 /
# issue #137 def-time-default fix (7b56a1f3) without turning a single test
# red. A re-revert now fails here, hard: the SD slice has NO xfail markers.
#
# Two halves, following the tests/t05_values + tests/t06_classes conventions:
#  (A) FIXTURE self-checks (green today, no implementation needed): every
#      closures case's expected triple is byte-reproducible under the
#      reference CPython 3.14 (tests/README.md corpus rules 1-3).
#  (B) DIFFERENTIAL gates (executed): the implementation's stdout/stderr/exit
#      bytes must equal the pinned triples. SD01 (loop snapshot), SD02
#      (shared mutable default) and SD03 (eval-once/order) gate the S-02-7
#      def-time evaluation fix directly — HARD, no xfail: a #137 re-revert
#      turns these RED. SC01-03 (comprehension-lambda cells) are also hard:
#      the pins (SC01/SC03 -> "2 2 2", SC02 -> "[0, 1, 2]") match the
#      call-time cell read the A9 bughunt wiring in bind_params (is_comp
#      cell wrap) already provides on trunk — issue #34's original NameError
#      symptom is fixed there. If any SC param still fails at verification,
#      the test owner decides the marker (corpus-grows: never weaken
#      silently) — deliberately no pre-marking in this re-land.
#
# FIREWALL: authored from the corpus pins + spec (docs/spec/02-control-flow.md
# S-02-7) only; written for GitHub issue #137 (RT-01).

import json
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
CORPUS_DIR = REPO_ROOT / "tests" / "corpus" / "closures"
EXPECTED_DIR = CORPUS_DIR / "expected"

# Reference discovery: unified env+PATH ladder (robustness-ci 01.01) with the
# AP_REQUIRE_REFERENCE=1 skip->fail policy — see tests/tools/_ref_python.py.
sys.path.insert(0, str(REPO_ROOT / "tests" / "tools"))
from _ref_python import reference_or_skip  # noqa: E402
from _target_dir import build_dir as _td_build_dir  # noqa: E402


def _pinned_env() -> dict:
    """S-06-15 scrubbed environment + pinned locale (C-27) — the t05/t10
    convention; the closures triples were pinned under LANG=C."""
    env = {k: os.environ[k] for k in ("PATH", "HOME") if k in os.environ}
    env["LANG"] = "C"
    return env


def cases():
    return sorted(p for p in CORPUS_DIR.glob("*.py") if p.is_file())


ALL_CASES = cases()
_CASE_PARAMS = [pytest.param(p, id=p.stem) for p in ALL_CASES]


def _ap_conform_base() -> list[str]:
    override = os.environ.get("AP_CONFORM")
    if override:
        return shlex.split(override)
    found = shutil.which("ap-conform")
    if found:
        return [found]
    for profile in ("debug", "release"):
        cand = _td_build_dir(REPO_ROOT) / profile / "ap-conform"
        if cand.exists():
            return [str(cand)]
    return []


def _impl_cmd() -> list[str] | None:
    override = os.environ.get("APX_IMPL")
    if override:
        return shlex.split(override)
    found = shutil.which("antipythony")
    if found:
        return [found, "run"]
    for profile in ("debug", "release"):
        cand = _td_build_dir(REPO_ROOT) / profile / "antipythony"
        if cand.exists():
            return [str(cand), "run"]
    return None


# ---------------------------------------------------------------------------
# (A) Fixture self-checks — green today, no implementation needed.
# ---------------------------------------------------------------------------


def test_corpus_slice_is_populated():
    # Issue #137: the family must exist with all six pins (corpus only
    # grows; assert the FLOOR). If a revert deletes the family dir, this
    # fails loudly rather than vanishing silently at collection.
    assert len(ALL_CASES) >= 6, f"only {len(ALL_CASES)} cases in {CORPUS_DIR}"
    stems = {p.stem.split("-")[0] for p in ALL_CASES}
    for req in ("SD01", "SD02", "SD03", "SC01", "SC02", "SC03"):
        assert any(s.startswith(req) for s in stems), f"missing {req} pin"


@pytest.mark.parametrize("case", _CASE_PARAMS)
def test_expected_triple_exists(case):
    stem = case.stem
    for suffix in (".stdout", ".stderr", ".exit"):
        assert (EXPECTED_DIR / (stem + suffix)).is_file(), (
            f"missing expected/{stem}{suffix}"
        )


@pytest.mark.parametrize("case", _CASE_PARAMS)
def test_reference_reproduces_expected_bytes(case):
    # Pin integrity: the reference CPython 3.14 must still reproduce the
    # recorded stdout/stderr/exit bytes (S-06-1/S-06-2). This is the CPython
    # ground truth the impl side is graded against: `def g(k=i)` in a loop
    # snapshots per-def (SD01: 0 1 2), `acc=[]` is ONE shared list
    # (SD02: [1, 2] [1, 2]), a side-effecting default runs ONCE at the def
    # statement (SD03: 'side' before 'before' ordering).
    stem = case.stem
    proc = subprocess.run(
        [reference_or_skip(), str(case)],
        capture_output=True,
        env=_pinned_env(),
        cwd=str(REPO_ROOT),
        timeout=60,
    )
    assert proc.stdout == (EXPECTED_DIR / (stem + ".stdout")).read_bytes(), (
        f"{stem}: reference stdout drift vs pin"
    )
    assert proc.stderr == (EXPECTED_DIR / (stem + ".stderr")).read_bytes(), (
        f"{stem}: reference stderr drift vs pin"
    )
    assert str(proc.returncode) == (
        EXPECTED_DIR / (stem + ".exit")
    ).read_text().strip(), f"{stem}: reference exit drift vs pin"


# ---------------------------------------------------------------------------
# (B) Differential gates — executed, NO blanket xfail. A def-time-default
#     re-revert (the silent 755863d0 deletion class) turns the SD params RED.
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("case", _CASE_PARAMS)
def test_impl_matches_pinned_bytes(case):
    # Per-channel differential (the t05 spot-case convention): run ONE case
    # under the implementation and diff the three channels against the
    # pinned triples.
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    stem = case.stem
    proc = subprocess.run([*impl, str(case)], capture_output=True,
                          env=_pinned_env(), cwd=str(REPO_ROOT), timeout=120)
    assert proc.stdout == (EXPECTED_DIR / (stem + ".stdout")).read_bytes(), (
        f"{stem}: impl stdout diverges from CPython pin "
        f"(got {proc.stdout!r})"
    )
    assert proc.stderr == (EXPECTED_DIR / (stem + ".stderr")).read_bytes(), stem
    assert proc.returncode == int(
        (EXPECTED_DIR / (stem + ".exit")).read_bytes()
    ), stem


_AP_CONFORM = _ap_conform_base()
_ap_conform_present = bool(_AP_CONFORM) and (
    Path(_AP_CONFORM[0]).is_file() or shutil.which(_AP_CONFORM[0]) is not None
)


@pytest.mark.skipif(not _ap_conform_present, reason="ap-conform bin missing")
def test_apconform_self_comparison_green():
    # 00.04 harness contract re-proven on THIS slice: reference vs reference
    # through ap-conform must pass byte-exactly on all three channels.
    proc = subprocess.run(
        _AP_CONFORM + ["run", "--corpus", "tests/corpus/closures/*.py",
                       "--impl", reference_or_skip(), "--timeout", "60",
                       "--json"],
        capture_output=True,
        text=True,
        timeout=600,
        cwd=str(REPO_ROOT),
    )
    assert proc.returncode == 0, proc.stdout + proc.stderr
    summary = json.loads(proc.stdout)["summary"]
    assert (
        summary["failed"] == 0
        and summary["errors"] == 0
        and summary["timeouts"] == 0
    ), f"harness self-comparison not green: {summary}"
    assert summary["passed"] == summary["total"] == len(ALL_CASES), summary


@pytest.mark.skipif(not _ap_conform_present, reason="ap-conform bin missing")
def test_apconform_def_defaults_slice_green_tier0():
    # Issue #137 slice gate: the SD (def-time default) cases byte-exact under
    # tier-0 through the ap-conform differential. HARD: no xfail. This is
    # the re-revert alarm — bind_params' stored-tuple path, the LocalDef /
    # Lambda / exec_module def-time evaluation, and __defaults__ serving all
    # show up here. (The SC comp-lambda cases gate via
    # test_impl_matches_pinned_bytes above.)
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    proc = subprocess.run(
        _AP_CONFORM
        + ["run", "--corpus", "tests/corpus/closures/SD*.py",
           "--impl", " ".join(impl), "--tier", "0", "--json"],
        capture_output=True,
        text=True,
        timeout=1800,
        cwd=str(REPO_ROOT),
    )
    assert proc.returncode == 0, (
        f"SD slice not green under tier-0:\n"
        f"stdout:\n{proc.stdout[-4000:]}\nstderr:\n{proc.stderr[-2000:]}"
    )
    if proc.stdout.strip():
        summary = json.loads(proc.stdout)["summary"]
        assert summary["failed"] == 0 and summary["errors"] == 0, summary
        assert summary["total"] >= 3, summary


if __name__ == "__main__":
    raise SystemExit(pytest.main([__file__, "-q"]))
