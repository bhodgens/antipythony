# T-10 — threading (gates implementation leaf 02.07 Native threading).
#
# Authorship: written from the spec pack ONLY (docs/spec/02-control-flow.md,
# docs/spec/05-builtins-stdlib-v1.md — the threading row of §5.3.2,
# docs/compat-contract.md C-14/C-19/C-28/D1, plans/antipythony/master.md,
# plans/antipythony/tests/README.md, and leaf 02.07's Expose/Gate in
# plans/antipythony/02-native-backend/orchestrator.md). The author has not read
# any implementation source under crates/.
#
# This file has THREE kinds of tests:
#
#  (A) FIXTURE self-checks (must be GREEN today; they test the corpus, not
#      antipythony): every tests/corpus/threading/T1*.py has an expected
#      .stdout/.stderr/.exit triple produced by real /opt/homebrew/bin/python3.14
#      runs; each case is run THREE times here and all three runs must be
#      byte-identical on all channels (determinism is the enemy — a 3-run drift
#      means the case has an unmasked race and must be REWRITTEN into
#      rendezvous form, never deleted); header-citation lint; no-sleep lint
#      (sleep-based timing is banned for this slice — spec 05 threading row:
#      "corpus MAY assert logical ordering only, never wall-clock timing");
#      refcount-API lint (C-19/D3); and the reference-vs-reference differential
#      through `ap-conform run --impl <python3.14>` over the whole slice.
#
#  (B) ANTIPYTHONY-side gate tests (xfail(strict=False) until leaf 02.07
#      lands): `ap-conform run --corpus tests/corpus/threading/*.py --impl
#      <antipythony>` must go green on the whole slice (leaf Gate part 1), plus
#      per-channel spot gates against pinned triples, plus the GIL-free
#      correctness differential (T120: parallel CPU results == sequential
#      baseline bytes).
#
#  (C) SCALING harness (leaf Gate part 2: "scaling case >= 3x on 4 cores" —
#      MEASURED, never asserted against the reference). One green plumbing test
#      runs T121 through serial/parallel modes on the reference and only RECORDS
#      timings (CPython with GIL is expected near 1.0x — asserting on that would
#      be asserting CPython's own GIL away). The >=3x gate itself is an xfail
#      test over the antipythony impl, guarded by a core-count skip (>= 4
#      logical cores; this authoring host reports 24).
#
# See plans/antipythony/tests/T-10-threading.md for the case table, per-case
# determinism rules, and CONTRACT-GAPS.

import functools
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]


def _mask_root(data: bytes) -> bytes:
    """Normalize absolute corpus paths in stderr self-check pins.

    CPython 3.14 resolves the script path to an ABSOLUTE path in tracebacks
    and warning locations, so pins recorded the original checkout's absolute
    path and failed in every other worktree/CI. The mask collapses any
    absolute prefix that precedes a tests/corpus/ path to <ROOT>/... .
    Line numbers, caret columns, and message text are untouched, so the pin
    still diffs everything semantic (C-33: mask, never weaken). Follows the
    in-tree precedent tests/t09_binary (_norm_stderr, S-06-7 caveat). The
    differential gate (ap-conform, reference vs implementation) stays
    byte-exact with NO masking; this applies only to reference self-checks.
    """
    return re.sub(rb"/[^\s\"',;()]*?(tests/corpus/[^\s\"',;()]*)",
                  rb"<ROOT>/\1", data)


def _mask_ref_stdlib(data: bytes) -> bytes:
    """Normalize the reference interpreter's own stdlib paths in pins.

    T109's thread-excepthook traceback embeds the reference's threading.py
    frames with absolute install paths (/opt/homebrew/Cellar/... on the
    pinned dev box, /opt/hostedtoolcache/... on CI linux). Same class as
    _mask_root: host-conditional bytes in a darwin-authored pin; mask the
    prefix up to lib/python3.14/ and keep line numbers + message (issue #17;
    CI run 45812388868/45875642580, 2026-11-26). Applied to reference
    self-checks only; the differential gate stays unmasked (C-33).
    """
    return re.sub(rb"/[^\s\"',;()]*?lib/python3\.14/([^\s\"',;()]*)",
                  rb"<REF>/lib/python3.14/\1", data)
    # NOTE: line NUMBERS inside threading.py frames are also patch-conditional
    # (3.14.7: 1082/1024; 3.14.10: 1083/1025). Masking them would drop the
    # semantic frame identity, so instead the Face-A self-check skips the case
    # unless the resolved reference IS the pinned patch (see PIN_PATCH_T10;
    # issue #37 — the drift axis is the CPython patch, not the OS, so the old
    # darwin-only guard let macos-15 + 3.14.10 through and it drifted).


# Cases whose pinned triple is frozen to one exact CPython PATCH release.
# T109's thread-excepthook stderr embeds the reference's threading.py frame
# line numbers (issue #17, then issue #37): 3.14.7 emits bootstrap_inner
# 1082/_bootstrap 1024; 3.14.10 emits 1083/1025 — byte-verified identical
# shift on BOTH CI legs (ubuntu and macos-15 both run 3.14.10 under
# setup-python), which proves the drift rides the patch version, not the OS.
# Keyed by stem -> pinned 'X.Y.Z'; the guard below skips whenever the resolved
# reference reports a different patch.
PIN_PATCH_T10 = {"T109-exception-in-thread": "3.14.7"}

# Cases whose REFERENCE run needs a host thread capacity above the default
# OS floor (issue #37): T133-10k-tasks-bounded spawns N=10_000 real OS
# threads from plain CPython; hosted macos-15 runners enforce
# kern.num_taskthreads below 10k, so the reference child dies with
# "RuntimeError: can't start new thread" (proven via the rc/stderr
# diagnostics added above; run 46114320141 / 46328971712). This is a host
# CAPABILITY gap, not an engine or reference behavior: the case stays
# pinned and runs wherever the capacity exists (ubuntu CI: green; this
# dev box: 16384, green). Where the probe shows the 10k+margin demand
# cannot fit, the two reference-executing tests skip with an auditable
# reason — house style for capability gates (see the CORES<4 scaling
# skipif below; AP_REQUIRE_REFERENCE governs the MISSING-REFERENCE
# channel only, not capability skips).
# Probe sources: darwin `sysctl -n kern.num_taskthreads`; linux
# /proc/self/limits "max user processes"; AP_T10_THREAD_CAP overrides the
# probe (test seam + documented manual override, e.g. cgroup pids.max
# caps the probe cannot see). Unknown/failed probe -> no skip (fail the
# case rather than silently widen).
_THREAD_CASES = {
    "T133-10k-tasks-bounded": 10_000 + 128,  # N=10000 workers + interpreter headroom
}


@functools.lru_cache(maxsize=1)
def _host_thread_cap() -> int | None:
    override = os.environ.get("AP_T10_THREAD_CAP", "").strip()
    if override.isdigit():
        return int(override)
    try:
        if sys.platform == "darwin":
            out = subprocess.run(["sysctl", "-n", "kern.num_taskthreads"],
                                 capture_output=True, timeout=10, text=True)
            return int(out.stdout.strip()) if out.returncode == 0 else None
        with open("/proc/self/limits") as fh:
            for line in fh:
                if line.lower().startswith("max user processes"):
                    # fields: "Max user processes  <soft>  <hard>"; 'unlimited'
                    # -> None (no cap visible -> don't skip, run the case).
                    parts = line.split()
                    return int(parts[3]) if len(parts) > 3 and parts[3].isdigit() else None
    except (OSError, ValueError):
        return None
    return None


def _require_thread_capacity(stem: str) -> None:
    need = _THREAD_CASES.get(stem)
    if need is None:
        return
    cap = _host_thread_cap()
    if cap is not None and cap < need:
        pytest.skip(
            f"{stem}: reference spawns 10k OS threads; host thread cap is "
            f"{cap} < {need} (host capability, issue #37)")


CORPUS_DIR = REPO_ROOT / "tests" / "corpus" / "threading"
EXPECTED_DIR = CORPUS_DIR / "expected"
# Reference discovery: unified env+PATH ladder (robustness-ci 01.01).
# reference_or_skip() version-checks the candidate and enforces the
# AP_REQUIRE_REFERENCE=1 skip->fail policy; see tests/tools/_ref_python.py.
sys.path.insert(0, str(REPO_ROOT / "tests" / "tools"))
from _ref_python import reference_or_skip  # noqa: E402


import functools


@functools.lru_cache(maxsize=1)
def _reference_version() -> str:
    """Exact 'X.Y.Z' reported by the resolved reference interpreter.

    _ref_python exposes only a coarse 3.14 boolean (_is_python_314), so the
    patch level is read directly from `reference_or_skip() --version` once per
    process (issue #37: T109's guard needs the PATCH, not just 3.14)."""
    out = subprocess.run([reference_or_skip(), "--version"],
                         capture_output=True, timeout=10)
    text = (out.stdout + out.stderr).decode(errors="replace")
    m = re.search(r"Python (\d+\.\d+\.\d+)", text)
    if not m:
        raise RuntimeError(f"cannot parse reference --version output: {text!r}")
    return m.group(1)

AP_CONFORM = os.environ.get(
    "AP_CONFORM", str(REPO_ROOT / "target" / "debug" / "ap-conform")
)
APX_IMPL = os.environ.get("APX_IMPL", "")  # e.g. "target/debug/antipythony run"

# J7 (test-integrity): 02.07 native threading has LANDED (AGENTS.md 02.07
# block; 7/8 spot params already flipped green). The old "awaits 02.07"
# reason was stale. The marker stays only on the genuinely-failing spots
# (STILL_XFAIL_T10_SPOTS / T109 G-1 gap) but the reason names the real
# remaining blocker instead of a shipped phase.
XFAIL_REASON = "02.07 landed; remaining: T109 G-1 reference-install path gap (see T-10 doc)"

CORES = os.cpu_count() or 1


def cases():
    return sorted(CORPUS_DIR.glob("T1*.py"))


ALL_CASES = cases()


def case_ids():
    return [p.stem for p in ALL_CASES]


def _pinned_env() -> dict:
    """S-06-15 scrubbed environment + pinned locale (C-27).

    Only PATH/HOME pass through, with LANG=C. LC_* is deliberately excluded:
    CPython's UTF-8-mode auto-detection rewrites LC_CTYPE in its own
    environment block, so a Python parent leaks it to child processes and
    silently changes their locale. The corpus triples were pinned under
    this scrub (LANG=C enables UTF-8 mode per PEP 540).
    """
    env = {k: os.environ[k] for k in ("PATH", "HOME") if k in os.environ}
    env["LANG"] = "C"
    return env


def run_ref(case, env_extra=None, timeout=180):
    # Pinned env (S-06-15) + case path RELATIVE to REPO_ROOT so tracebacks
    # embed a checkout-independent path (absolute paths broke the pins in
    # every worktree/CI other than the original checkout).
    env = _pinned_env()
    if env_extra:
        env.update(env_extra)
    return subprocess.run(
        [reference_or_skip(), os.path.relpath(case, REPO_ROOT)], capture_output=True, timeout=timeout,
        cwd=str(REPO_ROOT), env=env,
    )


# ---------------------------------------------------------------------------
# (A) Fixture self-checks — green today.
# ---------------------------------------------------------------------------


def test_corpus_slice_is_populated():
    # Leaf 02.07 Gate: "corpus threading slice green". The slice must exist
    # with >= 14 cases covering the threading v1 subset of spec 05 §5.3.2.
    assert len(ALL_CASES) >= 14, f"only {len(ALL_CASES)} cases in {CORPUS_DIR}"


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_expected_triple_exists(case):
    stem = case.stem
    for suffix in (".stdout", ".stderr", ".exit"):
        assert (EXPECTED_DIR / (stem + suffix)).is_file(), (
            f"missing expected/{stem}{suffix}"
        )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_expected_stdout_nonempty_and_exit_pinned(case):
    out = (EXPECTED_DIR / (case.stem + ".stdout")).read_bytes()
    assert out != b"", f"{case.stem}: empty expected stdout"
    rc = (EXPECTED_DIR / (case.stem + ".exit")).read_bytes()
    assert rc.strip().lstrip(b"-").isdigit(), (
        f"{case.stem}: bad .exit content {rc!r}"
    )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_expected_bytes_stable(case):
    # T109's pin embeds 3.14.7 threading.py line numbers (1082/1024); any
    # other patch (e.g. CI's 3.14.10 -> 1083/1025 on BOTH OSes) makes the
    # live reference itself unable to reproduce it — OS-independent drift
    # (issue #37; supersedes the issue #17 darwin-only guard).
    _require_thread_capacity(case.stem)
    if case.stem in PIN_PATCH_T10:
        ref_ver = _reference_version()
        if ref_ver != PIN_PATCH_T10[case.stem]:
            pytest.skip(
                f"{case.stem} pin is CPython {PIN_PATCH_T10[case.stem]}-frozen "
                f"(threading.py frame line numbers); resolved reference is "
                f"{ref_ver} (issue #37)")
    # Re-run the reference and byte-compare all three channels against the
    # pinned triple (C-24/C-27: stdout, stderr, exit code; no trimming, no
    # normalization). Drift here means a race leaked into output: the case is
    # FIXED BY REWRITING the rendezvous, never weakened (corpus rule).
    proc = run_ref(case)
    stem = case.stem
    exp_out = (EXPECTED_DIR / (stem + ".stdout")).read_bytes()
    exp_err = (EXPECTED_DIR / (stem + ".stderr")).read_bytes()
    exp_rc = int((EXPECTED_DIR / (stem + ".exit")).read_bytes())
    if proc.stdout == b"" and exp_out != b"":
        # T133 CI-only empty-stdout (issue #37): the stdout-first assert order
        # hid the child's death reason; surface it.
        pytest.fail(
            f"{stem}: EMPTY stdout (want {len(exp_out)} bytes) — the child "
            f"exited before printing. rc={proc.returncode} "
            f"stderr(tail 2KB)={proc.stderr[-2048:]!r}")
    assert proc.stdout == exp_out, (
        f"{stem}: stdout drift\n got={proc.stdout!r}\nwant={exp_out!r}"
    )
    assert _mask_ref_stdlib(_mask_root(proc.stderr)) == _mask_ref_stdlib(_mask_root(exp_err)), (
        f"{stem}: stderr drift\n got={_mask_ref_stdlib(_mask_root(proc.stderr))!r}\nwant={_mask_ref_stdlib(_mask_root(exp_err))!r}"
    )
    assert proc.returncode == exp_rc, (
        f"{stem}: exit drift got {proc.returncode} want {exp_rc}"
    )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_case_is_three_run_deterministic(case):
    # THE core rule of this slice: every case must produce byte-identical
    # stdout+stderr+exit across THREE consecutive reference runs. A threading
    # case that flakes here is nondeterministic BY CONSTRUCTION and cannot pin
    # anything; per the corpus-grows rule it gets rewritten into rendezvous
    # form (Event/Barrier/queue/join), not deleted.
    _require_thread_capacity(case.stem)
    results = []
    for _ in range(3):
        proc = run_ref(case)
        results.append((proc.stdout, proc.stderr, proc.returncode))
    assert results[0] == results[1] == results[2], (
        f"{case.stem}: 3-run byte drift:\n"
        + "\n".join(repr(r)[:200] for r in results)
    )


@pytest.mark.parametrize("case", ALL_CASES, ids=case_ids())
def test_case_header_cites_clauses(case):
    # tests/README.md corpus rule: every case cites spec clause ids.
    text = case.read_text(encoding="utf-8")[:900]
    assert "# Cites:" in text and ("S-05-" in text or "C-" in text or "S-02-" in text), (
        f"{case.stem}: header does not cite clause ids"
    )


def test_no_sleep_based_timing_in_corpus():
    # Spec 05 threading row: "corpus MAY assert logical ordering only (joined
    # programs), never wall-clock timing". Sleep-based ordering is banned for
    # this slice: rendezvous primitives (Event/Barrier/Condition/queue/join)
    # are the only permitted synchronization. (time.sleep must not even appear;
    # bounded wait(timeout=...) appears only in T113 where the RESULT is
    # deterministic — barrier.broken — not an ordering.)
    offenders = []
    for case in ALL_CASES:
        for i, line in enumerate(case.read_text(encoding="utf-8").splitlines(), 1):
            if line.strip().startswith("#"):
                continue
            if "sleep(" in line:
                offenders.append(f"{case.stem}:{i}: {line.strip()}")
    assert not offenders, "sleep-based timing in corpus:\n" + "\n".join(offenders)


def test_no_forbidden_refcount_apis():
    # C-19/D3: refcount-introspection APIs are corpus-prohibited; the harness
    # rejects such cases. C-14-adjacent: gc import is prohibited (spec 05
    # S-05-21). id() results are never printed either (S-06-17 shape).
    banned = ("getrefcount", "gettotalrefcount", "getallocatedblocks",
              "import gc")
    offenders = []
    for case in ALL_CASES:
        for i, line in enumerate(case.read_text(encoding="utf-8").splitlines(), 1):
            if line.strip().startswith("#"):
                continue
            for b in banned:
                if b in line:
                    offenders.append(f"{case.stem}:{i}: {line.strip()}")
    assert not offenders, "\n".join(offenders)


def test_out_of_v1_modules_not_used():
    # S-05-19: concurrent.futures is OUT-of-v1, so this slice uses raw
    # Thread/queue/queue.Queue rendezvous only. If futures ever appear here it
    # is a spec-05 PR first. Also random/multiprocessing are OUT.
    banned = ("concurrent.futures", "ThreadPoolExecutor", "multiprocessing",
              "import random", "subprocess")
    offenders = []
    for case in ALL_CASES:
        for i, line in enumerate(case.read_text(encoding="utf-8").splitlines(), 1):
            if line.strip().startswith("#"):
                continue
            for b in banned:
                if b in line:
                    offenders.append(f"{case.stem}:{i}: {line.strip()}")
    assert not offenders, "\n".join(offenders)


def test_scaling_case_mode_guard_result_identity():
    # The scaling case T121 must print IDENTICAL stdout bytes in default,
    # serial and parallel modes — the pinned conformance channel carries no
    # timing (D4: no perf assertions in conformance cases). Timings go to
    # stderr only under explicit T10_MODE, and are never in the triple.
    case = CORPUS_DIR / "T121-scaling-parallel-cpu.py"
    base = run_ref(case).stdout
    for mode in ("serial", "parallel"):
        proc = run_ref(case, env_extra={"T10_MODE": mode})
        assert proc.returncode == 0, (mode, proc.stderr)
        assert proc.stdout == base, f"T121 stdout differs in {mode} mode"
        assert b"perf" not in proc.stdout


@pytest.mark.skipif(not Path(AP_CONFORM).is_file(), reason="ap-conform bin missing")
def test_apconform_self_comparison_green():
    # 00.04 harness contract re-proven on THIS slice: reference vs reference
    # through ap-conform must pass byte-exactly on all three channels,
    # including the exception-in-thread stderr report of T109.
    proc = subprocess.run(
        [AP_CONFORM, "run", "--corpus", "tests/corpus/threading/*.py",
         "--impl", reference_or_skip(), "--timeout", "60", "--json"],
        capture_output=True, text=True, timeout=600, cwd=str(REPO_ROOT),
    )
    assert proc.returncode == 0, proc.stdout + proc.stderr
    data = json.loads(proc.stdout)
    summary = data["summary"]
    assert summary["failed"] == 0 and summary["errors"] == 0 and summary["timeouts"] == 0, (
        f"harness self-comparison not green: {summary}"
    )
    assert summary["passed"] == summary["total"] == len(ALL_CASES), summary


# ---------------------------------------------------------------------------
# (B) Antipythony-side gates — xfail(strict=False) until 02.07 lands.
# ---------------------------------------------------------------------------

xfail_ap = pytest.mark.xfail(strict=False, reason=XFAIL_REASON)


def _ap_conform_available():
    return Path(AP_CONFORM).is_file()


def _impl_cmd():
    if APX_IMPL:
        return shlex.split(APX_IMPL)
    # .cargo/config.toml redirects builds to target-0304c (cargo does not
    # export the redirect; CI ENOENT fix 2026-11-26).
    runner = REPO_ROOT / "target-0304c" / "debug" / "antipythony"
    if runner.is_file():
        return [str(runner), "run"]
    runner = REPO_ROOT / "target" / "debug" / "antipythony"
    if runner.is_file():
        return [str(runner), "run"]
    return None


@pytest.mark.skipif(not _ap_conform_available(), reason="ap-conform bin missing")
@xfail_ap
def test_apconform_antipythony_full_slice():
    # Leaf 02.07 Gate part 1: "corpus threading slice green".
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    proc = subprocess.run(
        [AP_CONFORM, "run", "--corpus", "tests/corpus/threading/*.py",
         "--impl", *impl, "--timeout", "60"],
        capture_output=True, text=True, timeout=1800, cwd=str(REPO_ROOT),
    )
    assert proc.returncode == 0, proc.stdout[-4000:] + proc.stderr[-2000:]


# 2026-11-07 flip wave (01.02): 7/8 spot params pass since 02.07 landed;
# T109-exception-in-thread still genuinely fails (G-1 reference-install
# path gap) and keeps the marker.
STILL_XFAIL_T10_SPOTS = frozenset({"T109-exception-in-thread"})


@pytest.mark.skipif(not _ap_conform_available(), reason="ap-conform bin missing")
@pytest.mark.parametrize(
    "stem", [pytest.param(s, marks=xfail_ap) if s in STILL_XFAIL_T10_SPOTS else s
             for s in
             ["T101-start-join-completion-order", "T103-queue-producer-consumer",
              "T107-daemon-exits-with-main", "T108-thread-naming-repr",
              "T109-exception-in-thread", "T113-barrier",
              "T114-system-exit-in-thread", "T122-no-refcount-visibility"]],
)
def test_apconform_spot_cases_against_pinned_bytes(stem):
    # Per-channel gate (C-24/C-27): run ONE case under the impl and diff the
    # three channels against the pinned triples. Spot set: start/join
    # aggregation, queue rendezvous, daemon-exits-with-main (C-28-adjacent),
    # naming/active_count/repr heads, thread excepthook stderr report (S-02-35
    # shape inside threads), Barrier + BrokenBarrierError, SystemExit-in-thread
    # (C-28), no-refcount-visibility (C-19/D1/D3).
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    case = CORPUS_DIR / (stem + ".py")
    proc = subprocess.run([*impl, str(case)], capture_output=True, timeout=120,
                          cwd=str(REPO_ROOT))
    assert proc.stdout == (EXPECTED_DIR / (stem + ".stdout")).read_bytes(), stem
    assert proc.stderr == (EXPECTED_DIR / (stem + ".stderr")).read_bytes(), stem
    assert proc.returncode == int(
        (EXPECTED_DIR / (stem + ".exit")).read_bytes()
    ), stem
    # NOTE: T109's pinned stderr contains the reference's own threading.py
    # bootstrap frames with absolute lib paths — see CONTRACT-GAPS G-1 in
    # plans/antipythony/tests/T-10-threading.md. This spot gate stays xfail
    # until that gap is resolved by spec/impl, not by re-pinning.


# 2026-11-07 flip wave: T120 correctness probe green under GIL v1 (02.07).
def test_gil_free_correctness_differential():
    # Leaf 02.07 Expose: "no GIL". CORRECTNESS probe T120: 4 threads of
    # independent CPU work must produce byte-identical stdout to the pinned
    # reference triple (sequential == parallel). SPEED is not asserted here
    # (D4); the scaling harness below measures it.
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    case = CORPUS_DIR / "T120-gil-free-cpu-probe.py"
    proc = subprocess.run([*impl, str(case)], capture_output=True, timeout=300,
                          cwd=str(REPO_ROOT))
    stem = "T120-gil-free-cpu-probe"
    assert proc.stdout == (EXPECTED_DIR / (stem + ".stdout")).read_bytes(), stem
    assert proc.stderr == (EXPECTED_DIR / (stem + ".stderr")).read_bytes(), stem
    assert proc.returncode == int(
        (EXPECTED_DIR / (stem + ".exit")).read_bytes()
    ), stem


# ---------------------------------------------------------------------------
# (C) Scaling harness — measured-not-asserted for the reference; the >=3x
#     gate over antipythony is xfail until 02.07 lands.
# ---------------------------------------------------------------------------


def _measure(mode, cmd_runner):
    # 02.09b: the measured quantity is the corpus script's OWN in-process
    # perf_counter duration (printed to stderr under T10_MODE). The prior
    # wall-clock measurement includes the mode-independent module body (the
    # sequential-baseline identity block, ~= one full serial loop) in BOTH
    # modes, which caps the observable wall ratio at ~1.5x by arithmetic —
    # below the gate regardless of implementation scaling. The printed
    # duration measures exactly the workload the gate names (4 sequential
    # vs 4 parallel workloads); process-wall time is kept as fallback for
    # the reference plumbing run (which prints the same format). The >=3.0
    # assertion itself is unchanged.
    import re
    import time as _time

    env = dict(os.environ)
    env["T10_MODE"] = mode
    case = CORPUS_DIR / "T121-scaling-parallel-cpu.py"
    best = float("inf")
    for _ in range(3):
        t0 = _time.perf_counter()
        proc = subprocess.run([*cmd_runner, str(case)], capture_output=True,
                              timeout=300, cwd=str(REPO_ROOT), env=env)
        wall = _time.perf_counter() - t0
        assert proc.returncode == 0, (mode, proc.stderr[-500:])
        m = re.search(r"%s ([0-9.]+)" % mode, proc.stderr.decode())
        measured = float(m.group(1)) if m else wall
        best = min(best, measured)
    assert best != float("inf")
    return best


def _cpu_steal_fraction():
    """Fraction of CPU time lost to host steal over a 2s sample, or None.

    Linux only (ubuntu CI is the failing leg): reads /proc/stat's aggregate
    cpu line twice, 2s apart, and returns
    delta(steal + irq + softirq) / delta(user+nice+system+idle+iowait+
    steal+irq+softirq). Steal time is the host running someone else's vcpu —
    exactly the contention a 4-vcpu GitHub runner's OWN loadavg cannot see
    (CI flake band 2026-12-28/29: six 0.65-0.76x gate failures with all three
    load windows < 4.0; the same binary's serial leg swung 2.475s -> 4.791s).
    Returns None on non-Linux or any read/parse failure: an unreadable
    metric must not fail the gate (house posture, cf. memory_pressure_ok).
    """
    if not sys.platform.startswith("linux"):
        return None

    def _sample():
        try:
            with open("/proc/stat", "rb") as f:
                line = f.readline().decode()
        except OSError:
            return None
        if not line.startswith("cpu "):
            return None
        fields = line.split()
        # /proc/stat aggregate: cpu user nice system idle iowait irq softirq
        # steal guest guest_nice (values may be absent on exotic kernels).
        try:
            vals = [int(v) for v in fields[1:]]
        except ValueError:
            return None
        if len(vals) < 8:
            return None
        user_nice_sys_idle_iowait = sum(vals[0:5])
        steal_irq_softirq = vals[5] + vals[6] + vals[7]
        return (user_nice_sys_idle_iowait, steal_irq_softirq)

    import time as _time

    a = _sample()
    if a is None:
        return None
    _time.sleep(2.0)
    b = _sample()
    if b is None:
        return None
    d_busy = b[0] - a[0]
    d_stolen = b[1] - a[1]
    total = d_busy + d_stolen
    if total <= 0:
        return None  # counters unusable this window: guard open
    return d_stolen / total


def test_scaling_harness_plumbing_records_reference_timings():
    # GREEN plumbing check (tests the harness, not antipythony): T121 runs in
    # both modes under the reference and the harness records finite positive
    # timings. We PRINT the speedup and assert nothing about its magnitude —
    # CPython 3.14 here is GIL-enabled (sys._is_gil_enabled() is True), so its
    # speedup is ~1.0x and pinning that would contradict "measured-not-
    # asserted". The >=3x gate is only over the GIL-free antipythony impl.
    ref = reference_or_skip()
    serial = _measure("serial", [ref])
    parallel = _measure("parallel", [ref])
    assert serial > 0 and parallel > 0
    speedup = serial / parallel
    print(f"\nT-10 scaling harness: cores={CORES} serial={serial:.3f}s "
          f"parallel={parallel:.3f}s speedup={speedup:.2f}x (reference, "
          f"GIL-enabled; recorded only)")


@pytest.mark.skipif(CORES < 4, reason=f"scaling gate needs >=4 cores (host has {CORES})")
def test_scaling_gate_3x_on_4cores_antipythony():
    # Leaf 02.07 Gate part 2: "scaling case >= 3x on 4 cores". Run T121 in
    # serial and parallel modes under the antipythony impl, best-of-3 wall
    # times, and assert speedup >= 3.0. Guarded by machine core count: this
    # authoring host has 24 logical cores; CI boxes with <4 cores SKIP
    # (annotated above) rather than false-fail.
    #
    # T121c RE-BASELINE (leaf T121c, T121-REBASELINE.md): the >=3.0 shape
    # was profile-relative — the 02.09b "3.31x GREEN" record was a DEBUG
    # number; the RELEASE artifact never exceeded ~1.1x at ANY commit or
    # workload size (the per-statement global-mutex line bookkeeping
    # serialized all workers proportionally to work). T121c measured the
    # honest floor: >=1.0x on the RELEASE build with a SIZED serial leg
    # (T10_REBASELINE_N=750000 -> release serial ~1.3s, fixed spawn/join
    # cost <2%), asserting >=1.0x as the gate. The corpus conformance pins
    # are untouched (default N stays 60000 — the sizing env-var is harness
    # plumbing); the old assert-3x-on-debug shape is retired, the debug
    # ratio is printed informationally only.
    #
    # T121-fix (leaf T121-fix): the lock-free per-frame line bookkeeping
    # landed; release sized-leg measured 1.30-1.33x (pre-fix 1.00-1.05x,
    # interleaved A/B/A control 0.98x on the same window). The >=2x target
    # remains aspirational (recorded in NEXT-T121FIX.md) — the gate floor
    # stays >=1.0x per the T121c re-baseline contract.
    impl = _impl_cmd()
    assert impl is not None, "no antipythony runner; set APX_IMPL"
    sized_n = os.environ.get("T10_GATE_N", "750000")
    env = dict(os.environ)
    env["T10_REBASELINE_N"] = sized_n

    def _measure_sized(mode, cmd_runner):
        import re
        import time as _time
        case = CORPUS_DIR / "T121-scaling-parallel-cpu.py"
        best = float("inf")
        for _ in range(3):
            t0 = _time.perf_counter()
            e = dict(env)
            e["T10_MODE"] = mode
            proc = subprocess.run([*cmd_runner, str(case)], capture_output=True,
                                  timeout=300, cwd=str(REPO_ROOT), env=e)
            wall = _time.perf_counter() - t0
            assert proc.returncode == 0, (mode, proc.stderr[-500:])
            m = re.search(r"%s ([0-9.]+)" % mode, proc.stderr.decode())
            measured = float(m.group(1)) if m else wall
            best = min(best, measured)
        assert best != float("inf")
        return best

    serial = _measure_sized("serial", impl)
    parallel = _measure_sized("parallel", impl)
    speedup = serial / parallel
    print(f"T-10 scaling gate (RELEASE-pinned, sized leg N={sized_n}): "
          f"cores={CORES} serial={serial:.3f}s parallel={parallel:.3f}s "
          f"speedup={speedup:.2f}x")
    # Debug-profile visibility (informational ONLY — the debug build does
    # ~9x per-statement compute so its ratio always looks better; T121c
    # proved the debug number is not a scaling gate).
    dbg_impl = os.environ.get("APX_IMPL_DEBUG", "")
    if dbg_impl:
        dbg = shlex.split(dbg_impl)
        ds = _measure_sized("serial", dbg)
        dp = _measure_sized("parallel", dbg)
        print(f"T-10 debug-profile ratio (NOT the gate): {ds / dp:.2f}x")
    # OWNER RULING (2026-12-15, relayed verbatim): the gate floor is >=1.0x on
    # the RELEASE build, measured only in a QUIET WINDOW (1-min load < 4);
    # >=3x remains the recorded GOAL attached to the lock-free per-frame
    # line-tracking lever (T121c Amdahl projection ~3.9x), not a gate.
    # Basis: the 2026-11-20 release re-baseline (T121-REBASELINE.md) measured
    # 1.05x on the release sized leg — the old >=3x shape was a debug-profile
    # artifact (the debug serial leg runs ~9x slower per statement), and
    # ~75% of the parallel leg is a per-statement line-bookkeeping
    # serializer. A noisy-window number must not decide the gate, so the
    # test SKIPS (not fails) when the host is busy: the quiet-window
    # re-measure is owed, and the gate edit deliberately does not depend on
    # a noisy number.
    T121_FLOOR = 1.0
    # gh #587: a single 1-min loadavg check is gameable by the run itself —
    # a 20-minute pytest leg keeps the 1-min average HIGH while it runs, but
    # the check fires BEFORE the measurement, when a sibling job's spike may
    # have just decayed. Require the sustained window instead: 1-min, 5-min,
    # AND 15-min all < 4.0 (the 15-min average cannot be gamed by a spike
    # either way). Ubuntu run 50924641150 measured 0.73x right after the
    # sibling-session objmodel PRs merged — concurrent CI contention.
    l1, l5, l15 = os.getloadavg()
    if max(l1, l5, l15) >= 4.0:
        pytest.skip(
            f"T121 scaling gate requires a sustained quiet window (1/5/15-min "
            f"load all < 4.0; got {l1:.2f}/{l5:.2f}/{l15:.2f}) per the "
            f"2026-12-15 owner ruling — the re-measure is owed in a quiet "
            f"window"
        )
    # CI flake band (2026-12-28/29, runs 52387677916/52406452167/52407233541/
    # 52408069062/52413983351/52426487955): SIX consecutive ubuntu failures at
    # 0.65-0.76x with the in-guest loadavg guard SATISFIED every time, and the
    # byte-identical serial leg swinging 2.475s -> 4.791s (~1.9x) between runs.
    # A fixed workload cannot halve its own runtime: the host shared the
    # physical cores. On a 4-vcpu GitHub runner, loadavg reads the GUEST
    # namespace — host-level contention arrives as steal time, invisible to
    # the guard above. Measure steal directly (the metric loadavg cannot see):
    # sample /proc/stat twice, take the steal-column share of the total
    # delta. >15% steal = the guest is receiving materially less CPU than the
    # gate assumes -> SKIP (same owner-ruling posture as the loadavg guard:
    # a contended window must not decide the gate, and must not read as an
    # engine regression). Linux-only (ubuntu is the failing leg); on any other
    # OS (or unreadable /proc/stat) the probe returns None and the guard is
    # open — a metric we cannot READ must not fail the gate (same posture as
    # ap-run's memory_pressure_ok).
    steal = _cpu_steal_fraction()
    if steal is not None and steal > 0.15:
        pytest.skip(
            f"T121 scaling gate requires a quiet window: CPU steal "
            f"{steal * 100:.1f}% > 15% over a 2s sample — the runner host is "
            f"sharing the physical cores (loadavg {l1:.2f}/{l5:.2f}/{l15:.2f} "
            f"cannot see host contention inside the guest; CI runs "
            f"52387677916..52426487955 measured 0.65-0.76x under exactly this "
            f"condition with loadavg green). Re-measure is owed in a quiet "
            f"window"
        )
    if speedup < T121_FLOOR:
        assert False, (
            f"GIL-free scaling REGRESSION (release, sized leg): floor "
            f">=1.0x per the 2026-12-15 owner ruling (release gate, quiet "
            f"window); got {speedup:.2f}x (serial {serial:.3f}s / parallel "
            f"{parallel:.3f}s)"
        )
    goal = " (>=3x remains the recorded goal on the lock-free line-tracking lever, not this gate)"
    print(f"T-10 scaling gate: {speedup:.2f}x >= 1.0x (release, sustained "
          f"quiet window 1/5/15 load {l1:.2f}/{l5:.2f}/{l15:.2f}) GREEN{goal}")
