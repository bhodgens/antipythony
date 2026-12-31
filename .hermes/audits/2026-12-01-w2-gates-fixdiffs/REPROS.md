# Unrun repros for the w2-gates fix wave (written 2026-12-01, NEVER executed per task constraints)

## #111 G02 — package-release.sh pipefail abort + wrong candidate dir
```bash
# A) pipefail trap (the exact old assignment shape; exits 1 before "reached"):
bash -c 'set -euo pipefail; ROOT=/nonexistent; TARGET=x
  C=("$(cd "$ROOT" && ls target*/release/libap_aot_crt.a 2>/dev/null | head -1)" "fallback")
  echo reached' ; echo "rc=$?"   # OLD: rc=1, "reached" never printed
# FIXED shape prints: reached

# B) end-to-end: fake repo + cross-target BIN_DIR containing ONLY the
# target-specific archive; a STALE native archive in a dummy target-0304c/.
mkdir -p /tmp/g02/{scripts,target/aarch64-apple-darwin/release,target-0304c/release}
: > /tmp/g02/target/aarch64-apple-darwin/release/libap_aot_crt.a
echo STALE-NATIVE > /tmp/g02/target-0304c/release/libap_aot_crt.a
# run scripts/package-release.sh aarch64-apple-darwin <repo>/target/aarch64-apple-darwin/release /tmp/g02/out
# OLD: aborts at the assignment (no tarball, rc=1, no WARNING).
# NEW: tarball ships the $BIN_DIR archive (rc from stale never wins).
```

## #112 G04 — fresh-machine-smoke.sh relative DIST
```bash
# OLD shape: DIST=dist survives the chdir -> cp fails.
bash -c 'set -euo pipefail; DIST=dist; mkdir -p /tmp/g04/real /tmp/g04/scratch
  echo X > /tmp/g04/real/antipythony-T.tar.gz; cd /tmp/g04/scratch
  cp "$DIST/antipythony-T.tar.gz" . 2>/dev/null || echo FAILS  # old behavior'
# NEW: case "$DIST" in /*) ;; *) DIST="$PWD/$DIST";; esac BEFORE cd; the cp
# resolves against the caller's original cwd. Full script repro needs the
# release artifacts; the relative-path failure mode is the line above.
```

## #113 G05 — install.sh never installs include/apx_python.h
```bash
# Fake unpacked archive layout, run install tail against $PREFIX:
P=/tmp/g05/prefix; T=/tmp/g05/tmp; N=antipythony-x
mkdir -p $T/$N/include $T/$N/bin $P
: > $T/$N/include/apx_python.h; : > $T/$N/bin/antipythony; : > $T/$N/bin/ap-run-eval
# OLD: no $P/include anywhere after install. NEW block installs it to
# $P/include/apx_python.h — exactly the <ancestor-of $P/bin/antipythony>/include
# path build_ext.rs include_dir() walks (current_exe ancestors, then cwd ancestors).
# Verify discovery without cargo:
#   PATH=$P/bin:$PATH $P/bin/antipythony build-ext hello.c -o hello.so   # finds header
```

## #120 G14 — cli_corpus_gate.py empty-dump green + probe passes
```bash
# OLD: empty logs/wasm-corpus + fake binary -> "0 passed, 0 failed", rc 0.
mkdir -p /tmp/g14/logs/wasm-corpus
printf '#!/bin/sh\nexit 7\n' > /tmp/g14/ap-host; chmod +x /tmp/g14/ap-host
# copy scripts/cli_corpus_gate.py next to a tests/corpus tree, run with the fake:
#   OLD → "CLI corpus gate: 0 passed, 0 failed" exit 0
#   NEW → "FATAL: no .wasm artifacts ..." exit 2
# probe inflation: dump a JUNK.wasm → OLD counted it as passed regardless of rc;
#   NEW prints [extra] JUNK: rc=7 and passed does NOT move.
```

## #118 G12 — pins.rs existential group hash
```text
Model (matches the audit's in-memory check): case f33_bytes_adjacent_error,
hosts ["darwin-aarch64:<sha of empty .out>"], host_independent=true.
Corrupt .err -> "CORRUPTED STDERR", .rc -> "99\n", leave .out empty.
OLD check(): for each recorded sha, does ANY file in {sha(.out),sha(.err),sha(.rc)}
match? sha(.out) matches -> no finding (PASS on corrupt pins).
NEW check(): bare sha binds Channel::Out ONLY -> drift reported (PinDrift on
e/f33....out only if .out changed; err/rc drift needs the per-channel spec,
which --fix now prints and the new unit tests check_per_channel_spec_detects_
stderr_and_rc_corruption + check_bare_digest_cannot_be_satisfied_by_non_
primary_channel pin both directions).
Run: cargo test -p xtask pins  (UNRUN — source-only constraint)
```

## #119 G13 / #122 G16 — ap-conform unbounded build + descendant-pipe hang
```python
# repro.py — builder that hangs forever; and a runner that forks a holder.
# case A (G13): --impl-wasm-builder ./hang.sh   (hang.sh: #!/bin/sh; sleep 999999)
#   OLD: ap-conform blocks forever in Command::output(); --timeout useless.
#   NEW: spawn_bounded kills the group at --timeout, case verdicts Timeout.
# case B (G16): script.py: import os
#     if os.fork(): pass          # parent exits, child keeps fd 1 open
#   impl=<that python-like binary>. OLD: direct child exits -> unbounded
#   thread join on stdout pipe hangs forever. NEW: bounded DRAIN_GRACE ->
#   exit_code None / decidable Timeout, group kill sweeps the holder.
```

## #121 G15 — fenced_output descendant pipe hang (audit-era shape)
```python
# child.sh: #!/bin/sh
#   sleep 600 & exec sleep 600 &  wait  # parent exits quickly, holder lives
# fenced_output(Command::new("sh").arg("child.sh")):
#   OLD-at-fc9ca571: drained only AFTER wait_with_output -> deadline-killed
#     healthy verbose probe (the audit's shape).
#   mid-tree (cb7620d6): concurrent readers but unbounded join() ->
#     fence itself hangs on a surviving holder.
#   NEW: recv_timeout(DRAIN_GRACE) on both paths; holder case panics with a
#     loud "pipes did not reach EOF within 30s" instead of hanging the suite.
```
