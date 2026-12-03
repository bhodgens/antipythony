#!/usr/bin/env python3
"""Leaf 03.05 CLI gate: run every currently-green wasm corpus case through
the ap-host BINARY and diff stdout/stderr/exit byte-exactly against the
CPython 3.14 pins (tests/corpus/<fam>/expected/).

Runs OUTSIDE cargo: the deliverable is that corpus cases run through the
CLI without a cargo test harness. Machine policy: no cargo involved here.

G14 (gh #120) contract fixes:
  * The expected-case list is derived from the SOURCE inventory
    (tests/corpus/<family>/*.py of every mapped family), NOT from whatever
    artifacts happen to exist in logs/wasm-corpus. An empty or incomplete
    dump can no longer report green: a missing/never-emitted expected case
    is a FAILED case, and zero expected cases aborts the gate (exit 2).
  * Unknown-prefix modules are REPORT-ONLY probes: they never increment
    `passed`. The verdict counts only pinned conformance cases.
  * INT/FLT families (int_wasm/float_wasm) map like every other family —
    if they are ever dumped to logs/wasm-corpus they are graded against
    their pins instead of silently degrading to probes.

Usage: python3 crates/ap-host/src/ap-host  (see the actual path below)
       python3 scripts/cli_corpus_gate.py <path-to-ap-host-binary>
"""

import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
CORPUS = REPO / "tests" / "corpus"
WASM_DIR = REPO / "logs" / "wasm-corpus"

# family dir -> stem prefix (cli_corpus_dump.rs writes one .wasm per source
# .py under DUMPED_FAMILIES; the prefix identifies the family from the stem)
DUMPED_FAMILIES = [
    ("CF", "controlflow_wasm"),
    ("CLW", "classes_wasm"),
    ("EXW", "exceptions_wasm"),
    ("GE", "generators_wasm"),
    ("MA", "match_wasm"),
]

# Families with pins on disk that the dump tool does NOT emit yet. If a
# module with one of these prefixes ever appears in the dump it is GRADED
# against its pins (the old shape silently treated it as an unverified
# probe); it is not in the required inventory until the dump covers it.
EXTRA_GRADED_FAMILIES = [
    ("INT", "int_wasm"),
    ("FLT", "float_wasm"),
]

FAMILIES = DUMPED_FAMILIES + EXTRA_GRADED_FAMILIES

# Drain probes from cli_corpus_dump.rs — report-only by design (their pins
# live in cargo gates, not here). Listing them keeps them OUT of both the
# expected-case inventory and the passed count.
PROBE_STEMS = {
    "hello",
    "for-range",
    "for-list",
    "for-tuple-else",
    "for-range-sum",
    "for-break",
    "drain-list-lit",
    "drain-tuple-lit",
    "sum-min",
    "drain-gen-lit",
}


def family_of(stem: str):
    for prefix, fam in FAMILIES:
        if stem.startswith(prefix):
            return fam
    return None


def expected_cases():
    """Source-case inventory: every .py under the DUMP families.

    Returns {stem: family}. This is what the dump MUST contain; the gate
    fails on any expected case missing from the dump (previously missing
    cases simply vanished from the total)."""
    inv = {}
    for _, fam in DUMPED_FAMILIES:
        fam_dir = CORPUS / fam
        if not fam_dir.is_dir():
            continue
        for src in sorted(fam_dir.glob("*.py")):
            inv[src.stem] = fam
    return inv


def pin_set(fam_dir: Path, stem: str):
    """Return (stdout, stderr, exit) pins, tolerating both naming schemes."""
    for out_name, err_name, rc_name in (
        (".stdout", ".stderr", ".exit"),
        (".out", ".err", ".rc"),
    ):
        o = fam_dir / "expected" / f"{stem}{out_name}"
        e = fam_dir / "expected" / f"{stem}{err_name}"
        r = fam_dir / "expected" / f"{stem}{rc_name}"
        if o.exists() and e.exists() and r.exists():
            return o.read_bytes(), e.read_bytes(), int(r.read_text().strip())
    raise FileNotFoundError(f"pins for {stem} in {fam_dir}/expected")


def run_case(binary: Path, wasm: Path):
    return subprocess.run(
        [str(binary), "run", str(wasm)],
        capture_output=True,
        timeout=120,
    )


def grade(binary: Path, stem: str, fam: str, wasm: Path,
          passed: int, failed: int, failures: list) -> tuple[int, int]:
    """Run one dumped module and diff it against its family pins."""
    proc = run_case(binary, wasm)
    try:
        want_out, want_err, want_rc = pin_set(CORPUS / fam, stem)
    except FileNotFoundError as exc:
        failed += 1
        failures.append(f"{fam}/{stem}: {exc}")
        return passed, failed
    got_out = proc.stdout.replace(b"\r\n", b"\n")
    ok = got_out == want_out and proc.stderr == want_err and proc.returncode == want_rc
    if ok:
        passed += 1
    else:
        failed += 1
        failures.append(
            f"{fam}/{stem}: MISMATCH\n"
            f"  want out {want_out!r}\n  got  out {got_out!r}\n"
            f"  want err {want_err!r}\n  got  err {proc.stderr!r}\n"
            f"  want rc {want_rc}  got  rc {proc.returncode}"
        )
    return passed, failed


def main() -> int:
    if len(sys.argv) < 2:
        print(f"usage: {sys.argv[0]} <path-to-ap-host-binary>", file=sys.stderr)
        return 2
    binary = Path(sys.argv[1])
    if not binary.exists():
        print(f"cli_corpus_gate: ap-host binary missing: {binary}", file=sys.stderr)
        return 2

    expected = expected_cases()
    if not expected:
        # G14: an empty inventory means the checkout/families are broken —
        # a gate that polices nothing must not report green.
        print(
            "cli_corpus_gate: FATAL: source-case inventory is empty "
            f"(no .py under {[f for _, f in DUMPED_FAMILIES]})",
            file=sys.stderr,
        )
        return 2

    dumped = {w.stem for w in WASM_DIR.glob("*.wasm")} if WASM_DIR.is_dir() else set()
    if not dumped:
        print(
            f"cli_corpus_gate: FATAL: no .wasm artifacts under {WASM_DIR} — "
            "the gate has nothing to run (run the cli_corpus_dump test first)",
            file=sys.stderr,
        )
        return 2

    passed = failed = probes = graded_extra = 0
    failures = []

    # 1) Every EXPECTED case must be present and graded. Missing dumps are
    #    failures, not omissions (the old shape counted only what existed).
    for stem, fam in sorted(expected.items()):
        if stem not in dumped:
            failed += 1
            failures.append(f"{fam}/{stem}: NOT DUMPED (missing {WASM_DIR / (stem + '.wasm')})")
            continue
        passed, failed = grade(binary, stem, fam, WASM_DIR / f"{stem}.wasm",
                               passed, failed, failures)

    # 2) Dumped modules outside the required inventory:
    #    * a KNOWN family prefix (e.g. INT/FLT) that appeared in the dump is
    #      GRADED against its pins — the old shape counted every unknown-
    #      prefix module as a passed probe regardless of return code;
    #    * anything else is a report-only probe and NEVER touches the
    #      passed/failed verdict counts.
    for stem in sorted(dumped):
        if stem in expected:
            continue
        fam = family_of(stem)
        if fam is None:
            proc = run_case(binary, WASM_DIR / f"{stem}.wasm")
            tag = "probe" if stem in PROBE_STEMS else "extra"
            print(f"[{tag}] {stem}: rc={proc.returncode} out={proc.stdout[:60]!r}")
            probes += 1
            continue
        graded_extra += 1
        passed, failed = grade(binary, stem, fam, WASM_DIR / f"{stem}.wasm",
                               passed, failed, failures)

    graded = len(expected) + graded_extra
    print(
        f"CLI corpus gate: {passed}/{graded} passed, {failed} failed "
        f"(+{probes} report-only probes)"
    )
    for f in failures:
        print(f)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
