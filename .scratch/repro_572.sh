#!/bin/bash
# repro_572.sh — run on LXC 140 (bastion host: sudo pct exec 140 -- bash /root/repro_572.sh)
# Reproduces the three linux-only hanging probes under gdb and dumps all thread stacks.
set -u
cd /root/apx-main
export APX_TIER=tree
export APX_SLOT_TRACE=1
export RUST_LOG=warn

run_probe() {
    local name="$1" script="$2" timeout_s="${3:-30}"
    echo "=== $name: running $script (fence ${timeout_s}s) ==="
    gdb -batch \
        -ex "set pagination off" \
        -ex "handle SIGALRM nostop noprint pass" \
        -ex "run" \
        -ex "echo \n---- INTERRUPT: thread stacks ----\n" \
        -ex "thread apply all bt" \
        -ex quit \
        --args ./target/release/antipythony run "$script" \
        > "/root/572_$name.log" 2>&1 &
    local gpid=$!
    sleep "$timeout_s"
    # SIGINT gdb: it interrupts the inferior and executes the remaining -ex
    kill -INT "$gpid" 2>/dev/null
    sleep 5
    kill -9 "$gpid" 2>/dev/null
    wait "$gpid" 2>/dev/null
    echo "--- $name: gdb log (tail 120) ---"
    grep -v "^\[Thread\|^Reading\|^\[New LWP\|^warning" "/root/572_$name.log" 2>/dev/null | tail -120
    echo "--- $name: slot trace (WRITE + CONTENDED rows) ---"
    grep -E "WRITE|CONTENDED" "/root/572_$name.log" 2>/dev/null | tail -30
    echo ""
}

cat > /root/probe_longgc.py <<'EOF'
# minimal longgc-shaped probe: GC cycles + PyLong import/export surface
import gc
class Node:
    pass
for i in range(10000):
    a = Node(); b = Node()
    a.other = b; b.other = a
gc.collect()
print("gc done", len(gc.get_objects()) > 0)
EOF

cat > /root/probe_methodmem.py <<'EOF'
# minimal methodmem-shaped probe: method/class ctors + PyGILState surface
import threading
def g():
    print("in-worker")
t = threading.Thread(target=g)
t.start()
t.join()
print("join done")
EOF

cat > /root/probe_gh206.py <<'EOF'
# gh206-shaped probe: module-level random.main dispatch
import random
random.seed(1)
print(repr(random.main(['-c','a','b'])))
EOF

# The real hanging probes from tests/ce-s1 and tests/t09_binary, if they exist:
REAL=""
for p in tests/ce-s1/longgc_driver.py tests/ce-s1/methodmem_driver.py tests/t09_binary/cases/x010_thread_systemexit.py; do
    [ -f "$p" ] && REAL="$REAL $p"
done
echo "real probes found:$REAL"

# Priority: the REAL probes first (these are the ones that hang in CI)
for p in $REAL; do
    n=$(basename "$p" .py)
    run_probe "$n" "$p" 30
done

# Then the synthetic minimal probes
run_probe "min_longgc" /root/probe_longgc.py 20
run_probe "min_methodmem" /root/probe_methodmem.py 20
run_probe "min_gh206" /root/probe_gh206.py 20

echo "REPRO-572-COMPLETE — grep the output above for 'Thread N' frames blocked in futex/RwLock and match against the SLOT WRITE/CONTENDED rows."
