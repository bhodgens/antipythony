# Verification/build/packaging bughunt — 2026-12-01

**Verdict: release packaging has multiple deterministic blockers; several new regression gates either execute the wrong binary, silently pass without exercising their subject, or cannot enforce their claimed contract. The prior “bulk coverage” claim is not supported by the scopes of the reports it cites.**

## Scope and evidence limits

- Read-only source tree: `/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/gates`.
- Audit and final verification HEAD: `fc9ca57104c2b06e5b30889f2b06a983a999b37e`; base `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2`.
- Programmatic `git diff --name-only` count: 1,290 net changed files globally; 691 match this lane's paths (`crates/ap-cli`, `crates/ap-conform`, `crates/xtask`, `xtask`, workflows, scripts, tests, plus build.rs). This includes fixture/golden files; it is NOT a reviewed-file count.
- Inspected 39 source/config/script files, some only at targeted sections, and seven prior reports (inventory below). No exhaustive coverage claim.
- No cargo, compilation, tests, or project/reference interpreter processes were run, per task constraint. Findings are static control-flow/dataflow evidence, not runtime reproduction claims. Lightweight in-memory models and one shell-only semantics check are explicitly identified below.
- Initial and final `git status --porcelain` were empty. Only this report was written, outside the source worktree. No secrets or target artifacts inspected.

## New/recent software and verification bugs (severity-ranked)

### G01 — HIGH: release workflow packages from a directory Cargo does not build into

**Sites:** `.github/workflows/release.yml:117-118,130-132`; `.cargo/config.toml:1-2`; `scripts/package-release.sh:28-30`.

**Trigger:** any clean release matrix run with the committed configuration. Cargo writes target-specific builds to `target-0304c/<triple>/release`, but packaging is passed `target/<triple>/release`. Its mandatory binary check exits before producing an archive. No workflow `CARGO_TARGET_DIR` override reconciles the paths.

**Provenance:** workflow introduced `3887eb64` (Nov 19), after target-dir redirect `b06430f4` (Nov 17, before the audit base). Thus broken on introduction, not a later external-environment problem.

**Suggested fix:** set one explicit target root for build and package steps, or resolve Cargo metadata once and pass its target_directory. Pin the exact workflow argument against the build location.

### G02 — HIGH: CRT packaging searches unrelated native artifacts and aborts before its advertised fallback

**Sites:** `scripts/package-release.sh:50-59,67-75`; `.github/workflows/release.yml:117-118`.

**Trigger:** repair G01, then package a clean cross-target release. Plain CRT candidates are `target*/release/libap_aot_crt.a` and `target/release/libap_aot_crt.a`, never `$BIN_DIR/libap_aot_crt.a` (the target-specific archive just built). With no native-profile archive the `ls` command substitution fails under `set -euo pipefail`, aborting the array assignment rather than reaching the WARNING branch. With a stale native archive present it can instead ship the wrong architecture/build. Hybrid CRT is never built by release.yml; its optional packaging therefore also cannot provide the advertised installed hybrid feature.

**Evidence:** shell-only check `set -euo pipefail; CRT_CANDIDATES=("$(false | true)" "fallback")` exited 1 without reaching the next statement, confirming the assignment failure semantics. No packaging/build was executed.

**Provenance:** plain lookup `3887eb64`; hybrid packaging `d7dd0124` (Nov 22) added without the matching workflow build.

**Suggested fix:** require both archives from the supplied target-specific BIN_DIR; build both CRT packages explicitly. Do not scan unrelated target roots or silently accept absent required artifacts.

### G03 — HIGH: cleanup fixture deletes another live T-09 run's directories

**Sites:** `tests/t09_binary/conftest.py:21-33`; `tests/t09_binary/test_t09_binary.py:186-207,507,540-541`.

**Trigger:** two pytest invocations overlap (including isolated worktrees sharing TMPDIR). Session startup AND teardown recursively delete every `t09_build_*`, `t09_repro_*`, `t09_cwd1_*`, and `t09_cwd2_*` directory. There is no ownership, age, PID-liveness, or lock check. A second invocation can erase the first invocation's live compiled executables/cwd while its tests are running. The comment “project-unique ... safe” confuses project namespace with invocation ownership.

**Provenance:** introduced `1d763785` (Nov 27). The test module already tracks its own directories for atexit cleanup; the global sweep adds the destructive race.

**Suggested fix:** delete only invocation-owned paths. For stale cleanup, record owner PID/start identity and acquire an exclusive per-directory ownership lock before deletion; never infer staleness from the prefix alone.

### G04 — MEDIUM: fresh-machine smoke loses its relative artifact directory after chdir

**Sites:** `scripts/fresh-machine-smoke.sh:14,34,45-46`; `.github/workflows/release.yml:208`.

**Trigger:** the committed call `scripts/fresh-machine-smoke.sh "$SMOKE_TARGET" dist`. DIST remains `dist`; the script changes into a newly created scratch directory and then copies `dist/antipythony-...` relative to that empty directory. The smoke stops before running the installer.

**Provenance:** introduced `679168f6` (Nov 19).

**Suggested fix:** canonicalize DIST before changing directory, and exercise the documented relative-argument invocation in a shell test. Further container tooling prerequisites were not executed/verified.

### G05 — MEDIUM: installer discards the shipped build-ext header

**Sites:** `scripts/package-release.sh:78-84`; `scripts/install.sh:143-172`; `crates/ap-cli/src/build_ext.rs:93-124`.

**Trigger:** install the release on a machine without a checkout, then `antipythony build-ext module.c`. The archive contains `include/apx_python.h`, but install.sh copies only binaries, stdlib, notices, and CRTs. It never installs the include tree or sets APX_INCLUDE. The binary's ancestor-based header discovery therefore cannot find its own advertised SDK.

**Provenance:** header shipment added `eed5301e` (Nov 22); installer was not updated with its consuming half.

**Suggested fix:** install the header to `$PREFIX/include/apx_python.h` (which the ancestor lookup already supports) and verify build-ext against an installed, checkout-free layout.

### G06 — MEDIUM: host option parsing skips the next positional argument

**Sites:** `crates/ap-cli/src/main.rs:767-810`.

**Trigger:** `antipythony host --cap 10 app.wasm` or `antipythony host app.wasm --arg one two`. Option arms increment `i` by two, then the shared tail inspects the NEW token and increments again if it is positional. The first call loses its module path and returns usage; the second silently loses argument `two`.

**Evidence:** in-memory transcription of the cursor rules produced `(path=None,args=[])` for the first example and `(path='app.wasm',args=['one'])` for the second. This is a model of the inspected Rust, not a run of the binary.

**Provenance:** introduced `b6cc4625` (Nov 19).

**Suggested fix:** advance once per arm, or continue after option consumption. Pin options before the module and mixed explicit/positional arguments.

### G07 — MEDIUM: mutually-exclusive build flags have an unreachable guard

**Sites:** `crates/ap-cli/src/main.rs:620-641`.

**Trigger:** `antipythony build --wasm --hybrid app.py -o app`. The wasm branch succeeds and returns at line 632; only afterward does the hybrid branch test `if wasm`. Therefore the advertised incompatibility never fires and the command emits wasm instead of rejecting ambiguous artifact selection.

**Provenance:** hybrid addition `453a69a9` (Nov 19) placed the guard after the existing wasm return.

**Suggested fix:** reject incompatible flags before either artifact branch and assert rejection without any output artifact.

### G08 — MEDIUM: three new C-API differential suites ignore the committed target directory

**Sites:** `crates/ap-cli/tests/t5_descfunc_differential.rs:24-31`; `t5_heaptype_differential.rs:18-25`; `t5_entries_differential.rs:21-28`; `.github/workflows/ci.yml:141-153`; `.cargo/config.toml:2`.

**Trigger:** normal workspace CI/developer run without CARGO_TARGET_DIR. All three resolve `../../target/release/antipythony`; CI builds the release binary into `target-0304c/release`. If Python headers are available, the tests fail at spawn; if an old binary happens to exist under target, they test stale code instead. The child-only `.env("CARGO_TARGET_DIR", root.join("target"))` does not fix the already chosen executable.

**Provenance:** `aee02252` and `a56470f8` (Nov 30), `e7e8de40` (Dec 1); all in the requested revision interval.

**Suggested fix:** reuse a single profile-aware resolver based on the test executable/configured target directory; require an explicitly prebuilt release artifact and its provenance.

### G09 — MEDIUM: new C differential gates silently pass when the headers helper fails, despite CI strictness

**Sites:** `t5_descfunc_differential.rs:47-59,74-79`; `t5_heaptype_differential.rs:41-53,68-73`; `t5_entries_differential.rs:44-56,71-76`; `tests/common/mod.rs:101-109` (all under `crates/ap-cli`).

**Trigger:** Python 3.14 exists, but python3.14-config is missing or returns failure. `reference_or_skip()` honors AP_REQUIRE_REFERENCE, but the next independently implemented Option helper returns None and the test returns success with no skip message. None of the extension behavior runs. This is particularly misleading when reporting these tests as passed regression pins.

**Provenance:** same three introduction commits as G08.

**Suggested fix:** shared fail-closed prerequisite discovery for both interpreter and headers under CI; visible local skips; surface failed helper output rather than treating every error as absent tooling.

### G10 — MEDIUM: heaptype/entries reference compilation unconditionally uses Darwin linker flags

**Sites:** `crates/ap-cli/tests/t5_heaptype_differential.rs:101-114`; `t5_entries_differential.rs:104-117`.

**Trigger:** run these tests on the Ubuntu Rust CI job after resolving G08 and installing reference headers. Both append `-undefined dynamic_lookup` unconditionally. This is the Darwin unresolved-symbol form, not a Linux shared-object requirement; GNU compiler/linker handling is not equivalent and can fail the reference build. The production build-ext code correctly conditions these exact flags on macOS at `src/build_ext.rs:188-190`.

**Provenance:** `a56470f8`, `e7e8de40`. Static platform mismatch; no Linux compiler was run under the audit constraint.

**Suggested fix:** use the same explicit platform policy as build_ext and run a Linux reference compile in CI. Keep this distinct from G08: fixing the path does not fix compilation.

### G11 — MEDIUM: “release-chain CI pin” normally skips, and its fallback scenario can pass without Torch

**Sites:** `crates/ap-cli/tests/t5_release_chain_smoke.rs:23-42`; `.github/workflows/ci.yml:139-153`.

**Trigger:** ordinary CI. The test wants release/ap-run-eval, but CI explicitly builds release/ap-run-probe and release/antipythony, not release/ap-run-eval. Its default `target/release/ap-run-eval` is also relative to the package cwd and ignores the target redirect. Missing file simply returns success. Even if supplied explicitly, its Homebrew-only Torch search paths mean a Linux ModuleNotFoundError is caught and PROBE-END prints, passing without entering the C-extension chain whose release crash it claims to prevent.

**Provenance:** `aa3558c3` (Nov 30). The existing report's “t5_release_chain_smoke 1/0” does not establish this path was exercised on CI.

**Suggested fix:** build/provide the exact release binary, fail required prerequisites, and use a hermetic extension exercising the crash seam or assert a validated Torch milestone—not just successful handling of any import error. The sibling `t5_descfunc_differential.rs:191-197` chain check also accepts any signal/crash with stdout lacking the old error text; require terminal state/status there.

### G12 — MEDIUM: H10 “all channels” fix still lets stderr/exit pin corruption pass

**Sites:** `crates/xtask/src/pins.rs:680-725,939-943`; `tests/PIN_HOSTS.toml:85-90`.

**Trigger:** change f33_bytes_adjacent_error.err or .rc while leaving its empty .out unchanged, then check the manifest on its applicable host. The stored host hash is the stdout hash; the checker asks whether ANY file in the group matches that hash. An unchanged stdout satisfies it regardless of changed stderr/exit. This is not per-channel hashing; it merely searches more files for the same one-channel digest. fix_case still returns only primary_sha256 of stdout.

**Evidence:** in-memory check using actual committed pin bytes and manifest hash returned True both before and after replacing `.err` with `CORRUPTED STDERR` and `.rc` with `99\n`. No pin files were modified. This models the exact existential comparison, not an xtask run.

**Provenance:** original pin scheme `6c9bee56` (Nov 25), attempted H10 fix `dcc53ba9` (Nov 27). Later `11fa0e14` updates a test's expected diagnostic, not channel binding.

**Suggested fix:** record named per-channel digests or one unambiguous digest over the complete triple, and mutation-test each channel independently. Workflow search also finds no `pins --check` execution: enforcement wiring remains separate coverage debt.

### G13 — MEDIUM: new wasm conformance build subprocess bypasses the timeout contract

**Sites:** `crates/ap-conform/src/main.rs:221-242` (new wasm arm), `:302-307` (older native twin).

**Trigger:** builder hangs (compiler bug, linker stall, or a hanging user-provided --impl-wasm-builder). The runtime legs use run_with_timeout, but `b.output()` has no timeout, memory fence, or cancellation. `--timeout` cannot bound the case and no verdict is emitted. Native --impl-binary has the same older defect.

**Provenance:** new wasm path `b63d2cd2` (Nov 22); the native twin predates the window.

**Suggested fix:** use a bounded subprocess runner for build AND run, retain failed-builder diagnostics in CaseResult (currently discarded by `Err(_)` at 259), and clean up the temp directory on early returns.

### G14 — MEDIUM: CLI corpus gate accepts an empty/incomplete dump as green

**Sites:** `scripts/cli_corpus_gate.py:43-50,71-75,90-93`.

**Trigger:** logs/wasm-corpus exists but contains no .wasm files, or one expected module was never emitted/deleted. The script enumerates existing output artifacts, never the source-case inventory; zero files yields “0 passed, 0 failed” and exit 0, and missing cases vanish from the total. Unknown-prefix probes increment passed regardless of return code. Newly added INT/FLT families also have no prefix mapping and are treated as unverified probes if dumped there.

**Provenance:** `697f25d5` (Nov 17, reachable after this audit's base); the static script still has this shape.

**Suggested fix:** derive expected case IDs from a versioned manifest/source inventory, require exact artifact set equality/nonempty input, and separate report-only probes from passed conformance cases.

## Older defects confirmed at newly used boundaries (not attributed as new regressions)

### G15 — MEDIUM: fenced_output fills pipes before draining them

**Sites:** `crates/ap-cli/tests/common/mod.rs:254-258,281-327`.

A child producing more than pipe capacity blocks on stdout/stderr while the parent only polls try_wait. The parent does not read until wait_with_output AFTER observed exit, so a healthy verbose probe reaches the 240-second fence and is killed as a “hang”. The new build-ext/T5 suites reuse this helper. Source provenance is `067643961` (Nov 6), not this window; the diagnostic-env sanitation change did not introduce it. Fix with concurrent bounded pipe drains while monitoring. No large-output subprocess was launched here.

### G16 — MEDIUM: ap-conform's timeout can hang on descendants holding pipe handles

**Sites:** `crates/ap-conform/src/lib.rs:160-169,185-208`.

A corpus case forks a live child inheriting stdout/stderr. Killing only the direct child at timeout does not close descendant pipe writers; joins at 194-195 wait without deadline. A normally exiting parent with a live descendant also hangs joins at 207-208. The harness has no process group or descendant cleanup. Provenance `0f18715d0` (Oct 16); the new wasm seam uses this unchanged runner. Fix dedicated process groups/job ownership plus group termination and bounded draining/join, preserving signal/timeout distinctions. No child processes were created to reproduce it under the task's workload prohibition.

## Prior coverage claim: actual report scopes, not summaries

`prior-reports/2026-12-01-bughunt-week.md:3-8` says the bulk of Nov 24–30 was covered by three reports and limits itself to the tail. That is not a defensible broad line-audit claim:

| Cited report | Actual inspected/repaired scope it records | What it does not establish |
|---|---|---|
| 2026-11-29-bughunt-opens-closeout.md | Fifteen plan leaves addressing named prior runtime/wasm/C-API findings (lines 6-25), targeted merged gates (55-67), follow-up issues and wave 3 (145-198) | No comprehensive build/packaging/workflow review or changed-file coverage ledger. A leaf-status total and regression suite are not source audit coverage. |
| 2026-11-29-bughunt-fixall.md | Eleven remaining old bughunt issues dispatched to four fixers (3-5), enumerated fixes (9-29), later named C-API/wasm residuals | Fix verification of selected findings, not bulk new-change review. Overlaps the opens-closeout topics (A2/A11/B2/F1/C1/I5/G1/G7/G9/D9/D10/E1); counts cannot be added as disjoint coverage. |
| 2026-11-30-workspace-red-fixes.md | Four workspace-red issues #76–79 (6-57), a deletion audit of one wipe commit (59-76), named differential/full-workspace gates (81-99) | Explicitly does not chase #80 (78-79). Full workspace-green is test execution, not review of every changed file; missing-file restoration is not a broad packaging audit. |

The earlier Nov 26 report/addendum is broader and genuinely includes H gates, J corpus, K build-forensics scopes. But its own evidence qualifications matter: addendum lines 39-55 distinguish source/history-only and partial checks; H/J findings at 234-248 and 286-302 name particular sites, not all build surfaces. Nov 27 reverify lines 103-122 checks named old findings, not intervening changes comprehensively. The current bughunt-week itself admits message/stat-only review of a large C-API restore band and unaudited files (152-159).

**Coverage conclusion:** do not discard Nov 24–30 from the new audit solely on that prose. These reports establish coverage of enumerated findings and tests at their stated revisions, not coverage of the full revision interval. This report does not attempt to compute an invented percentage from commit-message review.

## Coverage debt / incomplete prior fixes (separate from product defects)

- H2 improved: ci.yml:151-153 now sets AP_FUZZ_STRICT=1; do not repeat the old “PR strict never set” claim. Nightly strict remains explicitly informational by policy, but its AP_FUZZ_EVAL_BIN at nightly-fuzz.yml:86,113 still points to target/release despite the target-0304c build. This is an older workflow/config integration defect, not a new nightly edit (workflow last changed `e899c9e0`, Oct 20).
- H4 coverage grew: scripts/unsafe_report.sh:85-94,152-159 now counts unsafe impl/trait and test blocks. Its clippy branch still treats any nonzero clippy exit with zero matching warnings as a green count at 75-79; no clippy run was performed. Informational workflow posture is explicit; do not describe it as a blocking guarantee.
- H5 bare python3/python fallback now version-checks (`crates/xtask/src/stdlib_provenance.rs:638-645`); do not repeat the old unqualified fallback finding. The explicitly named python3.14 remains trusted by name.
- H8 partial fix: cli-docs --check now rejects missing files at `cli_docs.rs:160-174`, but capture_help still returns None on an existing binary's failing --help at 78-81. If a NOT BUILT placeholder was committed from that failure, equality can still pass. No current committed placeholder was established; classify as remaining failure-mode coverage, not observed CI failure.
- H10 remains incomplete (G12) and unwired: workflow search finds no pins --check command.
- BL-2 “native executable” fix remains format-only: `wasm_build_gate.rs:47-52` and `hybrid_gate.rs:51-56` accept either ELF or Mach-O on every host and inspect no architecture. Therefore they do not catch the precise Linux-on-macOS artifact mix that motivated BL-2. These guards improve corrupt-file diagnostics, not platform identity.
- New `crates/ap-cli/build.rs:19` selects linker flavor using cfg!(target_os), which describes the build-script HOST, not CARGO_CFG_TARGET_OS. Native Linux/macOS and same-OS cross-arch release cases work; cross-OS builds select the wrong flavor. No cross-OS toolchain run was attempted; this is a platform-support debt outside the listed release matrix.
- `scripts/triple_diff_report.py:142-148,167-179,204-207` records live-reference mismatch as metadata only, excludes NO-PINS cases from lowered/verdict counts, and hardcodes old inventory totals. Treat historical generated green reports as scoped artifacts, not an enforced current full-corpus invariant.
- Release artifacts attach to the GitHub release in the build job before the dependent fresh-machine-smoke job passes (`release.yml:144-151,159-161`). No successful smoke is a prerequisite for publication. Correct the ordering before relying on “release smoke gated” language.
- Source-shared helper freshness: `tests/common/probe_bin.rs:109-123` prefers any existing release probe over the Cargo-fresh debug one without checking revision. This is a deliberate performance tradeoff, but a bare debug cargo test is not proof the fence exercised current source.
- No pytest corpus survey, Rust gate execution, remote CI execution, runtime timeout reproduction, cross-OS compile, installed SDK build, or remaining build-script dependency audit was done. Large fixture trees and most Python harnesses remain unreviewed in this bounded pass.

## Actual files inspected

“Targeted” means only named sections/diff/search hits were inspected; it is not a full-file correctness review. Paths relative to the pinned worktree:

**Full or substantial source reads (28):**
- `.cargo/config.toml`
- `.github/workflows/ci.yml`
- `.github/workflows/geiger.yml`
- `.github/workflows/release.yml`
- `crates/ap-ce/build.rs`
- `crates/ap-cli/build.rs`
- `crates/ap-cli/src/build.rs`
- `crates/ap-cli/src/build_ext.rs`
- `crates/ap-cli/tests/build_ext_gate.rs`
- `crates/ap-cli/tests/common/mod.rs`
- `crates/ap-cli/tests/common/probe_bin.rs`
- `crates/ap-cli/tests/t5_descfunc_differential.rs`
- `crates/ap-cli/tests/t5_entries_differential.rs`
- `crates/ap-cli/tests/t5_heaptype_differential.rs`
- `crates/ap-cli/tests/t5_release_chain_smoke.rs`
- `crates/ap-codegen-native/src/link.rs`
- `crates/ap-conform/src/lib.rs`
- `crates/ap-conform/src/main.rs` (new seam/diff plus run/output portions)
- `scripts/cli_corpus_gate.py`
- `scripts/fresh-machine-smoke.sh`
- `scripts/install.sh`
- `scripts/package-release.sh`
- `scripts/triple_diff_report.py`
- `scripts/unsafe_report.sh`
- `tests/PIN_HOSTS.toml`
- `tests/t09_binary/conftest.py`
- `tests/tools/_target_dir.py`
- `xtask/gen_embedded_stdlib.py`

**Targeted sections/diffs (11):**
- `.github/workflows/nightly-fuzz.yml`: build/run/env lanes, lines 65-134.
- `crates/ap-cli/src/main.rs`: revision diff; build flag and host parsers.
- `crates/ap-cli/tests/hybrid_gate.rs`: lines 18-122 and spawn/reference search hits.
- `crates/ap-cli/tests/wasm_build_gate.rs`: lines 18-77 and spawn/skip search hits.
- `crates/ap-codegen-native/src/aot.rs`: target model 1-100, linker 235-355.
- `crates/ap-run/tests/re_fuzz.rs`: binary resolver 163-182.
- `crates/xtask/src/cli_docs.rs`: resolver/capture/check 40-190.
- `crates/xtask/src/pins.rs`: check 629-793, reference/fix/CLI 800-1050.
- `crates/xtask/src/stdlib_provenance.rs`: upstream discovery 560-674.
- `tests/t04_fastapi_reach/test_t4_reach_regress.py`: binary/reference discovery 15-79.
- `tests/t09_binary/test_t09_binary.py`: tracked directory allocation/cleanup and consuming sites.

**Prior reports inspected (7), under sibling `prior-reports/`:**
- `2026-12-01-bughunt-week.md` — full.
- `2026-11-29-bughunt-opens-closeout.md` — full.
- `2026-11-29-bughunt-fixall.md` — full.
- `2026-11-30-workspace-red-fixes.md` — full.
- `2026-11-26-bughunt-report.md` — baseline/scope/disclosure portions and heading/site scan.
- `2026-11-26-bughunt-addendum.md` — scope/evidence qualifications and H/J tables.
- `2026-11-27-bughunt-reverify.md` — scope and gate recheck/disclosure sections.

## Recommended ordering

Repair release producer/consumer paths and destructive T-09 cleanup first (G01–G05). Then repair CLI parsing (G06–G07), make required C/release gates actually execute with correct prerequisites/platform flags (G08–G11), and replace existential pin hashing with per-channel integrity (G12). Add bounded build/run ownership and pipe handling (G13/G15/G16). Only after these are exercised on clean Linux and macOS lanes should broad “workspace/release gate green” claims be renewed.
