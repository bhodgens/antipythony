#!/bin/bash
SCRUB=$(env | grep -o '^APX_CE_[A-Z0-9_]*=' | tr -d '=' | sed 's/^/-u /')
env $SCRUB \
  APX_CE_R120_UFUNCCALL= APX_CE_R120_NOVAL= APX_CE_R111_FLOATBLOCK= \
  APX_CE_R121_SCALARDECODE=1 APX_CE_R131_KWPASS=1 APX_CE_R134_METHODKW=1 \
  APX_CE_R134_TRACE=1 APX_CE_R130_TRACE=1 APX_CE_R134_TINYPLAUS=1 \
  /Volumes/tmp/aptarget/t5r135/release/antipythony /Volumes/tmp/apwt/t5r135/pinit_method.py 2>&1 | grep -E '\[r131\]|\[r134\]|\[r130\]|\[r127\]|PRODINIT' | head -40
