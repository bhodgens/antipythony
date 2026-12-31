# T5 R66 (gh #600) — the wrap-copy mint site located; the R60 premise corrected; the degenerate-mro defect named and fixed; the all-faces-ON crash MOVED for the first time

STATUS: MINT-SITE + MOVED-CRASH + A/B-MRO PROOF PROGRESS STOP. The priced
R66 repair landed (branch fix/t5-r66 @ **86ce9400**, parent origin/main
01a715a8 verified; nothing to main). The all-faces-ON probe **moved off the
R60/R65 NULL+0x50 Py_None wall for the first time** — but 0 consecutive
clean end-to-end probes remain, so **GATE NOT FLIPPED (HONESTY RULE);
NUMPY-OK NOT REACHED.**

Worktree: /Volumes/tmp/apwt/t5r66; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r66.
Oracle: /opt/homebrew/bin/python3.14 (3.14.7).
Probe venv: /Users/caimlas/.venv (numpy 2.4.3), .so sha256[:8] **700142ac
STOCK** re-verified before and after the battery.

## 1. THE MINT SITE (disasm ground truth, stock .so, first-hand)

`_dtypemeta_wrap_legacy_descriptor` @ .so 0x108608:
- 0x108714 `mov w0,#0x3e8` + PyMem_Malloc — the META block is numpy's own
  heap allocation. **There is no prototype-block allocation on our side of
  the memcpy** — the task brief's "pre-populate the minted prototype
  block" variant is structurally impossible; the source-repair shape is
  the only source-side fix (and it landed).
- 0x108724-0x108734: `memcpy(meta, proto+0x80, 0x3e8)` — **the copy source
  base is proto+0x80**, so dst+0x100 (tp_base) <- **proto+0x180** and
  dst+0x158 (tp_mro) <- **proto+0x1d8**. Both FILE-ZERO (read from the
  .so bytes directly). **The R60/R65 notes' "proto+0x100/0x158" figures
  are the DESTINATION offsets, not the memcpy source words** — corrected
  this round.
- 0x108738/0x10873c: tp_name = arg x1, **tp_base = arg x2 stored live**.
- 0x108748 `PyType_Ready(meta)` — under real CPython this builds tp_mro
  from tp_base. **PyType_Ready on our image is OUR export** (crates/
  ap-ce/src/exports.rs) — see finding 3.
- Callers: ~100+ direct `bl` sites in the 0x92b8 band, each passing the
  family static in x0 and a base/type arg in x2.

## 2. FACE 1 LANDED — the wrap-copy SOURCE repair (env-gated APX_CE_R66_WRAPPROTO_BASEMRO)

In the R14 prototype-wire seam (state.rs, the same gate that repairs the
prototype's word0 — mapped writable __DATA, the R21/R22 precedent):
- proto+0x180 (-> tp_base) := the rebased PyLongArrType_Type static,
  shape-gated (word0 static-immortal tag + tp_name cstr plausible).
- proto+0x1d8 (-> tp_mro) := a leaked real CPython-layout tuple block
  (mint_pytuple_block, the R61 macro-parity face).
- Each store only when the live word is EXACTLY 0 (never clobber a wired
  word); trace under APX_CE_R66_TRACE.
- **Fires live** (trace: both repairs stored at base_src=0x…200,
  mro_src=0x…258 = proto+0x180/0x1d8 exactly).

## 3. THE A/B NAMED THE REAL DEFECT — degenerate MROs from OUR PyType_Ready

The in-process A/B dump (every registered wrapped family, env-gated
APX_CE_R66_TRACE; 31 families) showed:
- **tp_base is NOT zero at the post-exec seam** — numpy's own wrap x2 arg
  carried the real abstract-family type (`numpy.dtypes._IntegerAbstractDType`,
  `numpy.signedinteger` — the abstract types DO exist on this image). The
  R60 "wrapped metas carry ZERO tp_base" premise holds only for the
  memcpy half; the live store half was wired by numpy itself.
- **tp_mro was the defect, and it is OURS**: every foreign type whose mro
  our faces produced carried a DEGENERATE size-1 tuple — [type] (the
  PyType_Type-cell donor inheritance in PyType_Ready) or [object] (the
  object-bases mint / the heaptype mint face). Real CPython answers
  4-6-entry MROs: np.int64 = (np.int64, signedinteger, integer, number,
  generic, object); the DType metas = (meta, abstract, dtype, object).

## 4. FACE 2 LANDED — the proper MRO build (env-gated APX_CE_R66_PROPER_MRO)

In PyType_Ready (exports.rs), gated on ours-wrote (the word is 0, the
donor tuple, the object-bases tuple, or ANY size-1 tuple whose item0 is
the object cell — real CPython never mints a size-1 mro):
- Walk the tp_base chain [t, base, ..., object] (bounded 8, cycle-guarded).
- Mint a leaked real CPython-layout tuple block (mint_pytuple_block) and
  store it at +0x158.
- Never clobbers a foreign-wired mro.

**A/B PROOF (the deliverable)**: OFF — all 31 families mro_size=1. ON —
the scalar classes carry host-exact mros: numpy.Int64 size 6
mro0=numpy.int64; numpy.uint8/16/32 size 6; numpy.dtypes.BoolDType size 3;
ndarray size 2; 80+ rebuilds per run. Priced continuation: the DType META
heap blocks (the numpy.dtypes.Int8DType-class registrations) stay size-1
— their Ready runs through the heaptype mint path, not the donor path;
the same face shape applies there with the heaptype mint's own tuple
added to the ours-wrote gate.

## 5. THE PROBE — crash MOVED for the first time

| posture | result |
|---|---|
| default (clean env, no APX_CE_*) | clean `Cannot interpret '<class numpy.float32>'` TypeError, RC=0, DONE, zero signal |
| all-faces-ON (R66 both faces + REWIRE + R62 + R63 + R65) | **NEW STOP**: pc = a store-through-loaded-word in OUR binary (`str x8,[x11,#8]`, far=0x8 — the R61 RwLock::unlock_queue signature byte-exact), firing inside array_empty's parse band after `empty(shape, np.float32, "C")` dispatch with the float32 class as arg1 — i.e. **the converter got PAST its gate** (the R60/R65 descr=Py_None decline no longer happens) and the R61-named-but-unidentified corruption author re-reached and re-named |

The R65 report's wall ("crash after IsSubtype(float32-meta, PADTMeta)=1
walks the meta's zero tp_base/tp_mro") is GONE: the metas now carry real
base/mro and the walk survives. The new wall is the R61 corruption author
(it fires only when a descr-shaped answer flows into numpy's wrap
machinery) — its victim block, write-watchpoint arm, and the descr-answer
flow are priced in the continuation.

## 6. Band gates (committed tip 86ce9400, release, SERIALIZED)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap_differential | 11/0 |
| t5_r53_scalarmethod_differential | 11/0 |
| t5_r55_cpudispatch_differential | 10/0 |
| t5_r56_unionsub_differential | 12/0 |
| t5_r58_issubtype_differential | 11/0 |
| t5_r59_rewire_differential | 11/0 |

**108 passed / 0 failed** — t5_r50/t5_r55 flaked in the batched pass and
passed in isolation (the serialized-battery rule). `cargo fmt --all
--check` clean. Default posture zero signal (clean-env verified). .so
stock 700142ac re-verified post-battery.

## 7. HONESTY RULE (final)

No gate flip: APX_CE_R59_REWIRE, APX_CE_R62_METACLASS,
APX_CE_R63_WRITABLE_DESCR, APX_CE_R65_METACLASS_TYPE,
APX_CE_R66_WRAPPROTO_BASEMRO, APX_CE_R66_PROPER_MRO all stay default-OFF.
0 consecutive clean all-faces-ON end-to-end probes. NUMPY-OK: not
reached. dtypes band: unchanged posture.

## 8. CONTINUATION (priced, in order)

1. Name the R61 corruption author end-to-end (now reliably re-reached):
   FAULTPC handler dump of [x0-0x400..x0+0x40] with the mint registry
   snapshot + a write-watchpoint on the victim futex word armed before
   the first descr answer. The victim's payload word carrying a
   FLOAT_Descr-class static pointer is the R61 lead.
2. Extend FACE 2 to the DType META heap blocks: add the heaptype mint
   face's own (object,) tuple to the ours-wrote gate (or run the same
   chain-walk there) so numpy.dtypes.*DType-class blocks carry real mros
   too.
3. Re-drive all-faces-ON after (1): the R61 wall is the last named
   obstacle between the converter gate and the wrap machinery.
4. Only after >=10 consecutive clean fenced all-faces-ON probes: flip the
   gates default-ON and run the FULL #600 chain (all 10 T5 suites +
   t5_npband + version banner).

## 9. Commit

fix/t5-r66 @ 86ce9400 (state.rs: Face 1 + the A/B dump; exports.rs:
Face 2 + the degenerate-1-tuple gate; probe_r66.py + probe_r66_ab.py:
the probe + the in-process A/B harness. Nothing to main. Worktree kept —
the diagnostics and this round's logs are staged there: r66_*.log/.err,
ab_*.err.)

## 10. TOOLING NOTE (for every future round)

The persistent terminal session's exported APX_CE_* env LEAKED into a
later fence-run and silently flipped that run to all-faces-ON (rc=139
read as a default-posture crash until re-run with a clean env). Always
pass a scrubbed env to fence-run.sh (or `env -u` each APX_CE_* var).
