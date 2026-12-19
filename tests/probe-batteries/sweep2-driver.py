#!/usr/bin/env python3.14
"""Differential probe-sweep driver.

Runs each battery probe on BOTH interpreters and byte-compares stdout + rc.
Verdict per module: MATCH or DIVERGE. Artifacts: <outdir>/<mod>.{ref,ap}.{out,err}
Usage: sweep2-driver.py <worktree> <binary> <outdir> <mod> [<mod> ...]
"""
import subprocess
import sys
import os
import tempfile

REF = "/opt/homebrew/bin/python3.14"
FENCE = "/Volumes/tmp/apwt/sweep2-probe/tests/probe-batteries/fence-run.sh"

def run_ref(batt, mod):
    p = subprocess.run([REF, f"probe_{mod}.py"], cwd=batt, capture_output=True,
                       text=False, timeout=300)
    return p.stdout, p.stderr, p.returncode

def run_ap(batt, mod, binary):
    src = os.path.join(batt, f"probe_{mod}.py")
    env = dict(os.environ, FENCE_SECS="120")
    p = subprocess.run([FENCE, binary, "run", src], cwd=batt, capture_output=True,
                       text=False, timeout=300, env=env)
    out = p.stdout.decode("utf-8", "replace")
    # fence format: RC=<rc> PEAK_RSS_KB=<n>\n--- stdout\n<body>\n--- stderr\n<tail>
    rc = None
    body = out
    errtail = ""
    if out.startswith("RC="):
        first, rest = out.split("\n", 1)
        for tok in first.split():
            if tok.startswith("RC="):
                rc = int(tok[3:])
        if "--- stdout\n" in rest:
            body, rest2 = rest.split("--- stdout\n", 1)
            if "--- stderr\n" in rest2:
                body, errtail = rest2.split("--- stderr\n", 1)
            else:
                body = rest2
    ap_err = p.stderr.decode("utf-8", "replace")
    if errtail:
        ap_err = ap_err + errtail
    return body.encode("utf-8"), ap_err.encode("utf-8"), rc

def main():
    wt, binary, outdir = sys.argv[1], os.path.abspath(sys.argv[2]), sys.argv[3]
    mods = sys.argv[4:]
    batt = os.path.join(wt, "tests/probe-batteries/sweep2-probes")
    os.makedirs(outdir, exist_ok=True)
    print(f"# reference: {REF}")
    print(subprocess.run([REF, "-c", "import sys; print('#', sys.version)"],
                         capture_output=True, text=True).stdout.strip())
    results = []
    for mod in mods:
        try:
            rout, rerr, rrc = run_ref(batt, mod)
        except Exception as e:
            print(f"{mod}: REF-FAIL {e}")
            continue
        try:
            aout, aerr, arc = run_ap(batt, mod, binary)
        except Exception as e:
            print(f"{mod}: AP-FAIL {e}")
            continue
        open(os.path.join(outdir, f"{mod}.ref.out"), "wb").write(rout)
        open(os.path.join(outdir, f"{mod}.ref.err"), "wb").write(rerr)
        open(os.path.join(outdir, f"{mod}.ap.out"), "wb").write(aout)
        open(os.path.join(outdir, f"{mod}.ap.err"), "wb").write(aerr)
        out_ok = rout == aout
        rc_ok = rrc == arc
        verdict = "MATCH" if (out_ok and rc_ok) else "DIVERGE"
        ndiff = 0
        if not out_ok:
            rl, al = rout.decode("utf-8", "replace").splitlines(), aout.decode("utf-8", "replace").splitlines()
            for i in range(max(len(rl), len(al))):
                a = rl[i] if i < len(rl) else "<missing>"
                b = al[i] if i < len(al) else "<missing>"
                if a != b:
                    ndiff += 1
        print(f"{mod}: {verdict} ref_rc={rrc} ap_rc={arc} stdout_ok={out_ok} rc_ok={rc_ok} diff_lines={ndiff}")
        results.append((mod, verdict, ndiff))
    print("SUMMARY")
    for mod, verdict, ndiff in results:
        print(f"  {verdict}\t{mod}\t{ndiff}")

if __name__ == "__main__":
    main()
