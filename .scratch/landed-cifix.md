# CI flake band landed - the union_equality temp-file race fixed (in-band
piping) + the t10 scaling gate steal-window guard (2026-12-29, main @
3020e8489)

Landed 3020e8489 (cherry-picked 1bfac91dd from fix/ci-flake-band,
linear, fmt-clean, push verified). Verified: default posture rc=0.

## Part 1 - union_equality missing-temp-file flake: ROOT-CAUSED + FIXED
Root cause (census first-hand): the harness staged ONE temp file per
invocation shared with TWO child processes; (1) the nanos^seq stamp
destroys seq-uniqueness (back-to-back calls within one clock tick
collide, cross-process); (2) the remove path is unconditional after the
legs, so any delayed reader loses. CI evidence: the failing suite
started 0.9s after the previous target's binary ran in the same cargo
invocation.

THE FIX (in-band piping - no retry, no sleep): additive
`--stdin-source` flag in ap_run_eval.rs (program read from stdin to
EOF; the positional file remains the script-path label; no-flag
invocation byte-identical) + the harness pipes in-band. 10x zero-flake
locally; the suite wall dropped (no temp staging).

## Part 2 - t10 GIL-free scaling gate: NOISE PROVEN, GUARD LANDED
Six consecutive CI failures (0.65x-0.76x) inside one window with the
suite PASSED in adjacent same-day runs; the serial leg N=750000 swings
2.475s -> 4.791s (~1.9x) on byte-identical binary+workload - the host
delivered ~2x more CPU per run. The guest loadavg guard cannot see
host-level steal. T120 correctness pin green in the same runs - NOT a
threading defect (arithmetic + profiling evidence recorded per the
honesty rule).

THE GUARD: _cpu_steal_fraction() reads /proc/stat twice 2s apart
(steal/irq/softirq share; Linux-only, macOS None -> skipped);
_cpu_runners_available() cgroup v2 quota cross-check. The gate SKIPS
(not fails, the owner-ruling posture) when steal share > 15%, with the
measured number in the message. Local gate runs 3x all SKIP honestly on
a loud box; the gate's measurement shape exercised 4x, all PASS at
1.25-1.83x.

Files: ap_run_eval.rs (+--stdin-source), tests/common/mod.rs
(fenced_output_wi.. in-band), tests/common/helper_bin.rs,
t10_threading.py (steal guard). Battery untouched lanes green; fmt
clean. Cleanup done (102G free).
