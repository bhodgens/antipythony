import subprocess, os
# post-fix cold-equivalence re-check: base vs head with APX_AUTO_PROMOTE=0 over values
BASE = "/Users/caimlas/git/wt-pa-base/target-base/release/antipythony"
HEAD = "/Users/caimlas/git/wt-pa/target-pa/release/antipythony"
env_off = dict(os.environ); env_off["APX_AUTO_PROMOTE"] = "0"
import glob
mism = 0
files = sorted(glob.glob("/Users/caimlas/git/wt-pa/tests/corpus/values/*.py"))
for f in files:
    rb = subprocess.run([BASE, "run", f], capture_output=True, timeout=300)
    rn = subprocess.run([HEAD, "run", f], capture_output=True, timeout=300, env=env_off)
    if (rb.stdout, rb.stderr, rb.returncode) != (rn.stdout, rn.stderr, rn.returncode):
        mism += 1
        print("MISMATCH", f)
print(f"post-fix cold-equiv values: {mism}/{len(files)}")
