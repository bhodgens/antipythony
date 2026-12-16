#!/bin/bash
# osr-bitand measured bench: loop3d + intsum control, median of 3 per leg.
# Release binary, cold single-call discipline (the leaf-5/12 table),
# APX_SYNC_TIERUP unset. Byte-exact precheck before timing. The fence
# frame makes direct wall timing the harness (both legs identical).
BIN=/Volumes/tmp/aptarget/osr-ba/release/antipythony
PY=/opt/homebrew/bin/python3.14
FENCE=/Users/caimlas/.hermes/skills/software-development/antipythany/scripts/fence-run.sh
WS=/Volumes/tmp/apwt/osr-ba

precheck() {
  local probe="$1"
  $PY "$probe" > /tmp/osrba_pre_cpython.out 2>/dev/null
  for cfg in "APX_TIER=adaptive" "APX_TIER=adaptive APX_OSR_TYPED=0"; do
    local out
    out=$(bash $FENCE env $cfg $BIN run "$probe" 2>/dev/null | awk '/^--- stdout$/{f=1;next} /^--- stderr$/{f=0} f')
    if [ "$out" != "$(cat /tmp/osrba_pre_cpython.out)" ]; then echo "PRECHECK DIVERGE ($probe, cfg='$cfg')"; return 1; fi
  done
  echo "precheck OK ($(basename $probe))"
  return 0
}

med3() { # med3 <label> <probe> <env...>
  local label="$1" probe="$2"; shift 2
  local -a times
  for i in 1 2 3; do
    local t0 t1
    t0=$(python3 -c 'import time; print(time.time())')
    bash $FENCE env "$@" $BIN run "$probe" >/dev/null 2>&1
    t1=$(python3 -c 'import time; print(time.time())')
    times+=("$(python3 -c "print(f'{$t1-$t0:.4f}')")")
  done
  printf '%s\n' "${times[@]}" | sort -n | sed -n 2p
}

echo "=== prechecks (byte-exact vs CPython 3.14.7) ==="
precheck $WS/probes/osrbitand_loop3d_bench.py || exit 1
precheck $WS/tests/bench/fusedloop/shapes/intsum.py || exit 1

echo "=== medians of 3 (wall seconds incl fence overhead, identical harness both legs); $(uptime | sed 's/.*load average/load/') ==="
t=$(med3 loop3d $WS/probes/osrbitand_loop3d_bench.py APX_TIER=adaptive)
echo "loop3d typed:  $t s"
t=$(med3 loop3d $WS/probes/osrbitand_loop3d_bench.py APX_TIER=adaptive APX_OSR_TYPED=0)
echo "loop3d boxed:  $t s"
t=$(med3 loop3d $WS/probes/osrbitand_loop3d_bench.py APX_TIER=adaptive APX_PERF_MODE=1)
echo "loop3d perf:   $t s"

t=$(med3 intsum $WS/tests/bench/fusedloop/shapes/intsum.py APX_TIER=adaptive)
echo "intsum typed:  $t s"
t=$(med3 intsum $WS/tests/bench/fusedloop/shapes/intsum.py APX_TIER=adaptive APX_OSR_TYPED=0)
echo "intsum boxed:  $t s"

for p in probes/osrbitand_loop3d_bench.py tests/bench/fusedloop/shapes/intsum.py; do
  t=$(med3 cpython $WS/$p true)
  echo "cpython $(basename $p): $t s"
done
