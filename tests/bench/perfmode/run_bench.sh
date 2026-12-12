#!/bin/bash
# A-4 perf-mode bench driver: perf-mode vs byte-exact vs CPython 3.14.
# Release binary, fence-routed, median of 3, identical-output precheck.
# Usage: bash run_bench.sh <worktree> <targetdir>
set -u
WT="$1"; TD="$2"
BIN="$TD/release/antipythony"
FENCE="$HOME/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
PY=/opt/homebrew/bin/python3.14
SHAPES="intsum intmul loop3d widen divmod smi_calls widened_calls widened_calls_big"
OUT="$WT/tests/bench/perfmode/results.tsv"
: > "$OUT"
echo -e "shape\tconfig\tseconds\tload" >> "$OUT"
echo "reference: $($PY --version 2>&1) @ $PY" >> "$OUT"
echo "binary: $BIN ($($BIN --version 2>&1))" >> "$OUT"
echo "load-at-start: $(uptime)" >> "$OUT"

S="tests/bench/perfmode/shapes"

verify_output() {
  local shape="$1"
  local f1=/tmp/a4o_strict.txt f2=/tmp/a4o_perf.txt f3=/tmp/a4o_py.txt
  # fence-run.sh emits RC/PEAK banner + labeled sections; extract the
  # stdout section (between '--- stdout' and '--- stderr').
  local raw1 raw2
  raw1=$(bash "$FENCE" "$BIN" run "$WT/$S/$shape.py" 2>/dev/null)
  printf '%s\n' "$raw1" | awk '/^--- stdout$/{f=1;next}/^--- stderr$/{f=0}f' > "$f1"
  raw2=$(APX_PERF_MODE=1 APX_TIER=adaptive APX_SYNC_TIERUP=1 bash "$FENCE" "$BIN" run "$WT/$S/$shape.py" 2>/dev/null)
  printf '%s\n' "$raw2" | awk '/^--- stdout$/{f=1;next}/^--- stderr$/{f=0}f' > "$f2"
  "$PY" -S "$WT/$S/$shape.py" > "$f3"
  if ! cmp -s "$f1" "$f3"; then echo "OUTPUT-DIVERGE strict $shape"; return 1; fi
  if ! cmp -s "$f2" "$f3"; then echo "OUTPUT-DIVERGE perf $shape"; return 1; fi
  return 0
}

bench_one() {
  local shape="$1"; local label="$2"; shift 2
  local times=()
  for r in 1 2 3; do
    local t0=$(python3 -c 'import time; print(time.time())')
    "$@" > /dev/null
    local t1=$(python3 -c 'import time; print(time.time())')
    times+=("$(python3 -c "print(f'{$t1-$t0:.4f}')")")
  done
  local med=$(printf '%s\n' "${times[@]}" | sort -n | sed -n 2p)
  echo -e "$shape\t$label\t$med\t$(uptime | sed 's/.*load averages: //')" >> "$OUT"
}

for shape in $SHAPES; do
  if ! verify_output "$shape"; then
    echo -e "$shape\tOUTPUT-DIVERGE\tSKIP\t-" >> "$OUT"
    continue
  fi
  echo "=== $shape (output verified) ==="
  bench_one "$shape" cpython "$PY" -S "$WT/$S/$shape.py"
  bench_one "$shape" strict-jit env APX_TIER=adaptive APX_SYNC_TIERUP=1 "$BIN" run "$WT/$S/$shape.py"
  bench_one "$shape" perf-jit env APX_PERF_MODE=1 APX_TIER=adaptive APX_SYNC_TIERUP=1 "$BIN" run "$WT/$S/$shape.py"
done
column -t "$OUT"
