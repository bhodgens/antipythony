import json, subprocess
B = "target-pa/release/antipythony"
P = "tests/bench/primitive/probes/p06_str.py"
import os


def rows(env):
    e = dict(os.environ)
    e.update(env)
    out = subprocess.run([B, "run", P], capture_output=True, text=True, timeout=900, env=e)
    r = {}
    for l in out.stdout.splitlines():
        try:
            d = json.loads(l)
        except ValueError:
            continue
        if d["size"] == 49152 and d["probe"] in ("str.join", "str.split"):
            r[d["probe"]] = d["best_s"] * 1e6
    return r


for name, env in (("promo-off", {"APX_AUTO_PROMOTE": "0"}),
                  ("default-on", {}),
                  ("forced-bytecode", {"APX_TIER": "bytecode"})):
    for i in range(2):
        print(name, rows(env))
