#!/bin/bash
BIN=$1; LOG=$2; shift 2
for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done
export APX_CE_R59_REWIRE=1 APX_CE_R62_METACLASS=1 APX_CE_R63_WRITABLE_DESCR=1 APX_CE_R65_METACLASS_TYPE=1 APX_CE_R66_WRAPPROTO_BASEMRO=1 APX_CE_R66_PROPER_MRO=1
bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh "$BIN" "$@" > "$LOG" 2>&1
echo "WRC=$?" >> "$LOG"
