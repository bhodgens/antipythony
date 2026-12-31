#!/bin/bash
# repro_gh206.sh - the exact gh206_random_main probe under gdb
set -u
cd /root/apx-main/tests/ce-s1 2>/dev/null || cd /root/apx-main
export APX_SLOT_TRACE=1
BIN=/root/apx-main/target-r20/release/antipythony
cat > /root/probe_gh206main.py <<'EOF'
import random
random.seed(1)
print(repr(random.main(['-c','a','b'])))
random.seed(1)
print(repr(random.main(['7'])))
random.seed(1)
print(repr(random.main(['7.5'])))
random.seed(1)
print(repr(random.main(['x','y'])))
random.seed(1)
print(repr(random.main(['-i','10'])))
random.seed(1)
print(repr(random.main(['-f','10'])))
EOF
gdb -batch \
  -ex "set pagination off" \
  -ex "run" \
  -ex "echo \n---- THREADS ----\n" \
  -ex "thread apply all bt" \
  -ex quit \
  --args "$BIN" run /root/probe_gh206main.py \
  > /root/gh206main.log 2>&1 &
gpid=$!
sleep 60
kill -INT $gpid 2>/dev/null; sleep 5; kill -9 $gpid 2>/dev/null; wait $gpid 2>/dev/null
grep -v "^\[Thread\|^Reading\|^warning" /root/gh206main.log | tail -60
echo "--- SLOT rows ---"
grep -E "CONTENDED|WRITE" /root/gh206main.log | tail -15
echo GH206-REPRO-DONE
