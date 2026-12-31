# R97 wave-1 verdict census: does the +0x8 word on OUR image get CALLED with
# x1 = a scalar ob_type? Compare band behavior around the dot wall — count
# dtype-resolution-band crossings by instrumenting NOTHING and just reading
# the wall runs: the oracle probe (python3.14 arm) proves the answer bytes.
import subprocess, os
oracle = "/opt/homebrew/bin/python3.14"
print("== ORACLE (", subprocess.run([oracle, "-c", "import sys;print(sys.version.split()[0])"], capture_output=True, text=True).stdout.strip(), ") ==")
code = """
import sys
sys.path.insert(0, '/Users/caimlas/.venv/lib/python3.14/site-packages')
import numpy as np
x = np.ones((3,3), dtype=np.float32)
d = x.dot(x)
print('oracle dot dtype:', d.dtype)
print('oracle sanity expr value:', abs(d - np.float32(2.0)) < 1e-5)
"""
r = subprocess.run([oracle, "-c", code], capture_output=True, text=True)
print(r.stdout, r.stderr[:200])
