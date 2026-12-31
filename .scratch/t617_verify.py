import subprocess
# Orchestrator first-hand: 4-line repro + #615 repr + set-len, byte-compare vs oracle
repro = '''class T(tuple): pass
t = T((1, 2, 3))
a, b, c = t
print("unpack", a, b, c)

class G(tuple): pass
g = G((1, 2))
print("repr", repr(g))

class S(set): pass
s = S([1, 2])
print("setlen", len(s), sorted(s))
'''
open("/Volumes/tmp/t617_orch_probe.py","w").write(repro)
b = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
import os
env = dict(os.environ); env["CARGO_TARGET_DIR"]="/Volumes/tmp/aptarget/t-recon"
fence = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
r = subprocess.run(["bash", fence, b, "run", "/Volumes/tmp/t617_orch_probe.py"], capture_output=True, text=True, env=env, timeout=120)
print("PRODUCT rc:", r.returncode)
print(r.stdout)
o = subprocess.run(["/opt/homebrew/bin/python3.14", "/Volumes/tmp/t617_orch_probe.py"], capture_output=True, text=True, timeout=60)
print("ORACLE rc:", o.returncode)
print(o.stdout)
print("IDENTICAL:", r.stdout == o.stdout)
