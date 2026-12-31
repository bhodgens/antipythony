# w2-ci-harness fix wave — per-item report (2026-12-01)

Worktree: /Users/caimlas/.git/worktrees/bughunt-20261201-fixwaves/w2-ci-harness (detached 9e879def, UNCOMMITTED working-tree changes).
Full unified diff: 2026-12-01-w2-ci-harness-fix.diff (same dir).
Verification performed: `rustfmt --edition 2021 --check` clean on all six edited Rust files; PyYAML `safe_load` OK on both workflows. NO cargo/build/test/interpreter runs (hard constraint); nothing committed.

## #114 (G06) — host parser positional drop
- File:line: crates/ap-cli/src/main.rs:749-856 (new `HostRequest` struct + `parse_host_args`), cmd_host now :840-870, regression unit tests `mod host_parse_tests` :873-925.
- Fix: removed the shared tail `i += 1`; each arm now advances exactly once for the tokens it consumed (option arms `i += 2`, positional arms `i += 1`). Parsing extracted into a pure fn and pinned with 6 unit tests covering both audit triggers (`--cap 10 app.wasm`, `app.wasm --arg one two`), full interleaving, `run` sugar, usage error, missing-value errors.
- Rationale: single-owner cursor discipline; the old double-advance (arm + tail) is structurally impossible now.
- Residual risk: options are still position-independent by design (an arg literally named `--arg` after the module is treated as an option, pre-existing behavior); cli-docs drift gate untouched (usage string text unchanged, only line-wrapped as a const).
- Unrun repro: `cargo run -p ap-cli -- host --cap 10 app.wasm` → pre-fix: usage error; post-fix: runs app.wasm. `cargo test -p ap-cli --lib host_parse_tests` → pre-fix the two trigger pins fail (`option_before_module_keeps_module`, `args_after_option_keep_every_positional`).

## #115 (G09) — silent-pass header prerequisite
- File:line: crates/ap-cli/tests/t5_descfunc_differential.rs:47-104 (helper) + :117-122 (else-branch); t5_heaptype_differential.rs:41-98 + :111-116; t5_entries_differential.rs:44-101 + :115-120.
- Fix: `cpy_compile_args` now distinguishes spawn failure vs non-zero exit vs success, and routes every failure through `headers_prereq_failed`: panics under `AP_REQUIRE_REFERENCE=1` (mirroring common::reference_or_skip's interpreter contract), else prints a visible `SKIP: python3.14-config unavailable (<why>)` line surfacing the tool's stderr.
- Rationale: CI green-with-zero-coverage was the finding; helpers were independently fail-open.
- Residual risk: helper logic is duplicated per suite (Cargo integration tests are separate crates; shared module is out of my ownership — same note as tests/common/mod.rs duplication convention).
- Unrun repro: `PATH=/nonexistent AP_REQUIRE_REFERENCE=1 cargo test -p ap-cli --test t5_descfunc_differential` → pre-fix: `ok.` (0 assertions); post-fix: panic `python3.14 headers prerequisite failed (--includes: No such file or directory...)`. Locally without the env: `SKIP: python3.14-config unavailable (...)` on stderr.

## #116 (G10) — Darwin linker flags on Linux tests
- File:line: crates/ap-cli/tests/t5_heaptype_differential.rs:144-163; t5_entries_differential.rs:147-166.
- Fix: reference-arm `cc` invocation built into `cc_build`, `-undefined dynamic_lookup` appended only under `cfg!(target_os = "macos")` — the exact shape of the production gate at crates/ap-cli/src/build_ext.rs:188-190 (ELF `-shared` leaves undefined symbols legal by default).
- Residual risk: none static; Linux GNU ld accepts plain `-shared` with undefineds (dlopen-time resolution — same posture as build_ext). descfunc suite already used `ldflags` (embed) with no Darwin flag — untouched.
- Unrun repro: on ubuntu-latest with python3.14-dev: `cargo test -p ap-cli --test t5_heaptype_differential` → pre-fix cc dies with `gcc: error: unrecognized command-line option '-undefined'` (or ld "unknown option"); post-fix the reference .so links.

## #117 (G11) — release-chain smoke skip/pass without chain
- File:line: crates/ap-cli/tests/t5_release_chain_smoke.rs:48-172 (resolver, fail-closed missing bin, TORCH-ABSENT classification, milestone assert); .github/workflows/ci.yml:143-144 (new build step); .github/workflows/nightly-fuzz.yml:74-91,118 (path fix); t5_descfunc_differential.rs:241-262 (sibling terminal-state pin).
- Fix (three halves):
  1. Producer/consumer: ci.yml now builds `--release -p ap-cli --bin ap-run-eval` (ap-cli owns that bin — Cargo.toml:44-46; the `--bin` filter selects, `-p` only scopes), and the resolver's no-CARGO_TARGET_DIR fallback moved from repo-relative `target/release/...` (never existed under the target-0304c redirect) to `../../target-0304c/release/ap-run-eval` matching the sibling suites' path math.
  2. Fail-closed preconditions: missing binary now panics under AP_REQUIRE_REFERENCE=1 / prints visible SKIP locally.
  3. No more pass-without-chain: probe reports `ModuleNotFoundError` as TORCH-ABSENT (visible skip, or hard red under opt-in AP_REQUIRE_TORCH=1 — no lane sets it yet by design); the exit-by-code contract additionally requires a validated TORCH-OK/TORCH-STOP milestone. The signal-exit path keeps its named-marker (METACLASS-TYPE mint + enum-value caster) requirements unchanged.
  Also fixed the same bug class it cites: nightly-fuzz.yml exported AP_FUZZ_EVAL_BIN pointing at repo-level `target/release/` while the config-redirected build lands in `target-0304c/release/` (both lanes ENOENT'd every spawn); and t5_descfunc's torch-chain sibling loop (previously passed on empty stdout exit-by-code deaths) now requires a terminal marker.
- Residual risk: the CI `rust` job has no `.cargo/config.toml` CARGO_TARGET_DIR env export either, so in CI the resolver hits the target-0304c fallback — correct since the build step lands there; if the redirect ever changes, resolver + step must move together. Ubuntu CI torch absence means the smoke runs report the visible TORCH-ABSENT skip; real coverage lands on the macOS main-push lane (needs wheel staged there or AP_REQUIRE_TORCH=1 added with it).
- Unrun repro: pre-fix on a clean CI checkout: `cargo test -p ap-cli --test t5_release_chain_smoke --release` → `ok.` with zero execution (path math misses; silent `return`). Post-fix same run panics `release binary ... not built (AP_REQUIRE_REFERENCE=1)` when the build step is removed, and with the step present either reaches the chain (macOS+torch) or prints `SKIP: torch wheel not staged — chain leg not covered`.

## #101 — release-only address-distinctness test
- File:line: crates/ap-ce/tests/ce_t5efh_units.rs:184-234.
- Fix: members are now (name, addr) pairs. Every profile: all six exported (non-zero), names unique (catches copy-paste aliasing in the list). Pairwise address distinctness stays FULLY enforced in debug; in release every pair must still be distinct EXCEPT the documented `_PyEval_StartTheWorld`/`_PyEval_StopTheWorld` pair, which LLVM MergeFunctions/ICF may fold to one address (both are empty no-op stubs — exports_t5small.rs:1616/:1622 — symbol identity, not address identity, is the C contract; `nm` still shows both names). A non-barrier member folding with anything stays red in both profiles.
- Rationale for not choosing a nm-based external check: spawning `nm` on the test binary is toolchain-fragile (strip, dyld closure, Windows); the fold allow-list is explicit, commented, and keeps the mis-wire intent intact.
- Residual risk: if a future release build folds two DIFFERENT stubs whose bodies coincide (e.g. SliceIndex vs something), the assert still fires — intended. Allow-list could mask a real aliasing only within the barrier pair, whose addresses are behaviorally irrelevant (both no-ops).
- Unrun repro: `cargo test -p ap-ce --test ce_t5efh_units --release` on the pre-fix tree → `members 2 and 3 must be distinct fns` (Start==Stop folded); post-fix green. Debug lane: both pre-fix and post-fix green; injecting `band::_PyEval_SliceIndex` twice into the member list goes red on the name-uniqueness assert in every profile.
