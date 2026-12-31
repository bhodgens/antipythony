#!/bin/bash
# wrapper: fence-run + log to a named file (the terminal call's kill window
# kept eating the foreground fence output; this runs it detached-safe)
BIN=$1; LOG=$2; shift 2
for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done
bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh "$BIN" "$@" > "$LOG" 2>&1
echo "WRC=$?" >> "$LOG"
