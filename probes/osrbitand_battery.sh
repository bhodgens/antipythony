#!/bin/bash
# osr-bitand byte-exact battery: CPython == typed == boxed == perf on the
# loop3d shape + bitop admission shapes + intsum control. Every product
# run goes through the fenced executor; the fence's stdout frame
# (RC=/PEAK_RSS/--- stdout/--- stderr markers) is stripped before diffing.
set -u
BIN=/Volumes/tmp/aptarget/osr-ba/debug/antipythony
PY=/opt/homebrew/bin/python3.14
PROBE=/Volumes/tmp/apwt/osr-ba/probes/osrbitand_battery.py
FENCE=/Users/caimlas/.hermes/skills/software-development/antipythany/scripts/fence-run.sh
echo "reference: $($PY -V) at $PY"
$PY "$PROBE" > /tmp/osrba_cpython.out 2>/tmp/osrba_cpython.err; echo "cpython rc=$?"
fail=0
run_cfg() {
  local name="$1"; shift
  bash "$FENCE" "$BIN" run "$PROBE" > /tmp/osrba_$name.fenced 2>/dev/null
  local rc=$(sed -n 's/^RC=\([0-9]*\).*/\1/p' /tmp/osrba_$name.fenced | head -1)
  # stdout = lines between '--- stdout' and '--- stderr'
  awk '/^--- stdout$/{f=1;next} /^--- stderr$/{f=0} f' /tmp/osrba_$name.fenced > /tmp/osrba_$name.out
  if [ "$rc" != "0" ]; then echo "$name: rc=$rc (stderr: $(grep -A3 '--- stderr' /tmp/osrba_$name.fenced | head -4))"; fail=1; return; fi
  if diff -q /tmp/osrba_cpython.out /tmp/osrba_$name.out >/dev/null; then
    echo "$name: BYTE-EXACT vs CPython (rc=0)"
  else
    echo "$name: DIVERGED"; diff /tmp/osrba_cpython.out /tmp/osrba_$name.out | head -8; fail=1
  fi
}
run_cfg typed_default
run_cfg boxed APX_OSR_TYPED=0
run_cfg perf APX_PERF_MODE=1
run_cfg perf_boxed APX_PERF_MODE=1 APX_OSR_TYPED=0
run_cfg sync APX_SYNC_TIERUP=1
exit $fail
