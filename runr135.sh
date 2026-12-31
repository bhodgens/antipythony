#!/bin/bash
# R135 probe runner: SCRUB all APX_CE_* then arm exactly the requested faces, exec the
# product binary under the fence. Usage: runr135.sh FACES SCRIPT
BIN=/Volumes/tmp/aptarget/t5r135/release/antipythony
FACES="$1"; shift
SCRIPT="$1"
env $(env | grep -o '^APX_CE_[A-Z0-9_]*=' | tr -d '=' | sed 's/^/-u /') /Volumes/tmp/t5r64-venv/bin/python -c "
import os, sys
m = {'K1': ('APX_CE_R131_KWPASS','1'), 'SC': ('APX_CE_R121_SCALARDECODE','1'),
     'U': ('APX_CE_R120_UFUNCCALL',''), 'N': ('APX_CE_R120_NOVAL',''),
     'F': ('APX_CE_R111_FLOATBLOCK',''), 'IT': ('APX_CE_R121_ITER',''),
     'MS': ('APX_CE_R121_METHODSELF',''), 'RV': ('APX_CE_R121_ROWVIEW',''),
     'T': ('APX_CE_R121_TRACE',''), 'KD': ('APX_CE_R134_METHODKW','1'),
     'SW': ('APX_CE_R127_SEEDWIRE','1'), 'KDTRACE': ('APX_CE_R128_TRACE',''),
     'TR121': ('APX_CE_R121_TRACE','1'), 'R130': ('APX_CE_R130_TRACE',''),
     'RW2': ('APX_CE_R130_RESULTWIRE','1'), 'TP': ('APX_CE_R134_TINYPLAUS','1'),
     'TPTR': ('APX_CE_R134_TRACE','1'), 'MKW': ('APX_CE_R134_METHODKW','1'),
     'KDR': ('APX_CE_R134_KEEPDIMS_REWRAP','1'), 'ID': ('APX_CE_R135_INITDELEG','1'), 'RN': ('APX_CE_R135_REGNAME','1')}
for t in '$FACES'.split(','):
    if not t: continue
    k, v = m[t]
    os.environ[k] = v
os.execv('$BIN', ['antipythony', '$SCRIPT'])
"
echo "rc=$?"
