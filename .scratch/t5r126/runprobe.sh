#!/bin/bash
# r126 probe runner: fences the product binary with the compute env + face env
BIN=/Volumes/tmp/aptarget/t5r126/release/antipythony
VENV=/Volumes/tmp/t5r64-venv/bin/python
FACES="$1"; shift
SCRIPT="$1"
env APX_CE_TRACE= APX_CE_R125_LISTWIRE= APX_CE_R111_FLOATBLOCK= APX_CE_R120_UFUNCCALL= APX_CE_R120_NOVAL= APX_CE_R121_METHODSELF= APX_CE_R121_SCALARDECODE= APX_CE_R121_ITER= APX_CE_R121_ROWVIEW= \
  $VENV -c "
import os, sys
for kv in '$FACES'.split(','):
    if not kv: continue
    k, _, v = kv.partition('=')
    os.environ[k] = v
os.execv('$BIN', ['antipythony', '$SCRIPT'])
"
echo "rc=$?"
