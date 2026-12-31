#!/bin/bash
# GATE (a): stock NUMPY-OK probe, zero APX_CE_*, fenced.
BIN=/Volumes/tmp/aptarget/t5r135/release/antipythony
PROBE=/Volumes/tmp/apwt/t5r135/probe_gate.py
env $(env | grep -o '^APX_CE_[A-Z0-9_]*=' | tr -d '=' | sed 's/^/-u /') \
  /Users/caimlas/.hermes/skills/software-development/antipythany/scripts/fence-run.sh "$BIN" run "$PROBE"
