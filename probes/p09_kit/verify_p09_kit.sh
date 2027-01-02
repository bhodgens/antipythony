#!/bin/bash
# PERF-R2C-B Part B: oracle verification of the P09 kit.
#
# Runs every probe under the oracle (python3.14) and the implementation
# (antipythony release binary), SCRUBS APX_CE_* on both legs, fences the
# product launch, then compares:
#
#   1. STRUCTURE byte-identical: the (probe, size) label sequence must be
#      byte-identical between interpreters (exact row set/order).
#   2. TIMING named: timing rows cannot be byte-identical across
#      interpreters by construction, so each row's impl/oracle gbs ratio
#      is printed and the exact per-row deltas are named in the output.
#
# Exit 1 on structural mismatch or a failed leg; timing deltas never fail
# the exit (they are the measurement, not the verification).
#
# Usage: verify_p09_kit.sh /path/to/release/antipythony
set -u
IMPL_BIN="${1:?usage: verify_p09_kit.sh <antipythony-release-bin>}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"

if [ ! -x "$IMPL_BIN" ]; then echo "no impl binary: $IMPL_BIN" >&2; exit 2; fi

# mandatory env scrub (both legs)
while IFS='=' read -r v _; do
  case "$v" in APX_CE_*) unset "$v" ;; esac
done < <(env)

fail=0
for probe in "$HERE"/probe_*.py; do
  name="$(basename "$probe")"
  "$HERE/run_p09_kit.sh" python3.14 "$probe" > "/tmp/p09kit_oracle_$name.out" 2> "/tmp/p09kit_oracle_$name.err"
  orc=$?
  "$HERE/run_p09_kit.sh" "$IMPL_BIN" run "$probe" > "/tmp/p09kit_impl_$name.out" 2> "/tmp/p09kit_impl_$name.err"
  rc=$?
  if [ $orc -ne 0 ] || [ $rc -ne 0 ]; then
    echo "PROBE $name: RUN FAILED (oracle rc=$orc impl rc=$rc)"
    head -5 "/tmp/p09kit_impl_$name.err"
    fail=1
    continue
  fi
  # structural compare: label+size sequence
  python3 - "$name" <<PYEOF
import json, sys
name = sys.argv[1]
def rows(p):
    out = []
    for line in open(p):
        line = line.strip()
        if line.startswith("{"):
            d = json.loads(line)
            out.append((d["probe"], d["size"]))
    return out
a = rows("/tmp/p09kit_oracle_$name.out")
b = rows("/tmp/p09kit_impl_$name.out")
if a != b:
    print("PROBE $name: STRUCTURAL MISMATCH")
    print("  oracle:", a)
    print("  impl:  ", b)
    sys.exit(1)
def gbs(p):
    out = {}
    for line in open(p):
        line = line.strip()
        if line.startswith("{"):
            d = json.loads(line)
            out[d["probe"] + "@" + str(d["size"])] = d["gbs"]
    return out
ga, gb = gbs("/tmp/p09kit_oracle_$name.out"), gbs("/tmp/p09kit_impl_$name.out")
print("PROBE $name: structure BYTE-IDENTICAL (%d rows)" % len(a))
for k in ga:
    r = gb[k] / ga[k] if ga[k] else float("nan")
    print("  %-24s oracle %8.4f gbs  impl %8.4f gbs  impl/oracle %.3fx" % (k, ga[k], gb[k], r))
PYEOF
  [ $? -ne 0 ] && fail=1
done
exit $fail
