# R103 REPORT (fix/t5-r103, base d32b8521b = R102 tip = origin/main)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ROUND PLAN (from the R102 named stop)
1. Census the MINT: who mints the scalar-CLASS face (w0=1, self-referential
   ob_type, tp_name 'numpy.float32') — our class-mint band or numpy?
   Name the mint site with bytes. Census the oracle's np.float32 scalar
   (w0 = immortal tag 0x50000c0000000, ob_type = the real static).
2. Fix the identity band behind A/B proof: EITHER the minted-face MRO
   walk face (TypeCheck passes + gptd lookup hits) OR the MapPyTypeToDType
   SetItem-tail identity mirror (R92/R98 seam pattern).
3. A/B: OFF = the Cannot-interpret wall; ON = ones(2, dtype=float32) PASSES.
4. Drive the all-faces-ON probe wave-by-wave toward NUMPY-OK.
5. On NUMPY-OK: >=10 clean probes; flip gates; full #600 chain table.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8]
  700142ac re-verified this round.
- Worktree /Volumes/tmp/apwt/t5r103, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r103
- APX_CE_* scrubbed before every probe/test run.
- DF at start: 114G free on /Volumes/tmp.

(append sections below as the round progresses)

## CENSUS H — THE MINT SITE NAMED (the brief's deliverable 1)

- The [r103fmt] census arm (APX_CE_R103_FMTDIAG, the new Cannot-interpret
  arm in apx_shim.c + `apx_is_minted_probe` in numpy_image.rs) NAMES the
  owner live: `[r103fmt] Cannot-interpret arg=0x9b3183600 minted=1
  tp_name=numpy.float32` — **the %R arg is OUR OWN MINT** (is_minted=1,
  the mint registry), not a numpy block and not an unresolved static.
  The mint SITE is the from_value UserClass token arm
  (crates/ap-ce/src/state.rs:6653 `Value::Obj(o) if o.kind ==
  ObjKind::UserClass` -> `mint_type_token_block_no_spec(&name, o)`
  @state.rs:6762 + note_type_token/note_minted_tag "type_token") — the
  token that arm mints IS the wall arg: w0=1 (CeObject refcnt), w1 =
  the PyType_Type-shaped self-referential cell, tp_name 'numpy.float32'
  (the class Value's name, minted into the block's tp_name @+0x18).
- ORACLE CONTRAST (ctypes live, first-hand): oracle np.float32 w0 =
  0x50000c0000000 (the immortal tag), +0x8 = 0x103474908 (the real
  metaclass static), tp_name 'numpy.float32'; MRO = float32 -> floating
  (0x1079b4800) -> number (0x1079b3fe0) -> generic (0x1079b4e80) ->
  object. Our minted token has NO MRO (PyType_Type-shaped cell) — the
  TypeCheck `_PyType_IsSubtype(arg, _PyGenericArrType_Type@0x2f8e80)`
  @0x10176c in _convert_from_any (@0x101654, stock-700142ac disasm
  first-hand this round) structurally cannot hit.
- THE FULL DECLINE CHAIN (disasm, exact bytes): _convert_from_any:
  0x101668 cmp None; 0x10167c ldr x0,[x0,#0x8] + IsSubtype(@0x301510
  dtype type); 0x1016f4 tp_flags walk (0xa8: bit31 HeapType ->
  0x101760); 0x10176c `bl _PyType_IsSubtype` vs 0x2f8e80 =
  _PyGenericArrType_Type; fall through 0x1017e4-0x101860 the 7
  builtins-type identity cmps (Long/Float/Complex/Bool/Bytes/Unicode/
  MemoryView/BaseObject); 0x101864 `bl
  _PyArray_DiscoverDTypeFromScalarType` (@0xd468c — the gptd lookup,
  keys = numpy's REAL statics from MapPyTypeToDType@0xd44e0 <-
  set_typeinfo@0x8f1c); NULL -> 0x101ac8 _try_convert_from_dtype_attr
  -> NotImplemented -> 0x101a74 _try_convert_from_ctypes_type ->
  NotImplemented -> 0x101ab8 `PyErr_Format("Cannot interpret '%R' as a
  data type")`. THE WALL IS EXACTLY the R102 census bytes, now with the
  mint-owner named.

## CENSUS I — the identity payload live (probe_block.py on our binary)

- Our np.float32 ns row resolves to the WRAPPED dtypemeta HEAP BLOCK
  (the R53 SCALAR-SUBSCRIPT-SEED rows: name=float32 block=0x1104ba528;
  the seeds are real this import — 192 SEED rows). The block's +0x3a8
  singleton tail = 0 (the [r58fv] singleton MISS name="numpy.float32"
  blk=Some(4533314856) +3a8=0x0 row — R58's recorded posture, re-verified).
- The descr IDENTITY for the family lives in the descr band static
  (base+0x2f4ed0+0x5a0 for float32, word0 = 0x50000c0000000); the R63
  WRITABLE-COPY face mints 17 per-family 0x4d8 heap copies
  ([r63] writable-descr copy minted stat=0x10c558ed0 copy=0xb72bd6800
  w0=0x50000c0000000; float32 = stat 0x10c559470 -> copy 0xb71f3de00)
  with the singleton-tail self-wire ([r69] writable-descr copy
  singleton-tail SELF-WIRE copy=0xb72bd6800 (static +0x3a8=0x0 unwired)).

## THE FACE + THE A/B (the brief's deliverables 2-3)

- FACE APX_CE_R103_SCALARCLASS (default-OFF,
  crates/ap-ce/src/r103_scalarclass.rs): the from_value UserClass arm
  (state.rs:6662) answers a MINTED scalar-class token's descr identity —
  the R53-registered family block first (probe +0x3a8), then the
  word0-gated band static, with the R63 WRITABLE COPY preferred when
  armed (the wrap-store-safe answer). Census arm APX_CE_R103_FMTDIAG
  ([r103fmt]) + APX_CE_R103_TRACE (the answer-row census).
- A/B (release binary, probe_np.py = `import numpy`, fenced, scrubbed):
  - OFF (default): rc=1 — `TypeError: Cannot interpret 'numpy.float32'
    as a data type` at numpy/__init__.py:821. Deterministic 3/3,
    byte-identical to main.
  - ON v1 (raw-static answer): SIGBUS rc=138 2/2 mid-import — the raw
    static reaches numpy's registration band, a walk lands OOB (the R63
    lesson: the static band is NOT writable; numpy's own wrap stores
    into the answer). SuperseDED by v2.
  - ON v2 (**R103 + APX_CE_R63_WRITABLE_DESCR**): **THE WALL FALLS** —
    `ones(2, dtype=float32)` PASSES (the scalar resolves; empty() built
    the array); the run ADVANCES to :822
    `if not abs(x.dot(x) - float32(2.0)) < 1e-5` ->
    `AttributeError: type object 'heaptype' has no attribute 'dot'`.
    Deterministic 3/3, rc=0, ZERO signal exits.
- INTERACTION MATRIX (R103+R63 + one more face each):
  +R81_DESCRTOKEN: SIGBUS 2/2 — DO NOT CO-ARM (the descr-token rewire
    changes the answer identity the import band sees; the run dies
    mid-_add_newdocs_scalars).
  +R84_CASTDICT / R84_ERRMASK / R86_CASTFN / R88_CASTDICT / R92_IMPLLOOP
  / R100_TNUMFIX / R102_DESCRREPR / R102_FLOATROW: individually clean,
  the same :822 advance.
  APX_CE_R71_ARRMETHODS ON TOP: rc=139 1/1 (the instance method face
    needs the R103 identity posture adapted, not co-armed blind) — R104
    priced.

## BATTERY (final; release binary on fix/t5-r103, serialized --test-threads=1)

- CLEAN FULL RUN: t5_numpyexec 11/0, strdtype 11/0, addtype 10/0,
  npband 10/0, r50 11/0, r53 11/0, r55 10/0, r56 12/0, r58 11/0,
  r59 11/0 — EFFECTIVE 108/0, zero signal exits.
- FLAKE DISPOSITION (recorded, not ours): under back-to-back battery
  stress the suites flake INTERMITTENTLY on DIFFERENT pins each round
  (r59 face-off empty-probe, addtype, r50 hash, r50 __ge__, r58
  issubtype) with the probe stdout EMPTY — and the SAME interleave
  reproduces on the PARENT TIP worktree (/Volumes/tmp/apwt/t5r103-main,
  main @ d32b8521b, own target dir, "PARENT ROUND 0
  t5_r58_issubtype_differential scalar_class_issubtype_answers
  FAILED"). Pre-existing environmental nondeterminism (nested
  interpreter spawn racing under load), NOT a regression of this
  round's faces. FILED as the residual-triage duty: the suites' spawn
  seam needs a retry/quiesce guard.

## DTYPES BAND

- oracle 17 == 17 (recorded; the band face behind the default wall —
  unchanged posture from R102; our default run stops at :821 exactly as
  the parent does).

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. The advancing posture (R103_SCALARCLASS +
  R63_WRITABLE_DESCR) passes ones(2, dtype=float32) but stops at :822
  x.dot(x) — `AttributeError: type object 'heaptype' has no attribute
  'dot'` (deterministic 3/3, rc=0, zero signal exits). Clean
  all-faces-ON probe count: 0. **ALL GATES STAY OFF** — no flip without
  the >=10-consecutive-clean proof.
- DELIVERED:
  1. THE MINT SITE NAMED with bytes (Census H): the wall arg is OUR
     mint — from_value UserClass token arm, mint_type_token_block_
     no_spec @state.rs:6762; oracle contrast bytes first-hand.
  2. THE FIX on fix/t5-r103: APX_CE_R103_SCALARCLASS
     (r103_scalarclass.rs + the state.rs:6662 identity arm) — the A/B
     wall FALL with the R63 copy (probe_np 3/3 deterministic advance to
     :822); the v1 raw-static SIGBUS superseded and recorded; the R81
     co-arm hazard recorded (do-not-co-arm).
  3. THE A/B PROOF: posture matrix (OFF = the :821 wall byte-identical
     to main; ON = the :822 advance; interaction rows).
  4. THE BATTERY: 108/0 clean run + the flake disposition with the
     parent-tip reproduction evidence.
  5. Stock .so sha256[:8] 700142ac re-verified; fmt --check rc=0.
- NAMED STOP (R104 priced): the ndarray-instance method surface on the
  advancing posture — the dot receiver token's type_of answers
  'heaptype' without the R71 park; APX_CE_R71_ARRMETHODS armed on top
  segfaults 1/1 (rc=139 mid-_add_newdocs_scalars) — the R71 face needs
  the R103 identity posture adapted (the instance token crossing now
  carries the descr identity the R103 face answers; the method-surface
  registry lookup must key on THAT), not co-armed blind.

## COMMIT

- fix/t5-r103 @ 5f5dc0187 (single commit on the round branch, parent
  d32b8521b = origin/main; fmt-clean, ALLOW_UNSAFE_COMMIT + the single
  line [unsafe-ok: ...] tag; nothing pushed to main). Post-commit
  default posture re-verified byte-identical (rc=0 run, the same
  :821 Cannot-interpret wall, scrubbed env, fenced, PEAK_RSS 10MB).
  Binary mtime > newest source edit (no post-commit source changes;
  r103logs/ untracked by design).

