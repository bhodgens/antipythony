#!/usr/bin/env python3
"""Compare our binary vs oracle on the probe: normalize traceback paths +
binary paths, diff per-case blocks."""
import re
import subprocess
import sys

ORACLE = "/opt/homebrew/bin/python3.14"
BIN = sys.argv[1] if len(sys.argv) > 1 else "/Volumes/tmp/aptarget/gh672/release/antipythony"
PROBE = "/Volumes/tmp/apwt/gh672-datetime/.scratch/probe-datetime.py"

def normalize(text):
    # traceback file paths: ours = worktree rust paths; oracle = cpython lib paths
    text = re.sub(r'File "[^"]*"', 'File "P"', text)
    text = re.sub(r'/[^\s"\']*python3[^\s"\']*', "PY", text)
    return text

def run(cmd, argv):
    p = subprocess.run(cmd + argv, capture_output=True, text=True, timeout=60)
    return p.stdout, p.stderr, p.returncode

o_out, o_err, o_rc = run([ORACLE, PROBE], [])
a_out, a_err, a_rc = run([BIN, PROBE], [])

GREEN, RED = 0, 0
reds = []
for name in sorted(set(re.findall(r"=== (dt\d+_[a-z_]+) ===", o_out + a_out))):
    def block(text, err, rc, name=name):
        m = re.search(rf"=== {name} ===\n(.*?)(?==== dt\d+_|=== DONE ===)", text + err, re.S)
        body = m.group(1) if m else "<missing>"
        body += f"\n[rc={rc}]"
        return normalize(body)
    ob, ab = block(o_out + o_err, o_err, o_rc), block(a_out + a_err, a_err, a_rc)
    if ob == ab:
        GREEN += 1
        print(f"GREEN {name}")
    else:
        RED += 1
        reds.append(name)
        print(f"RED   {name}")
        print("--- oracle ---")
        print(ob[:1500])
        print("--- ours ---")
        print(ab[:1500])
        print("-" * 40)

print(f"\nTOTAL: {GREEN} GREEN / {RED} RED")
if reds:
    print("REDs:", ", ".join(reds))
sys.exit(1 if RED else 0)
