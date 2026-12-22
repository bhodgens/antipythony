#!/bin/bash
# repro_572 v2 — real CE drivers with built extensions, under gdb
set -u
cd /root/apx-main/tests/ce-s1
export APX_TIER=tree
export APX_SLOT_TRACE=1
BIN=/root/apx-main/target-r20/release/antipythony

run_probe() {
    local name="$1" script="$2" timeout_s="${3:-40}"
    echo "=== $name (fence ${timeout_s}s) ==="
    gdb -batch \
        -ex "set pagination off" \
        -ex "handle SIGALRM nostop noprint pass" \
        -ex "run" \
        -ex "echo \n---- THREAD STACKS AT HANG ----\n" \
        -ex "thread apply all bt" \
        -ex quit \
        --args "$BIN" run "$script" \
        > "/root/572v2_$name.log" 2>&1 &
    local gpid=$!
    sleep "$timeout_s"
    kill -INT "$gpid" 2>/dev/null
    sleep 5
    kill -9 "$gpid" 2>/dev/null
    wait "$gpid" 2>/dev/null
    echo "--- $name: gdb output (filtered) ---"
    grep -v "^\[Thread\|^Reading\|^\[New LWP\|^warning" "/root/572v2_$name.log" 2>/dev/null | tail -80
    echo "--- $name: SLOT WRITE/CONTENDED rows ---"
    grep -E "WRITE|CONTENDED" "/root/572v2_$name.log" 2>/dev/null | tail -30
    echo ""
}

echo "REAL probes (built .so modules present):"
ls liblonggc.so libmethodmem.so >/dev/null 2>&1 && echo "extensions staged"

run_probe "longgc_driver" longgc_driver.py 60
run_probe "methodmem_driver" methodmem_driver.py 60

echo "REPRO-572-V2-COMPLETE"
