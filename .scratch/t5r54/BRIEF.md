# Leaf brief: T5 R54 - numerictypes scalar band continuation (gh #600)

## Mission
R53 diagnosed but did not advance the stop (budget end, honest
NOT-ADVANCED verdict). Continue from its preserved WIP + priced fix: make
the fetch-face arm actually fire for the scalar tokens, move the stop, and
iterate toward NUMPY-OK.

## R53's diagnosis (verified; read REPORT.md + the WIP first)
- Work preserved UNCOMMITTED in /Volumes/tmp/apwt/t5r53 on branch
  fix/t5-r53 (7 files, ~520 lines, fmt-clean, builds clean, dtypes band
  17==17 intact, zero signal exits). INHERIT IT - do not redo.
- Root cause: the scalar tokens' mint-time tp_name is UNREADABLE on this
  image (R47 trace: six `foreign-type class-token mint name=<???>` rows),
  so tokens synthesize as `<???>` and no registry records them - every
  identity/registry gate in the R50 face misses. ALSO: the numerictypes
  ns rows are PYTHON stores (numerictypes.py:606 `globals()[key] =
  allTypes[key]`), not C attr stores, so the R41 C-store seed faces never
  fire (r41 NOTE count = 0 at the stop).
- R53's priced fix (~one build cycle), pick one:
  (a) seed the (block -> spelling) registry at the allTypes-dict
      construction (typeinfo v.type crossings carry the ns-row spelling
      through a block->name side channel at to_value mint), or
  (b) gate the GETATTR on the module ns key already in hand at the fetch
      site (`nt.float16` - the getattr receiver identity maps to the ns
      row) and answer the marker there.
  R53 recommends reading both against the WIP skeleton (which already has
  seed arms at module-ns-set / SetAttr / store_global / subscript_set)
  and choosing the one the trace supports.
- numpy version note: R53 staged numpy 2.4.6 (venv drifted from 2.4.3);
  band shape unchanged. Pin whichever the venv has; record it.

## Tasks
1. Read .scratch/t5r53/REPORT.md + the WIP diff (git -C /Volumes/tmp/
   apwt/t5r53 diff) + the R50 landed face (9a73a9ad) + R52 commit
   (1da5539a). Verify the stop is still live on current origin/main
   first (walls dissolve as siblings land).
2. Implement the priced seed fix on top of the inherited WIP; every face
   must stay BuiltinFn-kind, probe-before-deref, NO TypeRef synthesis.
3. RED-first: R53's pin file (t5_r53_scalarmethod_differential.rs) is
   RED on parent and in the WIP - finish making it GREEN (fetch face +
   stop-moved rows).
4. Waves with full gates: probe 3/3 release AND debug at the NEW named
   stop (or NUMPY-OK); t5_numpyexec 11/0, t5_strdtype 11/0, t5_addtype
   10/0 (x2, fresh test binaries); dtypes band 17==17 A/B; numpy .so
   sha stock (record - R53 saw d9c3921b-era stock on 2.4.6); zero
   SIGSEGV/SIGBUS.
5. If NUMPY-OK reached: re-run the full #600 chain (t5_npband too) and
   report the complete table.

## Discipline (binding)
- Load skill software-development/antipythany first (skill_view). Fence
  every antipythony run; oracle /opt/homebrew/bin/python3.14 absolute;
  mtime-verify binaries before probes; export CARGO_TARGET_DIR
  explicitly in EVERY cargo invocation.
- Worktree: INHERIT /Volumes/tmp/apwt/t5r53 and branch fix/t5-r53 (the
  WIP is already there, uncommitted). Commit when gates are green
  (pathspec, fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag if the
  hook demands); nothing to main. Fresh target dir:
  CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r53b (absolute; disk 56G
  free) - or reuse /Volumes/tmp/aptarget/t5r53 if its artifacts are
  consistent (verify mtimes first).
- Report EARLY and APPEND to the SAME file:
  /Users/caimlas/git/antipythony/.scratch/t5r53/REPORT.md (append a
  `## R54 continuation` section).
- Budget: 3h wall.
