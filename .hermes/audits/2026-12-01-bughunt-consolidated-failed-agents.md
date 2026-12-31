# Two-week bughunt: findings recovered from the failed agents (2026-12-01)

Six read-only agents were dispatched for the two-week audit. Five died mid-run
on provider billing (HTTP 402). One completed. This file collects everything the
six produced so no finding is lost. It also records which scopes produced
nothing and must be re-run.

Nothing here was fixed. Nothing here is committed.

## Which agents ran, and what survived

| Batch | Agent | Scope | Outcome |
|---|---|---|---|
| deleg_665952c1 | runtime | interpreter/frames/classes/iterators/generators | FAILED. No report. Died mid-investigation. |
| deleg_665952c1 | stdlib | builtins/methods/importer/codecs | COMPLETED. 8 findings. |
| deleg_665952c1 | objects | ap-obj / ap-gc / ap-sched | FAILED. No report. Died mid-investigation. |
| deleg_c724f2fa | ce | C-extension bridge | FAILED, but report complete. 11 findings. |
| deleg_c724f2fa | codegen | native/wasm/bytecode/ir/parse | FAILED. No report. Died mid-investigation. |
| deleg_c724f2fa | gates | cli/xtask/ci/build/tests | FAILED, but report complete. 16 findings. |

Failure cause for all five: `HTTP 402 Insufficient credits` for the child model
`openai/gpt-6-astra-pro` (OpenRouter). Billing limit, not a task error.

Recovered reports, copied beside this file:

- `2026-12-01-failed-agent-ce-report.md` — C-extension bridge (11 findings).
- `2026-12-01-failed-agent-gates-report.md` — verification/build/packaging (16 findings).
- `2026-12-01-stdlib-agent-report.md` — stdlib (8 findings; agent completed).

Source copies also remain at
`/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/*.md`.

## Revision under audit

- End revision: `fc9ca57104c2b06e5b30889f2b06a983a999b37e`.
- Base revision: `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2`.
- Window start: 2026-11-17 11:21:18 -0700.

## Part A — C-extension bridge findings (ce agent, report complete)

Source-confirmed contract violations. No live probe, build, or execution was run
by the agent. Severity is the agent's.

- CE-01 HIGH: string mint writes a Rust `CeObject` at an unaligned address.
  `exports_pyfunc.rs:414-450` (offset `40 + len + 1`), `state.rs:179-197`.
- CE-02 HIGH: exported `PyType_FromSpec` expects a nonexistent second argument.
  `exports_alias.rs:406`. PARENT-VERIFIED.
- CE-03 HIGH: exported `PyTuple_Pack` discards all variadic arguments.
  `c/apx_shim.c:324-340`. PARENT-VERIFIED.
- CE-04 HIGH: `tp_new` seeded with the allocator's signature pun.
  `exports_typelayout.rs:388-393`. PARENT-VERIFIED.
- CE-05 HIGH: both native allocator paths violate the requested instance size.
  `exports_pyfunc.rs:1063-1085`, `exports_pydantic.rs:576-652`.
- CE-06 HIGH: `GenericAlloc` borrows native type memory before its block guard.
  `exports_pydantic.rs:580-598`.
- CE-07 HIGH: minted `PyCMethod` loses `m_self` and conflates equal-named
  functions. `exports_pydantic.rs:1405-1426`, `ce_bridge.rs:662-714`.
- CE-08 HIGH: multiphase init calls `Py_mod_exec` with no module state.
  `exports_dlopen.rs:238-291`.
- CE-09 MED: layout-string round trips truncate at an embedded NUL.
- CE-10 MED: every non-ASCII string advertises an ASCII canonical form.
- CE-11 MED: binary loader bypasses the checked PyInit boundary and leaves
  failed modules registered. `exports_dlopen.rs:273-289,350-385`.

## Part B — verification / build / packaging findings (gates agent, report complete)

Source-confirmed control-flow/data-flow evidence. No cargo, build, or
interpreter was run. G01/G02 affect release artifacts only. Severity is the
agent's.

- G01 HIGH: release workflow packages from a directory Cargo does not build into.
  `release.yml:130-132` vs `.cargo/config.toml:2`. PARENT-VERIFIED.
- G02 HIGH: CRT packaging searches unrelated artifacts and aborts before its
  warning fallback under `set -euo pipefail`. `scripts/package-release.sh:50-60`.
- G03 HIGH: T-09 cleanup fixture deletes another live run's temp dirs.
  `tests/t09_binary/conftest.py:21-33`. PARENT-VERIFIED.
- G04 MED: fresh-machine smoke loses its relative `dist` dir after chdir.
- G05 MED: installer discards the shipped build-ext header.
- G06 MED: `host` option parsing skips the next positional argument.
- G07 MED: mutually-exclusive `--wasm`/`--hybrid` guard is unreachable.
  `crates/ap-cli/src/main.rs:621-641`. PARENT-VERIFIED.
- G08 MED: three new C-API differential suites resolve `target/release` and
  ignore the configured target dir.
- G09 MED: the same suites return success (no skip message) when the headers
  helper fails, despite CI strictness.
- G10 MED: heaptype/entries reference builds use Darwin linker flags
  unconditionally (breaks the Linux CI job).
- G11 MED: the "release-chain CI pin" normally skips and its fallback can pass
  without Torch.
- G12 MED: the H10 pin fix still lets stderr/exit corruption pass.
- G13 MED: the new wasm conformance build subprocess bypasses the timeout.
  `ap-conform/src/main.rs:221-242`.
- G14 MED: the CLI corpus gate accepts an empty or incomplete dump as green.
  `scripts/cli_corpus_gate.py:43-93`.
- G15 MED (pre-existing): `fenced_output` fills pipes before draining them.
- G16 MED (pre-existing): `ap-conform` timeout can hang on descendants.

## Part C — stdlib findings (stdlib agent, COMPLETED)

Source-supported findings. The agent ran reference-only CPython 3.14.7 checks
for some expected semantics but ran no product probe. Severity is the agent's.

- STDLIB-1 HIGH: Mutex conversion makes successful `Element.findtext`
  self-deadlock. `lxml.rs:2793,2797-2802`. Introduced `ed8564e1a`. NEW.
- STDLIB-2 HIGH: new UTF-8 decoder rejects valid U+D000–U+D7FF text
  (`0xED` leads below `0xA0`). `surr_codec.rs:379-394,429-441`. Introduced
  `f0c629d04`. NEW.
- STDLIB-3 MED: decoder error handlers silently replace input they must reject
  (surrogatepass/surrogateescape/xmlcharrefreplace on malformed UTF-8/16/32).
  `surr_codec.rs:514-782`. Introduced `f0c629d04`. NEW.
- STDLIB-4 MED: `SourceFileLoader.exec_module` replaces the module namespace
  instead of executing into it. `importer.rs:755,1921-1932`. Introduced
  `a54a9969a`. NEW.
- STDLIB-5 MED: pre-exec `ModuleSpec` package polarity reversed; later
  enrichment blocked. `importer.rs:785-800,1571-1621`. Introduced
  `f29dae1a4` / `8ae9d62f8`. NEW.
- STDLIB-6 MED: ImportError `.msg` is thread-global, not exception-owned.
  `importer.rs:50-83`; `interp.rs:17015-17051`. Introduced `252e9fd5d`. NEW.
- STDLIB-7 MED: explicit `print(file=...)` rejects surrogate sep/end even for
  StringIO. `builtins.rs:338-340,480-487,524-531`. Introduced `fdf6b75fe`. NEW.
- STDLIB-8 MED: UTF-16 BOM errors combine absolute offsets with a truncated
  `.object`. `methods.rs:2774-2783`; `surr_codec.rs:545-550,612-623,174-189`.
  Introduced `005d9990b`. KNOWN FAMILY, new residual.

The stdlib report also records unverified invariant risks (embedded-import
classification, fail-open loader surfaces, `SuperStackGuard` truncate) that it
did not promote to findings.

## Part D — agents that produced NO findings

Three failed agents died mid-investigation and wrote no report. Their work is
not recoverable as findings. The live transcript logs tool calls and results,
not assistant prose, so no intermediate conclusions were captured.

- runtime agent (interpreter/frames/classes/iterators/generators): FAILED with
  no report. Nothing recoverable.
- objects agent (ap-obj / ap-gc / ap-sched): FAILED with no report. It had read
  `ap-gc/src/gcmod.rs` (780-1837), `ap-obj` dict/int/hash/ops diffs,
  `ap-run/src/scheduler.rs` (new 911-line file), `threading.rs:910-1049`,
  `str_repr.rs`, `namehash.rs`, `value_conv.rs:70-100`, and the prior
  unsafe-soundness report. No findings were written before the cut.
- codegen agent (native/wasm/bytecode/ir/parse): FAILED with no report. It had
  read `ap-codegen-native/src/cfg.rs`, `bytecode_interp.rs`, `ap-ir/src/verify.rs`
  (fold/i128 fast path), `ap-codegen-wasm/src/lower.rs` and `prelude.rs`,
  `ap-bytecode/src/exctable.rs`, and the #69/#74 jit-fix tests. No findings.

Recommendation: re-dispatch the runtime, objects, and codegen scopes on a
working model.

## Parent verification performed this turn

The parent read the exact cited source (pinned worktree) for the highest-severity
claims. Results:

- CE-02 CONFIRMED. `exports_alias.rs:406`:
  `pub unsafe extern "C" fn PyType_FromSpec(spec: *mut c_void, slots: *mut c_void)`.
  Two parameters under the unprefixed CPython symbol; CPython's takes one.
- CE-03 CONFIRMED. `apx_shim.c:324-326` and `:339-341`: both `PyTuple_Pack`
  faces call `apx_PyTuple_PackV(n)` with only `n`; varargs are not forwarded.
- CE-04 CONFIRMED. `exports_typelayout.rs:388-393`: slots `0x130` (tp_alloc) and
  `0x138` (tp_new) both receive `alloc_fn`.
- MED-6 flag bit CONFIRMED. `exports_typelayout.rs:498-500` writes
  `PY_TPFLAGS_DEFAULT | (1u64 << 14)` labelled "Py_TPFLAGS_HEAPTYPE". CPython
  HEAPTYPE is `1 << 9`; `1 << 14` is HAVE_GC.
- G01 CONFIRMED. `.cargo/config.toml:2` redirects output to `target-0304c`;
  `release.yml:130-132` packages from `target/<triple>/release`.
- G03 CONFIRMED. `tests/t09_binary/conftest.py:21-33` deletes every `t09_*`
  directory in the shared tempdir at session start and teardown, no lock.
- G07 CONFIRMED. `crates/ap-cli/src/main.rs:621-632` returns at the wasm branch
  before the hybrid incompatibility check at 634-640.

Not re-verified by the parent (agent-reported): CE-01, CE-05, CE-07, CE-08,
CE-11, G02, G04-G06, G08-G16, and all STDLIB findings.

## Disclosure ledger

- One of six agents completed its scope (stdlib). Five died on billing; two of
  those five still wrote a complete report (ce, gates).
- The parent verified the highest-severity slice of ce and gates, not every
  finding, and none of the stdlib findings.
- Three scopes are unaudited: runtime, objects, codegen.
- No live probe, build, or test was run by the parent in this consolidation.
- Unverified items are subagent claims until reproduced.
- No source file was changed; no fix, commit, or push was made.

## Recommended next steps

1. Re-dispatch the runtime, objects, and codegen scopes on a model with credit.
2. Reproduce and fix the parent-verified HIGHs: CE-02, CE-03, CE-04, G01, G03,
   G07.
3. Triage CE-01, CE-05 (bridge memory safety) and STDLIB-1, STDLIB-2
   (self-deadlock and valid-input rejection) next.
