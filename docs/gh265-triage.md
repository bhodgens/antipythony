# gh #265 triage — ap-conform pre-existing fails (gc018, s016, s031)

Triage date: 2026-12-08. Method: detached read-only worktree off origin/main
(`git fetch` first; HEAD 7fc3f5c2). Reference: `/opt/homebrew/bin/python3.14`
(3.14.7 — printed per skill rule). Runner: `ap-conform run` (own crate, debug
build, fresh `target-r20` — no shared-target artifact trust).

## Case findings

### gc018_unraisable_source_echo_strip — REAL BUG — FIXED on fix/265-conformfix (2d2def1b)

- Reproduced at stdout byte 81: report echoed
  `Outer.<locals>.Inner.<locals>.Deep.__del__`; CPython prints
  `Outer.Inner.Deep.__del__` (`<locals>` only after FUNCTION scopes).
- Root cause: `Stmt::LocalDef` (crates/ap-run/src/interp.rs ~2138) builds the
  FnEntry qual from `frame.scope_path`, which embeds `<locals>` between class
  components (needed for scope_of matching). The class-frame qualname branch
  from 6f04e4d9 (issue #2, traceback byte-exactness) was silently deleted by
  parked-WIP 755863d0 and never re-landed (defaults were re-landed in
  32320ec7, the qualname branch was not).
- Consumer: `report_unraisable` (crates/ap-run/src/gcsupport.rs:628) reads
  `interp.fn_entry(id).qualname` — the gc009 source-echo trim fix (764ad5b)
  is present and correct; only the qualname was wrong.
- Fix (29 lines, 2 files): `exec_class_def` (crates/ap-run/src/classes.rs
  ~1228) seeds the class-body frame's `qualname` with the true dotted chain;
  `Stmt::LocalDef` joins `frame.qualname` for class-body defs. scope_path
  untouched (closure fixtures 02.04/s013/s024 unchanged).
- Gates on the fixed tree: ap-conform gc **20/20** (gc018 byte-identical);
  classes_differential 37/37, gc_differential 10/10, fix_pass_differential
  20/20, name_resolution_differential 34/34, gh212_os_posix_differential 15/15;
  values 53/53; fmt drift set identical before/after.
- Known-remaining (verified identical on the base binary, OUT of scope):
  stdlib s047 (importlib.util.spec_from_file_location None), tb001
  (issue-#2 co_name reversion), classes c002 (mappingproxy TypeError +
  `Outer.Inner.__qualname__` attr face), c030/c031 (metaclass hook rc=1).
- Residual known gap (documented, NOT fixed here): the `__qualname__` ATTR
  face of class-body functions still returns the bare/local shape
  (`Outer.Inner.m.__qualname__` → `Inner.m`; CPython `Outer.Inner.m`) — the
  classes.rs:1706 requalify uses `t.name`, and TypeObject.qualname comes from
  `qualname_for` (classes.rs:1971, `class_qual_prefix` is never seeded). The
  gc018 ap-conform row does not read it; a separate leaf should fix
  `qualname_for` to reuse the same chain.

### s016_collections_abc_isinstance — REAL BUG — ALREADY FIXED on main (no action)

- FAILS at the perf-campaign base 6da29bcf (2026-12-04): `abc_mod.rs` absent;
  vendored abc ran the `_py_abc` fallback (no `_abc` accelerator), so the
  registered-integral isinstance row answered False (`s016 flipped a
  pre-existing False to expected True` per 7c37b1df).
- PASSES at the current tip: 7c37b1df (gh #97 _abc accelerator, landed
  2026-12-07) flipped it. Verified byte-identical stdout+stderr+rc=0 on the
  fresh origin/main build. Gate tables in PERF-P10-* simply predate that fix.

### s031_numbers_abc — REAL BUG — ALREADY FIXED on main (no action)

- Same story: red at 6da29bcf (abc instantiation enforcement missing —
  `_abc_init` did not compute `__abstractmethods__`, so `A()` did not raise
  the CPython-exact TypeError), green after 7c37b1df. Verified PASS on the
  current tip via ap-conform (10/10 in the s03 slice, 52/54 stdlib overall
  with only the two out-of-scope fails above).

## Deliverables

- Branch `fix/265-conformfix` pushed to origin (2d2def1b): gc018 fix, 29
  insertions across crates/ap-run/src/interp.rs + classes.rs. gc018
  differential row goes green on it.
- This file documents the triage + the accepted-divergence-register-worthy
  notes for the remaining pre-existing fails (s047/tb001/c002/c030/c031)
  discovered while gating.

## Umbrella note (gh #262)

Of gh #265's three rows: gc018 = real bug, root-caused and fixed on
fix/265-conformfix (merge + re-verify on the merged tip); s016/s031 = real
bugs already closed by 7c37b1df on main — the perf-leaf gate tables were
simply generated against the pre-#97 base, so the "3 pre-existing fails"
carve-out is stale and the suites should now read gc 20/20 and stdlib 52/54
(s047+tb001 are NEW pre-existing fails on the current tip, not covered by
gh #265's original three).
