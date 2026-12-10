# T-18 — exit-path semantics (gates gh #195: the interpreter-exit seam must
# map uncaught SystemExit codes byte-exactly against CPython, with NO
# OverflowError/stderr noise when a > 2^63 int is reachable at exit).
#
# Authorship: written from the probed CPython 3.14.7 reference behavior ONLY
# (handle_system_exit in pythonrun.c semantics, each row measured live —
# see tests/corpus/exit/expected/*.meta provenance). No implementation
# source under crates/ was read for the pins.
#
# Contract pinned here (all probed on /opt/homebrew/bin/python3.14):
#   - SystemExit int code fitting C long (i64) -> value passes to the OS
#     (& 0xFF truncation: 256 -> 0, 257 -> 1, 300 -> 44, -256 -> 0)
#   - int NOT fitting C long (|code| >= 2^63)  -> status 255, SILENT
#     (no OverflowError noise on stderr — the gh #195 headline)
#   - None / no arg -> 0; bool IS int (True -> 1, False -> 0)
#   - str/float/bytes code -> str(code) + "\n" on STDERR, status 1
#   - SystemExit(a, b, ...) -> str(args-tuple) on STDERR, status 1
#   - a CAUGHT SystemExit never sets the process status
#   - > 2^63 ints in module globals / atexit callbacks at exit: clean
#
# Structure (mirrors t05_values):
#  (A) FIXTURE self-checks — every tests/corpus/exit/X*.py has an expected
#      .stdout/.stderr/.exit triple recorded from the reference (with the
#      provenance .meta written by tests/tools/_gen_meta.py), and re-running
#      the reference reproduces the pinned bytes exactly.
#  (B) ANTIPYTHONY-side differential — `ap-conform run --corpus
#      tests/corpus/exit/*.py --impl <antipythony>` green on the slice
#      (byte-exact stdout + stderr + exit code, three channels).

import glob
import os
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]

sys.path.insert(0, str(REPO_ROOT / "tests" / "tools"))
from _ref_python import reference_or_skip  # noqa: E402

CORPUS_DIR = REPO_ROOT / "tests" / "corpus" / "exit"
EXPECTED_DIR = CORPUS_DIR / "expected"


def _pinned_env() -> dict:
    """S-06-15 scrubbed environment + pinned locale (C-27) — t05 convention."""
    env = {k: os.environ[k] for k in ("PATH", "HOME") if k in os.environ}
    env["LANG"] = "C"
    return env


AP_CONFORM = os.environ.get(
    "AP_CONFORM", str(REPO_ROOT / "target" / "debug" / "ap-conform")
)
APX_IMPL = os.environ.get("APX_IMPL", "")


def cases():
    return sorted(CORPUS_DIR.glob("X*.py"))


ALL_CASES = cases()


def case_ids():
    return [p.stem for p in ALL_CASES]


# ---------------------------------------------------------------------------
# (A) Fixture self-checks — green today.
# ---------------------------------------------------------------------------


def test_corpus_slice_is_populated():
    # The gh #195 pin family: bigint exit codes + non-int codes + caught
    # semantics. 18 cases at recording time; the floor keeps the family
    # from being gutted.
    assert len(ALL_CASES) >= 18, f"only {len(ALL_CASES)} cases in {CORPUS_DIR}"


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_expected_triple_exists(case):
    stem = case.stem
    for suffix in (".stdout", ".stderr", ".exit"):
        assert (EXPECTED_DIR / (stem + suffix)).is_file(), (
            f"missing expected/{stem}{suffix}"
        )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_expected_exit_pinned(case):
    rc = (EXPECTED_DIR / (case.stem + ".exit")).read_bytes()
    assert rc.strip().lstrip(b"-").isdigit(), (
        f"{case.stem}: bad .exit content {rc!r}"
    )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_expected_bytes_stable(case):
    # S-06-1: re-run the reference, byte-compare all three channels (no
    # trimming). Cases run with cwd = the corpus dir like the pin recording
    # (exit codes/stderr are path-independent for this family).
    ref = reference_or_skip()
    proc = subprocess.run(
        [ref, case.name],
        capture_output=True, timeout=120, cwd=str(CORPUS_DIR), env=_pinned_env(),
    )
    stem = case.stem
    exp_out = (EXPECTED_DIR / (stem + ".stdout")).read_bytes()
    exp_err = (EXPECTED_DIR / (stem + ".stderr")).read_bytes()
    exp_rc = int((EXPECTED_DIR / (stem + ".exit")).read_bytes())
    assert proc.stdout == exp_out, (
        f"{stem}: stdout drift\n got={proc.stdout!r}\nwant={exp_out!r}"
    )
    assert proc.stderr == exp_err, (
        f"{stem}: stderr drift\n got={proc.stderr!r}\nwant={exp_err!r}"
    )
    assert proc.returncode == exp_rc, (
        f"{stem}: exit drift got {proc.returncode} want {exp_rc}"
    )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_case_header_cites_clauses(case):
    # tests/README.md corpus rule: every case cites spec clause ids.
    text = case.read_text(encoding="utf-8")[:800]
    assert "# Cites:" in text and "C-" in text, (
        f"{case.stem}: header does not cite clause ids"
    )


# ---------------------------------------------------------------------------
# (B) Antipythony-side differential gate — byte-exact three channels.
# ---------------------------------------------------------------------------


def _ap_conform_available():
    return Path(AP_CONFORM).is_file()


def _impl_cmd():
    if APX_IMPL:
        import shlex

        return shlex.split(APX_IMPL)
    # Prefer a fresh release build when present (the fix binary); fall back
    # to the debug tree like t05.
    runner = REPO_ROOT / "target" / "debug" / "antipythony"
    if runner.is_file():
        return [str(runner), "run"]
    return None


@pytest.mark.skipif(not _ap_conform_available(), reason="ap-conform bin missing")
def test_apconform_antipythony_full_slice():
    # gh #195 gate: the antipythony binary must match CPython BYTE-EXACTLY
    # on all three channels (stdout, stderr, exit status) over the whole
    # exit-path slice — bigint exit codes exit 255 silently, non-int codes
    # print to stderr, no OverflowError noise anywhere.
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    proc = subprocess.run(
        [AP_CONFORM, "run", "--corpus", "tests/corpus/exit/*.py",
         "--impl", *impl, "--timeout", "60", "--json"],
        capture_output=True, text=True, timeout=1800, cwd=str(REPO_ROOT),
    )
    assert proc.returncode == 0, proc.stdout[-4000:] + proc.stderr[-2000:]
    import json

    data = json.loads(proc.stdout)
    summary = data["summary"]
    assert summary["failed"] == 0 and summary["errors"] == 0 and summary["timeouts"] == 0, (
        f"exit-path differential not green: {summary}"
    )
    assert summary["passed"] == summary["total"] == len(ALL_CASES), summary
