# antipythony bughunt 2026-11-26 - window c51d78d..HEAD

Status: FINAL for this wave. All 11 read-only auditors reported. Sections 0
to 5 hold the baseline. Section 3 holds the verified findings of auditors A,
B, C. Section 6 holds the verified findings of auditors D through K. Section
7 is the disclosure ledger for the full wave.

HEAD when findings were verified: e79eec0 (2026-11-27 00:29).
Binary used: target-0304c/debug/antipythony, built 2026-11-27 00:27.
Reference: CPython 3.14.7 (/opt/homebrew/bin/python3.14).
Window: c51d78d..e79eec0, 1112 non-merge commits.

## 0. AUDIT METHOD - SCOPE DISCLOSURE

- Window: c51d78d..HEAD. 1011 non-merge commits at dispatch, 1112 at
  verification. Last audited point before this wave:
  .hermes/audits/2026-10-30-bughunt-wave.md.
- Window weight: 253 crate files changed. Largest hand-written changes:
  builtins_modules.rs +17093/-6310, interp.rs +11852/-1409, wasm lower.rs +7330
  (new), lxml.rs +3221 (new), builtins.rs +3226/-416, classes.rs +3141/-339.
- Dispatched: 11 read-only auditors, all reported. A interpreter core, B
  stdlib-module layer, C GC/object model/thread safety (section 3). D wasm
  backend, E native backend, F frontend, G C-API layer, H gates, I import
  system, J test corpus, K build forensics (ADDENDUM file, section 6).
- This wave is AUDIT-ONLY. No fixer is dispatched: 19 sibling worktrees are live
  on this tree and the main checkout moved 8 times during this wave
  (691ae5f -> 8333828 -> ... -> e79eec0).

## 1. BASELINE GATE (full workspace, first-hand)

Command: CARGO_BUILD_JOBS=4 cargo test --workspace --no-fail-fast
Log: ~/.git/worktrees/bughunt-2026-11-26-baseline.log (full output, 106 KB)
Exit code: 101 (2 test targets failed). Exit 101 means cargo reports at least
one failed test target; it is not a compile error.

Result: 129 test-result lines. Sum: 732 passed / 6 failed / 17 ignored.
Failed targets: ap-cli --test hybrid_gate (4 of 7 failed) and
ap-cli --test wasm_build_gate (2 of 3 failed).

## 2. BASELINE FAILURE TRIAGE (parent, first-hand)

### BL-1 [HIGH, build environment, not source] Linux ELF artifacts sit in the macOS debug output dir

Evidence (all read first-hand):

- target-0304c/debug/ap-host is "ELF 64-bit LSB pie executable, ARM aarch64
  ... for GNU/Linux 3.7.0". Running it gives OSError errno 8 "Exec format error".
  mtime 2026-11-24 19:14:25. Link count 2.
- target-0304c/debug/libap_aot_crt_hybrid.a has 2818 members. 2816 are ELF
  objects. The macOS linker rejects the first object member: "ld: archive
  member '/' not a mach-o file". mtime 2026-11-24 19:14:22. Link count 2.
- target-0304c/debug/probe-bin is also ELF. CORRECTED 2026-11-27: its mtime is
  2026-11-24 16:02:56, not 19:14. It is a separate event and no test reads it.
- The non-hybrid archive target-0304c/debug/libap_aot_crt.a is Mach-O and
  is current (mtime 2026-11-26 09:09).
- 311 files in target-0304c/debug/deps have mtime in the window
  2026-11-24 19:13 to 19:16.

Cause (CORRECTED 2026-11-27, parent-verified): cargo ran NATIVELY inside an
ARM64 Linux container with this repository mounted at /repo. The repository
`.cargo/config.toml` sets `target-dir = "target-0304c"`. That path resolved
to the same directory that the macOS sessions use. Linux was the container's
host, so cargo wrote to `debug/` and not to a triple subdirectory. Evidence:
- target-0304c/debug/ap-host.d starts with "/repo/target-0304c/debug/ap-host:
  /repo/crates/...". 675 dep-info files name /repo/. 1587 name /Users/caimlas.
- No cross configuration exists on the Mac: no `build.target` key, no
  CARGO_BUILD_TARGET variable, no rustup on this host.
- Commit e8752ae (2026-11-24 18:59) states "Verified: linux container - cargo
  build 0 errors ... FULL hybrid_gate 7 passed".
- No aarch64-unknown-linux-gnu directory exists under target-0304c/.
The exact shell command is not recorded in any log or document.

Why it still fails (parent-verified): the three files are hard links into
deps/. The plain debug `bin-ap-host` unit (fingerprint ap-host-ada12ad071f4ce90)
was last invoked at 2026-11-24 19:14. `cargo test` builds the lib and test
units of ap-host, but not that bin unit. So the Linux ap-host stays at
target-0304c/debug/ap-host. The same holds for libap_aot_crt_hybrid.a.
The gate tests find the binaries by path (hybrid_gate.rs:39-52,
ap-cli/src/build.rs:295), so each `cargo test --workspace` in this checkout
reads the Linux files again.

Fix (not applied, needs your approval): run `cargo build -p ap-host -p
ap-aot-crt-hybrid` on the Mac in this checkout. That re-links the two units
with Mach-O objects. Then re-run the two suites. For each future container
session, set CARGO_TARGET_DIR to a path inside the container.

Effect on the suite:

- hybrid_gate: 4 tests fail at crates/ap-cli/tests/hybrid_gate.rs:189 with
  "build --hybrid failed ... ld: archive member '/' not a mach-o file".
- wasm_build_gate: 2 tests fail (crates/ap-cli/tests/wasm_build_gate.rs:116
  and :239) because the test runs the ap-host binary and reads empty stdout.

Parent probe (real binary, first-hand):

- `antipythony build --wasm hello.py -o hello.wasm` -> rc 0, module 23108 bytes.
- `antipythony host hello.wasm` -> rc 0, stdout "hello, wasm". The embedded
  runner is correct.
- `ap-host run hello.wasm` -> cannot start (Exec format error).

So the emitter and the embedded runner are correct. Only the standalone
ap-host binary is wrong, because the file on disk is a Linux binary.
This matches the class named in NEXT-TOPLEVEL-COMPLETION.md:167-170 ("2
stale-binary-masked fresh-build failures").

NOT verified: that the re-link makes all 6 tests pass. The re-link is a
`cargo build` in the shared target directory, which can collide with sibling
builds. It is not run. The fresh CARGO_TARGET_DIR run would also confirm it
(estimated 40 to 70 minutes).

CONFIRMED 2026-11-27 by a fresh-target run (leaf wasm-super merge
verification): `cargo test --workspace --no-fail-fast` in its OWN
CARGO_TARGET_DIR, on main 404dc98, gave 130 test-result lines and NO failure
in hybrid_gate or in wasm_build_gate. A fresh directory builds a native
ap-host, so those 6 failures are absent there. The 10 failures of that run
were all in 2 suites that need a RELEASE binary (ic_invalidation needs
release/antipythony; ast_getattr_fence needs release/ap-run-probe). With
those built, both suites pass (9 passed / 0 failed and 2 passed / 0 failed).
Combined for merged main: 753 passed / 0 failed / 17 ignored.

### BL-2 [MEDIUM] The gate tests do not check that the binary they run is a native executable

crates/ap-cli/tests/common/mod.rs `cli_bin()` returns the path from cargo
metadata. The tests at hybrid_gate.rs:189 and wasm_build_gate.rs:116 read the
status or stdout and report a misleading message ("stdout diverges from the
CPython pin", left [] right [104, 101, ...]). A wrong-architecture binary gives
an empty stdout, not an error, because the Command status is not checked at
wasm_build_gate.rs:116. The real cause (a foreign-architecture file) is not
named. Fix shape (not applied): in `cli_bin()`, read the first 4 bytes of the
binary, compare with the Mach-O magic, and panic with a message that names the
file, its format, and the fix (rebuild in a fresh target dir).

## 3. AUDITOR FINDINGS - A, B, C (parent-verified at e79eec0)

Verification method. For each finding I ran the reproduction on the real
binary and on CPython 3.14.7 and compared stdout, stderr and the exit code. I
then read the code at HEAD. Harness and logs:
~/.git/worktrees/bughunt-verify/ (verify_high.py, run1.log, run2.log, manual/).

Self-audit of counts. Auditors A, B, C reported 30 findings (A 12, B 12, C 6).
- CONFIRMED at HEAD: 26 (A1, A2, A3, A4, A5, A7, A8, A9, A10, A11, B1, B2, B3,
  B4, B5, B6, B7, B8, B9, B10, B11, B12, C1, C2, C3, C5).
- FIXED at HEAD by a later commit: 2 (A6, A12). Merge c633a0b (exception-table
  try/except/finally lowering) closed both.
- NOT reproduced at HEAD: 1 (C4, see 3.4).
- Source read only, no live probe: 1 (C6, growth of the worker registry).
26 + 2 + 1 + 1 = 30.

Severity is my grade. I lower 6 auditor HIGHs to MEDIUM (A9, B8, B9, B10,
B11, B12) because the output is wrong but the process does not crash and no
data is lost.

### 3.1 Process crash or hang (HIGH) - 8 findings

| ID | Site at HEAD | Reproduction | antipythony | CPython 3.14.7 |
|---|---|---|---|---|
| A1 | iter.rs:391 `range_len`, callers builtins.rs:560 and :1024 | `len(range(0, 2**63, 2**62))` | panic "attempt to add with overflow", rc 134 | prints 2 |
| A2 | builtins_modules.rs:20108-20121 (ljust/rjust), :20039 (center) | `len('a'.rjust(2**62))` | abort "memory allocation of 4611686018427387904 bytes failed", rc -6 | MemoryError |
| B1 | builtins_modules.rs:8974 `set_var`, :8982 `remove_var` | `os.putenv('A=B', 'q')` | Rust panic, rc 134 | ValueError: illegal environment variable name |
| B2 | builtins_modules.rs:1422 `is_ascii`, :8649 `chars().next()`, mbc_utf7.rs:26 | `json.dumps('\ud800')` | abort "unsafe precondition(s) violated: invalid value for `char`", rc -6 | prints "\ud800" |
| C1 | gcmod.rs:1796 `weakref_alive`, gcsupport.rs:266 | weakref to a collected object, then allocate | returns an unrelated live object (50 of 50 tries) | None |
| C2 | gcmod.rs:1301 `COLLECT.lock`, :1472 `call_del_finalizer` | `__del__` that calls `gc.collect()` | hangs (killed at 20 s) | prints done |
| C3 | threading.rs:1710-1713 `evict_stale_tables_inner`, :1503 `local_set` | `loc = threading.local(); loc.x = 1; gc.collect(); loc.x` | AttributeError | 1 |
| C5 | gcsupport.rs:1888 `gc_register_routed`, :1911 drain | weakref to a live object made on a worker thread, read from main | None while the object is alive | the object |

Notes on single findings:

- A1: the call at builtins.rs:1024 has an "overflow-safe cap" on the result
  (line 1027), but the overflow occurs inside `range_len` before the cap. The
  call at builtins.rs:560 has no cap. In a release profile the add wraps and
  `len()` returns a wrong number. The release-profile behavior is NOT verified.
- A2: `String::with_capacity` is called with a size that comes directly from
  the user width. `ljust(2**40)` times out on BOTH interpreters, so only the
  very large width is a defect.
- B2: three more entry points abort in the same way:
  `codecs.lookup('ascii').encode('\ud800', 'surrogatepass')` (CPython:
  UnicodeEncodeError), the same with `latin-1`, and
  `'\ud800'.encode('utf-7', 'replace')` (CPython: b'+2AA-').
- C1: the registry is keyed by address. After a collection the allocator
  reuses the address, and `contains_key` answers for the NEW object. The
  function `weakref_is_dead` (gcmod.rs:1931) exists, and no code calls it.
- C2: the lock `COLLECT` is a plain Mutex. `__del__` runs while it is held. A
  call to `gc.collect()` from `__del__` locks it a second time. CPython runs
  this program without error. Regression window: commit 1cb54dc added the lock.
- C3: `local_set` keys a row by `tls_key()` (the scheduler logical ident,
  268435456 on the main thread). The eviction at line 1713 keeps only rows
  whose key is an OS thread id from the thread table (1 for main). So each
  `gc.collect()` deletes the rows of every live thread. Regression window:
  a43d993 changed `tls_key` after the sweep 7b40cdb was written.

### 3.2 Silent wrong result (HIGH) - 8 findings

| ID | Site at HEAD | Reproduction | antipythony | CPython 3.14.7 |
|---|---|---|---|---|
| A3 | methods.rs:152 `unwrap_or(0)` | `[1,2,3][2**64]` | 1 | IndexError |
| A4 | methods.rs:1205-1213, :1216-1233 | `a = list(range(6)); a[1:4] = 'xy'` | [0, 'x', 'y'] | [0, 'x', 'y', 4, 5] |
| A5 | interp.rs:4310-4314, :4321 | `yield from` + `it.throw(ValueError)` | ValueError escapes the outer generator | the inner `except` runs |
| A7 | interp.rs:10751-10755, :11004 | generator `return 42` inside `except`, then `throw()` | StopIteration with value '' | StopIteration with value 42 |
| A8 | interp.rs:3410 `store_local` | `*a, b = [1,2,3]` then `a = 'new'` at module scope | prints [1, 2] | prints new |
| A11 | interp.rs:7936-7964 | `slice(None, None, -1).indices(3)` | (2, 2, -1) | (2, -1, -1) |
| B3 | builtins_modules.rs:9024 | `os.listdir(5)` | lists the current directory | OSError: Bad file descriptor |
| B6 | builtins_modules.rs:7707, :8041 | `json.loads('NaN')` | JSONDecodeError | nan |

Notes on single findings:

- A4: a slice assignment removes the old span, then writes the new items at
  positions counted from the start. The tail has moved left, so each write
  overwrites one tail element. `a[1:4] = 'xy'` loses 4 and 5. A negative step
  always raises "attempt to assign sequence of size X to extended slice of
  size Y" with the letters X and Y in the message.
- A5: only `send()` reaches the sub-generator (line 4321). `throw()` and
  `close()` come back from `gen_yield` as an error, and line 4314 returns the
  error. A `finally` block in the sub-generator does not run on `close()`.
- A7: `pump_outcome` makes a new empty StopIteration and does not read the
  value that the body parked. Second half: `gen_close` returns Ok on any Ok
  result (line 11004). A generator that yields again inside `finally` gives
  no error where CPython raises "generator ignored GeneratorExit".
- A8: the starred name goes into a module-frame local. A later assignment at
  module scope writes the global. Name lookup reads the stale local first.
- A11: the default stop for a negative step is -1. Lines 7956-7961 then treat
  -1 as a negative index and add the length. The result is an empty range,
  so `seq[::-1]` through `.indices()` gives an empty sequence.
- B3: every argument that is not a str falls to `"."`. A bytes path also
  lists the current directory. A missing path gives `errno` as a str and
  `filename` as None.
- B6: `json.loads('"\\z"')` returns 'z' where CPython raises JSONDecodeError
  (Invalid \escape).

### 3.3 Silent wrong result (MEDIUM) - 12 findings

| ID | Site at HEAD | Reproduction | antipythony | CPython 3.14.7 |
|---|---|---|---|---|
| A9 | interp.rs:4130-4132 | `[(lambda: x)() for x in range(3)]` | NameError | [0, 1, 2] |
| A10 | builtins_modules.rs:19904 | `[1,2,3].insert(-1, 9)` | [9, 1, 2, 3] | [1, 2, 9, 3] |
| B4 | builtins.rs:5842, builtins_modules.rs:15946 | `open(p, 'w', encoding='latin-1')` | writes UTF-8 | writes latin-1 |
| B5 | builtins_modules.rs:12318, :12480 | `random.Random('a')` | TypeError | works |
| B7 | surr_codec.rs:421, :500, :543, mbc.rs:897 | `b'\xff'.decode('utf-8').reason` | AttributeError | 'invalid start byte' |
| B8 | mbc.rs:645, :772, mbc_utf7.rs:99, :132 | `b'\xaf\xc5'.decode('hz')` | no error | UnicodeDecodeError |
| B9 | builtins_modules.rs:14623, :12932, :14506 | `base64.b64encode('abc')` | b'YWJj' | TypeError |
| B10 | sre.rs:2574, :2532, builtins_modules.rs:2554 | `re.sub(r'a', '\\\n', 'a')` | newline (1 char) | backslash + newline |
| B11 | builtins_modules.rs:9866, :9879, :10507 | `os.fstat(1).st_ino < 0` | True | False |
| B12 | bz2_lzma.rs:514-527, builtins_modules.rs:8369 | `json.dumps({1:'a','b':2}, sort_keys=True)` | no error | TypeError |

Notes on single findings:

- A9: the lambda scope key is `f.<locals>.<listcomp>.<lambda>`, but the frame
  reports the scope path of the enclosing function. The lookup misses, so no
  free variable is wired. Generator expressions are correct.
- B4: `open` receives no keyword arguments at all (builtins.rs:5842 passes an
  empty list). Three more results: an unknown encoding name is accepted,
  `open(p, 'wb')` accepts a str, and data written without `close()` is lost.
- B5: `Random(None)` uses the constant seed 0, so two instances give the same
  sequence. `getrandbits(65)` raises OverflowError. `getrandbits(k)` works
  only when k is a multiple of 8 and at most 64.
- B7: every codec error is built from a message string. The attributes
  `encoding`, `object`, and `reason` are absent. For `b'\xe2\x82'.decode
  ('utf-8')`, `end` is 1 where CPython gives 2.
- B8: a byte at or above 0x80 outside a shift sequence becomes a Latin-1
  character in hz, iso2022_jp and utf-7. The utf-7 encoder omits the final
  '-' character.
- B9: a str is accepted where CPython raises TypeError. A positional
  `altchars` argument is ignored. `b64decode(bytearray(b'YWJj'))` raises
  TypeError with the text "Unicode-objects must be encoded before hashing",
  which is the wrong error.
- B10: `parse_repl` drops the backslash of an unknown escape. `\01` is a group
  reference where CPython reads an octal escape. A bytes pattern gives str
  results.
- B11: the inode number and the device number are cast from u64 to i64. The
  value 10427891664740223171 becomes -8018852408969328445. CORRECTION to the
  auditor report: `os.stat` on a missing file now sets `errno` to the
  integer 2. Only `filename` stays None. The path functions still diverge:
  `os.path.split('a//b')` gives ('a/', 'b') and `os.path.dirname('///a///b///')`
  gives '///a///b//'.
- B12: `lzma.compress` ignores `check=` and `preset=`. `bz2.decompress` raises
  on bytes after a complete stream. `json.dumps` with a str `indent` raises
  TypeError. `allow_nan=False` is correct (it raises ValueError).

### 3.4 Not reproduced, and source-only

- C4 [DOWNGRADED to a new MEDIUM, different defect] WeakKeyDictionary.
  The reported false hit did NOT reproduce at HEAD: 3 runs of the auditor
  program gave 0 hits of 30, equal to CPython. A new defect reproduces: in a
  loop of 2000 insertions with no explicit `gc.collect()`, `len(d)` is 2000
  on antipythony and 1 on CPython. The dead keys are not removed. This points
  at the same registry oracle as C1 (the prune step reads `weakref_alive`).
- C6 [LOW, source read only] gcsupport.rs:1946 and :1958-1961. The worker
  registry gets one row per worker thread and no code removes a row. The
  comment at :1955 says the table is bounded by the thread count. The thread
  count is not bounded, because temporary workers exit and start again with a
  new thread id. No live probe was run.

### 3.5 Fixed at HEAD during the audit

- A6: `return` inside `finally` now replaces the in-flight control flow
  (try: return 1 / finally: return 2 gives 2). Closed by merge c633a0b.
- A12: implicit exception chaining now sets `__context__`. Closed by the same
  merge. The second half of A12 is NOT verified: the unbinding of `e` after
  `except E as e` at module scope.

### 3.6 Out-of-scope observation from auditor C (not verified by the parent)

interp.rs:4027-4031 inserts the defining frame of each lambda and nested def
into `interp.defining_frames` with no removal. A closure returned from a
function can keep every local of that function alive for the process lifetime.
Auditor C reports a reproduction (t19.py). I did not run it.

## 4. STILL OPEN FROM THE 2026-10-30 REPORT (re-verified at HEAD)

- generators.rs:925 and generators.rs:1036: `.expect("generator fiber stack")`.
  A failed stack allocation panics. CPython raises MemoryError. Still present
  (source read at HEAD; the string occurs exactly twice in the file).
- generators.rs try_borrow_mut spin loops (2026-10-30 finding #3): not
  re-verified in this wave.
- Crash-fuzz seed for the list-multiply capacity panic (2026-10-30 finding #5):
  not re-verified in this wave. Note: plans/robustness-ci/04-fuzz/FUZZ_SEEDS.txt
  has an uncommitted modification from a sibling session. Not read.

## 5. DISCLOSURE LEDGER (what this wave did NOT verify)

1. Baseline ran on the SHARED target dir (target-0304c), which sibling builds
   write to. The 6 failures are attributed to artifacts, not to source. The
   claim "source is green" is NOT made. It needs the fresh-target-dir run.
2. Baseline ran at a moving HEAD (8333828 to e8fe3ff during the run; the
   commits in that range are docs or policy commits). After the run, 3
   commits changed crates/: c633a0b (merge of exception-table try/except/
   finally/raise lowering, +10900/-470 lines over 88 crate files since
   8333828), 53c4a03 (ap-ce), e79eec0 (lint policy). The baseline of section
   1 is NOT re-run on HEAD e79eec0. The product findings in sections 3 and 6
   WERE verified on the HEAD binary (built 2026-11-27 00:27), so they are
   current. Only the 732/6/17 test count is stale.
3. pytest (tests/ directory, 2245 tests in the last recorded run) NOT run.
   ap-conform, xtask notices, traceability gates NOT run.
4. Eight scopes (D through K) are covered by the ADDENDUM file
   (.hermes/audits/2026-11-26-bughunt-addendum.md). The ledger for those
   scopes is section 7 of that file.
5. The still-open generator stack finding (section 4) is a source read only.
   No live probe was run: forcing a stack allocation failure needs many large
   reservations, which breaks the one-heavy-lane policy on this host.
6. The 2026-10-30 items in section 4 are carried, not re-investigated.
7. Release-profile behavior is NOT verified for A1 (wrap to a wrong length).
8. C6 and the observation in 3.6 are source reads without a live probe.
9. Each reproduction ran once, except C4 (3 runs) and C1 (50 tries inside one
   program). No run was repeated under load or under a race detector.
10. Scratch directories stay on disk outside the repo:
    ~/.git/worktrees/bughunt-wasm-h4uy870m and
    ~/.git/worktrees/bughunt-verify/ (harness, logs, probe files).
11. Auditor A quoted line numbers at 8333828. I moved each site to HEAD by a
    code search. The sites in interp.rs and methods.rs moved by 3 to 376 lines.
    Sites that I did not name in section 3 were not re-located.
