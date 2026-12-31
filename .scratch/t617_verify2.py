import subprocess, os
# Run the same probe against the LEAF's binary (built from branch @ 4d9bce20)
env = dict(os.environ); env["CARGO_TARGET_DIR"]="/Volumes/tmp/aptarget/t-recon"
fence = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
r = subprocess.run(["bash", fence, "/Volumes/tmp/aptarget/t617/release/antipythony", "run", "/Volumes/tmp/t617_orch_probe.py"], capture_output=True, text=True, env=env, timeout=120)
print("LEAF-BIN rc:", r.returncode)
print(r.stdout)
print("stderr:", r.stderr[:200])
