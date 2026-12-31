# Fix wave: parent-verified HIGHs (2026-12-01)

Task #2 from the consolidated bughunt report: reproduce and fix the six
parent-verified HIGH findings, via subagents. This file records what was
produced, what was verified, and what is deliberately not yet done.

## Status of the six findings

| ID | Finding | Status |
|---|---|---|
| CE-02 | exported PyType_FromSpec two-arg ABI | FIXED (source) + companion test updated |
| CE-03 | exported PyTuple_Pack drops varargs | FIXED (source) |
| CE-04 | tp_new seeded with the allocator pun | DROPPED (sibling file) |
| G01 | release workflow target-dir mismatch | FIXED (source) |
| G03 | T-09 fixture deletes other runs' dirs | FIXED (source) |
| G07 | build --wasm/--hybrid guard unreachable | FIXED (source) |

Five of six fixed at the source level. CE-04 dropped. Nothing merged, committed,
compiled, or reproduced yet.

## Where the changes live

Two isolated detached worktrees at HEAD fc9ca571:

- `/Users/caimlas/.git/worktrees/bughunt-20261201-fixes/fix-bridge`
  - crates/ap-ce/src/exports_alias.rs (+23/-4)
  - crates/ap-ce/c/apx_shim.c (+30/-7)
  - crates/ap-ce/tests/ce_t5r10_units.rs (+29/... ) — parent-authored companion
- `/Users/caimlas/.git/worktrees/bughunt-20261201-fixes/fix-gates`
  - .github/workflows/release.yml (+5)
  - crates/ap-cli/src/main.rs (+7/-5)
  - tests/t09_binary/conftest.py (+73/-8)
  - tests/t09_binary/test_t09_binary.py (+13/-1)

Each worktree is isolated; the main checkout is untouched.

## Why CE-04 was dropped

CE-04's fix site is crates/ap-ce/src/exports_typelayout.rs:388-393. That file,
and its helper crates/ap-ce/src/exports_pyfunc.rs, carry LIVE uncommitted edits
from a sibling session (modified 25 minutes before dispatch; the sibling is
still building). The repo's binding rule is to never race a file with live
sibling edits. CE-04 moves to the next wave, against the sibling's committed
state.

## Why nothing is compiled or committed

- Host load was 8.4 to 12.9 with several sibling cargo/rustc lanes active. The
  repo's load policy forbids a second heavy lane, so no build, test, or
  interpreter run was permitted.
- The fixers were therefore source-only: they edited code and reasoned from the
  ABI contract, and wrote reproduction scripts they did NOT execute.
- The orchestrator rule is to re-verify a fix on the merged binary before
  committing. No binary could be built, so no commit was made.

## Adversarial review of each fix (parent, read from the worktrees)

- CE-02: exports_alias.rs now declares one argument and reads `slots` from the
  spec's embedded member at byte +24 (`(spec as *const usize).add(3)`). CPython's
  PyType_Spec layout is name@0, basicsize@8, itemsize@12, flags@16, slots@24 —
  correct on LP64. The internal `apx_PyType_FromSpec(spec, slots)` is unchanged,
  and our own C sources reach it through the `#define` in include/apx_python.h,
  so only a real one-argument wheel call hits the export. Verified: the only
  in-tree Rust caller was ce_t5r10_units.rs, which this wave updated.
- CE-02 companion (parent-authored): ce_t5r10_units.rs previously modelled a
  4-field spec and called the export with two args. It now has the 5-field
  CPython PyType_Spec (with `slots`) and calls the one-argument export. Without
  this, the CE-02 fix would read 8 bytes past the 24-byte test struct.
- CE-03: apx_shim.c factors the walk into `apx_PyTuple_PackV_va(n, va_list)`;
  each variadic face (`apx_PyTuple_PackV`, `apx_tuple_pack_trampoline`,
  exported `PyTuple_Pack`) now starts its own va_list and forwards it. Only the
  starting frame va_end()s. The n bounds and the CPython-exact SystemError string
  are preserved. `apx_tuple_pack_trampoline` has no in-tree caller; fixed anyway.
- G01: release.yml sets `CARGO_TARGET_DIR: target` at workflow level, which
  overrides .cargo/config.toml's `target-dir = "target-0304c"`, so the existing
  package argument `target/<triple>/release` becomes correct.
- G03: conftest.py reaper now stamps each temp dir with `.t09_owner`
  (pid + `ps -o lstart=`), skips dirs whose owner is alive (pid-reuse guarded by
  start-time compare), and reaps only dead/unstamped dirs. test_t09_binary.py
  writes the stamp. Residual: a pre-fix sibling from another checkout stamps
  nothing and would still be reaped — unavoidable.
- G07: main.rs rejects `wasm && hybrid` before either branch and deletes the now
  dead inner guard. Error string preserved.

## Residual risks and open items

- CE-02 relies on the LP64 PyType_Spec layout (true on Apple aarch64 and x86-64).
- G03 writes T09_OWNER_ID into os.environ in conftest; it reaches subprocesses
  unless the suite scrubs their env. Harmless (children create no t09 dirs) but
  worth a check when the suite is next run.
- No compile has run, so none of the five fixes is proven to build.
- CE-04 is unfixed.

## Result: VERIFIED and LANDED (2026-12-01)

Ran one verify lane when load dropped to 5.4 with no sibling build lanes. A
combined worktree (bughunt-20261201-fixes/verify) was built at the moved HEAD
e7606f95 (a sibling had committed its bughunt wave; none of my target files
changed between fc9ca571 and e7606f95).

Build and tests:
- `cargo build --release -p ap-cli` exit 0 (2m51s). CE-02, CE-03 and the
  ce_t5r10_units companion all compile.
- `cargo test --release -p ap-ce`: all suites green except
  `ce_t5efh_units::exports_have_stable_addresses`, which FAILS in release only.
  Cause: `_PyEval_StartTheWorld` and `_PyEval_StopTheWorld`
  (exports_t5small.rs:1616,1622) are byte-identical empty stubs that the release
  build folds to one address. The same suite passes 7/7 in debug. This is
  pre-existing and touches none of this wave's symbols.

Live reproductions (all PASS against the built release binary):
- CE-02: a one-argument `PyType_FromSpec` call from a foreign-CPython-ABI
  extension returns OK.
- CE-03: `PyTuple_Pack(3,10,20,30)` from a foreign extension returns checksum
  402030 (the varargs are now forwarded).
- G07: `build --wasm --hybrid` exits 1 with "mutually exclusive"; `--wasm`
  alone still succeeds.
- G03: the reaper keeps a live-owner dir and reaps a stale-owner dir.

Landed: commit 776d47f8 on main, exactly the seven intended files
(153 insertions, 32 deletions). The pre-commit unsafe-gate was satisfied via
its documented ALLOW_UNSAFE_COMMIT=1 + `[unsafe-ok: ...]` bypass (one new
`read_unaligned` with a SAFETY comment). Sibling-staged files in the index were
left untouched and did not enter the commit.

## Remaining

1. CE-04 (tp_new alloc pun) is unfixed. Its files are now committed and clean,
   so it can be done without racing a sibling.
2. `ce_t5efh_units::exports_have_stable_addresses` is a genuine pre-existing
   RELEASE-only test bug (identical-code folding of empty stubs). Fix by
   comparing the exports' symbol names or by using a non-empty body, or gate
   the distinct-address assertion to debug.
3. The redundant fix-bridge and fix-gates worktrees can be removed; the verify
   worktree holds the built binary and the evidence.
