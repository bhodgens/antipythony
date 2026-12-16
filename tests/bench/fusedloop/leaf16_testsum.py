#!/usr/bin/env python3
"""Sum test-result lines from a cargo test log."""
import re
import sys

log = sys.argv[1] if len(sys.argv) > 1 else "/tmp/fl16_native_tests.txt"
tot_p = tot_f = suites = 0
fails = []
current = None
for line in open(log):
    m = re.search(r"Running tests/(\S+)\.rs", line)
    if m:
        current = m.group(1)
    m = re.search(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed", line)
    if m:
        suites += 1
        tot_p += int(m.group(2))
        tot_f += int(m.group(3))
        if m.group(1) == "FAILED":
            fails.append(current)
print(f"suites={suites} passed={tot_p} failed={tot_f}")
print("failed suites:", fails or "none")
