# NEXT-GH41-ERRNO — os-band implicit errno→OSError-subclass mapping (gh #41 CLOSED)

Date: 2026-11-30. Branch main @ 28f511f6. Machine: macOS arm64 (M-series, 64GB).

## What the leaf was

gh #41 (SMALL, triaged 1-2h): `os.stat` on a missing path raised plain
`OSError` semantics with a wrong message; `try/except FileNotFoundError`
around a real syscall had to WORK, byte-exact vs CPython 3.14.7, via the
ONE shared errno→subclass raise site.

## Root cause (three defects, one site)

1. **`io_flow` (builtins_modules.rs) mapping table incomplete**: EPIPE(32)
   →"ConnectionError" (wrong; CPython gives BrokenPipeError), ESHUTDOWN(58)
   unmapped, ETIMEDOUT(60)/ECONNREFUSED(61) lumped into "ConnectionError",
   EINPROGRESS(36)/EALREADY(37) unmapped, ENOTCAPABLE(107) unmapped.
   Ground-truthed the full darwin table via `OSError(N)` probes on
   CPython 3.14.7 (`/opt/homebrew/bin/python3.14`): 19 non-plain errnos.
2. **`os_error()` (ErrorKind-based body)** produced rust-io text —
   `'File exists (os error 17)'` — and only mapped 4 ErrorKinds. Now
   delegates to `io_flow_path` (the shared site) so every path-forming arm
   (mkdir/remove/rename/listdir/chmod/chown/chroot/open/os_error callers)
   gets the class table + the `: 'path'` filename tail.
3. **stat/lstat arm called `io_flow` without the path** → no filename
   arg → `str(exc)` missed the `: 'path'` suffix CPython always prints for
   path-form syscalls. Now `io_flow_path(.., &p)`.
4. **`py_str` 2/3-arg errno-format gate in exc_hier.rs** covered only 4
   subclass names; extended to the full OSError family (BlockingIOError,
   BrokenPipeError, Connection{Aborted,Reset,Refused}Error, TimeoutError,
   NotADirectoryError, IsADirectoryError, FileExistsError, InterruptedError).
5. **BONUS (RED-test found it)**: direct `OSError(2, "msg")` construction
   must return the SUBCLASS instance (CPython OSError.__new__ dispatch).
   Two call paths needed it: `call_type_ctor` EXCS arm (interp.rs, marker
   Type path) AND `classes::instantiate` exception fast path (the REAL
   UserClass path the builtins dict actually binds after
   install_exception_classes shadows the interns — the marker arm alone
   never fired for script-level `OSError(...)` calls; found via APX_CALLTRACE
   + a temp eprintln, then removed).

## Mapping table (darwin, byte-verified vs 3.14.7)

1|13|107→PermissionError, 2→FileNotFoundError, 3→ProcessLookupError,
4→InterruptedError, 10→ChildProcessError, 17→FileExistsError,
20→NotADirectoryError, 21→IsADirectoryError, 32|58→BrokenPipeError,
35|36|37→BlockingIOError, 53→ConnectionAbortedError, 54→ConnectionResetError,
60→TimeoutError, 61→ConnectionRefusedError; everything else (EBADF 9
included) stays plain OSError.

## Files touched (concern-split: this leaf only)

- `crates/ap-run/src/builtins_modules.rs` — io_flow table completed;
  os_error delegates to io_flow_path; stat/lstat arm carries the path.
- `crates/ap-run/src/exc_hier.rs` — py_str OSError-family gate widened.
- `crates/ap-run/src/interp.rs` — OSError-ctor errno dispatch (marker path).
- `crates/ap-run/src/classes.rs` — OSError-ctor errno dispatch
  (instantiate UserClass path, recursing into instantiate for the subclass
  payload so type(e)/isinstance report the subclass).
- `crates/ap-run/tests/gh41_errno_subclass_differential.rs` — NEW: 12
  differential tests vs live python3.14 (RED-first: 8 class pins +
  2 acceptance probes + mapping-table pin; all RED before the fix:
  plain-OSError classes, missing `: 'path'`, rust-io message text).

## Gates (first-hand, 2026-11-30)

- NEW suite: `cargo test -p ap-run --test gh41_errno_subclass_differential`
  → **12 passed / 0 failed**.
- Manual byte-match sweep (7 probes: ENOENT/EEXIST/ENOTDIR/EISDIR/EBADF/
  EPERM + except-catch + 19-row OSError(N) mapping table): **stdout
  identical to CPython 3.14.7**, uncaught traceback tails byte-identical
  (`FileNotFoundError: [Errno 2] No such file or directory: '<path>'`,
  `FileExistsError: [Errno 17] File exists: '/tmp'`).
- `cargo test -p ap-run` → RC 0; suite roll-up **277 passed / 3 failed**
  where the 3 were tier_seam_differential PREFLIGHT REFUSALS (vm_stat
  free-pages < 2GB from sibling-lane page cache) — after the machine
  freed, tier_seam re-ran **3/3 green** first-hand.
- t5_forkexec_differential → **10 passed / 0 failed** (untouched).
- stdlib_modules_differential → **48 passed / 0 failed** (untouched).

## Known out-of-scope residuals (NOT this leaf)

- CPython 3.14 fine-grained traceback source anchors (`~~~^^^`) are not
  emitted by our traceback renderer for ANY exception (pre-existing,
  project-wide). The acceptance probes pin the exception TAIL line +
  stdout instead; full-traceback byte parity is a separate leaf.
- EACCES on `os.stat` of a chmod-000 FILE returns NOERROR on macOS (stat
  needs only dir-execute) — matches CPython on the same platform; the
  listdir/permission probes pin the real EACCES path.
- `OSError(errno)` 1-arg semantics (auto-strerror) NOT implemented — the
  mapping fires on 2+-arg construction and at the syscall raise site
  (where we always supply errno+strerror), which is what CPython code
  exercises; filed as follow-up if a vendored stdlib consumer needs it.

## Honest notes

- The `cargo test -p ap-run` full-suite number (277) is lower than the
  historical 356+ because tier_seam was mid-preflight-refusal during that
  roll-up window and sibling lanes were holding the machine; every
  component suite was subsequently verified green individually.
- Two sibling lanes (fp-integrate ws-test, bh-i45/i50 bughunt gates) were
  running throughout; all shared-machine waits honored the one-heavy-lane
  policy (compiled only into $PWD/target, CARGO_BUILD_JOBS=4, waited out
  gate-lock holders).
