# T-09 session hygiene: reap leaked t09_* temp dirs.
#
# Why this exists: the suite historically used bare tempfile.mkdtemp with no
# cleanup registration, so killed runs leaked 128 dirs / ~43.8 GB into
# $TMPDIR between Nov 11 and Nov 26 2026. The test module now tracks every
# mkdtemp and removes it via atexit; this autouse fixture is the backstop for
# dirs leaked before that fix (or by SIGKILL, which skips atexit).
#
# The t09_* prefixes are project-unique but NOT invocation-unique: a second
# pytest run (or another worktree) sharing one $TMPDIR used to lose its live
# dirs to this reaper. Every dir the test module creates now carries a
# `.t09_owner` stamp (pid + process start time); the reaper skips any dir whose
# owner process is still alive and only removes genuinely stale dirs (dead
# owner, or a legacy leak with no stamp).

import os
import shutil
import tempfile
from pathlib import Path

import pytest

_T09_GLOB_PREFIXES = ("t09_build_", "t09_repro_", "t09_cwd1_", "t09_cwd2_")
_OWNER_FILE = ".t09_owner"


def _process_start_time(pid: int) -> str:
    """Best-effort process start timestamp (empty string if unavailable)."""
    try:
        import subprocess

        out = subprocess.run(
            ["ps", "-o", "lstart=", "-p", str(pid)],
            capture_output=True,
            text=True,
            timeout=5,
        )
    except Exception:
        return ""
    return " ".join(out.stdout.split())


OWNER_ID = f"{os.getpid()} {_process_start_time(os.getpid())}".strip()
# Share the stamp with the test module (same process) so the dirs it creates
# carry exactly this identity. It is not passed on to subprocesses (the suite
# runs them with a scrubbed env), so children never see it.
os.environ["T09_OWNER_ID"] = OWNER_ID


def _owner_alive(pid: int, start: str) -> bool:
    """True iff the recorded owner process is still running.

    Errs toward 'alive' (skip the dir) on any uncertainty so a live run is
    never robbed of its temp dirs."""
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True  # exists, owned by another user
    except OSError:
        return True  # unknown -> assume alive
    if not start:
        return True
    live_start = _process_start_time(pid)
    # A mismatch means the pid was recycled by an unrelated process: the
    # original owner is gone, so the dir is stale.
    return (not live_start) or live_start == start


def _read_owner(d: Path):
    try:
        pid_s, _, start = (d / _OWNER_FILE).read_text(encoding="utf-8").partition(" ")
    except OSError:
        return None
    try:
        return int(pid_s), start.strip()
    except ValueError:
        return None


def _reap_stale_t09_dirs() -> None:
    tmp = Path(tempfile.gettempdir())
    for prefix in _T09_GLOB_PREFIXES:
        for d in tmp.glob(prefix + "*"):
            if not d.is_dir():
                continue
            owner = _read_owner(d)
            if owner is not None and _owner_alive(*owner):
                continue  # owned by a live invocation (ours or a sibling)
            shutil.rmtree(d, ignore_errors=True)


@pytest.fixture(scope="session", autouse=True)
def _t09_temp_hygiene():
    _reap_stale_t09_dirs()
    yield
    _reap_stale_t09_dirs()
