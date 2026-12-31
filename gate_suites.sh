#!/bin/bash
# The 10 T5 suites SERIALIZED (global interpreter gate flock) on the R135 binary.
set -u
export CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r135
cd /Volumes/tmp/apwt/t5r135
LOCK=/tmp/apx_interpreter_gate.lock
SUITES="t5_addtype_differential t5_npband_differential t5_numpyexec_differential t5_r50_slotwrap_differential t5_r53_scalarmethod_differential t5_r55_cpudispatch_differential t5_r56_unionsub_differential t5_r58_issubtype_differential t5_r59_rewire_differential t5_strdtype_differential"
FAIL=0
for s in $SUITES; do
  while ! mkdir $LOCK 2>/dev/null; do sleep 2; done
  cargo test --release -p ap-cli --test $s 2>&1 | tail -3 > /tmp/t5r135_${s}.log
  rmdir $LOCK
  if grep -q "test result: ok" /tmp/t5r135_${s}.log; then
    echo "$s PASS $(cat /tmp/t5r135_${s}.log | tr '\n' ' ')"
  else
    echo "$s FAIL"; cat /tmp/t5r135_${s}.log; FAIL=1
  fi
done
echo "SUITE-BATTERY-FAIL=$FAIL"
