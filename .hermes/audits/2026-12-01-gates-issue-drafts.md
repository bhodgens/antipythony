# Verification/build/packaging findings — verification at HEAD 0df50997

- Worktree (read-only): `/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/gates`, detached at `0df50997acb950cb95d60d767448a843e49d38c4` (clean).
- Report under verification: `.hermes/audits/2026-12-01-failed-agent-gates-report.md` (written at HEAD `fc9ca571`, an ancestor of `0df50997`; 10 commits between).
- Dedupe source: `open-issues-now.json` (issue titles only; no bodies were available).
- Method: static read of each cited `file:line` at `0df50997`; `git diff fc9ca571..HEAD` on the cited paths to separate "already changed" from "unchanged". No cargo/build/test/gh/commit run.

## Status table

| F. | Status | HEAD site read | One-line evidence | Class |
|----|--------|----------------|-------------------|-------|
| G01 | FIXED (776d47f8) | `.github/workflows/release.yml:48` | `CARGO_TARGET_DIR: target` added after report HEAD → build and packaging now agree on one root | — |
| G02 | OPEN | `scripts/package-release.sh:50-55` | plain CRT candidates are `target*/release/...` + `target/release/...`; neither is `$BIN_DIR`; `ls|head` under `pipefail` aborts the assignment before the WARNING | software defect |
| G03 | FIXED (776d47f8) | `tests/t09_binary/conftest.py:9-14` | reaper now stamps `.t09_owner` (pid+start) and skips dirs whose owner is alive | — |
| G04 | OPEN | `scripts/fresh-machine-smoke.sh:14,34,45-46` | `DIST` stays literal `dist`; line 34 `cd "$SCRATCH"`; line 45 copies `$DIST/...` relative to the empty scratch dir | software defect |
| G05 | OPEN | `scripts/install.sh:143-172`; `crates/ap-cli/src/build_ext.rs:93-124` | installer copies bin/stdlib/notices/CRTs only — never `include/apx_python.h` nor `APX_INCLUDE`; `include_dir()` finds it only via `APX_INCLUDE` or checkout ancestors | software defect |
| G06 | OPEN | `crates/ap-cli/src/main.rs:806-812` | option arms do `i += 2`, then the shared tail `i += 1`s again when the next token is positional → skips it | software defect |
| G07 | FIXED (776d47f8) | `crates/ap-cli/src/main.rs:620-625` | `if wasm && hybrid` guard now runs BEFORE the wasm branch returns | — |
| G08 | DUPLICATE (#71) | `t5_descfunc_differential.rs:24-32`; `t5_heaptype_differential.rs:18-26`; `t5_entries_differential.rs:21-29` | each resolver's fallback is `CARGO_MANIFEST_DIR/../../target/release`; repo's own `ci.yml:267-270` documents "cargo does not export the redirect" → CI builds `target-0304c` but tests spawn `target/release` | coverage debt (dup) |
| G09 | OPEN | `t5_descfunc_differential.rs:47-59,74-79` (+ heaptype 41-53/68-73, entries 44-56/71-76) | `cpy_compile_args()` returns `None` on any `python3.14-config` failure and the test `return`s with no skip message; `AP_REQUIRE_REFERENCE` is checked only for the interpreter | coverage debt |
| G10 | OPEN | `t5_heaptype_differential.rs:112-113`; `t5_entries_differential.rs:115-116` | both reference arms append `-undefined dynamic_lookup` unconditionally (Darwin-only), unlike `build_ext.rs:188-190` which gates on `target_os` | software defect |
| G11 | PARTIAL | `t5_release_chain_smoke.rs:52-57,61-72,81-92`; `ci.yml:139-142` | CI builds `release/ap-run-probe`, not `release/ap-run-eval` → default path missing → skip; the torch probe catches any Exception and still prints PROBE-END | coverage debt |
| G12 | OPEN | `crates/xtask/src/pins.rs:687-698,939-943`; `tests/PIN_HOSTS.toml:85-90` | host hash is matched against ANY file in the group (existential); `f33`'s stored hash is the empty-string hash of the empty `.out`, so `.err`/`.rc` drift passes; `fix_case` emits only `primary_sha256` (stdout); no `pins --check` in any workflow | software defect + coverage debt |
| G13 | OPEN | `crates/ap-conform/src/main.rs:232,257-260,307` | the wasm build subprocess is `b.output()` (no timeout/fence); the native twin is `cmd.output()` at 307; `Err(_)` drops builder diagnostics | software defect |
| G14 | OPEN | `scripts/cli_corpus_gate.py:50,71-75,90-93` | enumerates `wasm_dir.glob("*.wasm")` (never the source inventory) → 0 files yields "0 passed, 0 failed", exit 0; unknown-prefix probes `passed += 1` regardless of rc; no INT/FLT mapping | software defect |
| G15 | OPEN | `crates/ap-cli/tests/common/mod.rs:254-258,281-327` | stdout/stderr piped; loop only `try_wait()`+sleep; `wait_with_output()` only after exit → child blocks on a full pipe and is killed at the 240s fence | software defect |
| G16 | OPEN | `crates/ap-conform/src/lib.rs:160-169,185-208` | kill targets only the direct child; `stdout_thread.join()`/`stderr_thread.join()` at 194-195 (and 207-208) have no deadline → a live descendant holding the pipe write-end blocks `read_to_end` forever | software defect |

Coverage debt vs software defect: pure software defects = G02, G04, G05, G06, G10, G12(checker), G13, G14, G15, G16. Coverage debt (a gate that does not enforce / does not build its subject) = G08 (dup), G09, G11, and G12's "never wired in CI".

---

## G02 — OPEN

**Title:** package-release.sh: CRT lookup ignores $BIN_DIR and aborts under set -euo pipefail

**Summary**
`package-release.sh` looks for the plain AoT CRT in unrelated `target*/release` roots instead of the target-specific `$BIN_DIR` it was just handed, and with no candidate present the `ls … | head -1` command substitution fails under `set -euo pipefail`, aborting the run before the intended WARNING branch.

**Exact site (0df50997)**
`scripts/package-release.sh:50-55` (candidate array + selection loop); invoked from `.github/workflows/release.yml:135-137` with `BIN_DIR = target/<triple>/release`.

**Trigger**
Package a clean cross-target release after G01 is repaired. Plain candidates are `target*/release/libap_aot_crt.a` and `target/release/libap_aot_crt.a`; the just-built archive lives at `target/<triple>/release/libap_aot_crt.a`, which neither pattern matches.

**Evidence**
Line 50: `CRT_CANDIDATES=("$(cd "$ROOT" && ls target*/release/libap_aot_crt.a 2>/dev/null | head -1)" "target/release/libap_aot_crt.a")`. With `nullglob` unset, a non-matching glob makes `ls` exit 2; `pipefail` propagates it; the assignment is the last command substitution, so `set -e` exits the script. `$BIN_DIR/libap_aot_crt.a` never appears in the list. The hybrid staticlib block (`:67-75`) lists `$BIN_DIR/libap_aot_crt_hybrid.a` first, but `release.yml` builds only `-p ap-cli` and `-p ap-aot-crt`, so hybrid is not produced for release.

**Provenance**
Plain lookup `3887eb64`; hybrid packaging `d7dd0124` (added without a matching release.yml build).

**Suggested fix**
Require both archives from the supplied `$BIN_DIR` (fail closed if absent), stop scanning unrelated target roots, and build the hybrid staticlib explicitly in `release.yml` so the shipped `build --hybrid` path exists.

**Revisit conditions**
Re-check when `release.yml` or `package-release.sh` changes, or after the first clean release matrix run.

---

## G04 — OPEN

**Title:** fresh-machine-smoke.sh: relative DIST breaks after chdir; smoke aborts before install

**Summary**
The committed CI call passes `dist` as a relative path; the script `cd`s into a fresh scratch directory and then copies `dist/antipythony-…` relative to that empty directory, so the smoke stops before it runs the installer.

**Exact site (0df50997)**
`scripts/fresh-machine-smoke.sh:14` (`DIST="${2:?}"`), `:34` (`cd "$SCRATCH"`), `:45-46` (relative `cp`); called from `.github/workflows/release.yml:213` as `"$SMOKE_TARGET" dist`.

**Trigger**
Any fresh-machine smoke run with the committed relative-dist invocation.

**Evidence**
`DIST` is never canonicalized (only `REPO_ROOT` is resolved at line 15). After `cd "$SCRATCH"` (line 34), line 45's `cp "$DIST/antipythony-${TARGET}.tar.gz" …` resolves against the empty scratch dir and fails under `set -euo pipefail`.

**Provenance**
`679168f6` (Nov 19).

**Suggested fix**
Canonicalize `DIST` to an absolute path before any `cd`, and add a shell test that exercises the documented relative-argument invocation.

**Revisit conditions**
After the smoke script or its release.yml call site changes; container prerequisites were not executed here.

---

## G05 — OPEN

**Title:** install.sh never installs include/apx_python.h; installed build-ext cannot find its SDK

**Summary**
The release archive ships `include/apx_python.h`, but `install.sh` installs only binaries, stdlib, notices, and CRTs. `build-ext` on an installed, checkout-free layout therefore cannot locate the header it advertises.

**Exact site (0df50997)**
`scripts/install.sh:143-172` (install body; no include tree, no `APX_INCLUDE`); consumer `crates/ap-cli/src/build_ext.rs:93-124` (`include_dir()`); shipment `scripts/package-release.sh:78-87`.

**Trigger**
Install the release on a machine without the repo, then run `antipythony build-ext module.c`.

**Evidence**
`install.sh` copies `bin/*`, `vendored_stdlib`, `THIRD_PARTY_NOTICES`, and the two CRT archives only. `include_dir()` returns `APX_INCLUDE` if set, else walks the exe/cwd ancestors for `<r>/include/apx_python.h`. Under `$PREFIX/bin` no such ancestor exists, and install.sh never sets `APX_INCLUDE` — so the lookup errors.

**Provenance**
Header shipment `eed5301e` (Nov 22); installer not updated with the consuming half.

**Suggested fix**
Install the header to `$PREFIX/include/apx_python.h` (already supported by the ancestor walk) and set/export `APX_INCLUDE`; verify `build-ext` against an installed, checkout-free layout.

**Revisit conditions**
After install.sh or package-release.sh changes; an installed-SDK build was not executed here.

---

## G06 — OPEN

**Title:** antipythony host: option arms double-advance, dropping the next positional/module arg

**Summary**
In `cmd_host`, each option arm advances the cursor by two and then a shared tail advances by one more when the new token is positional. The next positional token (often the module path) is silently skipped.

**Exact site (0df50997)**
`crates/ap-cli/src/main.rs:806-812` (arms `--arg`/`--env`/`--argv0`/`--cap` at `:771-805`; shared tail at `:810-811`).

**Trigger**
`antipythony host --cap 10 app.wasm` → `wasm_path` is never set → usage error; `antipythony host app.wasm --arg one two` → argument `two` is dropped.

**Evidence**
`host --cap 10 app.wasm`: at `i=0` the `--cap` arm sets `i=2`; the tail sees `rest[2]="app.wasm"` (not an option) and sets `i=3`, so the module is never matched. `host app.wasm --arg one two`: after `--arg` consumes `one` (`i=3`), the tail skips `rest[3]="two"`. Static control-flow read of the inspected Rust; the binary was not run.

**Provenance**
`b6cc4625` (Nov 19).

**Suggested fix**
Advance once per arm (or `continue` after consuming an option pair) and pin option-before-module and mixed explicit/positional argument cases in a test.

**Revisit conditions**
After `cmd_host` changes; confirm against a live binary when a build is available.

---

## G09 — OPEN (coverage debt)

**Title:** t5 descfunc/heaptype/entries: silent pass when python3.14-config is missing (fail-open)

**Summary**
The three new T5 C-API differential suites honor `AP_REQUIRE_REFERENCE` for the interpreter, but a second, independently implemented headers helper returns `None` on any `python3.14-config` failure and the test returns success with no skip message. The extension behavior is never exercised, yet the run is green under CI strictness.

**Exact site (0df50997)**
`crates/ap-cli/tests/t5_descfunc_differential.rs:47-59,74-79`; `crates/ap-cli/tests/t5_heaptype_differential.rs:41-53,68-73`; `crates/ap-cli/tests/t5_entries_differential.rs:44-56,71-76`; shared `tests/common/mod.rs:101-109`.

**Trigger**
Python 3.14 exists but `python3.14-config` is absent or returns failure (common on a runner where only the interpreter is installed).

**Evidence**
`cpy_compile_args()` returns `None` whenever `inc.status.success() && ld.status.success()` is false; the caller does `let Some((includes, _ldflags)) = cpy_compile_args() else { return; };` with no `eprintln!` skip line. `reference_or_skip()` only guards the interpreter, so an `AP_REQUIRE_REFERENCE=1` run still passes with zero extension behavior executed. (Distinct from G08: this is the headers prerequisite, not binary resolution.)

**Provenance**
Introduction commits `aee02252`, `a56470f8`, `e7e8de40` (Nov 30 / Dec 1).

**Suggested fix**
Route both interpreter and header discovery through one fail-closed prerequisite helper (honoring `AP_REQUIRE_REFERENCE`), emit visible `SKIP:` lines locally, and surface helper stderr instead of treating every error as absent tooling.

**Revisit conditions**
After the three suites or tests/common change; related to #71 but separately actionable (different prerequisite).

---

## G10 — OPEN

**Title:** t5 heaptype/entries tests hardcode Darwin '-undefined dynamic_lookup'; breaks Linux CI

**Summary**
The CPython reference arms of the heaptype and entries suites append the Darwin-only unresolved-symbol linker form unconditionally. On a Linux runner the GNU linker does not accept the same semantics, so the reference compile can fail once G08/headers are resolved.

**Exact site (0df50997)**
`crates/ap-cli/tests/t5_heaptype_differential.rs:101-115` (flags at `:112-113`); `crates/ap-cli/tests/t5_entries_differential.rs:104-118` (flags at `:115-116`). Correct platform policy: `crates/ap-cli/src/build_ext.rs:188-190`.

**Trigger**
Run these suites on the Ubuntu CI runner with reference headers installed.

**Evidence**
Both reference builds do `.arg("-undefined").arg("dynamic_lookup")` with no `cfg!(target_os = "macos")` gate, unlike `build_ext.rs:188-190` which conditions exactly those flags on macOS. Linux `-shared` already leaves undefined symbols legal by default; the GNU linker does not need (and may reject) this form. Static platform mismatch — no Linux compiler was run here.

**Provenance**
`a56470f8`, `e7e8de40`.

**Suggested fix**
Use the same explicit platform policy as `build_ext`, and run a Linux reference compile in CI. Keep distinct from G08: fixing the path does not fix the compile flags. (Related family to #89 — another Darwin-ism surfacing on Linux CI — but a different file and failure mode; not a duplicate.)

**Revisit conditions**
After the suites adopt the shared platform policy, or on the first Linux reference compile.

---

## G11 — PARTIAL (coverage debt)

**Title:** t5_release_chain_smoke skips in CI and can pass without entering the C-extension chain

**Summary**
The release-chain pin normally skips on CI: CI builds `release/ap-run-probe` and `release/antipythony`, not the `release/ap-run-eval` the test requires, and its default path is relative and ignores the target redirect. Even when supplied explicitly, its Homebrew-only Torch search paths mean a Linux `ModuleNotFoundError` is caught and the probe still prints `PROBE-END`, passing without exercising the C-extension seam it claims to protect.

**Exact site (0df50997)**
`crates/ap-cli/tests/t5_release_chain_smoke.rs:52-57` (binary resolver), `:61-72` (torch probe: `/opt/homebrew/...` paths; broad `except` → `TORCH-STOP`+`PROBE-END`), `:81-92` (exit-by-code path asserts only PROBE-START/PROBE-END). CI: `.github/workflows/ci.yml:139-142` builds `ap-run-probe`, not `ap-run-eval`.

**Trigger**
Ordinary CI run of the rust job (`cargo test --workspace`).

**Status detail**
- Binary-resolution half (relative/stale probe ignoring the committed target dir) = same class as **#71**; not re-filed.
- Distinct, separately actionable half: (a) CI never builds the exact binary, so the pin always skips — a gate with no CI coverage; (b) the test can pass without Torch / without entering the chain.

**Evidence**
Resolver default is `target/release/ap-run-eval` or `{CARGO_TARGET_DIR}/release/ap-run-eval`; `cargo` does not export `CARGO_TARGET_DIR` (documented at `ci.yml:267-270`), so the fallback is used and the file is absent → `return`. The probe catches every Exception and still prints `PROBE-END`, which satisfies the exit-by-code assertions. Separately, the sibling `t5_descfunc_differential.rs:191-197` chain check only asserts absence of the old text and accepts any signal/crash.

**Provenance**
`aa3558c3` (Nov 30). The report's earlier "t5_release_chain_smoke 1/0" does not establish this path was exercised on CI.

**Suggested fix**
Build/provide the exact release binary in the lane, fail required prerequisites, and make the pin assert a validated terminal state (hermetic extension exercising the crash seam, or a validated Torch milestone) rather than merely successful handling of any import error. For `t5_descfunc_differential.rs:191-197`, require a terminal status/named stop rather than only missing text.

**Revisit conditions**
After the release lane builds the needed binary, or when the smoke stops skipping in CI.

---

## G12 — OPEN (software defect + coverage debt)

**Title:** pins --check matches any file in a case group; stderr/exit drift passes and it is unwired

**Summary**
The H10 "all channels" fix still compares one stored stdout digest against every file in a pin group, so a changed `.err`/`.rc` passes as long as the unchanged `.out` matches. `fix_case` records only the stdout hash, and no workflow runs `pins --check`, so the manifest is never enforced in CI anyway.

**Exact site (0df50997)**
`crates/xtask/src/pins.rs:687-698` (existential group match); `:939-943` (`primary_sha256: sha256_hex(&masked_out)`); `tests/PIN_HOSTS.toml:85-90` (`f33_bytes_adjacent_error`, host hash = empty-string SHA-256).

**Trigger**
Change `f33_bytes_adjacent_error.err` or `.rc` while leaving the empty `.out` unchanged, then check the manifest.

**Evidence**
For each applicable host hash the loop sets `matched_here = true` if ANY pin file's sha256 equals the stored hash (`:694-698`). `f33`'s `.out` is empty and its stored hash `e3b0c442…b855` is the empty-string digest, so it always matches regardless of `.err`/`.rc`. `fix_case` returns only the stdout digest. Workflow search under `.github/` finds no `pins --check` invocation.

**Provenance**
Pin scheme `6c9bee56`; attempted H10 fix `dcc53ba9`; `11fa0e14` updates a test diagnostic, not channel binding.

**Suggested fix**
Record named per-channel digests (or one digest over the complete stdout/stderr/rc triple) and compare per channel; mutation-test each channel independently. Wire `pins --check` into a workflow (enforcement wiring is separate coverage debt).

**Revisit conditions**
After pins.rs or the pin scheme changes, and when `pins --check` is added to CI.

---

## G13 — OPEN

**Title:** ap-conform wasm/native build subprocess has no timeout; hanging builder ignores --timeout

**Summary**
The new wasm path builds each case with an unbounded `b.output()`; the older native `--impl-binary` twin has the same defect. A hanging builder (compiler bug, linker stall, or a hanging user `--impl-wasm-builder`) cannot be bounded by `--timeout`, and no verdict is emitted.

**Exact site (0df50997)**
`crates/ap-conform/src/main.rs:232` (wasm build `b.output()`), `:257-260` (`Err(_) => (None, true)` drops builder diagnostics), `:307` (native twin `cmd.output()`).

**Trigger**
Builder process hangs while a corpus case is being built.

**Evidence**
Runtime legs use `ap_conform::run_with_timeout` (`:221`, `:237`), but the build step is a bare `.output()` with no timeout, memory fence, or cancellation. The failed-builder diagnostics captured at `:244-251` are discarded when converted to `(None, true)` at `:259`. The native branch's build at `:307` is likewise unbounded.

**Provenance**
New wasm path `b63d2cd2` (Nov 22); the native twin predates the window.

**Suggested fix**
Use a bounded subprocess runner for build AND run, retain failed-builder diagnostics in `CaseResult`, and clean up the temp directory on early returns.

**Revisit conditions**
After ap-conform's build path changes; a hanging builder was not reproduced here.

---

## G14 — OPEN (software defect in a gate script)

**Title:** cli_corpus_gate.py reports 0 passed / 0 failed as green on an empty or incomplete dump

**Summary**
The CLI corpus gate enumerates the dumped `.wasm` artifacts rather than the source-case inventory, so an empty or incomplete dump yields "0 passed, 0 failed" and exit 0, and missing cases vanish from the total. Unknown-prefix probes increment `passed` regardless of return code, and new INT/FLT families have no prefix mapping.

**Exact site (0df50997)**
`scripts/cli_corpus_gate.py:50` (artifact enumeration), `:71-75` (unknown-prefix probe `passed += 1`), `:90-93` (exit on `failed` only).

**Trigger**
`logs/wasm-corpus` exists but contains no `.wasm` files, or one expected module was never emitted/deleted.

**Evidence**
The loop is `for wasm in sorted(wasm_dir.glob("*.wasm"))`; with zero files, `passed=failed=0` and `return 1 if failed else 0` returns 0. `fam is None` prints a probe line and does `passed += 1` unconditionally (`proc.returncode` ignored). Prefix mapping at `:53-64` covers only CF/CLW/EXW/GE/MA.

**Provenance**
`697f25d5` (Nov 17).

**Suggested fix**
Derive expected case IDs from a versioned manifest/source inventory, require exact artifact-set equality and a non-empty input, and separate report-only probes from passed conformance cases. (Unrelated to #80, which is a wasm_build_gate test-lane flake.)

**Revisit conditions**
After the gate script or the corpus dump layout changes.

---

## G15 — OPEN

**Title:** ap-cli tests/common fenced_output fills pipes before draining; verbose probes killed as hangs

**Summary**
`fenced_output` pipes stdout/stderr, then polls `try_wait()` without reading until after the child exits. A child producing more than the pipe capacity blocks on write and never exits, so a healthy verbose probe reaches the deadline and is killed as a "hang". The new build-ext/T5 suites reuse this helper.

**Exact site (0df50997)**
`crates/ap-cli/tests/common/mod.rs:254-258` (piped spawn), `:281-327` (poll loop, then `wait_with_output()` at `:327`).

**Trigger**
Any fenced child whose combined stdout/stderr exceeds the pipe capacity (~64 KB) before it exits.

**Evidence**
Stdout/stderr are set to `Stdio::piped()` (`:256-257`); the loop only calls `child.try_wait()` and sleeps (`:282-320`); the buffers are drained by `child.wait_with_output()` only after the loop observes exit (`:327`). A child blocked on a full pipe is never observed to exit and hits the `AP_PROBE_TIMEOUT_SECS` (default 240s) deadline.

**Provenance**
Source `0676439` (Nov 6); the diagnostic-env sanitation change did not introduce it. (Distinct from #91: this is pipe draining, not shared-target-dir SIGBUS.)

**Suggested fix**
Drain stdout/stderr concurrently with bounded reader threads while monitoring exit, rather than waiting for exit before reading.

**Revisit conditions**
After `fenced_output` changes; a large-output child was not launched here.

---

## G16 — OPEN

**Title:** ap-conform run_with_timeout: descendants holding pipes hang the join (no deadline)

**Summary**
`run_with_timeout` kills only the direct child at timeout; pipe-drain threads `join()` with no deadline, so a live descendant that inherits stdout/stderr keeps the pipe write-end open and blocks the join indefinitely. A normally exiting parent with a live descendant also hangs the joins.

**Exact site (0df50997)**
`crates/ap-conform/src/lib.rs:160-169` (spawn, piped stdout/stderr), `:185-208` (poll loop; `child.kill()` at `:191`; `stdout_thread.join()`/`stderr_thread.join()` at `:194-195`; normal-exit joins at `:207-208`).

**Trigger**
A corpus case forks a live child that inherits stdout/stderr; the harness kills only the direct child at timeout.

**Evidence**
The drain threads run `read_to_end` to EOF (`:174-183`); killing the direct child does not close a descendant's inherited write-end, so EOF never arrives and the `join()` calls at `:194-195` / `:207-208` block without a deadline. There is no process group or descendant cleanup.

**Provenance**
`0f18715d0` (Oct 16); the new wasm seam (`main.rs`) uses this unchanged runner.

**Suggested fix**
Run each case in its own process group / job object and terminate the whole group on timeout, with bounded draining/join that preserves signal-vs-timeout distinctions.

**Revisit conditions**
After the runner is modified to own process groups; no child processes were created to reproduce it here.

---

## Not drafted

- **G01, G03, G07** — recorded as ALREADY FIXED (commit `776d47f8`); independently confirmed at `0df50997` (`release.yml:48`; `tests/t09_binary/conftest.py:9-14`; `main.rs:620-625`).
- **G08** — DUPLICATE of open issue **#71** (relative-resolved probe binaries); the three T5 suites are a concrete instance.
