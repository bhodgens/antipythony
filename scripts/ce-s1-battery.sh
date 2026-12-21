#!/usr/bin/env bash
# ce-s1-battery.sh — gh #453: run the tests/ce-s1 manual driver legs in CI.
#
# These legs are the C-API regression probes (ce02/ce03/ce04 + i47 + Plan-10
# differential families). Before this script they were MANUAL-ONLY: the
# documented recipes in tests/ce-s1/ce0*.md were never executed by
# .github/workflows/*, so the g10_tp_new antipythony-arm regression sat
# undetected (issue #453 / triage @ sl-triage).
#
# Per leg: compile the extension with `antipythony build-ext` (the verb
# already splits the darwin/ELF link flags via cfg!(target_os) in
# crates/ap-cli/src/build_ext.rs — no -undefined dynamic_lookup here, so the
# battery is platform-safe on ubuntu AND macOS), run the driver under the
# antipythony debug binary from tests/ce-s1/ (the loader looks beside the
# driver), and byte-diff stdout against the committed pin:
#   expected/<leg>_antipythony_stdout.txt  preferred (records divergences)
#   expected/<leg>_cpython314_stdout.txt   fallback (oracle pin — the
#                                          antipythony arm must match it)
#
# Usage: scripts/ce-s1-battery.sh <antipythony-bin> [repo-root]
# Env:   CE_S1_LEGS="space list"   override the leg list (one-leg debug)
#        CE_S1_ENFORCE_ALL=1       treat KNOWN_RED legs as blocking too
#                                  (flip this on when #462 + the discovered
#                                  regressions land)
#
# Tiers (measured locally on darwin @ 60d37cd4, 2026-12-17):
#   GREEN  19 legs — block CI right now.
#   #462   g10_tp_new (variant-B cached-instance identity) + weakdict (W4
#          token type_name) — fix landing in parallel via sl-regr; both
#          issues land together with this wiring.
#   OTHER  11 legs red against committed pins for separate causes (see the
#          KNOWN_RED table); none of these has a fix in flight. They are
#          reported + annotated but non-blocking so the wiring lands green;
#          each needs its own issue/triage before joining the blocking set.
set -u

BIN="${1:?usage: ce-s1-battery.sh <antipythony-bin> [repo-root]}"
ROOT="${2:-$(cd "$(dirname "$0")/.." && pwd)}"
DIR="$ROOT/tests/ce-s1"
# gh #475 tail (sl-battletail, 2026-12-18): HARD-PIN the shim include dir.
# An inherited APX_INCLUDE pointing at a stale checkout silently bakes old
# macro polarity (e.g. apx_iter_next rc) into the leg .so files at build-ext
# time - the X3/X5/X7 'flip' was exactly this, not a product regression.
export APX_INCLUDE="$ROOT/include"
# PyErr_Print row ordering in merged-stream pins (weakdict) depends on stream
# buffering; background shells inherit PYTHONUNBUFFERED=1 and interleave.
unset PYTHONUNBUFFERED
export LANG="${LANG:-C}"

if command -v timeout >/dev/null 2>&1; then
  TMO="timeout 90"
else
  TMO=""
fi

# leg|C-source-base|driver  (C-source/driver default to <leg> when empty).
# Excluded, by classification:
#   g12_rss.sh               heavy + darwin-only tool (/usr/bin/time -l)
#   g12_payload_leak_check   heavy (N=20000 GC churn) — manual RSS lane
#   pdc_validate_driver      needs pip-installed pydantic + real core
#   pydantic_core_driver     probe-surface self-report, no committed pin
#   mphase_truth_probe       truth-table probe, no pin (spawns subprocesses)
#   callback/errtb/objproto/payload  no committed pin (cargo-side gates cover
#                                    the equivalent shapes in tests/ce-examples)
#   alias38_cpy_driver       CPython-arm reference runner (hardcoded /tmp path)
LEGS="
alias38|alias38|
buffer|buffer|
bufferslot|bufferslot|
# gh #455: PyErr_SetObject instance fidelity + PyObject_Call __init__
# dispatch (dual-arm pin: antipythony == CPython 3.14.7 byte-exact).
ceexc|ceexc|
capsule|capsule|
containers|containers|
g2_mutex|g2_mutex_stress|
# gh #453 integration fix: g1's driver imports g3_doubleconv's .so, so the
# build-ext leg for g3 MUST run before g1 (integration leaf 10 caught the
# alphabetical-ordering defect; g1 passes in isolation both ways).
g3_doubleconv|g3_doubleconv|
g1_vectorcall|g1_vectorcall|
g4_bounds|g4_bounds|
g5_sharedhandle|g5_sharedhandle|
g6_dynexc|g6_dynexc|
g7_errstate|g7_errstate|
g7_init_stale|g7_init_stale|
g8_frame_rows|g8_frame_rows|
g9_excidentity|g9_excidentity|
g10_tp_new|g10_tp_new|
g11_nullargs|g11_nullargs|
i47_nargsoffset|i47_nargsoffset|
longgc|longgc|
methodmem|methodmem|
nd|nd|
pydantic_diff|pydantic_diff|
t5efh|t5efh|
t5frame|t5frame|
t5mddict|t5mddict|
t5r4w1|t5r4w1|
t5r4w2|t5r4w2|
t5r4w3|t5r4w3|
t5r4w4|t5r4w4|
t5small|t5small|
t5thread|t5thread|
weakdict|weakdict|
"
[ -n "${CE_S1_LEGS:-}" ] && LEGS=$(for l in $CE_S1_LEGS; do echo "$l||"; done)

# leg|reason. gh #462 legs (g10_tp_new, weakdict) are FIXED on the campaign
# tip (merged a27e2479) - removed from the known-red table so they BLOCK now.
# gh #465 disposition pass (leaf sl-465tri, 2026-12-17): every leg below was
# A/B'd — live CPython 3.14.7 twin compile vs the committed pin (pins ALL
# byte-exact vs the live oracle => zero stale pins) and the antipythony arm.
# t5r4w1 was compile-drift ONLY in the C source (PyErr_Print is a
# function-like macro in apx_python.h post fa6093c7) — fixed in place with
# an #ifndef guard, leg now PASSES and left the table. The remaining 7 are
# triaged LIVE-BUGS with repro evidence in .scratch/465/*-issue-draft.md
# (attached to gh #465); the crash/hang cluster (longgc gh #474, t5r4w2
# gh #478, t5r4w3 gh #479, t5small gh #480) shares the dict/error-state
# corruption family: the export faces borrowed a layout-BLOCK face's
# CPython head word (+0x10: length/ma_used/ob_size) as a PayloadSlot RwLock
# — park/hang (PyLong_Export(str), PyMapping_Keys on a PyDict_New dict) or
# SIGSEGV in unlock_queue (PySequence_DelItem OOB, PyList_SetSlice over a
# PyList_New list). Gate helpers (is_non_ce_layout_block / dict_of /
# list_items_of / sync_list_items) route block faces without ever touching
# a bogus RwLock; RED pins delitem_probe/M3 added to the leg drivers,
# oracle-verified against the live CPython 3.14.7 twin.
# gh #471/#472/#477/#480 fix wave (leaf sl-dictface, 2026-12-18): capsule,
# containers, t5mddict, t5small re-verified byte-exact vs their pins and
# REMOVED from the table. (fix(ce) gh #471/#472/#477/#480: four battery legs green+enforcing (battery 28/0/5 4x stable). #471 capsule lost-wiring restore (8d6db7a5 arms dropped by 4412a874/fa6093c7 churn): exec_class_def unacceptable-base + display_type_name + gcsupport weakrefable-false + set_capsule_bridge; P10 dtor fires. #472 PyDict_Contains unhashable -> -1 (R19 scoped) + ce_newref_refcnt_observable R1 row. #477 GenericGetDict attrs-store + per-handle identity (1f796871 restored). #480 t5small header ABI drift + GetDictPtr bare-object NULL + private __init__-seeded object root (shared-root A/B-broke bufferslot+nd) + value_conv token readback + units assert corrected to oracle. state.rs untouched. [unsafe-ok: 2 new gated sites, block-tail payload read + non-freeing refcnt bump, per-site SAFETY])
known_red_reason() {
  case "$1" in
    # gh #572: linux-only futex deadlock in the longgc probe. Strace from the
    # fence-timeout diagnostic shows one thread parked on a futex (resumed
    # only with ERESTARTSYS at SIGTERM) plus a 100 ms clock_nanosleep poll
    # loop; the probe emits no output. Live runtime bug, tracked; darwin PASS,
    # methodmem PASSES (fixed by the tier-seam Arc-key tail). Strict posture:
    # CE_S1_ENFORCE_ALL=1 still blocks on this leg.
    longgc|methodmem)
      # gh #572: linux-only intermittent deadlock while a C-extension module
      # initialises (interpreter thread blocked on PayloadSlot::borrow inside
      # apx_method_register; no writer thread visible). Owner decision
      # 2026-12-21: macOS is the current green target, so these two legs are
      # PARKED with the issue as the follow-up record. Remove BOTH entries
      # when #572 lands.
      echo "gh #572 (PARKED - macOS-focus pass): linux-only deadlock in C-extension module init"
      return 0
      ;;
  esac
  return 1
}

pass=0; fail=0; known=0; failed=""
for entry in $LEGS; do
  leg="${entry%%|*}"
  rest="${entry#*|}"; csrc="${rest%%|*}"
  drv="${entry##*|}"
  [ -z "$csrc" ] && csrc="$leg"
  [ -z "$drv" ] && drv="${leg}_driver.py"
  [ -f "$DIR/$csrc.c" ] || { echo "SKIP $leg (no $csrc.c)"; continue; }
  [ -f "$DIR/$drv" ]     || { echo "SKIP $leg (no $drv)"; continue; }

  pin="$DIR/expected/${leg}_antipythony_stdout.txt"
  if [ -f "$pin" ]; then
    # Antipythony-era pins (recorded incl. error-print rows): compare MERGED
    # stream, matching the cargo twin gates (e.g. weakdict's PyErr_PrintEx
    # rows land on CPython-correct stderr post gh #462).
    stream=merged
  else
    pin="$DIR/expected/${leg}_cpython314_stdout.txt"
    stream=stdout   # oracle pins are strict stdout captures; stderr drift stays visible on failure only
  fi
  # Per-leg override: the weakdict CPython pin was recorded with the
  # error-print rows inline (merged stream, matching the driver's 2>&1
  # capture and the cargo twin gate build_ext_weakdict_tier_...).
  case "$leg" in
    weakdict) stream=merged;;
  esac
  if [ ! -f "$pin" ]; then
    echo "SKIP $leg (no committed pin)"; continue
  fi

  reason="$(known_red_reason "$leg" 2>/dev/null)" || reason=""
  enforce=1; [ -n "$reason" ] && [ -z "${CE_S1_ENFORCE_ALL:-}" ] && enforce=0

  status=PASS
  if ! "$BIN" build-ext "$DIR/$csrc.c" -o "$DIR/lib${csrc}.so" >/dev/null 2>"$DIR/.battery-build-err.txt"; then
    status="FAIL(build-ext)"; sed 's/^/    /' "$DIR/.battery-build-err.txt"
  else
    # one run: capture per the pin's stream posture (see the pin-selection
    # block) + rc; rc!=0 (crash) always fails.
    got_file="$(mktemp)"; rc_file="$(mktemp)"
    if [ "$stream" = stdout ]; then
      ( cd "$DIR" && $TMO "$BIN" run "$drv" >"$got_file" 2>"$DIR/.battery-stderr.txt" ) ; echo $? > "$rc_file"
    else
      # merged-stream pin posture: error rows (PyErr_PrintEx) land on stderr;
      # the cargo twin gates compare the merged stream too. rc still gates
      # crashes; stderr-only drift fails the diff against the recorded pin.
      ( cd "$DIR" && $TMO "$BIN" run "$drv" >"$got_file" 2>&1 ) ; echo $? > "$rc_file"
    fi
    rc="$(cat "$rc_file")"
    # FENCE-TIMEOUT DIAGNOSTIC (permanent): rc=124 means the $TMO fence killed
    # the leg and the log would otherwise say nothing about WHERE it wedged.
    # Re-run just that leg under strace for a short window and print the tail:
    # zero cost for passing legs, and any future linux-only hang explains
    # itself in the CI log (longgc/methodmem 2026-12-20 motivated this).
    if [ "$rc" -eq 124 ] && command -v strace >/dev/null 2>&1; then
      st="$DIR/.strace-$leg.txt"
      ( cd "$DIR" && strace -f -tt -o "$st" timeout 20 "$BIN" run "$drv" >/dev/null 2>&1 ) || true
      echo "    ---- $leg: fence timeout; last syscalls before the kill ----"
      tail -30 "$st" 2>/dev/null | sed 's/^/    /'
      echo "    ---- futex/clone activity: $(grep -c "futex\|clone" "$st" 2>/dev/null || echo 0) lines ----"
      rm -f "$st"
    fi
    # STACK DUMP on fence timeout: syscalls name the lock, stacks name the
    # holder. GitHub runners ship no gdb; install it once per battery run
    # (sudo is passwordless there) so the dump actually happens.
    if [ "$rc" -eq 124 ] && ! command -v gdb >/dev/null 2>&1 && command -v sudo >/dev/null 2>&1; then
      sudo apt-get -y update >/dev/null 2>&1 || true
      sudo apt-get -y install gdb >/dev/null 2>&1 || true
    fi
    # Attach needs yama ptrace_scope=0 (runners default to 1, which refuses
    # tracing a non-child - the first attempt printed nothing; running gdb as
    # the PARENT in -batch mode cannot be interrupted either). sudo is
    # passwordless on the runner, so lift the knob for this diagnostic only.
    if [ "$rc" -eq 124 ] && command -v gdb >/dev/null 2>&1; then
      sudo sysctl -q -w kernel.yama.ptrace_scope=0 >/dev/null 2>&1 || true
      ( cd "$DIR" && APX_SLOT_TRACE=1 exec "$BIN" run "$drv" >/dev/null 2>"$DIR/.slot-$leg.txt" ) &
      gp=$!
      sleep 10
      # `exec` keeps the subshell PID as the binary's PID, but a shell that
      # could not exec leaves bash in place (the first attach dumped BASH's
      # wait4 frames). Resolve the actual interpreter PID explicitly.
      bp=$(pgrep -P "$gp" 2>/dev/null | head -1)
      [ -z "$bp" ] && bp=$gp
      echo "    ---- $leg: thread stacks at the hang (gdb attach pid=$bp) ----"
      gdb -p "$bp" -batch -ex "set pagination off" -ex "thread apply all bt" 2>/dev/null \
        | grep -v "^\[Thread\|^Reading\|^\[New LWP\|^warning" | head -400 | sed 's/^/    /'
      echo "    ---- $leg: slot trace - every WRITE and every CONTENDED read ----"
      grep -E "WRITE|CONTENDED" "$DIR/.slot-$leg.txt" 2>/dev/null | tail -12 | sed 's/^/    /'
      echo "    ---- $leg: last 10 borrows ----"
      tail -10 "$DIR/.slot-$leg.txt" 2>/dev/null | sed 's/^/    /'
      kill -9 "$gp" "$bp" 2>/dev/null || true
      wait "$gp" 2>/dev/null || true
      rm -f "$DIR/.slot-$leg.txt"
      sudo sysctl -q -w kernel.yama.ptrace_scope=1 >/dev/null 2>&1 || true
    fi
    if [ "$rc" -ne 0 ]; then
      status="FAIL(rc=$rc)"
      diff -u "$pin" "$got_file" | head -20 | sed 's/^/    /'
    elif ! diff -q "$pin" "$got_file" >/dev/null; then
      status="FAIL(diverges $(basename "$pin"))"
      diff -u "$pin" "$got_file" | head -30 | sed 's/^/    /'
    fi
    rm -f "$got_file" "$rc_file"
  fi

  if [ "$status" = PASS ]; then
    echo "PASS $leg"; pass=$((pass+1))
  elif [ "$enforce" = 0 ]; then
    echo "EXPECTED-RED $leg [$status] — $reason"
    if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
      if [ "$known" -eq 0 ]; then
        { echo "### ce-s1 expected-red legs (gh #453 wiring; gh #462 fix in flight, other legs untriaged)";
          echo "| leg | status | reason |"; echo "|---|---|---|"; } >> "$GITHUB_STEP_SUMMARY"
      fi
      echo "| ${leg} | ${status} | ${reason} |" >> "$GITHUB_STEP_SUMMARY"
    fi
    known=$((known+1))
  else
    echo "FAIL $leg [$status]${reason:+ — $reason}"
    fail=$((fail+1)); failed="$failed $leg"
  fi
done
rm -f "$DIR/.battery-build-err.txt" "$DIR/.battery-stderr.txt"

echo "----"
echo "ce-s1 battery: $pass passed, $fail failed, $known expected-red${failed:+ — blocking failures:$failed}"
[ "$fail" -eq 0 ]
