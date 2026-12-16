#!/usr/bin/env python3
"""Rebuild bench_report.json preserving the seed file's 64-row layout
(including the 4 documented P09 duplicate rows), with each row updated
to the fresh best-of measurement."""
import json

seed = json.load(open('/tmp/parts/.seed.json'))
cur = json.load(open('tests/bench/primitive/bench_report.json'))
best = {(r['id'], r['primitive'], r['size']): r for r in cur['rows']}
out = dict(seed)
out['rows'] = [best[(r['id'], r['primitive'], r['size'])] for r in seed['rows']]
json.dump(out, open('tests/bench/primitive/bench_report.json', 'w'), indent=2)
open('tests/bench/primitive/bench_report.json', 'a').write('\n')
print('rows', len(out['rows']))
