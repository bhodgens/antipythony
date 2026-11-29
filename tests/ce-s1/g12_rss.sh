#!/bin/bash
# g12_rss.sh — the G12 RSS table (tests/ce-s1/ce04-lifecycle-probes.md).
#
# usage: tests/ce-s1/g12_rss.sh <antipythony-binary> [outfile]
#
# Runs the three G12 drivers at N=5000 and N=20000 and reports peak RSS
# ("maximum resident set size" from /usr/bin/time -l) in MB. Pass criterion:
# Big within ~1 MB of Small at N=20000, Small within ~5 MB of control, no
# growth between N=5000 and N=20000.
set -u
BIN="${1:?usage: g12_rss.sh <antipythony> [outfile]}"
OUT="${2:-/dev/stdout}"
DIR="$(cd "$(dirname "$0")" && pwd)"

rss() { # rss <driver> <N> <KIND>
    local drv="$1" n="$2" kind="$3" log rc bytes
    log="${TMPDIR:-/tmp}/g12_rss_$$.log"
    N="$n" KIND="$kind" /usr/bin/time -l "$BIN" run "$DIR/$drv" > /dev/null 2> "$log"
    rc=$?
    bytes=$(awk '/maximum resident set size/ {print $1; exit}' "$log")
    rm -f "$log"
    if [ -z "${bytes:-}" ]; then
        echo "ERR(rc=$rc)"
    else
        awk -v b="$bytes" 'BEGIN { printf "%.1f", b/1048576 }'
    fi
}

{
    printf '%-10s %-8s %-10s %-10s %-10s\n' N Big_MB Small_MB Control_MB
    for n in 5000 20000; do
        b=$(rss g12_payload_leak_driver.py "$n" Big)
        s=$(rss g12_payload_leak_driver.py "$n" Small)
        c=$(rss g12_payload_leak_control.py "$n" control)
        printf '%-10s %-10s %-10s %-10s\n' "$n" "$b" "$s" "$c"
    done
} | tee "$OUT"
