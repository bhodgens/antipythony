# Oracle reference for the R97 A/B table: what numpy 2.4.3 on CPython 3.14
# answers for the dot band + the exact sanity check
import subprocess
oracle = "/opt/homebrew/bin/python3.14"
code = """
import sys
sys.path.insert(0, '/Users/caimlas/.venv/lib/python3.14/site-packages')
import numpy as np
from numpy import float32
x = np.ones((3,3), dtype=float32)
d = x.dot(x)
print('dot dtype:', d.dtype)
print('dot[0,0]:', d[0,0])
diff = d - float32(2.0)
print('diff dtype:', diff.dtype, 'abs<1e-5:', bool(abs(diff[0,0]) < 1e-5))
# the actual _sanity_check from numpy/__init__.py:820-822
a = np.arange(3*3, dtype=float32).reshape(3,3)
out = a.dot(a)
print('arange dot[2,2]:', out[2,2], '(expect 13.0)')
"""
r = subprocess.run([oracle, "-c", code], capture_output=True, text=True)
print(r.stdout)
print("STDERR:", r.stderr[:300])
