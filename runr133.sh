#!/bin/bash
# R133 probe runner: SCRUB all APX_CE_* then arm exactly the requested faces, exec the
# product binary under the fence. Usage: runr133.sh FACES SCRIPT   (FACES: K1=KWPASS1,
# SC=scalardecode=1, U=ufunccall=, N=noval=, F=floatblock= ; empty FACES = stock posture).
BIN=/Volumes/tmp/aptarget/t5r133/release/antipythony
VENV=/Volumes/tmp/t5r64-venv/bin/python
FACES="$1"; shift
SCRIPT="$1"
env $(env | grep -o '^APX_CE_[A-Z0-9_]*=' | tr -d '=' | sed 's/^/-u /') /Volumes/tmp/t5r64-venv/bin/python -c "
import os, sys
m = {'K1': ('APX_CE_R131_KWPASS','1'), 'SC': ('APX_CE_R121_SCALARDECODE','1'),
     'U': ('APX_CE_R120_UFUNCCALL',''), 'N': ('APX_CE_R120_NOVAL',''),
     'F': ('APX_CE_R111_FLOATBLOCK',''), 'IT': ('APX_CE_R121_ITER',''),
     'MS': ('APX_CE_R121_METHODSELF',''), 'RV': ('APX_CE_R121_ROWVIEW','')}
for t in '$FACES'.split(','):
    if not t: continue
    k, v = m[t]
    os.environ[k] = v
os.execv('$BIN', ['antipythony', '$SCRIPT'])
"
echo "rc=$?"
