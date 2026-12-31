#!/bin/bash
# Stock-env streak: zero APX_CE_*, fenced, N runs, all claimed ops oracle-exact.
N=$1
BIN=/Volumes/tmp/aptarget/t5r135/release/antipythony
FENCE=/Users/caimlas/.hermes/skills/software-development/antipythany/scripts/fence-run.sh
SCRUB=$(env | grep -o '^APX_CE_[A-Z0-9_]*=' | tr -d '=' | sed 's/^/-u /')
CLEAN=0
for i in $(seq 1 $N); do
  OUT=$(env $SCRUB bash $FENCE $BIN run /Volumes/tmp/apwt/t5r135/probe_r135ext.py 2>/dev/null); echo "$OUT" > /tmp/t5r135_streak_$i.txt
  ok=1
  echo "$OUT" | grep -q "SUM_M 10.0" || ok=0
  echo "$OUT" | grep -q "MIN_M 1.0" || ok=0
  echo "$OUT" | grep -q "MAX_M 4.0" || ok=0
  echo "$OUT" | grep -q "MEAN_M 2.5" || ok=0
  echo "$OUT" | grep -q "DOT_M 11.0" || ok=0
  echo "$OUT" | grep -q "KEEPDIMS_TYPE ndarray" || ok=0
  echo "$OUT" | grep -q "KEEPDIMS_ERR" && ok=0
  echo "$OUT" | grep -q "PRODINIT1 24.0" || ok=0
  echo "$OUT" | grep -q "SUMINIT2 12.0" || ok=0
  echo "$OUT" | grep -q "MININIT0 0.0" || ok=0
  echo "$OUT" | grep -q "MAXINIT9 9.0" || ok=0
  echo "$OUT" | grep -q "NUMPYOK 2.4.3" || ok=0
  echo "$OUT" | grep -q "RC=0" || ok=0
  echo "$OUT" | grep -q "has no attribute 'type'" && ok=0
  echo "$OUT" | grep -q "_ERR" && ok=0
  if [ $ok -eq 1 ]; then CLEAN=$((CLEAN+1)); echo "run $i CLEAN"; else echo "run $i NONCLEAN"; echo "$OUT" | tail -6; fi
done
echo "STREAK-CLEAN=$CLEAN/$N"
