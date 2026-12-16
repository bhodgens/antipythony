import subprocess, os
BASE = "/Users/caimlas/git/wt-pa-base/target-base/release/antipythony"
HEAD = "/Users/caimlas/git/wt-pa/target-pa/release/antipythony"
env_off = dict(os.environ); env_off["APX_AUTO_PROMOTE"] = "0"
for f in ("s020_inspect_basics.py", "s025_dataclasses_fields.py"):
    p = f"/Users/caimlas/git/wt-pa/tests/corpus/stdlib/{f}"
    rb = subprocess.run([BASE, "run", p], capture_output=True, timeout=300)
    rn = subprocess.run([HEAD, "run", p], capture_output=True, timeout=300, env=env_off)
    print("==", f)
    print(" stdout equal:", rb.stdout == rn.stdout)
    b, n = rb.stderr.decode(errors="replace"), rn.stderr.decode(errors="replace")
    bl, nl = b.splitlines(), n.splitlines()
    for i in range(max(len(bl), len(nl))):
        x = bl[i] if i < len(bl) else "<none>"
        y = nl[i] if i < len(nl) else "<none>"
        if x != y:
            print(f"  line {i}: base={x[:150]!r}")
            print(f"          head={y[:150]!r}")
