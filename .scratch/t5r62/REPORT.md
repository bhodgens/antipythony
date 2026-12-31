# T5 R62 — the corruption-author round (gh #600)

STATUS: NAMED-AUTHOR PROGRESS STOP — five authors (A1–A5) named with live bytes and FIXED on the
branch; GATE NOT FLIPPED (0 consecutive clean REWIRE-ON probes); NUMPY-OK not reached.

Branch: fix/t5-r62 (parent: origin/main b69420d8, verified 0 ahead)
Worktree: /Volumes/tmp/apwt/t5r62 ; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r62 (absolute, fresh)
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probe venv: /Users/caimlas/.venv (numpy 2.4.3).

Mission:
1. NAME the upstream corruption author behind the rewire-ON RwLock crash.
2. Fix it behind proof.
3. >=10 consecutive clean fenced REWIRE-ON (with answer flow) probes -> flip
   APX_CE_R59_REWIRE default-ON. HONESTY RULE: no flip on unproven stability;
   a named-author progress stop is a valid deliverable.
4. NUMPY-OK -> full #600 chain table (10 T5 suites + version banner).

## Round log

- [t0] Worktree cut at origin/main b69420d8 (0 ahead, verified). Build started.
- [t1] Baseline default posture: the R58-named wall (TypeError), RC=0. numpy .so sha[:8] 700142ac stock.
- [t2] REWIRE=1+STATICFB=1 baseline: RC=139, pc=file 0xede8c = PyArray_NewFromDescr_int+164, far=0x50
  (descr=Py_None at Empty) — repro of the R61 wall. Fence `tail -40` was CUTTING the trace lines; a
  full-stderr fence variant is in .scratch/fence-full.sh.
- [t3] Added `foreign_block_word_dump` (fault-free apx_read_words dump) to the seed SHAPE-REJECT trace line.
  THE AUTHOR IS NAMED: the dump shows meta tp_name = 0x…4dc (&7=4) — an IN-IMAGE STRING-POOL C STRING
  ("numpy.dtypes.Int8DType" verbatim at .so file 0x29b4dc) REJECTED by the `tp_name & 7 == 0` alignment
  clause. C strings carry no alignment; numpy's merged name pool is byte-granular. **AUTHOR A1: the
  tp_name alignment clause in both shape gates.**
- [t4] Registry dump decode: the 40 "scalar-token cells" are numpy's band STATIC scalar types (word0 =
  the static-immortal tag, tp_name = in-image cstr, ob_type = 0 — the half-applied wrap never wired
  them). **AUTHOR A2: the `[ob_type+0x8] > 0x10000` refcnt probe** — impossible for the unwired
  statics AND for PADTMeta itself (file +0x8 = 0). Live dump confirmed mob+8 = 0x0.
- [t5] FIXES A1+A2 landed: tp_name gates now use the R18 fault-free cstr probe
  (`foreign_cstr_plausible`); ob_type gates use tp_basicsize [+0x20] (PADTMeta file basicsize = 0x3e8)
  and a `ob_type == 0 && word0 == 0x50000c0000000 && cstr(tp_name)` band-static posture.
- [t6] The rewire now FIRES (21 families: Bool..Void band statics get [+0x3A8]=stat) — and the seed
  CLOBBERED numpy's real wired tails: [Int8 type +0x3c8] was genint_type_str+0 (an in-image CODE
  pointer, &7=4), rejected by the dt_slots alignment clause and overwritten with our shell.
  **AUTHOR A3: the dt_slots live-word gate** (alignment + word0 clauses) clobbering wired words.
- [t7] FIX A3 landed: never-clobber-a-wired-word rule — any plausible in-image (numpy_image_base..
  +0x800000, any alignment) or mapped-range pointer is KEPT; only 0 / tag-class / non-pointer garbage
  is replaced.
- [t8] Rewire-ON walk still dies NULL+0x50: the rewire-tail answer path SKIPPED the R61 ob_type-chain
  seed (it lives only in the STATICFB arm). **AUTHOR A4: the answer-time seed gap.** FIX landed
  (seed at the singleton-answer arm, probe-first cur==0).
- [t9] With A4 fixed: singleton answer carries the band static FLOAT_Descr; the DTypeOrDescr converter
  still DECLINES it — Py_TYPE(static) = the heap meta whose tp_base/tp_mro are 0 (the half-applied
  wrap), so IsSubtype(Py_TYPE(static), &PyArrayDescr_TypeFull) walks to 0 → dtype slot stays Py_None
  → NULL+0x50. **AUTHOR A5: the converter decline (broken meta base chain).**
- [t10] FIX A5 landed: THE METACLASS-IDENTITY SUBTYPE FACE (in the R58 PyType_IsSubtype export, env-
  gated APX_CE_R62_METACLASS): a FOREIGN type-shaped block whose [+0x8] == &PyArrayDTypeMeta_Type
  answers TRUE for b in {&PyArrayDescr_TypeFull, &PyArrayDTypeMeta_Type} — CPython-faithful (a real
  scalar descr's type IS a DTypeMeta; DTypeMeta's base IS PyArrayDescr_TypeFull), probe-before-deref.
  A/B PROOF (same binary): arm OFF → NULL+0x50 at NewFromDescr_int+164; arm ON → numpy gets PAST
  _sanity_check and import reaches InitOperators (add_newdoc warnings for identity/nargs/nin/nout/
  ntypes/types/signature/reduce/accumulate/reduceat/outer/at all fire — deeper than any prior round).
- [t11] NEW WALL (named to bytes, NOT fixed): with the face ON, numpy's InitOperators writes a
  CORRUPTED descr word 0xffffffffb0000000 (UNREADABLE, FAULTPC x1) which a runtime-frame reader
  derefs (SEGV far=0x80, x0 = heap block 0xb8dbef218, pc/lr = runtime anon symbols +0x605d8/0x623fc;
  zero numpy-image frames). This is the next round's first probe (write-watch the corrupted word /
  catch the runtime reader's caller).

## Band gates (committed-tip binary 139a4278, release)

All 10 T5 suites GREEN in isolation (the documented flock-flake pattern: a single-suite failure moved
between strdtype/r53/r56 under host contention with sibling fence runs; every suite green on rerun):

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap (R50 pin) | 11/0 |
| t5_r53_scalarmethod (R53 pin) | 11/0 |
| t5_r55_cpudispatch (R55 pin) | 10/0 |
| t5_r56_unionsub (R56 pin) | 12/0 |
| t5_r58_issubtype (R58 pin) | 11/0 |
| t5_r59_rewire (R59 pin, R62-amended contract) | 11/0 |

Total 108 passed / 0 failed (same totals as R59/R60/R61). dtypes band: DTYPES-REGISTERED 17 (recorded;
the addtype pin's own >=16 gate passes it). Default posture: the clean named wall, RC=0, no signal.
numpy .so sha256[:8] 700142ac STOCK (verified after the battery). `cargo fmt --all --check` clean.
Binary mtime (07:28, post-fmt rebuild) newer than the newest source edit. Diagnostics env-gated only
(APX_CE_R61_TRACE / APX_CE_R59_TRACE / APX_CE_R29_FAULTPC / APX_CE_R62_METACLASS / APX_CE_R58_STATICFB;
APX_CE_R59_REWIRE stays the master gate, default-OFF).

**NUMPY-OK: NOT REACHED.** **APX_CE_R59_REWIRE STAYS default-OFF** (0 consecutive clean
REWIRE-ON-with-answer probes; the face-ON run crawls ~112 s into _add_newdocs and then dies at the
new InitOperators-band wall).

## Commit

fix/t5-r62 @ 139a4278 (4 files: state.rs, exports_pyfunc.rs, exports_pydantic.rs,
t5_r59_rewire_differential.rs; nothing to main; worktree kept for R63).

## CONTINUATION (priced, in order)

1. NAME the InitOperators-band writer of the corrupted descr word (0xffffffffb0000000): FAULTPC
   handler already captures x1; add a write-watch (lldb) or a descr-slot canary face armed before the
   first ufunc registration; symbolize the runtime reader (anon +0x605d8/+0x623fc — resolve via the
   pc-window byte match used in R61).
2. Re-drive REWIRE=1 (+STATICFB, +METACLASS) with that word protected; the crash-free DONE contract
   (the original R59 pin) is the target posture.
3. >=10 consecutive clean fenced REWIRE-ON probes → flip APX_CE_R59_REWIRE default-ON; then the full
   #600 chain table + NUMPY-OK.
4. A1-A4 are default-path gate fixes (all inside the REWIRE-gated fn, so the default posture is
   unchanged — verified by the default-probe byte-identical wall); A5 is env-gated pending stability.

## Round log (earlier entries preserved above)

## THE HONEST VERDICT (the honesty rule)

- The corruption/stall surface upstream of the rewire is now FULLY NAMED: five authors (A1-A5), each
  with live byte ground truth and each fixed behind A/B proof on this branch.
- REWIRE-ON WITH answer flow: with A5's face OFF the run still dies (NULL+0x50); with the face ON
  numpy runs much deeper but dies 1/1 in the InitOperators band (corrupted descr word, runtime-frame
  reader). **0 consecutive clean REWIRE-ON-with-answer probes. APX_CE_R59_REWIRE STAYS default-OFF.**
- NUMPY-OK: NOT REACHED. Gate flip: NOT EARNED. This is a named-author progress stop per the
  honesty rule.

