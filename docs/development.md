# Development Guide

How to work on antipythony: environment, gates, workflow, and the
project's plan-tree execution protocol.

## Environment

- Rust 1.94.0, installed via Homebrew on this machine (no rustup).
  `rust-toolchain.toml` pins 1.94.0; Homebrew cargo ignores the file but
  CI must match the version. Do not upgrade ad hoc: the ruff crates are
  pinned 0.0.4 because 0.0.5+ exceeds that MSRV (get-size2 pinned
  `=0.10.1` for the compact_str split). Revisit both at a toolchain bump.
- Reference interpreter: `python3.14` on PATH (Homebrew Cellar install).
  Differential suites hardcode `/opt/homebrew/bin/python3.14`; anything
  that runs "CPython" must verify `--version` is a real 3.14.
- pytest for the conformance suite (`pytest tests/` from the repo root).
- No installs without the project owner's explicit OK (standing rule in
  `AGENTS.md`).

## Gates (what "green" means)

Run these separately. Never chain a gate behind a pipe into a commit -
pipes mask exit codes and a red suite once rode into a commit this way.

```
cargo build --workspace
cargo test --workspace            # Rust unit + integration (differential) tests
cargo fmt --check
pytest tests/                     # full conformance suite
cargo run -p xtask -- notices --check   # THIRD_PARTY_NOTICES drift gate
```

Current baseline: rust 289/0, pytest 1272 passed / 0 failed (plus
skips/xpasses tracked in `plans/antipythony/tests/TRACKING.md`).

### Clean-env gate runs (APX_* diagnostic env leakage)

Diagnostic env vars such as `APX_TIER` / `APX_TIER_STATS` are opt-in knobs for
human debugging, NOT gate configuration. If one is exported in the invoking
shell, the interpreter under a differential harness may append a stats line
to stderr; the byte-pinned exception-tail assertion in
`import_guard_differential.rs` then sees the stats line as stderr's last line
and goes RED on a healthy tree. The Rust harnesses now scrub these keys from
probe children (`crates/ap-run/tests/common/diagnostic_env.rs`), but a gate
should still be launched from a clean env so the *test binary itself* and any
reference process agree with CI. To run a gate with every diagnostic knob
unset (macOS/Linux `env -u`):

```
env -u APX_TIER -u APX_TIER_STATS -u APX_TIER_DEBUG -u APX_TIER1_STATS \
    -u APX_TIERUP_STATS -u APX_OSR_STATS -u APX_CALLDBG -u APX_CE_TRACE \
    -u APX_GC_THRESHOLD -u APX_HASHDBG -u APX_TDEBUG -u APX_SCHED_TRACE \
    -u APX_BP_DEBUG -u APX_AUTO_PROMOTE -u APX_AUTO_PROMOTE_STATS \
    -u APX_AUTO_PROMOTE_TRIPS \
    cargo test -p ap-run --test import_guard_differential
```

### Tier policy: opt-in knobs vs. auto-promotion (gh #358 PA-lite)

Historically all tiers beyond the default tree-walker were strictly opt-in:
`APX_TIER` selects a mode explicitly and the runtime never changes tier by
itself (`effective_tier` was a static, run-wide read). The primitive-perf
campaign (gh #358 W1) established that this made the *shipping default*
dict-loop rows tree-dispatch-bound (280 ns/op vs 83 ns/op on the bytecode
route — a 3.4x gap inside one binary).

Amended policy:

1. The tree-walker remains the COLD default. Hot loop bodies and hot called
   defs are **auto-promoted to the bytecode interpreter** on the existing
   lowerer (tree→bytecode only — the rung is semantics-preserving dispatch
   with the standard `Ok(None)` tree fallback; no speculation, no deopt,
   no background compiler thread). Trip points: per-code-object call-entry
   counter (4) + tree-walker `for` back-edge counter (8); promotion pins
   SUBSEQUENT calls, one-promotion-per-code-object, counted in a
   thread-local table keyed on the `Arc<FnDef>` pointer (the same identity
   key `tier_override` and the bytecode cache use).
2. **Tier-1/JIT stays strictly opt-in** (`APX_TIER=adaptive|jit`, AoT
   pipeline unchanged) until the tier-1 emission-floor campaign lands and
   the gh #359 background-install anomaly is pinned. `APX_AUTO_PROMOTE=tier1`
   is rejected loudly. The product's no-JIT static-binary posture is
   unaffected by auto-promotion.
3. `APX_AUTO_PROMOTE=0` pins the tree tier for the whole run (escape hatch,
   benchmark baselines, and any tier-policy debugging); an explicit
   `APX_TIER` value or `--tier` flag suppresses auto-promotion (explicit
   mode wins). `APX_AUTO_PROMOTE_TRIPS=<n>` overrides the threshold (gate
   hook); `APX_AUTO_PROMOTE_STATS=1` prints the `[AUTO-PROMO] promos=N
   lower_fallbacks=N call_trip=N loop_trip=N` exercise line under the
   existing APX_TIER_STATS report seam.
4. Gates: `gh358_autopromote_differential` pins kill-switch-off zero
   footprint (cold runs byte-identical to the pre-change build), trip
   shapes, one-pin stability, gh #359-class comp-shape cleanliness on the
   bytecode ladder, and promoted-frame traceback fidelity.

Explicit per-test opt-ins (e.g. the JIT-exercise gate's
`APX_TIER_STATS=1`) are re-applied by the harness AFTER the scrub; the
`env -u` above only removes *inherited shell* values. Suites that intentionally
set a knob do so on the individual child `Command`, never via process-global
`set_var`.

### Heavy-suite memory discipline (2026-11-05 OOM mitigation)

The ap-run differential suites run each probe in a SUBPROCESS
(`ap-run-probe` bin, spawned via `CARGO_BIN_EXE_` from
`crates/ap-run/tests/common/mod.rs`), never in-process: a suite's GC heap
previously accumulated across probes inside one test binary (~10 GB RSS
for the gc suite alone in a debug build). Three layers now keep the box
safe:

1. Subprocess-per-probe: each probe's interpreter heap dies with its
   process; nothing accumulates across probes.
2. Cross-process serialization: every probe takes an exclusive flock on
   `/tmp/aprun_heavy_gate.lock`, so two overlapping `cargo test`
   invocations of these suites WAIT instead of running two ~10 GB
   interpreters at once (two concurrent gate scripts caused the 2026-11-05
   OOM). Do not delete the lock file while a suite runs.
3. Hard fence per probe: the helper SIGKILLs a probe at a 6 GB RSS cap
   (`AP_PROBE_MAX_RSS_GB`, 0 disables) or a 240s deadline
   (`AP_PROBE_TIMEOUT_SECS`), whichever comes first, and fails the test
   with a "killed by fence: memory/deadline" message. A pathological
   probe (one was observed growing to ~44 GB on this path) dies alone;
   unrelated processes survive.

Manual gate-launch discipline: before launching a heavy gate by hand,
check for a live copy (`pgrep -f 'cargo test.*gc_differential'`) - the
flock makes overlap safe (serialized) but a forgotten background run
still delays every later gate by its full runtime. Workspace-wide runs:
`cargo test --workspace` under default parallelism still builds many
suites at once; on a memory-pressured box use `-j 2` (this rule predates
the mitigation - the GC differential was SIGKILLed under default
parallelism once before).

### Test helper binaries: one resolver (issue #71)

Every suite that spawns a helper (`ap-run-probe`, `ap-run-eval`,
`antipythony`, `ap-host`) resolves it through ONE implementation:
`crates/ap-run/tests/common/helper_bin.rs`, included by path from
`crates/ap-cli/tests/common/mod.rs` (the same sharing pattern as
`diagnostic_env.rs`). It

1. prefers `CARGO_BIN_EXE_<name>` (cargo-fresh by construction),
2. makes `CARGO_TARGET_DIR` ABSOLUTE against the TEST process's cwd — a
   relative value used to dissolve into the child's `current_dir()`
   (`bughunt_surrogate_repr` reported 24/24 failures in 0.12 s that way),
3. asserts the file EXISTS and is FRESH (not older than the newest build
   input, and not older than the test binary by more than 600 s —
   `AP_HELPER_MTIME_SLACK_SECS` overrides the slack), and
4. panics with a `SETUP error` naming the exact `cargo build` command and
   saying no helper ran, so a stale or missing helper can never read as a
   product regression (`gh41` reported 10/12 failures from a stale
   `ap-run-eval`) and never runs the probe against the wrong build.

A stale candidate is skipped, never silently used; if nothing usable is
found the suite fails as SETUP. Pins (no probe spawned, temporary dirs
only): `cargo test -p ap-run --test helper_resolver_pin`.

### The ast-getattr fence probe profile (issue #50)

`crates/ap-cli/tests/ast_getattr_fence.rs` spawns `ap-run-probe` and prefers
the release build (strict 600 s deadline, the profile its calibration was
measured on). `cargo test --workspace` only builds the DEBUG probe; that is
fine — the suite detects the profile, scales its own deadline x10 (debug
frames are ~10x slower), and prints the exact fast-path command. An explicit
`AP_AST_FENCE_DEADLINE_SECS` always overrides either default. If NO probe
exists (e.g. `cargo test -p ap-cli --test ast_getattr_fence` on a clean
target dir), the suite refuses to run with a SETUP error naming
`cargo build --release -p ap-run --bin ap-run-probe` — a missing helper is
never reported as a probe hang. The profile/deadline policy lives in
`crates/ap-cli/tests/common/probe_bin.rs`; path resolution is the shared
resolver described above.

### Why CI gates, not git hooks

These gates run in CI, not as local git hooks, on purpose: this machine
has a global `core.hooksPath=~/.githooks` (git-lfs hooks only; verify with
`git config --get core.hooksPath`), which silently overrides and disables
any repo-local `.git/hooks` — a pre-commit hook added here would be a
no-op that *looks* like it runs. If repo hooks are ever wanted, onboarding
must explicitly set `git config core.hooksPath .githooks` per clone;
until then, treat CI (`.github/workflows/ci.yml`) as the only gate that
actually fires. (robustness-review finding #15; documented by leaf 03.03.)

## Repository conventions

- Commit by explicit pathspec. Never `git add -A` after a gate whose exit
  code you did not see. Machine-regenerated reports
  (`tests/t08_tier1/bench_report.json`) are gitignored - gitignore such
  files the day they are created.
- `AGENTS.md` is this repo's cross-session memory. Update its "Current
  status" block whenever project state changes; keep OPEN items current -
  a stale OPEN item sends agents re-investigating solved problems.
- Per-plan `PROGRESS.md` is the session-continuity record: read it before
  dispatching into a plan, write (merge, never overwrite) after each leaf
  commits.
- License headers: every crate carries the SPDX line. Before any
  pon-derived commit: LICENSES/ entries plus attribution headers on
  adapted files. Nuitka is AGPL - subprocess tool only, never vendored.

## Plan-tree execution protocol

Work is organized as a hierarchical plan tree under
`plans/antipythony/` (see `master.md` for the contract):

1. Implementation leaves fit one 256K-context agent; split along a named
   expose/gate boundary when a leaf overruns.
2. Tests are written from the spec pack (`docs/spec/`) by DIFFERENT
   agents, in a separate pass, never from implementation source. Test
   agents get no `crates/` reads and no git history.
3. Nothing dispatches from Plans 01+ until the spec pack (00.05) exists -
   it is the single semantics source.
4. A leaf's completion gate is its named test leaf green, verified by the
   orchestrator with fresh five-line spec probes against python3.14 - the
   leaf's own green suite misses exactly the constructs it never tested.
5. Two implementer agents in parallel: ownership is quarantined by FILE
   (one agent owns interp.rs/frame.rs, another builtins.rs + its new
   modules); the workspace-level gate is the orchestrator's, run after
   both land. State ownership lines in every dispatch.
6. When two leaves' work must meet, sequence the merge into the SECOND
   leaf's dispatch rather than letting two agents edit a shared region.
7. Every leaf report carries an HONEST gap list (what it did not
   implement, with repro ids). Gaps are queue entries, not shame; a
   hidden gap is the only failure. Copy gaps into the plan PROGRESS.md
   queue.
8. When sources disagree: pinned fixtures and live reference behavior
   beat the leaf brief's paraphrase. Record the delta in PROGRESS.md.
9. Precedence for divergence: a spec amendment is a NUMBERED entry
   (rationale + narrowed name lists, original clause ids preserved).
   Never let code silently diverge from spec.

## Useful paths

- Plan tree: `plans/antipythony/{master.md, 00..04, 10, tests/}`
- Design notes: `docs/` (gc-mmtk-swap, pon studies, import machinery,
  path-to-targets)
- Audits/reports: `.hermes/audits/` (gitignored)
- Delegation transcripts (append-only forensic records of agent runs,
  including full file contents later lost):
  `~/.hermes/cache/delegation/live/<id>/task-N.log`

## Adding a conformance corpus case

1. Pick the family dir under `tests/corpus/`.
2. Write `<case>.py` - one statement per line where practical; start the
   file with `# Cites: S-NN-NN, C-NN` citing real spec clauses.
3. Generate expected bytes with the family's `gen_expectations.py` (runs
   live python3.14). Never hand-write a pin.
4. Run the traceability lint and the differential runner; the new case
   must pass or be a named queue entry.
5. Never weaken an existing case to make a gate pass; the corpus only
   grows.
