#!/bin/bash
# r132 probe runner (the R126 pattern, byte-faithful): arms the listed faces by setting them
# EMPTY before execv — an empty value makes var_os().is_some() true, i.e. ARMED. This is the
# R126-R131 probe posture (documented: empty APX_CE_* vars = armed-by-presence).
BIN=${BIN:-/Volumes/tmp/aptarget/t5r132/release/antipythony}
VENV=${VENV:-/Volumes/tmp/t5r64-venv/bin/python}
FACES="$1"; shift
SCRIPT="$1"
env APX_CE_TRACE= APX_CE_R111_FLOATBLOCK= APX_CE_R120_UFUNCCALL= APX_CE_R120_NOVAL=     APX_CE_R121_METHODSELF= APX_CE_R121_SCALARDECODE= APX_CE_R121_ITER= APX_CE_R121_ROWVIEW=   $VENV -c "
import os, sys
for kv in '$FACES'.split(','):
    if not kv: continue
    k, _, v = kv.partition('=')
    os.environ[k] = v
os.execv('$BIN', ['antipythony', '$SCRIPT'])
"
echo "rc=$?"
