#!/usr/bin/env python3
"""gh #444 truth-table probe: what CPython 3.14.7 does with each mphase variant.
One subprocess per import (fresh counters), prints `NAME | OK|FAIL class: msg`.
"""
import subprocess, sys, os

SO = os.environ.get("MPHASE_SO", "/tmp/mphase_build")
VARIANTS = ["mphase", "mphase2x", "mphasece", "mphasebad", "mphasedup",
            "mphasegil", "mphasezemi", "mphasaneg", "mphasemi", "mphasefail"]

CHILD = r'''
import importlib.util, sys, os
name = sys.argv[1]
# Plain `.so` (EXTENSION_SUFFIXES always includes it): probes the same file
# on darwin and linux — the old hardcoded darwin triple was never
# resolvable off-darwin (gh #454 CI tail).
path = os.path.join(os.environ["MPHASE_SO"], name + ".so")
spec = importlib.util.spec_from_file_location(name, path)
mod = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(mod)
    print(f"{name} | OK")
except BaseException as e:
    print(f"{name} | FAIL {type(e).__name__}: {e}")
'''

for v in VARIANTS:
    r = subprocess.run([sys.executable, "-c", CHILD, v],
                       capture_output=True, text=True,
                       env={**os.environ, "MPHASE_SO": SO})
    out = (r.stdout + r.stderr).strip().splitlines()
    tag = next((l for l in out if " | " in l), f"{v} | CRASH rc={r.returncode} {' / '.join(out[-2:])}")
    print(tag)
