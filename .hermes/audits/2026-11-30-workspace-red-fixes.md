# Workspace-RED fixes 2026-11-30 — gh #76 #77 #78 #79

Branch main, base 3731094e. Lane discipline honored (nursery gate + sibling
gates observed; my full gate queued via lane-free watcher).

## #76 — fmsg test helper (commit 93bafc10)
- CPython 3.14.7 probed: UnicodeEncodeError args = ('utf-8', obj, 0, 1,
  reason) 5-tuple; LookupError unknown-handler stays a 1-tuple.
- Fix: surr_codec.rs `mod tests::fmsg` reads `unicode_error.message` then
  `unicode_error_str()` reconstruction; args.first() fallback kept for the
  LookupError arm. Test-only; engine was already correct.
- Gates: `cargo test -p ap-run --lib surr` 10/0.

## #77 — exec(code,g,l) default-arg resolution (commit 85fca530)
- CPython ground truth (probed): exec'd module stmts use LOAD_NAME —
  locals-first (g={_T:1},l={_T:2} -> 2; only-l -> LVAL; neither -> NameError);
  imports bind into l; def-time default names follow the same order.
- Root cause: exec_stmts_in_ns_named ran a module frame over globals with a
  post-hoc globals->locals key copy (v0 echo); eval_default's pinned
  defining frame was locals-blind.
- Fix: park the locals dict in the exec frame's class_ns slot (Frame.lookup
  consults class_ns before globals; store_name's class_ns branch intercepts
  writes) — live LOAD_NAME(l,g,builtins); removed the obsolete copy loop;
  the builtin_exec defining-frame pin carries class_ns=locals too.
- Byte-exact probe matrix green on fresh build (B/C/D/E cases incl. the
  timeit import shape).

## #78 — hashlib hasher silent deletion (commit 677fbb87)
- Wipe line: 755863d0 (WIP parked, parent 020978a1) deleted 195 files +
  gutted builtins_modules.rs; the "indent-only" 8f1e5de4 merge resolution
  then dropped the c30e6264 hasher model from the landing line (tracked by
  per-commit has_hasher probe: fa6093c7 True -> 755863d0 False ->
  0ee8c625 True -> 8f1e5de4 False).
- Restored from fa6093c7 into builtins_modules.rs: live <data>/<alg> ctor
  shape (md5/sha family + blake2), alg_is_shake/bound_hasher_marker/
  call_hashlib_hasher block, native_attr digest/hexdigest/update/copy arms
  WITH the alg_is_shake guards (needed because fixed hashers now also carry
  <data>), the <hashlib.hasher.> marker router. Plus the _HASH type arms in
  interp.rs (3 sites: 6487-region cpb, __class__ region, cpb type arm) and
  builtins.rs (builtin_type arm + interned_type #38 dotted-name logic +
  weakref "ref" repr_text) — all present at fa6093c7, gone on main.
- Gates: classx5_hashlib_hasher_methods 1/0 GREEN; note the suite drives
  target/debug/ap-run-eval — rebuild ap-cli --bin ap-run-eval after engine
  edits or you test a stale eval binary (hit twice).

## #79 — deep_recursion_alloc_bound rc=-6 (commit bf3de5e4)
- Bisect (ap-run-probe /tmp probe, ~2-3min builds): be3a9321 PASS,
  3b995349 PASS, f032e49a PASS, 005d9990 ABORT. lldb: EXC_BAD_ACCESS
  code=2 (stack overflow) on the 256MB interpreter thread, top frame
  eval_expr.
- Root cause: NOT a missing recursion guard — 005d9990 added an INLINE
  UnicodeErrorValue (Value + 3 String + 2 i64) field to ExceptionValue,
  which rides in every Flow/Result across the recursive evaluator; every
  native eval frame grew and 800-deep recursion overflowed.
- Fix: `unicode_error: Option<Box<UnicodeErrorValue>>` (one word); all read
  sites auto-deref. GREEN on deep_recursion_alloc_bound (rootscan_gc_shim
  4/0).

## Silent-deletion audit (755863d0 vs parent 020978a1)
- 195 files deleted, 55 modified in the wipe; 188 of the deleted paths were
  re-landed later (fa6093c7 revert + T5 wave). Still missing at HEAD
  (content gone, no superseding change):
  - crates/ap-ce/tests/ce_t5pyfunc_units.rs (PyCFunction block identity/
    methoddef/get_self walk units — feature code exports_pyfunc.rs EXISTS,
    only the unit suite is lost)
  - crates/ap-ce/tests/ce_t5pystr_units.rs
  - crates/ap-ce/tests/ce_t5r10_units.rs
  - crates/ap-ce/tests/ce_t5reprdef_units.rs
  - plans/antipythony/05-ecosystem-t2/NEXT-T5-PYFUNC.md
  - plans/antipythony/05-ecosystem-t2/NEXT-T5-R10.md
  - plans/antipythony/05-ecosystem-t2/NEXT-T5-REPRDEF.md
  (the 4 unit suites' unique test fn names appear NOWHERE in the tree —
  re-land candidate; the 3 docs are session records)
- Modified-file audit (builtins.rs full diff vs fa6093c7): the only
  removed feature-comment sites were SUPERSEDED reworks (B2/F1 step 11
  str_derived_payload_pystr; print kwargs parse reorder), not deletions.

## #80 — NOT chased (setup-only per brief)
wasm_build_gate classes-pin lane-sensitivity: document-and-skip.

## Gates
- Per-issue gates green (see above).
- Named differentials (target-wsfix fresh dir): t5_forkexec 10/0, t5_ctypes
  7/0, t5_openfd 2/0, t5_cppfn 2/0, t5_release_chain_smoke 1/0,
  tier_mode 3/0, build_ext geom 8/0, stdlib_modules 52/0 (suite grew past
  the named 48 baseline — 0 failed). Torch chain: t5 suites green, still at
  its named stop (str-not-callable), no regression.
- Full workspace gate (target-wsfix fresh dir, helper bins DEBUG+RELEASE
  prebuilt): ran to completion after lane contention with sibling gates;
  164 suites; the only 2 failing targets were BOTH non-code:
  (a) hybrid_gate 6F = missing ap-aot-crt-hybrid staticlib in the fresh
      target dir (setup; `cargo build -p ap-aot-crt-hybrid` -> 7/0 GREEN);
  (b) bughunt_jitfix 1F = a sibling session's UNCOMMITTED interp.rs/
      exports_method_mem.rs WIP in the shared checkout — verified 20/0 GREEN
      at my committed HEAD in a clean worktree (/tmp/ap-myhead, since
      removed) and 1/0 at base 3731094e.
  Conclusion: committed tree is workspace-GREEN modulo sibling WIP noise.
  Per-issue gates: surr lib 10/0, classx5_hashlib 1/0, rootscan_gc_shim
  4/0 (deep_recursion_alloc_bound GREEN), fix_pass classx5 + full suite 0F.

## Process hazards hit
- rustfmt --check is dirty on TRUNK for these files — whole-file rustfmt
  mixes fmt hunks into fix commits; hunk-split staging used to keep the
  concern-split clean (fmt residuals = separate commit 872cf037).
- git stash + bisect checkout dance ate a working-tree state once
  (hasher splices regenerated from /tmp blocks); keep /tmp copies of splice
  blocks when bisecting with a dirty tree.
