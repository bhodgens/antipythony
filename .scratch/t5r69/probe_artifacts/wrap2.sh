#!/bin/bash
BIN=$1; LOG=$2; shift 2
bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh "$BIN" "$@" > "$LOG" 2>&1
echo "WRC=$?" >> "$LOG"
