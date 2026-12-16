# REMAINING SCOPE — handoff-completion campaign (2026-12-12)

Owner directive: completion of ALL work in HANDOFF-2026-12-12.md. This
register is the source of truth for what remains; updated in the same
commit that merges a wave. Orchestrator session: fix/91-sharedtarget
parent (deleg_9cec48c0 wave 1, deleg_a528f893 wave 2).

## In-flight (7 lanes)

| lane | branch | handoff item | verification path |
|---|---|---|---|
| Linux port (gh #381, filed this session) | fix-381-linux | item 1+2 | parent runs CT 140 build after landing |
| gh #366 residue J1/J2 + emit() lowering coverage | fix-366-j1j2 | item 4 | bench rows + differential A/B |
| gh #368 vendored _py_warnings NameError | fix-368-warnings | stdlib sweep | ast_getattr_leak_fence + A/B |
| fix-stdlib-sweep2 merge ruling (read-only) | audit-stdlib-sweep2-ruling | item 6 | orchestrator merges STILL-NEEDED rows |
| T5 R34 save-slot provenance | fix-t5-r34 | item 7 | R34 doc + honest-negative rules |
| gh #359 comp-anomaly pin+fix (PC Phase 0) | fix-359-comp | item 3 precondition | tier1/t08/race-stress + A/B |
| gh #364 S3 fused single-alloc mint | fix-364-s3 | item 5 | bench + join canary + A/B |

## Queued (dispatch-ready after in-flight lands)

1. Phase 2 PC campaign (14-18 leaves per DISCOUNT-TIER-PLAN.md §3) -
   unblocked when fix-359-comp proves the anomaly pinned. PA-lite and
   J1 already landed on main; PC rides the promoted route.
2. Linux verification build in bastion CT 140 (parent-only, ssh bastion
   sudo pct exec 140) + then CT 140 becomes the second build/gate host
   (handoff item 2, option a).
3. Optional bench regen (item 8) after perf lanes land: gen_report.py +
   commit; README embed follows bench_report.json.

## Landing queue (gates done; merge builds + post-merge A/B in flight)

- LANDED TO MAIN (sequential): a86faf98 (#359/#364/#366), 20dcb797
  (#381 -lsystem), 025e8ac8 (#368), 18f3943b (#381 errno accessor
  __error/__errno_location per-target - CT 140 found this THIRD Linux
  class post--lsystem), 425ebe2f (#389 fast_bound_mint func marker).
- gh #389 CLOSED with evidence. gh #381 errno residual LANDED (18f3943b)
  and ACCEPTED: CT 140 build BUILD_EXIT=0 + binary smoke (version /
  format probe / errno OSError dialect via __errno_location). Linux
  x86_64 is fully green; CT 140 = second build/gate host (item 2 DONE).
  Acceptance comment posted on #381. 425ebe2f (#389) rides the next CT
  pass (it post-dates this build; macOS gates green on it).
- #382 follow-ups LANDED: cf179b0b (merge fix-382-residuals 6 commits -
  sweep-corrected loader/builtins/doc rows + SourceFileLoader route,
  gh382_residual_faces_differential 13 tests, dir() __annotations__,
  os.sysconf darwin table (fixed import pdb), path-stream write-through
  + UserNext snapshot drain (fixed importlib.metadata)). Gates: probe
  byte-identical vs CPython, 13/13 + 60/60. CT 140 pass running
  (proc_3db4a5853ab9). Known pre-existing residual: third
  entry_points(group=) returns [] (gh222) - left for a dedicated leaf.
- PC stage 1 LANDED: 4a1df66d (merge fix-pc-s1-unbox). tier-1 getitem
  146->124 ns/op (1.18-1.20x, row 0.17->~0.205x). Gates all green
  (tier1 15/80t, codegen-native 27 bins, race-stress 10/10, t08
  194p/428xf/0f, 8-suite differential, claim-count parity). Target
  band miss disclosed (stale receiver-mint pricing); residual floor
  = try_lock + mask-resident probe = stage-2 territory. Salvage
  pipeline worked: disk-full death -> WIP salvage -> audit ->
  verification -> land.
- BENCH REGEN (item 8) DISPATCHED: branch bench-regen-20261212, full
  64-row run on 4a1df66d + charts via committed generators + delta
  table vs 3c26c57c. Anti-wedge rules in the brief.
- CT 140 pass of cf179b0b running (proc_3db4a5853ab9); 4a1df66d next.

## Completed this session (evidence)

- Handoff item 6 (stdlib-sweep2 ruling): DONE - merge NOT warranted;
  audit doc on branch audit-stdlib-sweep2-ruling; 4 residuals filed
  as gh #382; fixer lane fix-382-residuals dispatched (read-only
  ruling leaf sa-3-5d54c5e5 completed).
- Handoff item 7 (T5 R34): DONE - GATE NOT MET (honest negative).
  Provenance chain NAMED as foreign numpy machinery
  (PyUFunc_FromFuncAndDataAndSignatureAndIdentity+0x898 ->
  add_and_return_legacy_wrapping_ufunc_loop+0x50 ->
  PyArray_NewLegacyWrappingArrayMethod -> get_initial_from_ufunc ->
  PyArray_Pack); pc block origin=new_handle. No slot our wire owns ->
  no repair landable per R33 gate rule. Doc: NEXT-T5-SCALAR-R34.md on
  branch fix-t5-r34; instruments stashed ("r34 WIP"), .so sha
  700142ac verified before+after, all suites at baseline.
- gh #381 filed (Linux port, 33-error table) - handoff item 1.

## Handoff completion (2026-12-12) + post-handoff rounds 1-2

PC STAGE 3 COMPLETE (2026-12-13, plan tree plans/pc-stage3-region-loop/):
- All 6 children landed on main: gate tests (aa10da27), C1 predicate
  (783ac891), DeoptKey (6cd74818), iternext-seam close-out (fc23ccf7),
  Wave C wiring + kill-switch seam (4e2956d2), Wave D gates+bench
  (5194ff65), tracking close-out (98f2220b).
- Verdict DISCLOSED MISS on the band: fused shape 93.6 vs 95.7 baseline
  (noise) / CPython 37.9 (row ~0.40x). Root cause confirmed source+runtime:
  no DictGet VALUE feedback site + infer.rs has no DictGet typing arm +
  bare-get emitter seam absent (h_dict_get_bit_t = IsNone bit only) ->
  compile_tier1 returns None on the production shape; unit pins pass on
  synthetic Mono snapshots only.
- Kill-switch A/B: byte-identical both states, 33 bins/216p/2f (the 2 REDs
  are exactly the disclosed partials). gh222 17/17, stdlib 60/60,
  pp2/loopbody/smirow green. Claim parity 419328 both legs.
- FOLLOW-UP LEAF 03-B (priced, exact requirements in tracking table):
  Mono(Dict,IntI64) VALUE feedback site + bare-get emitter VALUE seam +
  t3 harness independent-steppers fix. These unlock fused formation on
  production shapes.

Post-handoff round 1 (2026-12-13):
- gh #391 fixed + CLOSED: fast_bound_mint dotted func-wired markers
  for dict/list/set families (00619dde; gh #389 family closure).
  Pushed through main (94de2023 lineage). gh222 17/17.
- PC stage 2 LANDED (honest partial): inline smi-row probe emission
  infrastructure (sub-b raw-word serve + sub-c emitter, gates all
  green). Bench miss disclosed: mono-row design cannot own the
  6144-distinct-key shape (#176 abstain, hash modular not identity);
  levers recorded = mk-multi-key inline + stage-3 region-loop fusion.
- Batch disposal DONE (see below).

ALL 8 HANDOFF ITEMS DONE:
- gh #391 filed + fixer dispatched (entry_points(group=) empty-list;
  parent probe: cp 51 entries vs impl 0 on the group path).
- PC stage 2 dispatched (fix-pc-s2-inline-probe; 2a try_lock / 2b
  probe walk / 2c unboxed clone; target ~60-80 ns, row 0.30-0.40x).
- Batch disposal DONE: 13 worktrees removed (all clean+merged per
  disposal rule), 5 merged remote branches deleted
  (fix-382-residuals/368/359/381/364-s3), 16 aptarget caches removed.
  /Volumes/tmp: 100% peak -> 54% (108G free). Kept: dirty/ahead
  worktrees (fix-366-j1j2, fix-364-s3, fx380, bench-close2, landing-
  wave, scope-register, fx-t5r34/r35/r36, fx-dictfloor, fx365b, fx366,
  fx390 - sibling-owned or active), remote branches with unmerged
  content (bench-regen-20261212 docs, fix-389-pystrfmt 1 commit
  superseded-content reference, fix-366-j1j2 1 commit, fix-t5-r34 8
  doc commits, scope-register), aptarget caches of active siblings
  (fx-dictfloor 8.8G, fx-t5r35 4.5G, fx365b 7.6G, fx366 7.5G, fx390
  7.1G, landing-wave 4G).

ALL 8 HANDOFF ITEMS DONE:
1. Linux issue #381: filed + all 3 classes fixed + accepted (CT 140
   green). 2. CT 140 = second build/gate host, proven. 3. PC go:
   Phase 0 closed, stage 1 landed 4a1df66d, stage 2 priced. 4. join
   lane: a86faf98. 5. json S3: a86faf98. 6. sweep2 ruling: gh #382
   landed (core 9f1e9ac8 + follow-ups 29dbbdae lineage). 7. T5 R34:
   honest negative, R35 priced. 8. bench regen: LANDED 29dbbdae -
   45/15 -> 48 PASS / 12 FAIL (+3: md5-48K, sha256-1M, split-48K via
   #366; join 0.726->0.808; no PASS row regressed; P09 flat as
   expected on Tree+PA-lite route).
Main this session: a86faf98 20dcb797 025e8ac8 18f3943b 425ebe2f
cf179b0b 4a1df66d 29dbbdae (+fleet commits). Post-handoff priced:
PC stage 2 (inlined probe), gh222 entry_points leaf, gh #381 CT pass
for the last two tips.

## LINUX-PORT CAMPAIGN COMPLETE (2026-12-16)

The iterate-until-green loop from the handoff closed every first-exposure red,
each landing fixing exactly one class. Final lineage on main: fb0ddc24 ->
1041d106 -> 4efc3988 -> ... -> 588c6c48 -> a601d367 (full list in git log).
Closed with ubuntu-verified evidence: #402 (FromSpec MRO rooting + ml_doc
readback), #405 (ryu float repr, toolchain-independent ties), #408 (os-face
surrogate fence + fsencode band), #409 (tempfile version-skew gate),
#414 (glibc nl_langinfo/LC_* band), #415 (re-OSR off-by-one, composing
fixes 11d73d09+588c6c48). Also landed in the loop: kqueue/posix/locale/
addtype suite platform gates, the va_list O!/O& by-value fix (c21b1287),
the leaf-18 env-race serialization (a601d367). #404 (UFORMAT %d) fixed by
the fleet (46f8bdbd). OPEN: #416 (sys.executable darwin constant + gh228
identity-pin skew) - fixer in flight (fix-416). Wave-7 leaves all closed:
leaf-15 verified (fleet fixed f4a07d2e), leaf-16 verified-negative
(c95863cb closed loop3d), leaf-17 measurement (warm deficit was harness
artifact; the one real deficit = loop3d warm tier-1 call-boundary path,
priced), leaf-18 mono-call landed (disclosed ~1-2% = dispatch-shortcut
floor), leaf-19 dictget arm landed (row stays dispatch-floor bound by
design), ecosys-t3 zero-diff (F-STRUCT-1 already fixed; pydantic S2 GREEN).
The T5-stack merge (R40-R48B) landed via the fleet. Owner rulings executed:
T121 re-baseline GO recorded.

## OWNER GO RULING (2026-12-15 ~23:00 MST)

'completion of all scoped work' - this doubles as the GO ruling for every
owner-gated item in scope per the fleet rule: T121 gate re-baseline adoption
(re-baseline to >=1.0x RELEASE + sized leg), any dispatch-ready priced steps
in the fused-loop/eco trees. Recorded here so later turns do not re-ask.

## WAVE 7 DISPATCHED (2026-12-15 ~23:07 MST, deleg_da72417e)

6 parallel leaves, own worktrees under /Volumes/tmp/apwt/, root-disk targets:
- fl-leaf15: warm-widen strict tier-1 fix (VERDICT item 1; RED pin flip)
- fl-leaf16: loop3d BitAnd - VERIFY-FIRST (fleet leaf (a) c95863cb may have closed it)
- fl-leaf17: warm-vs-cold install-cost decomposition (VERDICT item 5, measurement-only)
- ecosys-t3: F-STRUCT-1 from-import ordering (T3 S2 wall, sys.modules-before-__getattr__)
- fl-leaf18: mono-call admission + emitter (VERDICT item 4; leaf-10 unsoundness binding)
- fl-leaf19: dictget typed dict arm (VERDICT item 6; D4 advance discipline binding)
Landing parent-side as each completes; disposal per campaign rules after landing.
Also in flight: CI 49731076762 on 6d884786 (CLOCK band split) awaiting green to close
#402/#405/#408/#409.

## POST-CLOSE-OUT ADDENDUM (2026-12-15 late)

- gh #402 root-caused + landed 1041d106 (slots.rs FromSpec empty-base rooting in the
  object TypeRef) on top of the fleet's fused-loop leaf 10 (27a36cd3). t5_docstr 10/10
  locally; ubuntu CI run 49677537884 is the final gate.
- STASH INCIDENT (owner call pending): the fix-402 leaf's A/B stash-pop applied a
  foreign 'WIP on fix-402' stash (base 4efc3988; exports_pyfunc/slots/format/
  mbc_tables). Reset out; applied diff preserved at
  /Volumes/tmp/apwt/fix-402/.foreign-wip-recovered-402.patch (+ .STASH-RECOVERY-402.md).
  Looks like T5 R-round lineage - recoverable from the patch or git fsck unreachable
  commits. Other stash entries untouched.
- Worktree/branch/scratch disposal complete: 13+13 worktrees, 8+ merged remote
  branches, ~28 target caches; register branch scope-register-2026-12-12 @ 82a6b02b.

## FINAL CLOSE-OUT (2026-12-15)

CI GREEN on main @ 4efc3988/6c87bad1/9fd01b15 lineage (the iterate-until-green loop):
- Landed this campaign on main: stage-3 plan tree + 6 leaves (aa10da27, 783ac891,
  6cd74818, fc23ccf7, 4e2956d2, 5194ff65, 98f2220b), leaf 03-b (15a3550a lineage),
  gh #391 (d1b35498), gh #393/#394 (aaab16b7), probe_bin config-read (e4d23200),
  fence re-price restoration + cc-flags platform-split (85f999e7, 6c87bad1, 4efc3988),
  unsafe baseline (0335e6f3), zlib gate (77512fc6), gh212 gate (655e2b09),
  gh338 fw3 gates (2acebabc).
- Issues closed: #381 #382 #384-#398 as evidenced; open priced: #395 follow-up
  (linux heap profile), #398 (zlib upgrade), #401-adjacent t5_ctypes (fleet),
  t5_release_chain_smoke SIGSEGV (pre-existing, priced).
- PC campaign verdict: stage-3 infrastructure landed; fused-formation on production
  shapes = leaf 03-b follow-up (Mono value feedback site + bare-get VALUE seam +
  t3 harness steppers) - exact requirements in the tracking table.
- Disposal: 13+13 worktrees removed, 11 merged remote branches deleted, ~28 cargo
  target caches removed. /Volumes/tmp 100% peak -> 54-60%. Remaining trees: dirty
  (sibling-owned or active), T5 R-round lineage, my register.

## Linux CT status (final)

18f3943b ACCEPTED (BUILD_EXIT=0 + smoke). cf179b0b ACCEPTED (0 errors,
JSONDecoder + errno probes green). 4a1df66d ACCEPTED (uncontended
rebuild BUILD_EXIT=0, 0 errors, 8m28s; version + errno probe green).
Linux green through every code landing; 29dbbdae is docs/bench-only.
All recorded on gh #381.

- None remaining. Owner directive lifted the two gated items:
  Phase 2 PC go/no-go (item 3) = GO; json S3 (item 5) = GO (fused
  single-alloc slice only, unboxed-container table stays sequenced).

## Documented-envelope-limitations

- str.join 48KiB >=1.10x is provably out of reach without wrapper
  tier-1'ing (W4 row_min 1.0-1.05x; PC last rung or PD-lite re-scope
  to >=1.00x per DISCOUNT-TIER-PLAN.md §5 Phase 3).
- dict.build stays FAIL regardless of PC: comp pseudo-frame FB1 lane
  (gh #362 shape), not tier-dispatch.
- R34 repair is conditional: only if provenance names a slot our wire
  owns (R33 gate ruling). Honest NOT-NAMED is an acceptable completion.
- The 4 duplicate bench rows are the P09 bucketing collision — documented,
  not fixable by row deletion.
