#!/usr/bin/env python3
"""Time each gh367 pin-suite probe individually under the tip binary."""
import re
import subprocess
import time

src = open("/Users/caimlas/git/wt-fixw6/crates/ap-run/tests/gh367_sorted_fastpath_differential.rs").read()
blocks = re.findall(r'"(\w+)",\n        r#"\n(.*?)\n"#,\n        ', src, re.S)
BIN = "/Users/caimlas/git/wt-fixw6/target-w6/release/antipythony"
BASE = "/Users/caimlas/git/wt-fixw6-base/target-base/release/antipythony"
for name, probe in blocks:
    path = f"/tmp/w6p_{name}.py"
    with open(path, "w") as f:
        f.write(probe + "\n")
    for label, binary in (("tip", BIN), ("base", BASE)):
        t0 = time.time()
        try:
            p = subprocess.run([binary, "run", path],
                               capture_output=True, text=True, timeout=75)
            dt = time.time() - t0
            print(f"{name:26s} {label:4s} rc={p.returncode} {dt:6.1f}s")
        except subprocess.TimeoutExpired:
            print(f"{name:26s} {label:4s} TIMEOUT >75s")
            break
