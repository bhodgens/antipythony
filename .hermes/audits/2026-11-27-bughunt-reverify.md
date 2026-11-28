# antipythony bughunt 2026-11-27 - re-verification of the 2026-11-26 wave at HEAD 506b976

Status: FINAL for this pass. Scope: re-verify the open findings of
.hermes/audits/2026-11-26-bughunt-report.md + 2026-11-26-bughunt-addendum.md
against the CURRENT trunk, and add new defects found during re-verification.
This pass is AUDIT-ONLY. No fixer dispatched. 19 sibling worktrees are live.

HEAD at verification: 506b976 (2026-11-27 17:23).
Binary: target-0304c/debug/antipythony, rebuilt first-hand 17:27 (Mach-O arm64,
after the last two commits ee6ddae/506b976 touched crates/).
Base binary for provenance: e79eec0 built in a detached worktree with its own
target dir (removed after use).
Reference: CPython 3.14.7 (/opt/homebrew/bin/python3.14).
Delta audited: e79eec0..506b976 = 22 non-merge commits. crates/ changes:
ap-bytecode (IC/superinstructions), ap-run bytecode_interp/ic/jit_hook/
tier-seam, ap-codegen-wasm lower/prelude_classes (D7/D4 leaf b1066b5).

## 1. Disposition of the 2026-11-26 wave (re-verified at HEAD)

### 1.1 FIXED since the audit (2)

| ID | Was | Now | Evidence |
|---|---|---|---|
| D7 | wasm zero-arg super() RuntimeError | CPython result | leaf b1066b5, re-verified: sub-leaf of the wasm recheck; D7 case passes at HEAD and at base e79eec0 the leaf was already merged... see note |
| D4 | wasm subclass method bound into base | "A.g" | same leaf, verified by that leaf's own gate record + code read |
| E2 | JIT `6/3` gives int 2 | 2.0 | RE-VERIFIED MYSELF: 5 shapes (literal/literal, var/var, loop 500 iters, mixed) under APX_TIER=jit+APX_SYNC_TIERUP=1 all give CPython results. The typed-region Div arm (clif.rs:2275) was NOT changed in the window (git log on the file), so the fix is elsewhere or the original probe shape no longer routes typed. Auditor's exact shape no longer reproduces. |

Note on D7: b1066b5 is IN the audited window's HEAD (e79eec0 already contains
it - the audit's addendum recorded it as landed). The recheck confirms it
stays fixed at 506b976.

### 1.2 STILL OPEN - reproduced first-hand at HEAD (interpreter, 24 of 27 probed)

HIGH, crash/hang (7):
- A1 len(range(0,2**63,2**62)): Rust add-overflow panic, rc 134. iter.rs range_len.
- A2 'a'.rjust(2**62): alloc abort rc -6. builtins_modules.rs ljust/rjust/center.
- B1 os.putenv('A=B','q'): Rust panic rc 134. builtins_modules.rs:8974.
- B2/F1 lone surrogate: json.dumps('\ud800') and f"{x:\ud800>5}" abort
  "non-unwinding panic" rc -6 (UB via from_utf8_unchecked). surrogates.rs:65.
- C1 weakref registry address reuse: 50/50 false hits. gcmod.rs weakref_alive.
- C2 __del__ calls gc.collect(): HANG (20 s timeout). gcmod.rs COLLECT mutex.
- C3 threading.local + gc.collect(): AttributeError. threading.rs evict_stale_tables_inner.

HIGH, silent wrong result (8):
- A3 [1,2,3][2**64] gives 1. methods.rs:152 unwrap_or(0).
- A4 slice assign a[1:4]='xy' gives [0,'x','y']. methods.rs:1205.
- A7 generator return-in-except value lost ('' not 42). interp.rs pump_outcome.
- A8 module-level starred assign then rebind prints [1,2]. interp.rs:3410.
- A9 listcomp lambda closure NameError. interp.rs:4130.
- B3 os.listdir(5) returns cwd listing, rc 0. builtins_modules.rs:9024.
- B6 json.loads('NaN') JSONDecodeError. builtins_modules.rs:7707.
- A5b NEW SHAPE of A5: throw() into a sub-generator via yield from: inner
  except does NOT run, ValueError escapes ("outer got ValueError" vs
  "inner caught"). interp.rs:4310-4321. The A5 shape with a genexpr sub-iter
  now matches CPython; the generator-object sub-iter shape diverges.

MEDIUM (9):
- A10 list.insert(-1,9) gives [9,1,2,3]. builtins_modules.rs:19904.
- A11 slice(None,None,-1).indices(3) gives (2,2,-1). interp.rs:7936.
- B4 open(...,encoding='latin-1') writes UTF-8 (file empty vs b'\xe9').
  builtins.rs:5842 drops kwargs.
- B5 random.Random('a') TypeError. builtins_modules.rs:12318.
- B7 UnicodeDecodeError has no .reason attribute. mbc.rs.
- B9 base64.b64encode('abc') accepted. builtins_modules.rs:14623.
- B10 re.sub(r'a','\\\n','a') drops the backslash. sre.rs parse_repl.
- B12 json.dumps({1:'a','b':2},sort_keys=True) no TypeError. bz2_lzma.rs:514.
- F2 0x1_0000_0000_0000_0000 % 1000: SystemError bad bigint literal. lowering.rs:1382.
- F5 len(rf"\ud800") gives 1. surrogates.rs:584.
- F9 del x then print(x) in a function prints the global. lowering.rs:1552.
- I5 __import__('json.decoder') ModuleNotFoundError. builtins.rs:6033.
- I7 importlib.reload(json) is a no-op; reload(42) accepted.
  builtins_modules.rs:22336.

### 1.3 NOT reproduced at HEAD (1)

- I2 (`__package__ = None` then `from . import mod`): both shapes now give
  the CPython result (ImportError / works). importer.rs:1841. Fixed in the
  window or never routed; either way the finding is closed at HEAD.

### 1.4 Wasm findings (auditor D) - 13 of 15 probed, ALL still open

D1 stored False is truthy ("then"), D2 i64 mul wrap, D3 -(2**63) trap,
D5 bare raise trap, D6 float eq False, D9 print(1.5) gives 1, D10 int
precision True, D11 finally skipped after raise, D12a `1 in [1,2]` trap.
D12b (1//0) now MATCHES CPython (ZeroDivisionError path works).
D8 (RecursionError) now matches - fixed by the b1066b5 leaf or the
prelude_classes changes in the window.
NEW base defects from the D7/D4 leaf all still open and re-verified:
- str+str traps even for two literals ('a'+'b'). WIDEST gap.
- print(A.m) traps (function repr in print).
- Nested print (Dnew2) now PASSES - the shared-buffer corruption is fixed.
Provenance: ran every wasm case against a base binary e79eec0 (own target
dir): identical results. No wasm regression in the window; the D-family is
untouched by the 22 new commits except D8/D12b improvements.

### 1.5 C-API (auditor G) - not re-run this pass

The C probes need build-ext + the probe sources in
~/.git/worktrees/bughunt-verify/ce/ (still on disk). No ap-ce commits in
the window (git log e79eec0..HEAD -- crates/ap-ce is empty). G1-G12 remain
as recorded; severity unchanged.

### 1.6 Gate findings (auditor H) - source re-checked, all still open

- H2: re_fuzz.rs:85 reads AP_FUZZ_STRICT; ci.yml has NO AP_FUZZ_STRICT
  (grep: zero hits in .github/workflows/). Confirmed open.
- H3: nightly-fuzz.yml:109,119 continue-on-error, :174 exit 0. Confirmed.
- H4: 42 `unsafe impl`/`unsafe trait` sites exist; docs/unsafe-baseline.txt
  has 20 lines and was regenerated at e79eec0 (the last commit). The
  ratchet still counts neither the impl/trait forms nor test dirs.
- H5: stdlib_provenance.rs:619 fallback python3/python with no version
  check. Confirmed at HEAD.
- H10: `pins` appears in NO workflow (grep only comments). Confirmed.
- H11: t08 xfail reason "awaits 02.05" at line 99. Confirmed.
- J7: t10 xfail "awaits 02.07" at line 107. Confirmed.
- J1: t4 _bin() searches target-t4/target/debug/PATH, never target-0304c
  (line 25). Confirmed.
- J2: test_a1_rustpython_backfill.py:88 AP_RUN_EVAL fallback to
  target/debug. Confirmed.
- J3: the non-strict xfail at :659 wraps subprocess timeout=120 with no
  TimeoutExpired handler (grep: zero hits). A hang reports xfail. Confirmed.
- BL-2/H1: cli_bin() still does no format check (common/mod.rs).

## 2. New defects found during this pass

- N1 [MED] A5b: yield-from + throw() skips the sub-generator's except and
  leaks ValueError to the outer frame (interp.rs:4310-4321). The send() arm
  was fixed in the window; throw()/close() arms were not.
- N2 [LOW] D12b and D8 wasm cases flipped to PASS without a recorded leaf -
  the corpus pins for those shapes (if any) were not updated in the window;
  check tests/corpus wasm expectations for stale xfail-style pins.

## 3. Disclosure ledger

1. One probe run per case. No race detector. No release-profile run
   (A1 wrap-to-wrong-len in release still unverified).
2. C-API findings not re-run (no ap-ce commits in window; probe dirs on
   disk at ~/.git/worktrees/bughunt-verify/ce/).
3. pytest suite NOT run. Baseline cargo gate NOT re-run (one-heavy-lane
   policy; the 2026-11-26 baseline 732/6/17 is stale but the 6 failures
   are attributed to the BL-1 Linux artifacts, not source).
4. J1/J2/J3 verified by source read only.
5. Auditor D's un-reported items (chained-comparison double eval, negative
   int hash, sum-over-negatives, len(str) bytes) NOT probed this pass.
6. Scratch: ~/.git/worktrees/bughunt-verify/ holds the probe scripts
   (recheck1-5.py, recheck_wasm*.py) and logs. The bughunt-base worktree
   was removed after use.
7. E2's "fixed" verdict rests on 5 shapes; the auditor's exact original
   probe is not preserved verbatim in the report, so a different shape
   could still diverge.