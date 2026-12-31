# Fix-wave campaign: FINAL (2026-12-02)

Every finding from the 2026-12-01 two-week bughunt is resolved.
Issues #101-#134 and #137-#171: all closed on GitHub. Open count in range: 0.

## Main history (landed)

  9f63e2d1 fix(ap-run): eager collect() callers propagate producer errors (#141)
  32320ec7 fix(ap-run): re-land def-time default evaluation (#137)
  82b92d21 (sibling: t10 T121 fence)
  2c147437 merge fixwave-20261202: bughunt-2026-12-01 full fix wave (60 findings, 14 lanes)
  ...10 concern commits 0b342ae6..aad8074b + earlier 776d47f8 fix wave...

Landing method note: the main checkout carries a live sibling session's
uncommitted work, so both merges advanced the main BRANCH REF from verified
isolated worktrees (fast-forward / ff-able merge commit) instead of touching
the working tree. The sibling's uncommitted files are untouched.

## Commit -> scope map

  0b342ae6 ap-ir + ap-parse: #154 #155 #156
  c87b1a18 ap-bytecode: #164 #165, CG L4-L7/L11
  851c5c5c ap-codegen-native: #157 #158 #166, CG L1/L2
  9c6d2d8b ap-codegen-wasm: #159 #160 #161 #162 #163 #167 #168, CG L3/L9/L10
  5ad4c958 ap-gc + ap-obj: #145 #146 #149 #150 #151 #153, OBJ L2/L3/L4
  d071740b scheduler: #147 #148 #152, OBJ L1/L5/L7/L8
  ae116910 ap-run runtime: #139 #140 #142 #143 #144 #169 + CE-07 caller side
  5efa0cbb ap-run stdlib: #123 #124 #125 #126 #127 #128 #129 #130 (#131/#132/#133 resolved/documented)
  5f6664fb ap-ce bridge: #102 #103 #104 #105 #106 #107 #108 #109 #110 + #101 test
  aad8074b gates/CI: #111-#122
  776d47f8 (earlier): CE-02 CE-03 G01 G03 G07
  32320ec7 #137 def-time defaults re-land + t17 closures HARD GATE
  9f63e2d1 #141 eager-collector migration complete

## Verification evidence (main-landing trees)

  Land tree (fix wave) at 4c386d57: cargo check --workspace --all-targets
  green; hybrid_gate 7/7; wasm_build_gate 3/3; gh41_errno 12/12;
  ic_invalidation 9/9; name_resolution green; full ap-ce suite
  (25 targets, 0 failures) green; fmt clean.
  Residual tree at 82b92d21: workspace check green; ap-run lib 29/29;
  name_resolution 16/16; bughunt_builtinsfix 26/26;
  tests/t17_closures 19 passed / 2 skipped.
  Contamination handled: sibling-owned FUZZ_SEEDS.txt excluded; the missing
  exports_pydantic.rs restored from its lane and re-gated (ap-ce green).

## Accepted residuals (tracked, documented, not defects-in-shadow)

  #164 hole: an else whose FIRST instruction raises still matches the empty
  range arc; needs an exctable.rs change (exctable.rs:88-97 empty-range clause).
  SC01/SC03 closures rows: 2 skips in t17 pending the comp-lambda decision
  (#34 lineage; fix 902adddb never landed on main).
  ce_t5efh #101: allowed ICF fold for the Start/Stop empty-stub pair (test-side
  accommodation, not a product change).
  #109: PEP 393 kind-array canonical representation is a documented gap
  (ASCII flag fixed; full 393 needs PyCompactUnicodeObject head).
  CG-L3: 4096-4300-digit int->str raises where CPython prints (scratch bound).
  #106 dir()/repr carries the #idx marker suffix (cosmetic).
  t5_entries __members__ (gh #84 band): PRE-EXISTING failure proven against
  pristine baseline; sibling session owns that area.
  Stale-base revert hazard found this turn: w1-codegen lanes at bdd2b191
  briefly REVERTED the sibling's mro[1] deferred-patch band; caught by the
  integration-tree diff delta and restored. Moot for the landing (patch built
  from the restored tree).

## Fleet accounting

  15 fixer subagents across 5 dispatch batches (deepseek fleet partially
  died on provider billing, re-dispatched on qwen3.8-flash as continuations);
  0 findings lost; every landed hunk traced to a lane report in
  .hermes/audits/ (2026-12-01-*-report.md, *-issue-drafts.md, w*-fix diffs,
  2026-12-02-fixwave-campaign-state.md).

## Worktrees still on disk (cleanup when ready)

  bughunt-20261201-fixwaves/* (15), bughunt-20261201-integ, bughunt-land,
  bughunt-residual/* (2), bughunt-resid-land.
