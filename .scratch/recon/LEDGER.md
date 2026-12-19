# origin/main merge reconciliation ledger — sl/recon-main-510 @ aa1bece0 + 0e327518

64 conflict hunks / 15 files. Class key: **U**=independent union, **D**=true duplicate (better-superset side picked), **C**=semantic collision (reconciled + pin-proved).

## .github/workflows/ci.yml (1 hunk)
- H1 [U]: their gh #465 ENFORCE_ALL=1 posture + env block (all 33 battery legs blocking) ∪ our
  known-red-table-is-empty note. Theirs supersedes our tiering comment (empty table @ a85f93c7).
  Verified: `CE_S1_ENFORCE_ALL=1 bash scripts/ce-s1-battery.sh` = 33/0/0 rc0.

## README.md (2 hunks)
- H1 [D]: "Delivers today" date — HEAD (2026-12-19) newer.
- H2 [D]: T3/T4/T5 rows — HEAD verdict rows (CLOSED) are current truth; main's REACH/walls-mapped
  text is the pre-campaign stale state (replayed branch point). Kept HEAD; no main-unique stdlib
  notes in this hunk.

## crates/ap-ce/src/exports.rs (1 hunk)
- H1 [C→D]: PyLong_FromString base-0. HEAD forwarded base 0 to parse_base (which Errs on 0 —
  silent-NULL bug); main's explicit base-0 INFER arm (0x/0o/0b, bare-0 reject, else base-10) is
  the correct superset, mirrors builtins.rs int() base-0 dialect. Took MAIN.

## crates/ap-ce/src/exports_pyfunc.rs (1 hunk)
- H1 [U]: HEAD's is_pycapsule_block admission into is_non_ce_layout_block (gh #435 futex-wedge
  fix) survived; main simply lacked the line (they replayed #474/#478/#479 without it). Kept HEAD.

## crates/ap-cli/tests/build_ext_gate.rs (1 hunk)
- H1 [D]: weakdict line-token mask — HEAD's saturating_sub/is_ascii_digit is the overflow-safe
  superset of main's "0123456789" variant. Kept HEAD. Suite: facenames/weakdict pins green.

## crates/ap-run/src/builtins.rs (3 hunks)
- H1 [U]: sum() gh #459 comment + collect_result (identical call both sides).
- H2 [D]: gh #449 iscode arm — main's gh #502 bracket-strip version ('<frame>'/'<code>'/
  '<traceback>') is a strict superset of our <code>-only arm (CodeType alias kept). Took MAIN.
- H3 [U]: sorted() gh #502 producer-propagation comment (same code both sides).
- Post-merge routing (rule 2): main's #501-remainder reintroduced ONE shape arm
  `o.name.split('.').count() == 2` in the isinstance "function" row (came in via the
  1a658ac6 auto-merged context, not a marked hunk). Routed through
  is_builtin_type_method_marker per sl-510green. `grep count() == 2 crates/` = 0 now.

## crates/ap-run/src/classes.rs (17 hunks)
- H1 qualname band [D]: HEAD's gh #470 eff_name/eff_qualname reads are replayed by main as
  gh #526 (live-slot) + gh #486 dict-follow seam — main's version is the superset. Took MAIN.
- H2 gh #486 gate [U]: HEAD's is_static_type_payload/immutable_name_refusal helpers + the gate
  inside gh470_name_slot_set(interp,..) (campaign de9af5de, richer than main's 2e2e85e9
  gh486_* pair — roots ptr-eq + builtin_exc∧__module__ face + PatternError + gate-before-str-check).
  Kept HEAD; main's gh486_* helpers remain for their own call sites (8 refs, compile-clean).
- H3/H7 call signature [U]: kept HEAD (interp-threaded, needed by the gate).
- H4 Type-kind setattr refusal [D]: HEAD's type_obj_name_slot_refusal is the superset of main's
  gh486_is_name_slot arm (static-name list included). Kept HEAD.
- H5/H10 SimpleNamespace gates [D]: HEAD's sn_readonly_mro (gh #487 identity pair, poison-tolerant)
  supersedes main's bare-MRO-name gate (the campaign regression main never had). Kept HEAD.
- H6/H12 comment attribution [U]: merged '#445/#488'.
- H8 [U]: main's gh #523 GenericAlias setattr-reject band — kept (independent new).
- H9 [U]: HEAD poison-tolerant lock in mro read. Kept HEAD.
- H11 name-slot DEL refusal [D]: HEAD's name_slot_del_refusal covers statics+heap+LIVE face via
  eff_name — superset of main's inline gh486 version. Kept HEAD.
- H13 del-parity intro comment [U]: kept HEAD (bullets hang off it).
- H14 Type-kind delattr arm [U/D]: HEAD's arm kept — it contains the gh #497 _thread._local
  Opaque del arm (campaign, must survive) + equivalent set-shape refusal.
- H15 [U]: main's gh #508 OSError filename/filename2 materialization — kept.
- H16 [U]: main's gh #502 Descriptor descr_kind type2kind row — kept.

## crates/ap-run/src/interp.rs (23 hunks)
- H1/H2 frozenset slice_parts eq [D→C]: their e9169355 replay of our #491/#485 (order-insensitive
  matching + __eq__-raise propagation) is the superset of HEAD's zip-pairwise compare. Took MAIN;
  HEAD's non-raising early comment kept in H1.
- H3 union builder [C]: HEAD's monolithic make_union_pub (#467+#484+#485) vs main's canonicalize-
  once split (canonicalize_union_parts + make_union_canon + combined make_union_pub with the
  #467 str->FR seam FIRST). Took MAIN's trio (mrgwave2 combined resolution) — it carries the
  same #467 seam + #493 user_eq_public/values_eq dedup lanes. Region rebuilt from origin/main's
  exact text to remove the interleaved HEAD-body/MAIN-header splice the raw merge produced.
- H4 eval_binop dict-view early arm [C]: HEAD wired the campaign gh490 dict_view_setop family
  EARLY; main moved the family to gh490_* + wired later. Reconciled: HEAD's EARLY wiring kept
  (campaign posture, rule 2 "eval_binop early-arms") routed to the surviving gh490_dict_view_setop;
  main's later duplicate call sits behind it (unreachable-but-harmless? no — it stays for the
  values-vs-nonview deferral path; early arm returns Some only when it decides). gh490 battery
  12/0, union family 53 green.
- H5 make_union body [D]: took MAIN inline canonicalization (same body as make_union_pub).
- H6 marker __setattr__ receiver set [U]: HEAD's gh #488 module/namespace/class-receiver
  refusals kept (superset of main's UserInstance-only).
- H7 SN readonly gate [D]: kept HEAD (sn_readonly_mro identity pair).
- H8 module-receiver dup store [C]: HEAD already rejects Module earlier in the same arm;
  main's later duplicate Module-reject block was dropped on union (dead-code prevention).
- H9 make_union_pub call comment [U]: kept HEAD (API note matches combined signature).
- H10 [U]: main's gh #508 OSError args-trim kept.
- H11–H15, H17 super-threading [D]: took HEAD everywhere — main's raw
  interp.super_stack.lock()/pending_super_ctx fields no longer exist post #497 thread-scoping
  (frame.rs with_super_state API); HEAD's take_pending_super/super_pop/super_len API is the
  surviving shape (cross_thread_super 14/0, super_depth 16/0).
- H16 [U]: main's gh #501 NotImplemented type() arm kept.
- H18 comment [U]: kept HEAD.
- H19 suppress_context read [D]: main's filter-non-None shape is the superset (stored None also
  answers False). Took MAIN.
- H20 comment [U]: kept HEAD.
- H21 [U]: main's standalone UserInstance __suppress_context__ arm kept.
- co_varnames region [C]: HEAD's gh #449 4-bucket reorder vs main's gh #502 two-pass restructure
  — both fix the same layout; MAIN's (pos/kwonly/vararg/kwarg two-pass, gh #502 root fix) taken
  wholesale for the region (their replay of #449 plus kwonly-defaults face). inspect/nameerror/
  facenames batteries green.

## crates/ap-run/tests/* (3 AA files)
- dict_rebind/proptype/union_member_identity: HEAD adds gh #486/#487/#488 test fns, main side
  empty (the AA is add/add vs their pre-#486 file). Kept HEAD fns; main file also got
  union_equality_differential.rs (kept, auto-merged) — dedup verified, counts 26/32/15.

## docs/unsafe-baseline.txt
- Regenerated post-resolution (rule 6). vs HEAD: content rows identical (merge carries both
  sides' tagged sites; main's gh #486/#523/#508/#501 arms ride existing block-face posture).
  Gate ignores '#' header lines => drift 0.

## plans/stretch-ladder-202612/master.md (1 hunk)
- [U]: kept HEAD's full landed-row table; main's stale 481-super IN_PROGRESS row dropped;
  appended one MAIN-SYNC row for their landed waves (rule 8).

## scripts/ce-s1-battery.sh (auto-merged, post-fixed)
- Merge auto-picked main's KNOWN_RED table (6 rows, incl. literal g6_dynexc/pydantic_diff
  duplicates). Rule 5: table reset to EMPTY (campaign a85f93c7 + sibling's own #465 disposition
  at 9ec87c50 agree all legs green) + ENFORCE_ALL guard note. Battery 33/0/0 rc0 verified.

## vendored_stdlib/DEVIATIONS.toml (6 hunks)
- _pydatetime/stat.py/zoneinfo/_zoneinfo.py [D]: HEAD rows (sha matches on-disk; main's rows
  were the pristine->deviated clobber from their --fix on stale checkout).
- _pydecimal.py [D]: HEAD note (disk a0bb9630 == HEAD row).
- types.py [C]: disk = main's merged face (b9d64c1a, includes both gh #320 band AND main's
  #501 SimpleNamespace.__eq__) — re-declared deviated_sha256 to disk + union note (rule 4).
- annotationlib.py / collections.py / typing.py: auto-merged disk bytes advanced past BOTH sides'
  declarations (main-side new faces). Reviewed re-declare via hash-of-disk (manifest-only;
  vendored bytes untouched) — matches main's own committed rows. provenance --check OK (604
  files, 162 deviated, 0 problems).

## Gate results (merge tree)
- cargo check -p ap-run -p ap-ce -p ap-cli: rc0
- cargo fmt --check: clean (one blank-line drift from the region splice fixed via cargo fmt)
- ap-run --lib 37/0 | ap-ce --lib 29/0
- facenames_large_a 22/0 | async_with 24/0(+1 ign) | array 22/0 | dict_rebind 26/0
- union_member_identity 15/0 | union_fwdref 18/0 | gh456 20/0 | gh490 12/0 (HEAD count)
- proptype 32/0 | nameerror 20/0 | add_note 22/0 | bc_tb 18/0 | traceback_lifecycle 15/0
- list_cmp 18/0 (18 = HEAD+main matrix union; gate expected 12=HEAD, merged superset green) | cross_thread 14/0 | super_depth 16/0
- abc_coroutine 15/0 | gh418 battery 10/0 | stdlib_modules 60/0 | method_surface 42/0
- ce-s1 battery (ENFORCE_ALL=1): 33/0/0 rc0 | provenance --check OK | unsafe drift 0
- build_ext_gate 17/0 | union_equality (main's new suite) 15/0

## Corpus (release binary vs live CPython 3.14.7, --timeout 60)
values 53/53, classes 30/33, exceptions 18/20, gc 20/20, stdlib 51/55, threading 21/22,
tier1-transparency 19/19, fstrings 34/35 => **246/257** (baseline aa1bece0: 245/257).
Reds: c002, c030, c031, e002, e014, f33, s016, s025, s047, tb001, T109 = strict SUBSET of the
known redset-12. s036_struct_heapq_bisect flipped GREEN (main-side fix, also green on
fx-t5r53 main-side binary). ZERO NEW REDS.
T130-concurrent-gen-pull: 10s default-timeout artifact (runs 11-13s on ALL binaries incl.
main-side and campaign-tip); passes byte-exact at --timeout 60 — not a red.

## Post-merge reconciliation fix (s017 NEW-red, found + fixed during gating)
Merge-side collision: main's types.py binds NotImplementedType = NotImplemented.__class__
(the __class__ read arm answers the INTERNED NotImplementedType face on the campaign engine),
while type(ni) on the campaign route degenerates to object => `type(ni) is
types.NotImplementedType` split False ONLY on the merge (green at aa1bece0 both-ways-agree,
green on main both-degenerate). Root: the live `type(x)` dispatch is the UserClass-`type`
inline route (interp.rs ~13552) — main's #501 arms in builtin_type/class_protocol_builtin
never see it. Fix: NotImplemented arm added to that route (plus the builtin_type twin for the
call_builtin path), returning the SAME interned NotImplementedType face the __class__ arm
answers. Proved: s017 1/1 green, nameerror 20/0, gh456 20/0, build_ext_gate 17/0, union
family intact, corpus re-run as above.
