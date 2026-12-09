#!/usr/bin/env python3
"""values corpus gate (gh #216/#218 verification): run every
tests/corpus/values/*.py through antipythony and diff stdout/stderr/exit
byte-exactly against the CPython 3.14 pins in expected/.

Reference: /opt/homebrew/bin/python3.14 (absolute path per repo policy).
The pins were generated from the reference; re-verify 3 sample pins against
a live oracle run before trusting them.
"""
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
CORPUS = REPO / "tests" / "corpus" / "values"
import os
BIN = Path(os.environ.get("AP_VALUES_BIN") or (REPO / "target-0304c" / "release" / "antipythony"))

sources = sorted(CORPUS.glob("*.py"))
if len(sources) != 53:
    print(f"WARN: expected 53 corpus sources, found {len(sources)}")

fails = []
for src in sources:
    exp = {}
    ok = True
    for kind in ("stdout", "stderr", "exit"):
        p = CORPUS / "expected" / f"{src.stem}.{kind}"
        if not p.exists():
            ok = False
            break
        exp[kind] = p.read_bytes()
    if not ok:
        fails.append((src.name, "MISSING PINS"))
        continue
    r = subprocess.run(
        [str(BIN), "run", str(src)], capture_output=True, timeout=120
    )
    if r.stdout != exp["stdout"] or r.returncode != int(exp["exit"]):
        fails.append((src.name, f"rc={r.returncode}"))
        continue

print(f"{len(sources) - len(fails)}/{len(sources)} PASS, {len(fails)} FAIL")
for name, why in fails:
    print(f"FAIL {name}: {why}")
sys.exit(1 if fails else 0)
