#!/bin/bash
# 3-run GB/s medians for the 4 b64 rows at 48KiB + 1MiB (P01 gate shape).
BIN=${1:-./target-0304c/release/antipythony}
PROBE=tests/bench/primitive/probes/p01_base64.py
for run in 1 2 3; do
  "$BIN" run "$PROBE" > /tmp/p01_run$run.json
done
python3 - <<'EOF'
import json, statistics
runs = []
for r in range(1, 4):
    with open(f"/tmp/p01_run{r}.json") as f:
        runs.append([json.loads(l) for l in f if l.strip()])
rows = {}
for run in runs:
    for row in run:
        key = (row["probe"], row["size"])
        rows.setdefault(key, []).append(row["gbs"])
print(f"{'probe':<22} {'size':>8}  median_gbs  runs")
for key in sorted(rows):
    v = rows[key]
    med = statistics.median(v)
    print(f"{key[0]:<22} {key[1]:>8}  {med:>9.3f}  {[round(x,2) for x in v]}")
EOF
