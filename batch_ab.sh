#!/bin/bash
# Usage: batch_ab.sh N FACES TAG
N=$1; FACES=$2; TAG=$3
OUTDIR=/tmp/t5r135_ab_$TAG
rm -rf $OUTDIR; mkdir -p $OUTDIR
EXACT=0; GARBAGE=0; OTHERERR=0; RCNONZERO=0
for i in $(seq 1 $N); do
  bash /Volumes/tmp/apwt/t5r135/runr135.sh "$FACES" /Volumes/tmp/apwt/t5r135/probe_r135ext.py > $OUTDIR/run_$i.txt 2>/dev/null
  ok=1
  grep -q "has no attribute 'type'" $OUTDIR/run_$i.txt && { GARBAGE=$((GARBAGE+1)); ok=0; }
  grep -q "PRODINIT1 24.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "SUMINIT2 12.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "MININIT0 0.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "MAXINIT9 9.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "SUM_M 10.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "MIN_M 1.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "MAX_M 4.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "MEAN_M 2.5" $OUTDIR/run_$i.txt || ok=0
  grep -q "DOT_M 11.0" $OUTDIR/run_$i.txt || ok=0
  grep -q "KEEPDIMS_TYPE ndarray" $OUTDIR/run_$i.txt || ok=0
  grep -q "KEEPDIMS_ERR" $OUTDIR/run_$i.txt && ok=0
  grep -q "NUMPYOK 2.4.3" $OUTDIR/run_$i.txt || ok=0
  grep -q "^rc=0$" $OUTDIR/run_$i.txt || { ok=0; RCNONZERO=$((RCNONZERO+1)); }
  # any other AttributeError (beyond the named walls) also marks non-clean
  grep -q "_ERR" $OUTDIR/run_$i.txt && { grep -q "has no attribute 'type'" $OUTDIR/run_$i.txt || OTHERERR=$((OTHERERR+1)); ok=0; }
  [ $ok -eq 1 ] && EXACT=$((EXACT+1))
done
echo "TAG=$TAG N=$N EXACT=$EXACT GARBAGE=$GARBAGE OTHERERR=$OTHERERR RCNONZERO=$RCNONZERO"
