# memperf Wave M3 — session record (2026-11-28)

Branch: `fix-memperf-m3` (worktree `~/.git/worktrees/leaf-memperf-m3`,
base `main` @ 8b853a2). Four items, one leaf. Gates green first-hand in
this worktree; probes byte-exact vs CPython 3.14.7
(`/opt/homebrew/bin/python3.14`).

## Commits (concern-split, explicit paths)

| commit | item |
|---|---|
| c2724b4 | cherry-carry: F9 del-local + A9 comp-lambda free-var wiring (from fixwave 644bfed) |
| 8b2892f | the four ap-run pin suites the carry needs (from fixwave 15d1012) |
| a6b15fa | L12 interned name keys (frame.rs lookup paths + interp.rs hot probes) |
| beb770a | L08 IntVal native i128 fast path (ap-ir verify.rs fold machinery) |
| dff0b0c | L10 + L03 hygiene: PENDING_GEN_ERROR remove-on-retire + dead sys_modules_value deleted |
| (this)  | L11 design doc plans/memperf/L11-cell-arena-design.md (DESIGN ONLY) |

## Item evidence (before = release binary @ base 8b853a2, /tmp/m3-baseline)

### L12 — interned name keys at the hot lookup sites
- Sites: frame.rs lookup (class-ns probe, globals retry loop — the old
  shape re-minted a fresh `Gc<PyString>` + full siphash PER RETRY, up to
  1000 for an absent name); interp.rs lookup_name builtins probe +
  module-globals fallback + 20 attr-get probe sites.
  Adopted `ap_obj::value::interned_str_ref` (the g3 helper, value.rs:36-57).
- Write paths (class-ns set, `__setitem__` call arg) deliberately keep the
  fresh mint: dict-subclass `__setitem__` receives the key object, key
  identity on stores is observable (EnumDict member tracking).
- Evidence: globals-heavy loop probe (`probes/m3_hotname_perf.py`,
  300k global reads): wall **0.128s → 0.114s (-11%)** across 3 runs each;
  closure-heavy loop unchanged (0.094 → 0.092s). RSS unchanged at this
  scale (the win is alloc-rate/GC-pressure, cf. M14's note). Byte-exact:
  `probes/m3_name_probe.py` (15 sections: locals/cells/class-ns/globals/
  builtins/NameError/UnboundLocal text/del-global/comp/walrus/exc reads/
  checksum/attr-miss/lambda/nonlocal) diff-clean vs CPython before AND
  after; `name_resolution_differential` suite green (24/24).

### L08 — IntVal native i128 fast path
- Site: ap-ir verify.rs fold machinery — `IntVal { neg: bool, digits:
  String }` round-tripped decimal strings per fold node (from_i128
  to_string, to_expr parse-back). Now an enum: `Small(i128)` fast path
  (checked arithmetic in big_add/sub/mul/floordiv/mod, digit-string only
  for >i128 or overflow-promote), `Big { neg, digits }` beyond i128;
  `normalize()` demotes fold results that fit back to Small so chains
  stay on the fast path. FOLD_INT_DIGIT_CAP / FOLD_POW_BIT_CAP unchanged.
- Evidence: ap-ir suite **43/43** (10 unit + 33 verify); compile-time
  fold probe `probes/m3_fold_probe.py` (21 constant-op shapes incl.
  2**100, 2**127, >i128 literals, mixed div/mod/pow/shift/bitop/str-repeat)
  diff-clean vs CPython before AND after; boundary probe
  (`/tmp/m3_edge_fold.py`: i128::MIN, MIN//-1, MIN%-1, MIN-1, ±2^127
  edges) diff-clean after.

### L11 — DESIGN ONLY (the doc is the deliverable)
- `plans/memperf/L11-cell-arena-design.md`: per-code-object cell-slot
  arena — shared interned-index + per-frame slot Vec with
  Empty/Bound/Escaped entry enum (escape-time Arc/RefCell promotion),
  frame-drop lifetime analysis, 6 byte-exactness invariants, 3-phase
  migration sketch, expected effect (~3MB/1k → flat), risks. NO code
  change for this item.

### L10 — PENDING_GEN_ERROR remove-on-retire
- Sites: `remove_pending_generator_error_for(fiber_id)` (new, interp.rs);
  wired at resume_live exhaustion-retire (AFTER the Return arm's take
  returns None) and gen_close's Ok(_) arm (close consumed the exit).
  The take-succeeded paths leave no slot by construction.
- **Gate-found bug during this item**: the first placement swept BEFORE
  the Return arm's take — deleting the staged error the resumer was about
  to surface (generator body-raise relayed as clean StopIteration; caught
  RED by `probes/m3_gen_hyg.py`, repaired, re-verified GREEN). Placement
  is now documented in-code at both call sites.
- Evidence: 12-shape generator probe (close mid-stream, abandon+gc,
  nested relay, throw late/fresh/pre-start) diff-clean vs CPython on both
  ap-run-eval and ap-run-probe.

### L03 — dead sys_modules_value deleted
- importer.rs `sys_modules_value()` (fresh-dict snapshot, v0): zero
  callers re-verified with a full-tree grep immediately before deletion.
  Live readers `sys_modules_values_pub` / `sys_modules_get` untouched.
- Evidence: tree compiles; import_differential + import_guard_differential
  green post-deletion.

### Carry: F9 + A9 cherry-pick (c2724b4) + pin suites (8b2892f)
- F9 (del-local keeps unbound slot): **verified GREEN** —
  `x=1; def f(): x=2; del x; return x` reads UnboundLocalError byte-exact;
  f9 pin green. STALE-BINARY GOTCHA hit once more (the 02:22 antipythony
  bin predated the cherry-pick; fresh build flipped the probe).
- A9 (comp-lambda free-var wiring): cherry-picked but **inert on this
  tree** — the pin still RED. Root-caused (APX_CLOSURE_DEBUG): the A9 arm
  sits inside `if let Some(scope) = entry_scope` and the lambda's scope
  classification lookup MISSES — the runtime builds lambda_scope as
  `{frame.scope_path}.<locals>.<lambda>` while the lowering's table keys
  are `<lambda>` (module level) / `maker.<locals>.<listcomp>.<locals>.
  <lambda>` (comp level; the comp pseudo-frame carries the parent's
  scope_path with no `<listcomp>` segment). The fixwave tree passed the
  pin on its own base. The comp-lambda scope-path modeling is a
  PRE-EXISTING frontend classification gap, filed for the frontend owner
  (exact lookup strings in .hermes/audits/m3-interim-f9-a9-notes.md).
  Not an M3 regression; the carry is a strict improvement (F9 half green,
  A9 arm harmless-when-hit).
- The 4 bughunt_* suites (builtinsfix 10, gcfix 2+1 timeout, gcfix_slice 5,
  interpfix 7) FAIL at CLEAN HEAD identically — they encode fixes from
  OTHER fixwave commits (1395545 builtins, e116519 gc, 6008f59 wasm) not
  in main. They are the fixwave branch's regression battery and merge
  with it; not an M3 gate.

## Gates (first-hand, this worktree, helper bins pre-built)

- `cargo test -p ap-run` (17 differential + name_resolution +
  fix_pass/ic_invalidation with `target/debug/{ap-run-eval,ap-run-probe,
  antipythony}` + release bins): **17 suites, 209 passed, 0 failed,
  1 ignored** (bughunt_* suites excluded per the note above — same
  failures at clean HEAD).
- `cargo test -p ap-obj`: **6 suites, 72 passed, 0 failed**.
- `cargo test -p ap-ir`: **43 passed, 0 failed** (10 unit + 33 verify).
- `cargo test -p ap-run --lib`: **17 passed, 0 failed**.
- Byte-exact probes vs CPython 3.14.7: m3_name_probe (15 sections),
  m3_fold_probe (21 shapes), m3_edge_fold (16 boundary shapes),
  m3_gen_hyg (12 generator shapes) — all diff-clean.
- rustfmt --edition 2021 on every touched file; zero `unsafe` on '+'
  lines (pre-commit unsafe-gate clean on every commit).
- ONE cargo lane; CARGO_BUILD_JOBS=4; CARGO_TARGET_DIR=$PWD/target.

## GOTCHAs hit (for the next leaf)

- STALE BINARY (3rd+ occurrence): always `ls -la` the bin mtime before
  probing a fix; an incremental "Finished" line is NOT a relink.
- `git stash pop` across a cherry-pick conflict leaves UU state + can
  resurrect SIBLING stashes from the shared ref — verify `git status`
  and `git log --oneline -1` after every stash dance; this session
  recovered the hygiene work from a dangling stash commit (fsck) after a
  pop-conflict drop.
- When a "cleanup" sweep touches a resumer handoff protocol, probe the
  ERROR-RELAY path first (this session's L10 sweep-before-take deleted
  the pending error the resumer was about to raise).
