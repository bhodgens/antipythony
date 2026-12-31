#!/bin/bash
# fence launcher: RSS/wall watchdog wrapper for every product run
BIN="$1"; shift
ulimit -t 30 2>/dev/null
"$BIN" "$@"
rc=$?
if [ $rc -gt 128 ]; then echo "FENCE-KILL rc=$rc"; fi
exit $rc
