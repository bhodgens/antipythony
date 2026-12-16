#!/usr/bin/env bash
# cpyc roundtrip differential gate (leaf #351).
#
# For every corpus file: compile with `antipythony build --pyc`, run the
# .pyc under the oracle /opt/homebrew/bin/python3.14, and diff stdout+rc
# byte-exact against running the source directly. Also loads-checks via
# marshal (catches "loads but wrong" vs "loads").
#
# Usage: scripts/cpyc_roundtrip.sh [path-to-antipythony-binary]
# Exit 0 = all files byte-exact. Prints one row per file.
set -u

BIN="${1:-target-r20/debug/antipythony}"
PY="/opt/homebrew/bin/python3.14"
CORPUS="$(dirname "$0")/../tests/cpyc-corpus"
OUT="$(mktemp -d /tmp/cpyc-roundtrip.XXXXXX)"
trap 'rm -rf "$OUT"' EXIT

echo "oracle: $($PY --version) at $PY"
echo "binary: $BIN"

pass=0
fail=0
for src in "$CORPUS"/*.py; do
    name="$(basename "$src")"
    pyc="$OUT/$name.pyc"
    if ! "$BIN" build --pyc "$src" -o "$pyc" >"$OUT/$name.build" 2>&1; then
        echo "FAIL $name (build): $(cat "$OUT/$name.build")"
        fail=$((fail + 1))
        continue
    fi
    # oracle execution of the source
    "$PY" "$src" >"$OUT/$name.src.out" 2>"$OUT/$name.src.err"
    src_rc=$?
    # oracle execution of the .pyc
    "$PY" "$pyc" >"$OUT/$name.pyc.out" 2>"$OUT/$name.pyc.err"
    pyc_rc=$?
    loads=yes
    if grep -q "Bad code object\|unknown type code\|bad marshal" "$OUT/$name.pyc.err" 2>/dev/null; then
        loads=no
    fi
    if [ "$loads" = "no" ]; then
        echo "FAIL $name (loads)"
        fail=$((fail + 1))
        continue
    fi
    if [ "$src_rc" = "$pyc_rc" ] && cmp -s "$OUT/$name.src.out" "$OUT/$name.pyc.out"; then
        echo "PASS $name (loads=yes runs=yes byte_exact=yes)"
        pass=$((pass + 1))
    else
        echo "FAIL $name rc=$src_rc/$pyc_rc"
        diff "$OUT/$name.src.out" "$OUT/$name.pyc.out" | head -5
        fail=$((fail + 1))
    fi
done

echo "----"
echo "gate: $pass passed, $fail failed"
[ "$fail" = "0" ]
