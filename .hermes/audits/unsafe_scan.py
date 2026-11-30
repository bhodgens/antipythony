#!/usr/bin/env python3
"""One-off audit scan: find undocumented `unsafe {` blocks per crate.
Complements clippy undocumented_unsafe_blocks; pure stdlib, repo-relative."""
import re, pathlib, collections

hits = collections.Counter(); details = []
for p in sorted(pathlib.Path('crates').rglob('*.rs')):
    if 'target' in p.parts:
        continue
    crate = p.parts[1]
    lines = p.read_text(errors='replace').splitlines()
    for i, l in enumerate(lines):
        if re.search(r'\bunsafe\s*\{', l) and 'forbid' not in l:
            found = False
            j, seen = i - 1, 0
            while j >= 0 and seen < 4:
                s = lines[j].strip()
                if s:
                    seen += 1
                    if 'SAFETY' in s.upper():
                        found = True; break
                    if not s.startswith('//'):
                        break
                j -= 1
            if not found:
                hits[crate] += 1
                details.append(f"{p}:{i+1}")
print("UNDOCUMENTED unsafe blocks per crate:", dict(hits), "TOTAL", sum(hits.values()))
for d in details[:100]:
    print(d)
