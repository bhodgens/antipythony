# HANDOFF — antipythony CI-greening + bench lane (2026-12-21)

Session `20261217_010214_59c029` (Hermes, default profile).
Main worktree `/Users/caimlas/git/antipythony` (now on `main` @ `97c686e8`).

## Landed

- **PR #531 merged** (squash) 2026-12-21T20:25Z with 49 commits: the whole
  CI-greening set (regex parser/matcher rules, errno/libc table, CE
  prototype, import/locale/oracle-split masks, tier-seam Arc-key fix,
  battery diagnostics). `origin/main` after that: `eda57670`.
- **PR #528 merged** (scope register, docs-only) after three follow-up
  fixes on main: `44b9901c` (workflow null-env), `e242f2ca` (known_red
  return code), `20d1f4b7` (corpus pin regen).
- **Main-only fixes**: `ea9ef579` (conformance oracle pinned to 3.14.7 +
  t3chat probe copy re-sync), `3eaed7fa` (corpus startup-agnostic
  warnings import), `9e7b1ee1` (conformance runs even when rust fails),
  `9fdc82c2` (license tests track MITNC relicense, gh #582),
  `337fef40` (sre dash face, gh #582's last re_fuzz divergence),
  `3dbbef38` (bench measurement-stability block), `97c686e8` (scope
  register landing).

## Bench state (primitive perf)

- Latest measured run (main `eda57670`): **39 PASS / 25 FAIL / 0 ERROR**.
- Non-base64 fails = **17** (12 dict, 2 hashlib, 2 json.loads, 1 str.join).
- The other 8 are base64 rows that FAIL only against the NEON PR #162443
  target (24/14 GB/s); they are 10-20x FASTER than CPython.
- **Variance**: three gated runs of the same binary gave 39/25, 39/25,
  38/26; base64 GB/s spread 26-44%. Near-parity rows can flip verdict
  (md5 x2, sha256 48KiB, str.split 48KiB, list.sort_1M). Documented in
  `docs/primitive-perf-report.md` "Measurement stability".

## Perf campaign findings (subagents, 2026-12-21)

Deliverables: `/Volumes/tmp/apwt/jitreview/JIT-REVIEW.md`,
`/Volumes/tmp/apwt/stagedB/{STAGE-D-PLAN,D1,D2,D3}.md + aot_p09.json`,
`/Volumes/tmp/apwt/fastpath/FINDINGS.md`. Issues: #576 (JIT review),
#577 (Stage-D program), #578 (module-level compile entry, 4.1x measured),
#579 (AOT dict 2.5x SLOWER than interpreter - boxed subscript seam).

Key numbers:
- Fused dict lane: 40.5 vs 538.4 ns/op with kill switch (13.3x), 4.7x vs
  tree, still 1.3x behind CPython. JIT default flip = 1 probe faster,
  8 slower/flat -> NOT recommended.
- Module-level compilation entry: 550 ns/item at module scope vs 133
  ns/item inside a compiled function (4.1x) - highest-leverage cheap win,
  benefits every tier.
- AOT dict rows are the slowest lane (boxed subscript seam, no typed
  regions); Stage D (unboxed smi dict, D1/D2/D3 staged plan with 12-entry
  risk register) must land on the AOT path first.
- plans/fast-path verdict: lane is real and byte-exact (1.7-2.9x over
  tree on dispatch-bound shapes) but the exit gate as written is
  unreachable by dispatch work; keep as differential reference + wasm
  tier, do not fund as a perf campaign.

## Parked (owner decision: macOS is the green target)

- **gh #572**: linux-only intermittent deadlock during C-extension module
  init. Evidence: interpreter thread blocked in `PayloadSlot::borrow`
  (`RwLock::read_contended`) inside `apx_method_register` during `PyInit`;
  only 3 threads exist; slot trace shows reads only from the blocked thread
  (write guard taken earlier or leaked). `longgc` + `methodmem` are on the
  battery's known-red table; `CE_S1_ENFORCE_ALL` is OFF until the fix.
  Un-park steps: fix, delete both table entries, restore the env line.
  Related: **#574** (asyncio+threading cross-thread deadlock) and
  **#591** (gh206 random main differential) are the SAME class - three
  sightings total, all linux-only, zero output, darwin green. All import
  a module that pulls the warnings machinery (#580's lazy-load may narrow
  them). Cross-linked on all three issues.

## Open issues

572 (linux module-init deadlock), 574 (linux startup deadlock, other
lane), 569 (8 stdlib-face divergence families), 576-579 (perf campaign),
580 (startup `_OptionError` face), 581 (conformance skipped-when-rust-
fails - FIXED in 9e7b1ee1, issue kept for the nightly-always follow-up).

## Environment lessons (do not rediscover)

- Pinned toolchain 1.95 has rustfmt: `rustup run 1.95.0-aarch64-apple-darwin
  cargo fmt --all -- --check`.
- Helper resolver wants helpers NEWER than the newest `crates/*/src` file:
  build test bins first, then helpers, then run.
- ce-s1 battery needs an ABSOLUTE repo root.
- unsafe-ratchet baseline must be regenerated in the same commit as any
  change that moves unsafe line counts.
- Pre-commit unsafe bypass: `ALLOW_UNSAFE_COMMIT=1` + `[unsafe-ok: <reason>]`.
- CI: a step `env:` with only comments parses to null and GitHub rejects the
  whole workflow file - remove the key instead.
- `known_red_reason` must `return 0` on a match or the caller's `|| reason=""`
  discards it.
- Conformance job now runs `if: always()` (#581) - latent main reds surface.

## Cleanup state

Done: worktrees `scopeland`, `scope-register`, `denyfix`, `gh454fix2`
removed; branches `fix/deny-mitnc`, `scope-land` deleted (local+remote);
lane targets cleaned (`gh454fix2` 16 GB, stray `/var/tmp` 1.6 GB);
sibling session WIP preserved in stash ("sibling-session WIP preserved at
handoff (2026-12-21)").

Remaining: nothing required. Optional: free the other landed lane targets
(gh439/gh441/gh445/gh447/gh498/gh504/gh508/gh536-gh539) the same way when
disk pressure returns.


## FINAL UPDATE (2026-12-22, ~14:00 MST): #572 family FIXED
- Root cause: apx_method_register re-borrowed a module BLOCK handle's payload
  raw (exports.rs) - futex word was block data -> intermittent linux deadlock.
- Fix: 03ab2db2 (mod_key = mn; module_payload_any already answers both faces).
  Un-park: 833a5e49 (known_red entries removed).
- Verified: LXC 140 linux gdb capture (both real drivers exit normally, zero
  CONTENDED rows after fix) + darwin drivers DONE + ap-ce 67 tests green.
- #572/#574/#591 CLOSED with evidence + reopen conditions.
- Repro assets: CT 140 /root/apx-main (clone @ 1384fb8), /root/repro_572_v2.sh,
  gdb + APX_SLOT_TRACE=1 recipe. pct push (not scp) stages files into the CT.
- Remaining open: #580 (lazy _py_warnings - may now be moot, the deadlock was
  NOT warnings-related), #578/#579/#577 (perf impl), #581, #569 (other session).


## SUBAGENT CAMPAIGN CLOSEOUT (2026-12-23)
Six fixer subagents dispatched/merged across three waves, all reviewed adversarially
(orchestrator-independent probes) before merge:
- Wave 1: #611 (88c27b7c - str-mixin enum, class-shape str() interception hoisted),
  #612 (10bdf820 - stale CRT staticlib + finalizer Option-interp; build.rs staleness
  gate), #580 (9aae5b92 - lazy _py_warnings; startup subclasses byte-exact).
- Wave 2: #618 (8e578591 - super() in property getters via #481 staging + Generic
  dual-base MRO dedupe), #578 (f8f2fd66 lineage - module-level bytecode entry,
  statement-granular, APX_NO_MODULE_BC; honest 1.062x + two latent bc bugs: dup
  <module> tb entry, c028 compare bool-vs-slot).
- Wave 3: #579 (19879aed - AOT typed dict subscript/get/iter fast paths, 1.5-2.2x,
  APX_NO_AOT_DICT_FAST; A/B caught a consumed-pull double-advance bug), #569
  (0fde2802 - 8 stdlib face families; 2 disclosed remainders: plain-Enum member-vs-int
  != face, tb caret art for d[E()]=1).
- Orchestrator follow-ups: f9d5dffe (ap-codegen-native into the CRT staleness gate -
  new seams made stale archives a link error), b211a273 (object-virtual __ne__ derives
  from __eq__ - mock assert_called_with), 6876faac (ce-spike PyImport_Import cast for
  linux arm headers).
Merge discipline lesson: fixer branches repeatedly forked from stale mains (3 of 3
late waves); EVERY merge was rebased onto origin/main first - check git diff
main..branch for deletions of sibling files before merging.
Open after this campaign: 13 (614/613 = sibling staged; 605-600 stretch ladder;
591 sibling branch; 581 bookkeeping; 20 umbrella).


## BENCH vs CPYTHON (2026-12-23, darwin M-series, post-campaign tip 972ef3a8+)
JIT lane (run verb, 64 rows): 44 PASS / 20 FAIL vs same-host CPython 3.14.7.
- PARITY (0.9-1.2x): hashlib md5/sha256 (~0.98x), list.sort/sorted (0.90-1.26x),
  json.dumps (1.1-1.2x), str.split (1.05-1.20x), list.sort_1M 0.90x, json.loads 1MiB 0.94x.
- FASTER than CPython: base64 family 13-26x, unhexlify 2.6-3.6x, hex(big) 1.6-1.7x,
  int(str) 2.6-4.3x, int.to_bytes 2.5-3.7x, str.upper 2.7-3.8x, str.find 3.5-4.8x,
  zlib.compress 2.5-7.2x.
- GAPS: dict family 0.17-0.35x (4-6x slower - the known boxed-subscript seam, #579
  closed the AOT side; the JIT tree path remains), json.loads 48KiB 0.71x,
  str.join 48KiB 0.76x.
AOT lane (native binaries, 6/9 probes compile; p06/p08/p10 fail codegen verify):
- base64 family 12-25x FASTER than CPython; hexlify 0.8-0.9x, unhexlify 3.6x faster.
- dict rows 5.5-9.7x SLOWER than CPython (better than the 2.5x-vs-interpreter
  pre-#579 in relative terms vs CPython; interpreter remains faster than AOT on dict).
- hashlib 1.3-1.7x slower; zlib decompress ~parity; compress 1.7-4.7x faster.
- int/str conversions mostly FASTER (0.23-0.76x = faster).
Artifacts: /Volumes/tmp/bench_report_run_jit.json (64 rows),
/Volumes/tmp/aot_bench_report.json (44 AOT rows), /Volumes/tmp/aotbins/ (built probes).
AOT coverage gap: p06_str/p08_sort/p10_json fail codegen verifier - filing as the
AOT-coverage follow-up (issue needed).


## WAVE-4 CLOSEOUT (2026-12-24)
- #620 (5229b6df): AOT coverage 9/9 primitive families - the codegen-verify failures
  were an arity-table bug (apjit_h_store_global declared ctx+3, ABI ctx+2); verifier
  errors now surface per-entry. Bench artifacts + AOT-coverage hole discovered and
  closed same-day.
- #569 remainders (b56dc77b): enum member-vs-int face (int-mixin gated payload arms;
  plain Enum identity-correct, IntEnum unchanged - b211a273 mock guard untouched) +
  d[E()]=1 caret anchor (membership/subscript bands before call-anchor fallback).
- #591/#613/#617 landed by the sibling session in parallel (363d5fdb lineage).
- Bench vs CPython tabled (JIT 44/20 PASS/FAIL vs same-host 3.14.7; AOT 9/9 coverage;
  dict family remains the structural gap - see #579b proposal and Stage-D D2).
FINAL BOARD: 11 open - 614 (sibling, landing), 598-600 (T3-T5, sibling active),
601-605 (T6-T10 ladder, owner go/no-go pending: rec T6+T7 yes, T8-T10 defer),
581/20 (bookkeeping). Owner decisions D2 (#579b JIT dict fast path - rec yes)
and D3 (Stage-D D2 - rec defer) pending.

## #579B DISPATCHED (2026-12-24, per D2 default recommendation)
- JIT/tier-0 lane gets the #579 typed dict seams (port of the proven AOT pattern);
  APX_NO_JIT_DICT_FAST kill switch; consumed-pull discipline replicated.
- D1 (T6-T10 ladder) + D3 (Stage-D D2) still await the owner's call - T6/T7 gates
  staged and ready to dispatch on approval; #569 remainders + #620 fixers landed.

## #579B NEGATIVE RESULT (2026-12-24)
The JIT-lane tier-0 port of the #579 typed dict seams was implemented, gated green
(586/0), and measured: NO material win - ON vs APX_NO_JIT_DICT_FAST OFF within noise
(0.95-1.09x, all 8 dict rows). The JIT dict rows are not seam-bound; the remaining
gap is the global-dict representation (same as #578's finding). Implementation
discarded with the worktree; evidence recorded on gh #579 (issuecomment-8029908125).
Dict-parity work should route to the representation problem if pursued. Subagent
stopped after 2.9h silent (wedged post-implementation).

## OWNER DECISIONS (2026-12-24)
- D1: ladder option A - T6 pip + T7 rich gates DISPATCHED (gate-setup + wall-surfacing
  sessions); T8 httpx / T9 PyNum / T10 Django DEFERRED until T5/T6/T7 are green.
- D2: APPROVED - dict-parity investigation dispatched with the owner constraint that
  mechanisms must fit the COMPILER endgame (AOT native + wasm; JIT temporary), NOT
  runtime-JIT tricks. Time-boxed, honest-negative allowed; decision doc to gh #579.
- D3: Stage-D D2 DEFERRED (per rec).
- #581 CLOSED (fix verified landed; conformance legs run independently of rust job).

## D2 INVESTIGATION RESULT (2026-12-24, 2782ac6e pushed)
Decision doc .scratch/dict-invest-decision.md + prototype .scratch/dict_probe_proto/
(posted to gh #579, issuecomment-8046314573). Measured findings:
- JIT tree lane: global-dict re-resolution NOT the cost (#66 glob_cache absorbed it;
  hoist moved 98.8->98.0 ns = noise). Remaining ~100ns = dict-probe machinery + boxing.
- AOT lane: name re-resolution IS ~80ns/op of the 185ns getitem row - loop-invariant
  name hoisting at the EMIT stage drops it to 104ns (1.8x) with ZERO codegen changes.
  This is the cheap 1-session companion win the investigation recommends FIRST.
- D2 open question ANSWERED: inline descriptor probe = 1.5ns/access vs seam-shaped
  call+try_lock floor 7.3ns (2.2ns with enter/exit gate) = ~3.3x per access; G5's
  30-60ns target reachable. Wasm: WasmGC struct/array loads express the probe 1:1
  (the design docs' NOT-VERIFIED guess was pessimistic); single-threaded wasm needs
  no reader gate.
- NOT-DOABLE verdicts: compile-time hidden-class/type-feedback for AOT (no feedback
  exists at build time; PGO is a separate architecture); slot-based module locals as
  specified (breaks global visibility; gh #578 stands) - replaced by the
  semantics-preserving emit-stage hoist.
ROADMAP: (1) loop-invariant name hoist at emit stage (1 session, 1.8x AOT dict);
(2) D2 published-descriptor inline probe (the big one, wasm-compatible).
