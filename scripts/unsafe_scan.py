#!/usr/bin/env python3
"""Find undocumented `unsafe {` blocks in ap-run/ap-parse (issue #22).
Port of .hermes/audits/unsafe_scan.py scoped to two crates.
Usage: python3 scripts/unsafe_scan.py [--json]
"""
import re, json, pathlib, sys, collections

ROOT = pathlib.Path(__file__).resolve().parent.parent
# Issue #181: (1) scan EVERY crate src/ — was ap-run/ap-parse only (the
# issue-#22 bands), so ap-ce/ap-obj/ap-gc went blind; (2) the SAFETY
# lookback window below covers the full comment block, not 4 lines —
# 6-line blocks ending 2+ lines above `unsafe {` were false-flagged
# (ce_bridge.rs:98, :777, weakrefs.rs:74 on c63d4256 all carry real
# SAFETY blocks and pass clippy's deny gate).
TARGETS = sorted(
    str(p.relative_to(ROOT))
    for p in (ROOT / "crates").glob("*/src")
)
pat = re.compile(r'\bunsafe\s*\{')

hits = collections.Counter(); details = []
for d in TARGETS:
    for p in sorted((ROOT / d).rglob('*.rs')):
        lines = p.read_text(errors='replace').splitlines()
        for i, l in enumerate(lines):
            if pat.search(l) and 'forbid' not in l:
                found = False
                j, seen = i - 1, 0
                skipped_code = 0
                while j >= 0 and seen < 10:
                    s = lines[j].strip()
                    if s:
                        seen += 1
                        if 'SAFETY' in s.upper():
                            found = True; break
                        if not s.startswith('//'):
                            # let-rhs / match-scrutinee continuations between
                            # the comment block and `unsafe {` (issue #181):
                            # tolerate up to 2 code lines, no more.
                            skipped_code += 1
                            if skipped_code > 2:
                                break
                    j -= 1
                if not found:
                    hits[str(p.relative_to(ROOT))] += 1
                    details.append({"file": str(p.relative_to(ROOT)),
                                    "line": i + 1,
                                    "text": l.strip()[:120]})
if '--json' in sys.argv:
    print(json.dumps({"total": sum(hits.values()), "per_file": dict(hits),
                      "details": details}, indent=1))
else:
    print("UNDOCUMENTED:", dict(hits), "TOTAL", sum(hits.values()))
    for x in details:
        print(f"{x['file']}:{x['line']}  {x['text']}")
