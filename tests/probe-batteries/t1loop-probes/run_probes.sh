#!/bin/bash
# run_probes.sh — differential probe runner for the tier-1 dict-loop battery.
#
# Runs each probe under three engines, captures stdout and exit code
# SEPARATELY (never the merged stream), and prints a per-probe per-engine
# verdict table plus an overall SAME/DIFF verdict.
#
# Engine commands come from env (or are overridable as $1/$2/$3 args, in
# that order): CPYTHON_BIN, AP_TREE_CMD, AP_ADAPTIVE_CMD.
#
# !!! PLACEHOLDERS !!! The AP_TREE_CMD / AP_ADAPTIVE_CMD values below are
# intentionally unusable defaults — the orchestrator MUST fill in the built
# antipythony binary path + flags at verification time, e.g.:
#   AP_TREE_CMD="/path/to/antipythony --tier tree"
#   AP_ADAPTIVE_CMD="/path/to/antipythony --tier adaptive"
# (or env: APX_TIER=tree / APX_TIER=adaptive per the runtime's driver env).
#
# Usage: ./run_probes.sh [CPYTHON_BIN] [AP_TREE_CMD] [AP_ADAPTIVE_CMD]

set -u

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
OUT_DIR="${OUT_DIR:-$SCRIPT_DIR/results}"
CPYTHON_BIN="${1:-${CPYTHON_BIN:-python3.14}}"

# PLACEHOLDER engine commands — orchestrator fills these in:
AP_TREE_CMD="${2:-${AP_TREE_CMD:-/path/to/antipythony PLACEHOLDER-APIX-TIER=tree}}"
AP_ADAPTIVE_CMD="${3:-${AP_ADAPTIVE_CMD:-/path/to/antipythony PLACEHOLDER-APIX-TIER=adaptive}}"

PROBES=(
  dict_getitem_loop.py
  dict_get_loop.py
  fused_isnot_none.py
  str_key_sideexit.py
  midloop_guard_fail_iteration.py
  dict_subscript_typeerror.py
  none_value_exactness.py
)

ENGINES="cpython ap_tree ap_adaptive"

engine_cmd() {
  case "$1" in
    cpython)     echo "$CPYTHON_BIN" ;;
    ap_tree)     echo "$AP_TREE_CMD" ;;
    ap_adaptive) echo "$AP_ADAPTIVE_CMD" ;;
  esac
}

mkdir -p "$OUT_DIR"
rm -f "$OUT_DIR"/*.stdout "$OUT_DIR"/*.rc "$OUT_DIR"/*.stderr 2>/dev/null

overall="SAME"
printf '%-34s %-10s %-6s %-6s %s\n' "PROBE" "ENGINE" "RC" "VERDICT" "NOTE"
printf '%.0s-' {1..80}; echo

for probe in "${PROBES[@]}"; do
  base="${probe%.py}"
  ref_out=""
  ref_rc=""
  for eng in cpython ap_tree ap_adaptive; do
    cmd="$(engine_cmd "$eng")"
    if [ ! -x "$cmd" ] && ! command -v "$cmd" >/dev/null 2>&1; then
      printf '%-34s %-10s %-6s %-6s %s\n' "$base" "$eng" "-" "SKIP" "engine cmd not found: $cmd"
      overall="DIFF"
      continue
    fi
    out_f="$OUT_DIR/${base}.${eng}.stdout"
    rc_f="$OUT_DIR/${base}.${eng}.rc"
    err_f="$OUT_DIR/${base}.${eng}.stderr"
    # stdout and stderr captured SEPARATELY; rc captured separately from both.
    $cmd "$SCRIPT_DIR/$probe" >"$out_f" 2>"$err_f"
    echo $? >"$rc_f"
    rc="$(cat "$rc_f")"
    if [ "$eng" = "cpython" ]; then
      ref_out="$(cat "$out_f")"
      ref_rc="$rc"
      printf '%-34s %-10s %-6s %-6s %s\n' "$base" "$eng" "$rc" "REF" "truth table source"
    else
      got_out="$(cat "$out_f")"
      if [ "$got_out" = "$ref_out" ] && [ "$rc" = "$ref_rc" ]; then
        printf '%-34s %-10s %-6s %-6s %s\n' "$base" "$eng" "$rc" "SAME" "stdout+rc byte-identical to cpython"
      else
        printf '%-34s %-10s %-6s %-6s %s\n' "$base" "$eng" "$rc" "DIFF" "stdout and/or rc differs from cpython"
        overall="DIFF"
      fi
    fi
  done
done

printf '%.0s-' {1..80}; echo
echo "OVERALL VERDICT: $overall"
[ "$overall" = "SAME" ] && exit 0 || exit 1
