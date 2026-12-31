#!/bin/bash
SCRUB=$(env | grep -o '^APX_CE_[A-Z0-9_]*=' | tr -d '=' | sed 's/^/-u /')
for i in $(seq 1 10); do
  env $SCRUB \
    APX_CE_R120_UFUNCCALL= APX_CE_R120_NOVAL= APX_CE_R111_FLOATBLOCK= \
    APX_CE_R121_SCALARDECODE=1 APX_CE_R131_KWPASS=1 APX_CE_R134_METHODKW=1 \
    APX_CE_R134_TINYPLAUS=1 APX_CE_R135_REGNAME=1 APX_CE_R135_TRACE=1 \
    /Volumes/tmp/aptarget/t5r135/release/antipythony /Volumes/tmp/apwt/t5r135/probe_r135ext.py 2>&1 | grep -cE '\[r135\] REGNAME'
done
