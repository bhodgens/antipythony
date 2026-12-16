import json, subprocess, os, sys
B = "target-pa/release/antipythony"
src = sys.argv[1]
e = dict(os.environ)
e["APX_TIER"] = "bytecode"
e["APX_TIER_STATS"] = "1"
out = subprocess.run([B, "run", src], capture_output=True, text=True, timeout=300, env=e)
print(out.stdout[:200])
print(out.stderr[-400:])
