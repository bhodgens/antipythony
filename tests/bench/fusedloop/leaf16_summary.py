#!/usr/bin/env python3
"""leaf-16: summarize the consolidated results.json run (verdict stability check)."""
import json

d = json.load(open('tests/bench/fusedloop/results.json'))
print("commit:", d['commit'])
print(f"{'shape':14s} {'typed':>8s} {'boxed':>8s} {'tier0':>8s}")
ahead = behind = 0
for row in d['rows']:
    c = row['configs']
    s = row['shape']
    r = c['cold-typed']['cold'] / c['cpython']['cold']
    rb = c['cold-boxed']['cold'] / c['cpython']['cold']
    rt = c['tier0']['cold'] / c['cpython']['cold']
    flag = 'AHEAD' if r < 1 else 'behind'
    if r < 1:
        ahead += 1
    else:
        behind += 1
    print(f"{s:14s} {r:8.3f} {rb:8.3f} {rt:8.3f}  {flag}")
print(f"\ncold-typed AHEAD: {ahead}, behind: {behind}")
print("geomean:", json.dumps(d['geomean_vs_cpython'], indent=1))
