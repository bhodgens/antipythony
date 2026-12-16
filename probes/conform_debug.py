import json, subprocess, sys
cmd = ["target-pa/release/ap-conform", "run", "--corpus", "tests/corpus/values/V001*.py",
       "--impl", "target-pa/release/antipythony run", "--tier", "adaptive", "--json"]
out = subprocess.run(cmd, capture_output=True, text=True, cwd="/Users/caimlas/git/wt-pa")
d = json.loads(out.stdout)
c = d["cases"][0]
print("keys:", list(c.keys()))
print("status:", c.get("status"), c.get("diff_kind"), c.get("reason"))
for k in ("actual", "expected"):
    if k in c:
        a = c[k]
        print(k, "rc", a.get("exit_code"), "stdout-len", len(a.get("stdout", [])),
              "stderr-tail", bytes(a.get("stderr", [])[-120:]))
