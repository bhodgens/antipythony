#!/usr/bin/env python3
"""Insert // SAFETY: lines above clippy-flagged undocumented unsafe blocks.
Reads `cargo clippy --all-targets` stderr, finds 'unsafe block missing a
safety comment' warnings, and patches exact sites with per-path messages.
One-off trunk sweep (issue #24 precondition); pattern ported from the
#27 leaf's add_safety_comments.py."""
import subprocess, re, sys

MSG = {
    "gate_watchdog": "// SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls\n"
                     "// on fds and pid values this harness itself created or probed;\n"
                     "// no lifetime crosses the block.",
    "osr_entry_tests": "// SAFETY: entry.ptr is a live finalized OSR entry handed out by\n"
                       "// the tierup driver and buf is populated + live for the whole\n"
                       "// call — the documented precondition of call_osr_status\n"
                       "// (crates/ap-codegen-native/src/tierup.rs # Safety section).",
    "common/mod": "// SAFETY: test-only harness — libc flock on an fd this harness\n"
                  "// opened; the file guard keeps the fd alive for the call.",
}

def msg_for(path):
    if "gate_watchdog" in path or "gate_wait_expiry" in path: return MSG["gate_watchdog"]
    if "osr_entry_tests" in path: return MSG["osr_entry_tests"]
    if "tests/common" in path: return MSG["common/mod"]
    return None

# 1. collect warning sites from clippy
p = subprocess.run(["cargo", "clippy", "--workspace", "--all-targets"],
                   capture_output=True, text=True, env=None,
                   cwd="/Users/caimlas/git/antipythony")
blob = p.stderr + p.stdout
sites = []  # (file, line)
for m in re.finditer(r"(unsafe (?:block|impl|fn) missing a safety comment|missing a safety comment on this .*unsafe.* use)\n\s*--> ([^\s:]+):(\d+):(\d+)", blob):
    sites.append((m.group(2), int(m.group(3))))
print("flagged sites:", len(sites))

# 2. patch per file, bottom-up so line numbers stay valid
byfile = {}
for f, ln in sites:
    byfile.setdefault(f, []).append(ln)
root = "/Users/caimlas/git/antipythony/"
total = 0
for f, lns in byfile.items():
    msg = msg_for(f)
    if not msg:
        print("NO MESSAGE for", f); sys.exit(1)
    path = root + f
    lines = open(path).read().splitlines(keepends=True)
    for ln in sorted(set(lns), reverse=True):
        idx = ln - 1
        indent = re.match(r"\s*", lines[idx]).group(0)
        lines.insert(idx, "\n".join(indent + c for c in msg.splitlines()) + "\n")
        total += 1
    open(path, "w").write("".join(lines))
    print(f"patched {f}: {len(set(lns))} sites")
print("TOTAL inserted:", total)
