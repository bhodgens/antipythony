# Stretch-ladder 202612 - master orchestrator

## Goal and architecture

Close the gh #20 epic child set so the stretch targets move to their final
gates: T3 hermes-agent chat-turn (t3chat S0-S5 green), T4 fastapi (import +
GET-route driver green), and price+slice T5's Plan 10 S2 buffer tier.
Epic: bhodgens/antipythony#20. Issues: #437 #438 #439 #440 #441 #442 #443.

Scope register (binding for "what remains"):
`.hermes/audits/2026-12-17-stretch-ladder-scope.md`.

Anchor survey frozen at `ce85c1ef`; anchors from
`.scratch/survey-anchors.md` (wave-0 lane sa-0). Every leaf re-fetches
origin/main at dispatch and re-verifies its wall first (fleet rule: walls
dissolve as side effects of unrelated merges - this tree already caught one
stale premise, see Correction C1 below).

### Correction C1 (premise audit, 2026-12-17, supersedes gh #437 body)

NEXT-T3-S2.md (2026-11-26, commit 65051a1) proved the filed F-STRUCT-1
mechanism (re-entrant PEP-562 lazy import) is NOT the wall: four
stdlib-only repros pass byte-exact. The real S2 blockers were (a) probe .so
str-markers (gh #438 class), (b) `_GenericAlias` re-subscription (FIXED),
(c) MATCH_TABLE eviction (FIXED), (d) `type.__instancecheck__` slot wrappers
(FIXED, NEXT-T3-S25.md DONE @ 4a270b5, through `from pydantic import
BaseModel` + instantiate via the pure-py shim). gh #437 converts to a
VERIFY-CLOSE leaf: if t3chat S2 is green on trunk, close with evidence;
else the survivor wall gets a fresh issue with exact bytes.

## Interface Contracts

Shared across all leaves (violations fail review):

- **Design answers from wave-0 survey (binding for leaves 01/06/08)**:
  - Leaf 01/#437 minimal seam: per-name 'executing' flag at
    `sys_modules_insert` (importer.rs:339) OR make the import_from_module
    fallback getattr-before-reimport ordering explicit (importer.rs:2778-
    2790); the AST interp path is the live seam (bytecode rejects ImportFrom
    at ap-bytecode/src/lower.rs:706).
  - Leaf 06/#441: SUPERSEDED by the 2026-12-17 pre-audit - file attribution
    is correct; land the FOUR frame-lifecycle fixes instead (chained-render
    exc.tb source, catch-push guard, split_off direction, run_loaded module
    frames). See leaf doc.
  - Leaf 08 slice A: `buffer_export_of` (runtime_ctx.rs:310) is the natural
    per-type registration seam; ap-obj needs NO buffer Value arm (the A-4
    no-arm posture stands; value.rs:165 Bytes-only is by design).

- **GATE-SUITES** (run in your worktree, report exact counts):
  `cargo test -p ap-run` (lib), `cargo test -p ap-cli --test
  stdlib_modules_differential` (48 baseline), `cargo test -p ap-ce` (36
  baseline), `cargo test -p ap-cli --test stdlib` (48), plus any suite your
  files own. Zero new failures required.
- **ORACLE**: `/opt/homebrew/bin/python3.14` (CPython 3.14.7, darwin).
  All behavior claims are byte-exact stdout+stderr+rc diffs vs the oracle.
- **CORPUS**: `tests/conform/` corpus only grows; never weaken a test to
  pass a gate (master.md AGENTS rule).
- **T3CHAT DRIVER**: `t3chat/t3chat.py` stages S0-S5; run
  `APX_EXT_DIR=t3chat/deps <release-bin> run t3chat/t3chat.py` from the
  worktree root. Stage verdicts are campaign evidence; do not edit the
  driver except where a leaf owns it explicitly.
- **PYDANTIC_CORE SURFACE** (gh #438 band): module attrs
  `__version__="2.50.1"`, core_schema, SchemaValidator (REAL type, not
  str), SchemaSerializer, ValidationError (real class with .errors()),
  PydanticUndefined, PydanticUndefinedType, MISSING, Some,
  to_jsonable_python, Url, MultiHostUrl, build_profile + the measured
  getattr-loop names (NEXT-T3.md probe-extension section). Version string
  MUST match pydantic 2.14.1's pinned compatible-core version or
  pydantic/version.py raises SystemError.
- **MACHINE POLICY** (binding): worktree
  `/Volumes/tmp/apwt/stretch-ladder-<leaf>`, own `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/<leaf>`,
  `CARGO_BUILD_JOBS=4`, ONE heavy cargo lane at a time (poll `uptime`,
  build only when 1-min load < 9; bench legs want < 6), scratch under the
  worktree `.scratch/` only, never ~ or /tmp.

## Child Index

| ID | Leaf | Issue | Depends | Est. ctx |
| --- | --- | --- | --- | --- |
| 00-survey | (wave-0, DONE-when-lands) anchors | - | - | read-only |
| 01-verify-s2 | verify/close #437 (C1 correction) | #437 | 00, 443-verdict | 40K |
| 02-staging-pure | `add --pure` seam | #440 | 00 | 70K |
| 03-pc-shim-import | pydantic_core real shim band 1 (import face) | #438 | 01 | 90K |
| 04-pc-shim-validator | band 2 (SchemaValidator hot path) | #438 | 03 | 100K |
| 05-t4-gate | fastapi import + GET-route driver green | #20 T4 | 03,04 | 80K |
| 06-traceback-attr | frame attribution (library frames) | #441 | 00 | 90K |
| 07-t5-prewalls | verify+fix typing hang / importlib | #442 | 00 | 80K |
| 08-s2-buffer-core | Py_buffer + getbuffer/releasebuffer | #439 | 00 | 100K |
| 09-s2-capsule-structseq | capsule + structseq faces | #439 | 08 | 90K |
| 10-integration | t3chat full-green + T4 driver + gates + close issues | all | - | 60K |

Concurrency groups (file-disjoint): G1={02}, G2={03,07,09*}, G3={06},
G4={08}; 09* serializes after 08 (same ap-ce files). 01 is read-mostly and
runs with any lane.

## Dispatch Protocol

Per hierarchical-plan-execution skill, in the campaign worktree
`/Volumes/tmp/apwt/stretch-ladder`:

1. Verify-first mandate in every brief: re-measure the wall against CURRENT
   origin/main before coding; a measured verified-negative naming the
   closing commit is a VALID deliverable.
2. Do NOT commit / do NOT git add (orchestrator commits after in-session
   review). Report Discovered issues (filed by orchestrator).
3. Owner-gated commands (sudo, pushes, worktree add) are the PARENT's job -
   child approvals auto-deny. Orchestrator pre-creates each leaf worktree
   from current origin/main and names its path + base sha in the brief.
4. Review checklist per leaf: gate counts match GATE-SUITES baseline or
   grew; byte-exact oracle diff present; no vendored_stdlib edits unless the
   leaf owns them; no weakened tests; unsafe delta zero unless tagged.
5. Commit per leaf with explicit pathspec + [unsafe-ok] tag stating the
   counted delta.
6. Tracking table updates after every child transition.

## Execution Budgets

| Leaf | Wall | Tool calls | Tier | Gate exceptions |
| --- | --- | --- | --- | --- |
| 01 | 20m | 40 | low | t3chat run 120s cap |
| 02 | 35m | 120 | full | cargo build (~10m cold) |
| 03 | 45m | 150 | full | cargo build + probe .so rebuild |
| 04 | 60m | 180 | full | cargo build + validator probes |
| 05 | 40m | 120 | low | fastapi driver run |
| 06 | 50m | 150 | full | differential battery |
| 07 | 40m | 120 | full | hang probes 120s cap each |
| 08 | 60m | 180 | full | cargo build |
| 09 | 45m | 150 | full | cargo build |
| 10 | 30m | 80 | low | full battery |

Stall-steer at 1.5x, audit at 2x tool calls.

## Test Gate

This tree inherits trunk's differential battery as its test gate (the repo
gates are byte-exact suites, not per-branch new suites): each impl leaf
carries its own pins (tests/probes or tests/ce-* additions) authored
BEFORE/in the same leaf as its fix, RED-first where the wall is live
(disclosed-partial RED pin protocol from the fleet skill). No separate
00T leaves: 1:1 pin-in-leaf ratio, justified by the repo's existing
byte-exact battery covering regression.

## Completion Tracking Table

| Leaf | Status | Commit | Notes |
| --- | --- | --- | --- |
| 00-survey | COMPLETE | 551dfe72 | anchors @ ce85c1ef; Q1 seam importer.rs:2764/2869; no re-entry marker exists |
| 443-verdict | COMPLETE (closed #443) | 551dfe72 | S0/S1/S3/S4 GREEN; S2 live via probe path; S5 NEW wall -> #445; url-repr -> #446 |
| 438-enum | COMPLETE | 551dfe72 | stage 0 = version pin 2.50.1->2.50.5 ONE LINE; stage 1 = pure-py restructure (donor uv cache JXc6fCfF7ZtcZdGp) |
| 439-survey | COMPLETE (retitled #439) | 551dfe72 | S2-CORE BAND LANDED; residual slices A bf_getbuffer slots / B N-D / C tokens; real head wall -> #444 (PyInit multiphase) |
| 01-verify-s2 | COMPLETE (closed #437) | a94d63f2 | S2 pure-py GREEN end-to-end on trunk; probe-.so residual -> #438 |
| 02-staging-pure | COMPLETE (branch) | dab15f07 -> c0e3d4dc merged | gates 13/0 + 60/0 run first-hand by orchestrator; close #440 at main-merge |
| 03-pc-shim-import | COMPLETE (branch) | 79f4e86d -> 2ee57fb9 | stage0 pin + nested shim landed; E2E gated by NEW gh #450 (set\|=frozenset rebind) - sl-ior lane running |
| 04-pc-shim-validator | COMPLETE (branch) | f3650073 | pure-face validator landed; RootModel closed via real _schema_gather |
| 05-t4-gate | IN_PROGRESS | 5e8c51d2 | walls closed 457/456/458/459 (459 = 3 stacked incl gen-raise truncation class); current stop = gh #463 |
| NEW: 457-tupleview | COMPLETE (branch) | e8ac1e3b | landed; 16/0 first-hand |
| NEW: 456-pep585 | COMPLETE (branch) | e8ac1e3b | landed; forward-ref re-surface -> sl-t4fwd lane |
| NEW: 458-nameerr | COMPLETE (branch) | 94f9635b | landed; 20/0 first-hand; T4 next stop = dict fwd-ref args |
| NEW: 447-w7 | COMPLETE (branch) | sl-w7 tip -> 29d2c2b9 | landed + evidence comment; closes at main-merge |
| NEW: 450-set-ior | COMPLETE (branch) | 644c97b0 | landed; evidence on #450; #438 stage-1 E2E green |
| NEW: 452-fw2pin | QUEUED | - | posix face pin row (face-owner scope, cheap) |
| 06-traceback-attr | COMPLETE (branch) | 849ce00b | four frame-lifecycle fixes landed, pins 15/0 first-hand; residuals -> gh #451 |
| NEW: 451-bctb | COMPLETE (branch) | sl-451 merge | bc exc.tb 4 seams + F2 engine-side (vendored untouched); 16/0 RED-first |
| NEW: 463-fwdns | COMPLETE (branch) | eb28a9db | 14/0; T4 stop -> #464 |
| NEW: 460-memview | COMPLETE (branch) | e02bd897 | slot-registry ctor + N-D face; 9/0 |
| NEW: 453-ciwire | COMPLETE (branch) | c6175283 | battery in CI, g10/weakdict enforcing; 11 reds -> #465 |
| NEW: 470-unionident | COMPLETE (branch) | e3dba4a5 | H1: real type name/qualname SLOTS + dir(None) allowlist; S1 fastapi import GREEN 2x |
| NEW: 481-super | COMPLETE (branch) | f2b77aff | super() ctx theft fixed; T4 S4 PASSES |
| NEW: 482-ctxvar | COMPLETE (branch) | abd4e9ac | _MISSING sentinel; T4 stop -> #483 |
| NEW: 483-array | COMPLETE (branch) | a29d7c6e | continuation lane landed: 22/22 first-hand, eval_binop conflict = UNION resolution, T4 S5-array cleared |
| NEW: 495-asyncwith | COMPLETE (branch) | d1bc482a | landed 24/24 both tiers first-hand + athrow/acm + fcntl pre-existing fixes; corpus 244 s026 green; T4 -> #496 |
| NEW: 496-corohook | COMPLETE (branch) | c83f6b2f | landed; 15/15 both tiers + composition 57/0 re-run first-hand; root corrected (abc_mod instance-class derivation, not the hook walks) |
| NEW: 497-t4race | **T4 CLOSED** | ef79b284 | landed; root = interpreter-global super stacks; ladder 10/10 TestClient-200 byte-exact; residuals -> #498 |
| CI-GREENING | LANDED | c99ff3e4 | deny wave-3 ignores + _pydecimal re-declare + weakdict oracle-line mask + gh #435 capsule futex-wedge fix (linux 300s->1.0s, RED witness first-hand); follow-ups gh #518/#519 |
| 10c-Integration | GO (recorded) | - | full battery passed; merge gate now = CI pass on c99ff3e4 |
| NEW: 492-deadlock | COMPLETE (branch) | 4b320575 | cyclic-compare lock fix (latent b553be60 class); scrapy hang->fail-fast first-hand; next wall -> #494 |
| NEW: 471-480-batterylegs | LANDED (branch) | a85f93c7 | known-red table EMPTY; tip battery 32/1/0 - pydantic_diff X3/X5/X7 composition flip under sl-battletail investigation |
| AUDIT-TAILS | LANDED | 227a996e + d69c1511 | sl-auditA (#484/#485/#489, closes #491 corpus s026) + sl-auditB (#486/#487/#488/#490) merged; composition 93/0 union family first-hand; #493 union-hash disclosed -> filed |
| NEW: 487-sn-regression | CLOSED via lane B | d69c1511 | campaign regression fixed (identity check, not name) |
| NEW: 493-unionhash | QUEUED | - | pre-existing, non-gate-blocking, post-merge pass |
| MAIN-SYNC 2026-12-19 | MERGED (this merge) | 0e327518 | sibling wrapped main: gh #499–#514 + #523 waves, R49/R52 T5 residuals, gh #526 qualname-live-slot band, #501 bracket-strip superset, #465 battery enforce-all, capsule-face replay (gh #435/#449 arms reconciled here: #502 superset taken), 108 commits → 64-hunk reconciliation in this merge (ledger: .scratch/recon/LEDGER.md) |
| NEW: 469-faces | COMPLETE (branch) | merged post-cfe46936 | 18/0 first-hand; qualname write-flip -> sl-super task |
| NEW: 455-ceexc | COMPLETE (branch) | 05f9b0d7 | dual-arm ceexc pin enforcing (23/0 battery base) |
| NEW: 465-batterytriage | COMPLETE (branch) | 8ec8d531 | 10 legs triaged: 0 stale-pin, fixes filed #471-480, 4 fix lanes live |
| NEW: 466-addnote | COMPLETE (branch) | 751852ca-chain | 22/0 first-hand at composition tip |
| NEW: 467-unionfwd | COMPLETE (branch) | a2139038 | 15/0 first-hand at composition tip |
| NEW: 468-proptype | COMPLETE (branch) | merged 751852ca | T3 S0-S5 CLOSED (identical shas) |
| NEW: 465-batterytriage | COMPLETE (branch) | 8ec8d531 | 10 legs triaged: 0 stale-pin, fixes filed #471-480, 4 fix lanes live |
| 07-t5-prewalls | COMPLETE (closed #442) | a94d63f2 | walls 1+2(GONE); head moved -> #448 numpy band crash (masks #444), #449 getargs gap |
| NEW: 448-numpyband | COMPLETE (branch) | 1be28928 | landed; 10/0 first-hand; #444 unmasked at named pybind stop |
| NEW: 449-getargs | COMPLETE (branch) | 3736516c | folded into sl-small row above (dup row cleaned) |
| 445-dict-rebind | COMPLETE (branch) | 95415aa7 | landed; 24/24 first-hand; S5 root closed, re-score at integration |
| 08-s2-buffer-core | COMPLETE (branch) | 1ab88652 | slice-A landed: bf slots carried + FillInfo dialect fix; ap-ce 0-fail re-verified on merged tip |
| NEW: 462-regr | COMPLETE (branch) | a27e2469 | 3 lost-fix restorations + CI weakdict gate; fixes #461 all 5 rows + #453 behavior |
| NEW: 461-weakdict | COMPLETE via #462 (branch) | a27e2469 | closes at main-merge |
| NEW: 453-g10gate | PARTIAL | a27e2469 | behavior closed via #462; CI-leg wiring = sl-ciwire lane |
| NEW: 446/449/452 | COMPLETE (branch) | 3736516c | all three landed; 14/14 + composition 60/0 first-hand |
| 09-s2-capsule-structseq | COMPLETE (branch) | af1e972d | slices B+C landed (N-D fills, IsContiguous table, tokens; UnnamedNamedTuple survey-claim corrected); residuals -> gh #460/#461 |
| NEW: 444-pyinit | COMPLETE (branch) | 710c06fe | landed; 10/0 + truth table; torch graft NOT needed (named pybind stop = T5 chain end-state this campaign, #455-adjacent) |
| NEW: 454-kwarg | COMPLETE (branch) | 82e1e7a2 | restored from e4914d55 shape; echo-back pin 9/0 first-hand; C-side validator route viable |
| 10-integration | IN_PROGRESS | 3f64bb2a base | sl-int10 lane running full battery at tip (T3/T4/T5 gates, suites, ce-s1 battery, corpus) + green-up commit landed (fmt + ratchet); merge to main per merge-plan on GO |

## Integration Test Plan

At leaf 10, on the merged branch tip, in order:

1. Fresh release build of ap-cli; t3chat driver S0-S5 all stages green
   byte-comparable against the CPython arm (T3 gate).
2. fastapi import + GET route driver to `{'msg':'pong'}`-equivalent output
   (T4 gate; shape per NEXT-T4.md stage map).
3. Full gate battery: cargo test -p ap-run, ap-cli --test stdlib, ap-ce,
   stdlib_modules_differential, conform corpus via the committed runner.
4. unsafe report delta zero; provenance/notices gates green.
5. Issue closes with evidence comments: #437 (C1 close), #438, #440, #441,
   #442, #443 (verdict), #439 (band-slice status comment; stays open if the
   47-symbol delta outlives the tree per the register's envelope note).
6. Worktree + aptarget disposal per the disposal rule; merge to main only at
   top-level completion, orchestrator-side.

## Coding Conventions

- Rust edition/workspace style per crate roots; `cargo fmt` before report.
- Exported C-API fns: CPython-spelled unprefixed `#[no_mangle] pub unsafe
  extern "C" fn` (NEXT-1004 gotcha; never prefixed names).
- Refcount contracts per CPython docs per function (borrow/steal documented
  in the fn doc-comment); error text probed from CPython 3.14.7, never
  synthesized.
- No pydantic/torch special-casing in interp/engine fixes - general
  mechanisms only (NEXT-T3 wrapper-class precedent).
- vendored_stdlib is do-not-edit except leaves that own the file (provenance
  gate).

## Review Checklist

Orchestrator runs per leaf before bumping to REVIEWED:

- [ ] Diff-purity vs leaf base (git diff <base>..<tip> --stat = declared files only).
- [ ] GATE-SUITES counts verified first-hand on the leaf's worktree, not trusted from report.
- [ ] Byte-exact oracle diffs present for each behavior claim.
- [ ] No weakened tests; corpus grew or held.
- [ ] unsafe delta zero or tagged with justification.
- [ ] Discovered issues reviewed by orchestrator; new problems filed same-turn.
