import os, subprocess, sys

WS = "/Users/caimlas/git/antipythony"
WT = "/Volumes/tmp/apwt/t5r97"
SRC = os.path.join(WT, "crates/ap-ce/src/state.rs")
ASM = "/tmp/t5r97_multarr.asm"

def grep(path, pats, ctx=2):
    lines = open(path, errors="replace").read().splitlines()
    out = []
    for i, l in enumerate(lines):
        for p in pats:
            if p in l:
                out.append((i+1, l))
                break
    return out

print("== walk_slots definition ==")
for n, l in grep(SRC, ["walk_slots"]):
    print(n, l[:150])
