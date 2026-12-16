"""gh #358 PA-lite cold-run equivalence battery: base f8c6715a vs head with
APX_AUTO_PROMOTE=0 over the full stdlib corpus (byte-exact triplets)."""
import subprocess, glob, os, sys

BASE = "/Users/caimlas/git/wt-pa-base/target-base/release/antipythony"
HEAD = "/Users/caimlas/git/wt-pa/target-pa/release/antipythony"

env_off = dict(os.environ)
env_off["APX_AUTO_PROMOTE"] = "0"
mism = 0
files = sorted(glob.glob("/Users/caimlas/git/wt-pa/tests/corpus/stdlib/*.py"))
for f in files:
    rb = subprocess.run([BASE, "run", f], capture_output=True, timeout=300)
    rn = subprocess.run([HEAD, "run", f], capture_output=True, timeout=300, env=env_off)
    if (rb.stdout, rb.stderr, rb.returncode) != (rn.stdout, rn.stderr, rn.returncode):
        mism += 1
        print("MISMATCH", os.path.basename(f), rb.returncode, rn.returncode)
print(f"stdlib cold-equiv (kill-switch OFF vs base): {mism} mismatches of {len(files)}")
