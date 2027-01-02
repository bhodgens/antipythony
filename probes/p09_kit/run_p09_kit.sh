#!/bin/bash
# PERF-R2C-B Part B: fenced + APX_CE-scrubbed runner for the P09 probe kit.
#
# Usage: run_p09_kit.sh <impl-cmd...> [probe.py]
#   <impl-cmd...>  the interpreter command (e.g. "python3.14" or
#                  "/path/to/antipythony run")
#   probe.py       default: the repo's tests/bench/primitive/probes/p09_dict.py
#
# Memory discipline (mandatory): SCRUB APX_CE_* before the launch — these
# carry counter-enable state from sibling lanes and change both timing and
# stderr between legs. Fence: every antipythony binary launch goes through
# fence-run.sh (RSS/wall watchdog, FENCE-KILL marker), never bare.
set -u
if [ "$#" -eq 0 ]; then
  echo "usage: run_p09_kit.sh <impl-cmd...> [probe.py]" >&2
  exit 2
fi
PROBE=""
LAST="${!#}"
if [ -f "$LAST" ]; then
  PROBE="$LAST"
  # drop the trailing probe arg
  args=("${@:1:$#-1}")
else
  args=("$@")
fi
if [ "${#args[@]}" -eq 0 ]; then
  echo "usage: run_p09_kit.sh <impl-cmd...> [probe.py]" >&2
  exit 2
fi
if [ -z "$PROBE" ]; then
  REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
  PROBE="$REPO_ROOT/tests/bench/primitive/probes/p09_dict.py"
fi

# --- mandatory env scrub -------------------------------------------------
while IFS='=' read -r v _; do
  case "$v" in
    APX_CE_*) unset "$v" ;;
  esac
done < <(env)

# --- fence every product launch ------------------------------------------
BIN="${args[0]}"
case "$BIN" in
  *antipythony*)
    REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
    exec "$REPO_ROOT/fence-run.sh" "${args[@]}" "$PROBE"
    ;;
  *)
    # oracle (python3.14): no fence needed, but same output contract
    exec "${args[@]}" "$PROBE"
    ;;
esac
