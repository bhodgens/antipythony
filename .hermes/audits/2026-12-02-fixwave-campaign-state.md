# Fix-wave campaign: all filed bughunt issues (2026-12-01/02)

Goal: work through every filed finding (#101-#134, #137-#171) with subagents
until completion. Status: INTEGRATION VERIFICATION IN PROGRESS.

## Fleet

14 lanes of read-verify-then-fix subagents, one isolated git worktree each
(/Users/caimlas/.git/worktrees/bughunt-20261201-fixwaves/w*), all source-only
(no builds by design — single heavy lane). Lane file ownership was disjoint
(verified: 49 files, zero clashes). One follow-up lane (w3-importer2) covers
cross-lane callers.

Lanes -> issues:
- w1-ir/parse: #154 #155 #156
- w1-bytecode: #164 #165 + CG L4-L7/L11 (#171 group)
- w1-cgnative: #157 #158 #166 + L1/L2
- w1-cgwasm: #159-#163 #167 #168 + L3/L9/L10
- w1-gcobj: #145 #146 #149 #150 #151 #153 + L2/L4
- w1-sched: #147 #148 #152 + L1/L5/L7/L8
- w2-runtime: #140 #141 #169 (RT-09/RT-10)
- w2-ce: #103 #107 (+ out-of-lane notes)
- w2-importer: #126 #127 #128 (cross-lane patch)
- w2-codec: #124 #125 #130 (~150 CPython 3.14.7 reference probes)
- w2-gates: #111 #112 #113 #118 #119 #120 #121 #122
- w2-ci-harness: #101 #114 #115 #116 #117
- w3-interp-ce: #138 #139 #142 #143 #144 + #102 #104 #105 #106 #108 #109 (+#110 patch text)
- w2-lxml-print: #123 #129

## Integration tree

/Users/caimlas/.git/worktrees/bughunt-20261201-integ at base 9e879def
(= main HEAD at dispatch). 53 files dirty. Orchestrator additions beyond the
lanes:
- threading.rs: wired slot_storage_evict_dead into the sweep (#142 cross-lane).
- importer.rs: fixed a MutexGuard-over-move compile error in the lane's #127 code.
- main.rs: #[derive(Debug)] HostRequest (lane test's unwrap_err bound).
- exports_dlopen.rs: #110 (CE-11) rollback wiring on the CE-08 error paths.
- interp.rs: #128 applied by hand from the importer agent's cross-lane design
  (its saved patch file was truncated).

## Gate results so far (integration tree, debug unless noted)

- cargo check --workspace --all-targets: GREEN after the two repairs.
- cargo test --workspace (first pass, 12 lanes): 16 ok + doc-tests; 8 targets
  failed — ALL attributed to SETUP (missing prebuilt binaries in a fresh tree),
  zero code failures.
- After prebuilding (ap-host, aot crts, release antipythony,
  CARGO_TARGET_DIR set): hybrid_gate 7/7 OK, ic_invalidation OK,
  gh41_errno_subclass 12/12 OK, t5_descfunc/heaptype/genalloc OK.
- REMAINING RED: t5_entries_differential ("type object 'entriesmod.EO' has no
  attribute '__members__'"). Being settled RIGHT NOW by a pristine
  baseline-9e879def worktree run: if baseline fails too, it is a
  pre-existing sibling-band gap (gh #84 lineage), not this wave's regression;
  if baseline passes, bisect the ap-ce lane edits (#104/#105/#106 most likely).

## Notes and residuals flagged by the lanes

- #141 is a deliberate two-step fix: this wave removes the SILENCE
  (collect_result API + debug-flag reporting); migrating ~30 eager callers
  (builtins/methods/gcsupport) is the follow-up, now dispatched in w3-importer2.
- #164 residual: an else whose FIRST instruction raises still matches the
  empty-range arc; needs an exctable.rs change (out of lane).
- cgwasm L3 residual: 4096-4300-digit ints raise where CPython prints
  (scratch-map bound; documented).
- sched #148: stolen half is now the TAIL (was front); order-agnostic for
  unstarted tasks but noted for any FIFO-steal pin.
- importer #127 agent advises re-running the six.py polarity gate at build time.
- w2-ci-harness fixed nightly-fuzz.yml AP_FUZZ_EVAL_BIN path in passing (a
  known gap from the gates audit's coverage-debt list).

## Not yet done

- t5_entries verdict pending. → CLOSED 2026-12-02: the interleave divergence
  does not reproduce on the current tree (fixer re-derived the full pipeline;
  antipythony matches CPython's PIPE-mode exit-flush ordering byte-exactly,
  5 stable repeats; both TTY modes match too). Suite GREEN.
- Full-workspace re-run with everything prebuilt (single lane, queued). → DONE
  2026-12-02: 176 targets, 174 ok / 2 failed / 1104 passed / 0 errored, no
  hangs, g10new fix intact (no SIGBUS). Log: ~/.git/worktrees/integ-full-gate.log
- Release-mode differential spot checks for the codec fixes. → DONE 2026-12-02:
  #124 MATCH, #130 MATCH (release+debug byte-identical); #125 exposed the
  EUC-family errors= bypass (fixed same day, below).
- Merge integ -> main by explicit pathspec + commits split by concern. → this
  session, after the gate-fix commits (below).
- Issue closure comments + the campaign index update. → pending merge.

## Gate-failure fixes (2026-12-02, post full-gate)

1. round2 wasm pins 12/15 -> 15/15 (w1 lane fixer): m5 root cause was NOT the
   promote gate — negative ints box kind=1(big) by construction (zero-extend),
   so -1<<40 hit the big-operand abort; routed to FN_BIG_OBJ_ARITH + an exact
   LSHIFT arm (sign(a)*mag(a)*2**vb). m6/a1 root cause: emit_rt_init_ordered
   stamped NULL into builtin mro[1] (the in-loop patch read `object` before it
   existed) -> deferred patch pass after all TYPE_ORDER globals; plus
   out.append had NO implementation on wasm -> emit-level list.append
   interception (array.copy + name rebind). ap-codegen-wasm 53 suites green.
2. EUC-family errors= bypass (w2-codec fixer; parent ported the diff onto this
   tree — the fixer had edited MAIN by mistake, main reverted): DecHandler had
   no BackslashReplace variant (fell to Other = strict on EVERY mbc decode
   path) + replace/ignore resumed 1 byte into error spans instead of the whole
   span. Now: CPython multibytecodec_decerror semantics (span-correct resume,
   one U+FFFD per span, iso2022 ESC-throughout, HZ restructure). 240-row
   differential sweep 0 divergences (was 65); suite 29/29; reproducers
   byte-exact vs CPython (parent re-verified first-hand).
3. gh41 resolver: local ap_run_eval() fell back to ../../target/debug;
   now the CARGO_BIN_EXE/CARGO_TARGET_DIR/target-0304c ladder via
   ap-run/tests/common/mod.rs::ap_run_eval_bin. 12/12 with CARGO_TARGET_DIR
   unset (the failing case) and set.
4. t5 stdout interleave: no fix needed (see closed item above).

PARENT VERIFICATIONS (first-hand): gbk/euc_jp backslashreplace reproducers
byte-match CPython on a fresh release build; round2 15/15; gh41 12/12 unset;
t5_entries green.

## SQUASH AUDIT (2026-12-02 late): the merge under-carried round-2 content

The sibling session's squash-merge (2c147437, "merge fixwave-20261202")
was cut from an integration-tree snapshot that PREDATED the round-2 wasm
fixes (fb4ea2f0: deferred mro[1] patch, list.append interception, LSHIFT
big-operand routing) and the round2 pin suite's landing. Main fresh-build
round2 gate measured 12/15 (then 14/15 after partial restore) until the
content landed as f86bc64d.

Root complication: the sibling session ALSO holds a staged 63-file
REVERT (active during this window) which had removed files (round2 test,
prelude_gen dead-mark) from the MAIN CHECKOUT'S WORKING TREE — so fresh
builds of that checkout tested the reverted tree, not HEAD. All
binaries used for gate evidence must now come from clean worktrees
(running convention: leaf worktrees, never the main checkout).

State at close of this arc: main + f86bc64d, round2 15/15 on a fresh
build of the restored tree, ap-codegen-wasm suite re-run in flight.

## FINAL LANDING STATE (2026-12-03 06:55 MST)

- main: 28a88126 (+ f86bc64d round2 wasm, e080a636 mach guard, 28a88126 t10 fence, provenance re-declare, tracker).
- Branches parked awaiting the sibling staged-set resolution (7+2 file overlap with main's index):
  - fixwave-tail-land (83284d12): merge of bughunt-fixwave-20261202 into main — the codec decode errors=
    fix, gh41 ladder, frame/interp tails, fuzz seeds. 72 suites green on the merged tree; gbk/euc_jp
    backslashreplace probes byte-match CPython. THIS RESTORES the decode BackslashReplace the 2c147437
    squash dropped (1d26b432 was not carried).
  - fix-189 (c994b272): T5 stack = #188 detach faces + #189 numpy 71-face band + main merge. Census 63->0;
    t5_numpy189 3/0, t5_detach 2/0, ap-ce 25 suites, name_resolution 26/0. Next T5 stop: numpy Py_mod_exec
    silent -1 (instrumentation leaf, LANDABLE).
  - perf-q1 (e7cb245c): P07 hex(big_int) direct formatter (0.797x -> 3.21x @48KiB, both rows PASS) +
    int.to_bytes BE exercise (single-pass REJECTED on measurement, bulk kept; latent sign-carry bug caught
    and fixed pre-landing; 1827-line battery byte-exact). Item 2 (quiet re-measures) deferred to a real
    quiet window.
- gh #190 final verdict: the "regression" was a measurement-context artifact; harness-graded anchor
  1.1696x vs HEAD 1.1442x (2.3%, inside noise). Fence floor question filed on #191 (interim 1.10x
  hard-fail live, 28a88126).
- gh #188 #189 closed with evidence; #164 reopened (bytecode-tier residual live, exctable empty-range arc).
- Owner decisions pending: gh #191 (7 items).

## GH #190 CORRECTION OF THE CORRECTION (2026-12-03 07:20)

The /tmp/t121_anchor_quiet.json was mislabeled (harness records CWD commit,
not the binary's): it had measured the HEAD binary twice. The TRUE anchor
binary (7137978e, commit field verified) harness-graded at 1.3802x
(serial 1.3389 / parallel 0.9701) vs HEAD 1.1442x. The ~0.24x ratio
regression is REAL — decomposition: serial leg 1.32x faster (good),
parallel absolute marginally WORSE (+20ms, consistent with the static
sweep's coherence candidates), ratio pinned by the unchanged ~0.6s
serialized constant. No culprit commit (diffuse serial-side wins across
850 commits). PyIterator 128B padding = the small perf follow-up. The
interim 1.10x hard-fail floor (28a88126) stands under either reading;
final calibration with the owner (gh #191 item 7).

## T121-2 ARC (2026-12-03): per-statement/per-call locks eliminated, honest marginal verdict

Branch fix-t121-2 (f7fa0ac4 recursion_limit Mutex->AtomicUsize; c847ea61
Stmt::Line arm lock-free via fs_top_line/fs_depth atomic mirror; stmt_lines
Mutex->OnceLock). The Line arm is now pure Cell/Relaxed-atomic writes --
zero global acquisitions per statement. Byte-exact: T121 stdout sha =
CPython = BASE = FIX; name_resolution 26/0, gc 2/0, fix_pass 34/0,
method_surface 26/0 (after the known ap-run-eval prebuild gotcha), t10
pytest 117/0; the T121 gate 1.17x GREEN at the 1.10x interim floor.

HONEST VERDICT: ratio 1.1831 -> 1.1899 best-of (paired delta +0.013 +
/-0.013, t=1.04 -- within noise; never a regression). The >=1.5x target
was NOT reached by lock removal: T121-fix had already retired most of the
frame_stack/recursion_limit cost. The residual ~0.55s serialized floor on
the parallel leg is NOT these locks -- remaining suspects: shared-stdout
Mutex, safepoint polling, allocator false-sharing (PyIterator pad). Needs
a profiler run (sample on the parallel leg), not another lock removal.

fix-t121-2 parked: 4-file overlap with the sibling staged set
(builtins/frame/generators/interp) blocks the main ff, same as the other
three parked branches.

## T121 PROFILE WAVE LANDED (2026-12-04): the 1.14x mystery solved + fixed

The profiler leaf (macOS sample on the parallel leg) EXONERATED every
static-sweep suspect except one: the dominant owner (61% of worker
self-time) was the eval_binop generic type-gauntlet, not locks. Four
iterations landed on branch prof-t121 (tip 5c0af721, supersedes main —
main merged in at 5c0af721):
1. a01cb666 int/bool binop fast path ahead of the type gauntlet
2. 4ff37ffb lock-free Range iterator pull + #[repr(align(64))] PyIterator
   (false-sharing killer)
3. d909aa0f per-thread frame-top-line mirror (fix-t121-2 removed the
   mutex but kept a per-statement SHARED atomic store)
4. 49426f53 marker-tracked frames skip the legacy ordinal path

PARENT-VERIFIED interleaved A/B (same window, 4 pairs, fresh release
binaries both sides): BASE median ratio 0.87x / FIX median 1.42x;
parallel absolute 2.56s -> 1.03s (-60%). Profiler leaf quiet-window:
3.949x (serial 0.716s / parallel 0.181s — -80% off the 0.889s floor).
Byte-exact gates on the merged prof tree: name_resolution 29/0,
gc 12/0(+1ign), fix_pass 34/0, method_surface 26/0, surrogate_repr 29/0,
values 53/53; t10 pytest 118/0.

Composed landing stack: fix-189 (T5 #188+#189) merged prof-t121 — tip is
the single landable superset of main (auto-merge clean; numpy/detach
differentials + ap-ce 25 suites green on the composed tip).
Attribution table + iteration log:
plans/antipythony/02-native-backend/T121-PROF-REPORT.md.
Residual: par4 floor 0.27-0.36s vs ~0.18 ideal — memory-bandwidth/
dispatch territory (tier-1 02.05 is the recorded mover).

## WAVE P RE-MEASURE (2026-12-05, composed fix-189 tree): NO-GO on the bytecode flip

18-row gate re-measured in bytecode mode on the composed tree (fix-189
@304cef84, fresh release build sha-verified): **0/18 rows >= 1.0x**, mean
of medians 0.477x (gate >= 1.5x). The profiler wave moved PARALLEL
scaling (T121 threading: 2.68x) but did NOT move the bytecode-tier
serial rows — every family reproduces its old verdict within noise.
str.split regressed to 0.08x on this lineage (fp-split-fuse not present;
fp-integrate-main merge is a prerequisite for rows 13-16). NO-GO posted
on #33/#40. Flip prerequisites: #196 Stages B/C, fp-integrate-main
merge, the approved memchr/json kernel (#191 item 1).

## T5 ADDTYPE ARC (2026-12-04): numpy dtypes chain advanced another wall

Root cause of the _add_dtype_helper "silent NULL": OUR shim's
PyObject_CallFunction va-'s' arm returned NULL without error state on a
NULL C string, where CPython's va-'s' contract maps NULL -> None (probed
with a built cc extension). Fix: NULL -> Py_None (f6b48d67,
crates/ap-ce/c/apx_shim.c). RED-first pin t5_addtype_differential 2/0.

Chain progress: 0 -> 16 legacy DType classes registered (24 traced
_add_dtype_helper calls succeed); import numpy now dies LATER — at the
StringDType init's wrapped DTypeMeta class construction ("created class
without payload" in classes.rs), classified LANDABLE (same face family
as the FromSpec heaptype ctor; recorded in NEXT-T5-ADDTYPE.md with entry
points). All gates green: t5_addtype 2/0, numpyexec 3/0, numpy189 3/0,
detach 2/0, descfunc 2/0, entries 1/0, build_ext_gate 8/0, ap-ce 166/0,
values 53/53 — merged into fix-189 (6a33887d), parent-verified.

Successor: StringDType dtypemeta ctor leaf (dispatch when the landing
queue clears or immediately — it is the same single-face class).
