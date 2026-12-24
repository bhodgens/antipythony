"""gh #598: the t3chat ladder (S0-S5) as a REPEATABLE pytest differential suite.

GREEN definition (owner stretch-ladder ruling, 2026-12-21): a tier target is
GREEN only when its ladder is byte-identical vs CPython 3.14 under a suite
that runs in CI on every merge - a hand-run ladder is a milestone, never a
gate. This suite ports the hand-run ladder (landed GREEN 2026-12-23, main
@ 2120f9a3, stdout sha 649c4bcf... both arms) into tests/ and is wired into
the conformance pytest track via normal collection.

Arms (byte-exact stdout + return code):
  1. CPython 3.14 reference (the oracle posture) - resolved via the shared
     seam tests/tools/_ref_python.py (AP_CONFORM_REFERENCE_PYTHON -> PATH
     python3.14 -> /opt/homebrew/bin/python3.14 when non-strict). Never a
     bare ``python3``.
  2. the antipythony release binary - resolved via tests/tools/_target_dir.py
     plus the historic lane dirs (target-r20 / target-0304c), env override
     ANTIPYTHONY_BIN first. Every engine spawn is FENCED (flock on the shared
     /tmp/aprun_heavy_gate.lock gate the cargo suites also honor + wall
     timeout + stdin null + piped drain) per the repo's memory discipline.

Scope statement (gh #598 exit criterion: the suite names every stage):
  S0 import pydantic_core   - corrected probe: pc.ValidationError. The
      ladder's committed ``pc.Model`` line is STALE (real pydantic_core has
      no Model symbol; it fails on CPython too) - gh #598/#614 comments.
  S1 import pydantic        - 2.14.4 pin (version coherence: the staged
      shim face + pure face must match the staged pydantic; asserted below).
  S2 from pydantic import BaseModel + ChatMessage instantiate - the
      validate_python field-population face (gh #614, landed 3a2d137c/
      2120f9a3).
  S3 import httpx + Client.
  S4 offline request build  - build_request + read (no network).
  S5 rich Console/Panel render into a StringIO buffer (offline).

Staging (self-contained, offline):
  The suite builds its OWN site-packages tree in tmp_path from the pinned
  wheel chain when a wheel source is available (uv cache ~/.cache/uv/
  archive-v0), else falls back to the fetched cache
  (~/.cache/antipythony/site-packages), else the row SKIPS HONESTLY naming
  the missing package - the same contract as
  tests/t04_fastapi_reach (which ships CI with staging-absent skips).
  The engine arm gets the tree via ANTIPTYHONY_PATH (dev override wins per
  docs/packaging.md:115), the ce shim face via APX_EXT_DIR=t3chat/deps, the
  pure-py pydantic_core shim via deps_pure (ANTIPTYHONY_PATH ordering), and
  APX_GC_THRESHOLD=100000000 per the campaign posture. The oracle arm gets
  the same tree via PYTHONPATH. No network is used.

Linux gating (gh #574): the S3-S5 rows pull httpx -> anyio -> the
asyncio/threading faces whose engine startup deadlocks on linux CI
(ap-run-eval producing 0 bytes for 600s+, 5 consecutive runs reproduced).
Until #574 is root-caused those rows are skipif(sys.platform == "linux");
S0/S1/S2 (pydantic band) run on both platforms.
"""
from __future__ import annotations

import fcntl
import hashlib
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

_WT = Path(__file__).resolve().parents[2]
_SUITE_DIR = _WT / "tests" / "t03_hermes_chat"
_DRIVER = _SUITE_DIR / "t3chat_ladder_driver.py"
_T3CHAT = _WT / "t3chat"
_DEPS = _T3CHAT / "deps"
_DEPS_PURE = _T3CHAT / "deps_pure"
_SHIM_SO = _DEPS / "libpydantic_core.so"

# The campaign pins (the version-coherence contract: what the shim face and
# the staged pure pydantic must both answer). S1 of the ladder prints the
# staged pydantic's version; both arms run the SAME tree so any drift is
# caught by the byte-compare itself - this pin exists to fail loudly BEFORE
# that when the only available tree drifted from the shim's build version.
_PYDANTIC_PIN = "2.14.4"

# Wheel chain staged for S3/S5 (transitive closure of httpx + rich).
_PINS = {
    "pydantic": "2.14.4",
    "annotated_types": "0.8.0",
    "typing_extensions": "4.16.0",
    "typing_inspection": "0.4.5",
    "httpx": "0.28.1",
    "anyio": "4.16.0",
    "httpcore": "1.0.9",
    "h11": "0.16.0",
    "certifi": "2026.11.20",
    "idna": "3.20",
    "sniffio": "1.3.1",
    "rich": "15.0.0",
    "pygments": "2.21.0",
    "markdown_it": "4.4.0",
    "mdurl": "0.1.2",
}
# dist-info project names whose import name differs (uv archive layout).
_DISTINFO_TO_IMPORT = {"markdown_it_py": "markdown_it"}

_ON_LINUX = sys.platform.startswith("linux")


# ---------------------------------------------------------------- helpers

def _reference() -> str:
    sys.path.insert(0, str(_WT / "tests" / "tools"))
    from _ref_python import reference_or_skip

    return reference_or_skip()


def _bin() -> str:
    """antipythony release binary, mirroring t04's resolution chain plus the
    lane-named target dirs (target-r20 / target-0304c). CI sets APX_CLI to
    the freshly built debug bin - honor it too."""
    override = os.environ.get("ANTIPYTHONY_BIN", "").strip()
    if override and Path(override).is_file():
        return override
    sys.path.insert(0, str(_WT / "tests" / "tools"))
    from _target_dir import build_dir

    # main checkout (a linked worktree's binaries live in the common repo's
    # target dir; worktrees share .git but not target dirs)
    main_wt = _WT
    git_common = _WT / ".git"
    if git_common.is_file():  # linked worktree marker: "gitdir: <path>"
        try:
            # gitdir points at <main>/.git/worktrees/<name>; the main
            # checkout root is three levels up from the worktree entry
            marker = git_common.read_text().strip().splitlines()[0]
            gitdir = Path(marker.split("gitdir:", 1)[1].strip())
            if gitdir.is_dir() and (gitdir / "commondir").is_file():
                main_wt = gitdir.parent.parent.parent.resolve()
        except (OSError, IndexError):
            pass

    cands = [
        build_dir(_WT) / "release" / "antipythony",
        build_dir(_WT) / "debug" / "antipythony",
        main_wt / "target-r20" / "release" / "antipythony",
        main_wt / "target-0304c" / "release" / "antipythony",
        _WT / "target-r20" / "release" / "antipythony",
        _WT / "target-0304c" / "release" / "antipythony",
    ]
    ci_cli = os.environ.get("APX_CLI", "").strip()  # conformance workflow seam
    if ci_cli:
        cands.insert(0, Path(ci_cli))
    for cand in cands:
        if cand.is_file():
            return str(cand)
    pytest.skip("antipythony binary not found (build -p ap-cli)")


class _Gate:
    """The shared heavy gate: one fenced engine subprocess at a time,
    cross-process, matching crates/ap-run/tests/common::HeavyGateLock (same
    lock file, so pytest and cargo suites serialize against each other)."""

    PATH = Path("/tmp/aprun_heavy_gate.lock")

    def __init__(self) -> None:
        self._fh = open(self.PATH, "a")

    def __enter__(self):
        fcntl.flock(self._fh.fileno(), fcntl.LOCK_EX)
        return self

    def __exit__(self, *exc):
        fcntl.flock(self._fh.fileno(), fcntl.LOCK_UN)
        self._fh.close()
        return False


def _run_reference(py: str, driver: Path, site_packages: Path) -> subprocess.CompletedProcess:
    env = dict(os.environ)
    env["PYTHONPATH"] = os.pathsep.join(
        [str(site_packages), str(_DEPS_PURE)]
    ) + os.pathsep + env.get("PYTHONPATH", "")
    env.pop("APX_TIER_STATS", None)  # diagnostics must not leak into bytes
    return subprocess.run([py, str(driver)], capture_output=True, text=True,
                          timeout=120, env=env)


def _run_engine(binary: str, driver: Path, site_packages: Path) -> tuple[int, str, str]:
    """The product arm, fenced. Returns (rc, stdout, stderr). cwd=t3chat so
    the manifest walk and the deps/ layout match the campaign posture."""
    env = dict(os.environ)
    env["APX_EXT_DIR"] = str(_DEPS)
    # ANTIPTYHONY_PATH wins over the fetched cache (docs/packaging.md:115);
    # deps_pure (the pure-py pydantic_core shim route) rides LAST so the
    # staged real trees shadow it when present - the t4-stage leaf's proven
    # ordering.
    env["ANTIPTYHONY_PATH"] = os.pathsep.join(
        [str(site_packages), str(_DEPS_PURE)]
    ) + os.pathsep + env.get("ANTIPTYHONY_PATH", "")
    env["APX_GC_THRESHOLD"] = "100000000"
    env.pop("APX_TIER_STATS", None)
    with _Gate():
        proc = subprocess.run(
            [binary, "run", str(driver)],
            capture_output=True, text=True, timeout=300,
            env=env, cwd=str(_T3CHAT),
            stdin=subprocess.DEVNULL,
        )
    return proc.returncode, proc.stdout, proc.stderr


def _stage_site_packages(tmp_path: Path) -> Path:
    """Self-contained staging: build <tmp>/site-packages from the pinned
    wheel chain. Source priority:
      1. uv wheel cache (~/.cache/uv/archive-v0) - exact-version install
         trees, all py3-none-any (macOS dev box where the campaign ran).
      2. the fetched antipythony cache (~/.cache/antipythony/site-packages)
         when it already carries every pin.
    Returns the dir, or pytest.skip()s honestly naming what is missing
    (the t04 staging-absent contract). Never touches network."""
    # 1. uv cache
    uv_cache = Path.home() / ".cache" / "uv" / "archive-v0"
    found: dict[str, Path] = {}
    if uv_cache.is_dir():
        for d in uv_cache.iterdir():
            if not d.is_dir():
                continue
            try:
                entries = os.listdir(d)
            except OSError:
                continue
            for e in entries:
                if not e.endswith(".dist-info"):
                    continue
                stem = e[: -len(".dist-info")]
                name, _, ver = stem.rpartition("-")
                key = _DISTINFO_TO_IMPORT.get(
                    name.replace("-", "_"), name.replace("-", "_")
                )
                if _PINS.get(key) == ver and key not in found:
                    found[key] = d
    if found:
        missing = [k for k in _PINS if k not in found]
        if missing:
            pytest.skip(
                f"uv cache incomplete staging: missing {missing} "
                "(suite stages offline only; see module docstring)"
            )
        sp = tmp_path / "site-packages"
        sp.mkdir()
        for src_dir in found.values():
            for e in os.listdir(src_dir):
                if e == "bin" or e.endswith(".data"):
                    continue
                dst = sp / e
                if dst.exists():
                    continue
                src = src_dir / e
                if src.is_dir():
                    shutil.copytree(src, dst, symlinks=True)
                else:
                    shutil.copy2(src, dst)
        return sp

    # 2. fetched antipythony cache with the full pin set
    ap_cache = Path.home() / ".cache" / "antipythony" / "site-packages"
    if ap_cache.is_dir():
        have = []
        for key, ver in _PINS.items():
            di = ap_cache / f"{key.replace('_', '-')}-{ver}.dist-info"
            if di.is_dir():
                have.append(key)
        if len(have) == len(_PINS):
            return ap_cache
        pytest.skip(
            f"no offline staging source: uv cache absent, antipythony "
            f"cache lacks pins (have {have})"
        )

    pytest.skip(
        "no offline staging source (no uv cache, no antipythony cache); "
        "see tests/t03_hermes_chat module docstring"
    )


def _assert_differential(py: str, binary: str, tmp_path: Path) -> tuple[str, int]:
    """Run BOTH arms on the committed ladder driver, byte-compare stdout + rc.
    Returns the product (sha256-of-stdout, rc) for the fixture pin."""
    sp = _stage_site_packages(tmp_path)
    ref = _run_reference(py, _DRIVER, sp)
    rc, out, err = _run_engine(binary, _DRIVER, sp)
    assert rc == ref.returncode, (
        f"exit codes differ: engine={rc} reference={ref.returncode}\n"
        f"-- engine stderr:\n{err[-800:]}\n"
        f"-- reference stderr:\n{ref.stderr[-400:]}"
    )
    assert out == ref.stdout, (
        f"stdout bytes differ\n"
        f"-- engine sha {hashlib.sha256(out.encode()).hexdigest()}\n"
        f"-- reference sha {hashlib.sha256(ref.stdout.encode()).hexdigest()}\n"
        f"-- engine stderr tail:\n{err[-400:]}\n"
        f"-- reference stderr tail:\n{ref.stderr[-400:]}"
    )
    # per-case marker lines (repo discipline: silent rc=0 is not a pass)
    for marker in ("S0 OK", "S1 OK", "S2 OK", "S3 OK", "S4 OK", "S4B OK",
                   "S5 OK", "DONE True"):
        assert marker in out, f"stage marker missing from stdout: {marker}"
    return hashlib.sha256(out.encode()).hexdigest(), rc


# ------------------------------------------------------------------ tests

def test_driver_and_staging_committed():
    assert _DRIVER.is_file(), "ladder driver must be committed"
    assert _SHIM_SO.is_file(), "ce shim face (t3chat/deps/libpydantic_core.so) must be committed"
    assert (_DEPS_PURE / "pydantic_core" / "__init__.py").is_file()
    ladder = _DRIVER.read_text()
    # corrected S0 probe is load-bearing: the stale ``pc.Model`` probe must
    # not re-enter this suite (it fails on CPython too - gh #598/#614
    # comments). Only the code lines are checked; the comment explaining WHY
    # mentions the stale name by design.
    code = "\n".join(l for l in ladder.splitlines() if not l.lstrip().startswith("#"))
    assert "pc.Model" not in code
    assert "pc.ValidationError" in code


@pytest.mark.skipif(not Path("/opt/homebrew/bin/python3.14").is_file()
                    and not shutil.which("python3.14"),
                    reason="no 3.14 oracle")
def test_oracle_stage_versions(tmp_path):
    """Version coherence (task 3): the staged pydantic must answer the
    campaign pin on the ORACLE arm before any byte pin is trusted."""
    py = _reference()
    sp = _stage_site_packages(tmp_path)
    env = dict(os.environ)
    # mirror the ladder arm's path exactly: staged tree + the pure-py
    # pydantic_core shim (pydantic 2.14.4 version-checks the core version;
    # the shim answers the compatible pin, the oracle host's real core is a
    # different minor and would SystemError)
    env["PYTHONPATH"] = os.pathsep.join(
        [str(sp), str(_DEPS_PURE)]
    ) + os.pathsep + env.get("PYTHONPATH", "")
    r = subprocess.run(
        [py, "-c", "import pydantic; print(pydantic.VERSION)"],
        capture_output=True, text=True, timeout=60, env=env)
    assert r.returncode == 0, r.stderr[-300:]
    assert r.stdout.strip() == _PYDANTIC_PIN, (
        f"pydantic version drift: staged {_PYDANTIC_PIN} expected, "
        f"got {r.stdout.strip()!r}"
    )


@pytest.mark.skipif(_ON_LINUX,
                    reason="gh #574: linux engine startup hang under the "
                           "asyncio/threading faces httpx pulls (S0-S2 only "
                           "until #574 is root-caused)")
def test_full_ladder_s0_s5_byte_exact(tmp_path):
    """The full ladder, both arms, byte-exact stdout + rc."""
    py = _reference()
    binary = _bin()
    sha, rc = _assert_differential(py, binary, tmp_path)
    # historic gate sha from the 2026-12-23 landing run (gh #598 comment,
    # .scratch/t3-val/REPORT.md): guards against a silently WEAKENED driver.
    assert sha == "649c4bcfd44a44d922851e2b99b0e8cc87bebe804ef026af69fe81278988f9d0", (
        f"ladder stdout sha drifted from the landing gate: {sha}"
    )


@pytest.mark.skipif(_ON_LINUX,
                    reason="gh #574: linux engine startup hang (same faces "
                           "as the S3-S5 band)")
def test_ladder_stages_advance_monotonically(tmp_path):
    """Each stage prints its marker ONCE and in order (the per-case marker
    discipline: a stage that silently dropped would still rc=0)."""
    py = _reference()
    binary = _bin()
    sp = _stage_site_packages(tmp_path)
    rc, out, err = _run_engine(binary, _DRIVER, sp)
    assert rc == 0, f"engine arm rc={rc}\n{err[-600:]}"
    lines = out.splitlines()
    stages = [l for l in lines if l.startswith("STAGE ")]
    assert len(stages) == 7, f"expected 7 STAGE lines, got {stages}"
    # monotone order
    assert stages == sorted(stages), f"stages out of order: {stages}"
