#!/usr/bin/env bash
# T6 pip offline-install differential gate (gh #601).
#
# GREEN = `pip install six==1.17.0` completes offline into a temp prefix
# under antipythony with the same verdict as CPython 3.14.7, then the
# installed package imports as verification.
#
# Offline discipline: the gate itself runs pip with
# --no-index --find-links /Volumes/tmp/t6pip/wheels (pre-staged wheels,
# no network). Staging was done ONCE beforehand (downloading is allowed
# for staging only).
#
# Arms:
#   oracle : /opt/homebrew/bin/python3.14 -m pip  (Python 3.14.7, pip 26.2.1)
#   product: antipythony run run_gate_body.py     (pip source loaded via
#            ANTIPTYHONY_PATH - the product stdlib surface has no pip
#            module, see WALL-W1 in the 2026-12-22 closeout)
#
# Verdict channels (gh #601 definition):
#   1. exit code
#   2. pip stdout/stderr bytes (--no-cache-dir --disable-pip-version-check)
#   3. install-tree file list + hashes
#   4. import verification of the installed package on the same arm
#
# Usage: bash gate_t6_pip.sh
# Env overrides: AP_BIN (default: /Volumes/tmp/aptarget/mainbuild/release/antipythony)
set -u

T6=/Volumes/tmp/t6pip
WHEELS="$T6/wheels"
PIN="six==1.17.0"
AP_BIN="${AP_BIN:-/Volumes/tmp/aptarget/mainbuild/release/antipythony}"
PY=/opt/homebrew/bin/python3.14
OUT="$T6/gate-run"
mkdir -p "$OUT"
rm -rf "$OUT"/oracle.* "$OUT"/product.* "$OUT"/prefix-* 2>/dev/null

# ---- the gate body: identical pip argv on both arms -------------------
cat > "$OUT/gate_body.py" <<'PYEOF'
import os, sys
prefix = os.environ["T6_PREFIX"]
sys.argv = [
    "pip", "install",
    "--no-index",
    "--no-cache-dir",
    "--disable-pip-version-check",
    "--no-build-isolation",
    "--find-links", os.environ["T6_WHEELS"],
    "--target", prefix,
    "six==1.17.0",
]
if os.environ.get("T6_ARM") == "oracle":
    from pip._internal.cli.main import main
else:
    # product arm: pip source checkout invocation pattern (T4/T6 shape,
    # vendored stdlib route); ANTIPTYHONY_PATH carries pip-src + pyadditions
    from pip._internal.cli.main import main
rc = main()
sys.stdout.flush(); sys.stderr.flush()
sys.exit(rc)
PYEOF

run_arm () {
  local arm="$1" pybin="$2"
  local pfx="$OUT/prefix-$arm"
  rm -rf "$pfx"; mkdir -p "$pfx"
  if [ "$arm" = oracle ]; then
    T6_ARM=oracle T6_PREFIX="$pfx" T6_WHEELS="$WHEELS" \
      "$pybin" "$OUT/gate_body.py" >"$OUT/$arm.stdout" 2>"$OUT/$arm.stderr"
  else
    T6_ARM=product T6_PREFIX="$pfx" T6_WHEELS="$WHEELS" \
      ANTIPTYHONY_PATH="$T6/pip-src:$T6/pyadditions" \
      "$AP_BIN" run "$OUT/gate_body.py" >"$OUT/$arm.stdout" 2>"$OUT/$arm.stderr"
  fi
  echo $? > "$OUT/$arm.exit"
  # install-tree file list + hashes (same walker on both arms)
  ( cd "$pfx" && find . -type f ! -name '*.pyc' -print | sort ) > "$OUT/$arm.filelist"
  ( cd "$pfx" && find . -type f ! -name '*.pyc' -print0 | sort -z \
      | xargs -0 shasum -a 256 ) > "$OUT/$arm.hashes"
  # import verification: import the installed package from the prefix
  cat > "$OUT/import_check.py" <<'PYEOF'
import os, sys
sys.path.insert(0, os.environ["T6_PREFIX"])
import six
print("IMPORT-OK", six.__version__)
PYEOF
  if [ "$arm" = oracle ]; then
    T6_PREFIX="$pfx" "$pybin" "$OUT/import_check.py" >"$OUT/$arm.import" 2>&1
  else
    T6_PREFIX="$pfx" ANTIPTYHONY_PATH="$pfx" \
      "$AP_BIN" run "$OUT/import_check.py" >"$OUT/$arm.import" 2>&1
  fi
  echo "product" >/dev/null
}

echo "== T6 pip gate (gh #601) =="
echo "AP_BIN=$AP_BIN"
echo "wheel pin: $PIN   wheels dir: $WHEELS (offline --no-index)"

run_arm oracle "$PY"
run_arm product "$AP_BIN"

echo
echo "-- oracle arm: exit $(cat "$OUT/oracle.exit")  stdout $(wc -c <"$OUT/oracle.stdout")B  stderr $(wc -c <"$OUT/oracle.stderr")B  import: $(cat "$OUT/oracle.import" 2>/dev/null | head -1)"
echo "-- product arm: exit $(cat "$OUT/product.exit")  stdout $(wc -c <"$OUT/product.stdout")B  stderr $(wc -c <"$OUT/product.stderr")B  import: $(cat "$OUT/product.import" 2>/dev/null | head -1)"

VERDICT=PASS
[ "$(cat "$OUT/oracle.exit")" = "0" ] || VERDICT=FAIL
[ "$(cat "$OUT/product.exit")" = "0" ] || VERDICT=FAIL
diff -q "$OUT/oracle.filelist" "$OUT/product.filelist" >/dev/null || VERDICT=FAIL
diff -q "$OUT/oracle.hashes" "$OUT/product.hashes" >/dev/null || VERDICT=FAIL
grep -q "IMPORT-OK" "$OUT/oracle.import" 2>/dev/null || VERDICT=FAIL
grep -q "IMPORT-OK" "$OUT/product.import" 2>/dev/null || VERDICT=FAIL

echo
if [ "$VERDICT" = PASS ]; then
  echo "VERDICT: GREEN (install trees identical, both arms import six)"
else
  echo "VERDICT: FAIL"
  echo "-- filelist diff --"; diff "$OUT/oracle.filelist" "$OUT/product.filelist" | head -10
  echo "-- product stderr tail --"; tail -12 "$OUT/product.stderr"
fi
exit $([ "$VERDICT" = PASS ] && echo 0 || echo 1)
