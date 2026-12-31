import subprocess, sys, resource, os
BIN = "/Volumes/tmp/aptarget/t5r107/release/antipythony"
def fence():
    try:
        resource.setrlimit(resource.RLIMIT_DATA, (8*1024**3, 8*1024**3))
    except Exception:
        pass
def run(args, env=None, timeout=120):
    e = dict(os.environ)
    for k in list(e):
        if k.startswith("APX_CE_"):
            del e[k]
    if env: e.update(env)
    try:
        r = subprocess.run([BIN]+args, capture_output=True, text=True, timeout=timeout, preexec_fn=fence, env=e)
        return r.returncode, r.stdout[-4000:], r.stderr[-4000:]
    except subprocess.TimeoutExpired:
        return 124, "", "TIMEOUT"
if __name__ == "__main__":
    script = sys.argv[1]
    envs = {}
    for a in sys.argv[2:]:
        k,v = a.split("=",1)
        envs[k]=v
    rc, out, err = run([script], env=envs, timeout=180)
    print("RC", rc)
    print("OUT:", out)
    print("ERR:", err[-2000:])
