import subprocess, os, json, time, sys
# R137 500-run shadow census driver (append mode, resumable)
FENCE = "/Users/caimlas/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
BIN = "/Volumes/tmp/aptarget/t5r137/release/antipythony"
PROBE = "/Volumes/tmp/apwt/t5r137/probe_r135ext.py"
EXPECT_LINES = {"MULREDUCE 24.0","PROD_M 24.0","SUM_M 10.0","MIN_M 1.0","MAX_M 4.0","MEAN_M 2.5","DOT_M 11.0",
"KEEPDIMS_TYPE ndarray","PRODINIT1 24.0","SUMINIT2 12.0","MININIT0 0.0","MAXINIT9 9.0","NUMPYOK 2.4.3"}
GARBAGE = ["e-32", "e+19", "e+2", "<foreign"]

def one():
    env = dict(os.environ)
    for k in list(env):
        if k.startswith("APX_CE_"): del env[k]
    env["ANTIPTYHONY_PATH"] = "/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages"
    env["APX_CE_R137_SHADOCEN"] = "1"
    r = subprocess.run(["bash", FENCE, BIN, "run", PROBE], capture_output=True, text=True, env=env)
    out = r.stdout
    rc = int([l for l in out.splitlines() if l.startswith("RC=")][0].split()[0].split("=")[1])
    sout = out.split("--- stdout",1)[1].split("--- stderr",1)[0].strip()
    serr = out.split("--- stderr",1)[1]
    lines = set(sout.splitlines())
    missing = EXPECT_LINES - lines
    garbage = [l for l in lines if any(g in l for g in GARBAGE)]
    disagree = sum(1 for l in serr.splitlines() if "SHADOW-DISAGREE" in l)
    return rc, len(missing), len(garbage), disagree

total = 0
try:
    st = json.load(open("/Users/caimlas/git/antipythony/.scratch/t5r137/shadow_state.json"))
    total = st["runs"]; exact = st["exact"]; rcbad = st["rcbad"]; dis = st["dis"]; failrows = st["fails"]
except Exception:
    exact = 0; rcbad = 0; dis = 0; failrows = []

TARGET = int(sys.argv[1]) if len(sys.argv) > 1 else 500
t0 = time.time()
while total < TARGET and time.time() - t0 < 270:
    rc, nmiss, ngarb, d = one()
    total += 1
    dis += d
    if rc != 0:
        rcbad += 1
    if rc == 0 and nmiss == 0 and ngarb == 0:
        exact += 1
    else:
        failrows.append([total, rc, nmiss, ngarb])
json.dump({"runs": total, "exact": exact, "rcbad": rcbad, "dis": dis, "fails": failrows},
          open("/Users/caimlas/git/antipythony/.scratch/t5r137/shadow_state.json", "w"))
print(f"progress: {total}/{TARGET} exact={exact} rc_bad={rcbad} disagreements={dis} nonclean={len(failrows)}")
