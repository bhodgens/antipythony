# T5 SCALAR ROUND 47 — SESSION RECORD

Date: 2026-12-15 (MST). Worktree: **fix-t5-r47** branched at a2765963
(the R46 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r47), CARGO_BUILD_JOBS=4. numpy 2.4.3 stock
— every face is on OUR side of the boundary (site-packages untouched).

VERDICT: **WALL ADVANCED TWO NAMED STOPS — THE .base STOP IS DEAD.** The
R46 stop (`AttributeError 'type' object has no attribute 'base'`) is
DEAD; the probe advanced through `… no attribute 'ndim'` (an
intermediate posture fixed en-route by the tp_members stride ground
truth) and now dies 3/3 release AND 3/3 debug rc=0 clean at a NEW named
non-signal stop:

    AttributeError 'type' object has no attribute '__ge__'

Suites at baseline (numpyexec 11/0, strdtype 11/0, addtype 10/0).
NUMPY-PAST-CAPSULE True throughout. No signal exit anywhere in the gate.
The dtypes registration band A/B'd BYTE-IDENTICAL against the parent-tip
binary (the R46 regression-fight gate: hand-run DTYPES-REGISTERED count
17 == 17 on both binaries, and the strdtype/addtype retry pins green).

## THE FACE (what landed — the band-safe mechanism R46 priced)

**THE FOREIGN-CLASS tp_getset/tp_members IMAGE FACE.** The R46 name-table
face regressed the dtypes C registration band because it answered names
the real C image never carried. R47's shape gates the answer on the REAL
image:

1. **THE PARK-TIME TABLE WALK** (ap-ce/exports.rs, the R42
   PyDict_SetItemString parking face): when a foreign static type block
   is parked into a module ns, beside the R42 tp_methods walk the face
   now ALSO walks
   - tp_getset (+0xf8 — cross-validated against the R42 tp_methods@0xe8
     / tp_base@0x100 / tp_dict@0x108 anchors; PyGetSetDef = {name*, get,
     set, doc*, closure*} = 40 bytes, NULL-name sentinel), and
   - tp_members (+0xf0; PyMemberDef on 3.14 = 40 bytes {name*, type@8,
     offset@16, flags@24, doc*@32}, name at +0, NULL-name sentinel —
     live-table ground truth: numpy.broadcast's members table holds
     {numiter, nd, ndim} at stride 40; an initial stride-32 guess
     mis-walked doc strings as names and was corrected by disassembly of
     the LIVE table bytes, not a header doc).
   into `state::foreign_tp_getsets` — a (block address -> names) map
   keyed by BLOCK IDENTITY, merged (never insert-overwritten; the merge
   bug — the getset walk clobbering the members-merged entry — was caught
   by the has_getset trace showing reg-hits=2 after a successful
   TPMEMBER-ROW print).

2. **THE ANSWERING FACE** (ap-run/classes.rs class_attr_get, placed after
   the R46 impostor face, BEFORE the final AttributeError): the receiver
   class Value's foreign block is recovered through the Arc-identity
   reverse bridges (heaptype_block_for_class_value + the
   block_class_values keyspace); the face answers a `numpy.getset.<name>`
   BuiltinFn marker ONLY when `state::foreign_class_has_getset` reports
   the block's own image table carries a row NAMED exactly `name`. The
   BuiltinFn marker kind is the R46 segv lesson (Descriptor-kind markers
   crossing into numpy's C add_docstring Py_TYPE dispatch crashed 3/3).

3. **NO class_ref population** — the token keeps its parent-exact None
   class_ref posture (the R46 regression's other half). The face lives in
   class_attr_get ahead of the protocol consult, so the class protocol
   never answers anything for these tokens.

WHY THIS IS BAND-SAFE: the dtypes C band's foreign meta classes carry no
tp_getset/tp_members rows named base/coords/T/…, so the face stays silent
there and the parent-exact AttributeError (swallowed by numpy's own
try/except — parent-proven safe in R46) is raised; numpy's own
flatiter/generic/ndarray/dtype/broadcast images, which DO carry those
rows, answer. Identity-keyed, never name-keyed.

## GROUND TRUTHS (live 3.14.7, numpy 2.4.3, the twice-validated rule)

- flatiter.base is a **MEMBER_DESCRIPTOR** (tp_members row), NOT a
  getset: flatiter tp_getset = {index, coords}, tp_members = {base} —
  the '.base' fetch that named this whole band is a members-table row.
- ndarray/generic/dtype `.base` ARE tp_getset rows (the walks found
  them: ndarray 20 getset rows; dtype 14 getset + 8 member rows; dtype
  members = {type,kind,char,num,byteorder,itemsize,alignment,flags}).
- broadcast.ndim is a members row (broadcast = getsets
  {size,index,shape,iters} + members {numiter,nd,ndim}).
- The R46-intermediate `ndim` stop en-route was the stride-32 members
  mis-walk missing broadcast.nd{,im}; the stride-40 ground truth fixed
  it and advanced the wall again in the same round.

## WALL LEDGER THIS ROUND

AttributeError 'type' object has no attribute 'base' (R46 stop)
  -> image face answers flatiter.base (members row) + coords/index
  -> AttributeError 'type' object has no attribute 'ndim'
     (intermediate: broadcast.nd/ndim members rows missing — stride-32
     mis-walk; stride-40 ground truth)
  -> AttributeError 'type' object has no attribute '__ge__'
     (CURRENT stop — the dtype slot-wrapper rich-comparison doc band,
     add_newdoc('numpy._core.multiarray','dtype',('__ge__',…)) at
     _add_newdocs.py:6649. On CPython `numpy.dtype.__ge__` is a SLOT
     WRAPPER (tp_richcompare) — it is in NO method/getset/member table,
     so the image-table face cannot answer it by construction.)

## R48 PRICED (the new wall)

- The slot-wrapper band: dtype/ndarray rich-comparison dunders
  (__ge__/__le__/__gt__/__lt__/__ne__/__eq__), __hash__, __len__,
  __getitem__/__setitem__/__repr__/__str__ doc attaches. These come
  from tp_richcompare/tp_hash/tp_as_sequence/tp_repr SLOTS, not tables.
  Band-safe candidate: answer slot-wrapper dunders ONLY for class
  tokens whose block is in the getset registry (identity-gated, the
  same posture this round proved safe) — the scalar DTypeMeta classes
  have NO registry entry (their blocks never took the park-time walk),
  so the dtypes C band stays untouched. Verify with an
  APX_CE_R41/R47_TRACE run on the C band which consumer, if any, reads
  comparison dunders on registry-bearing classes BEFORE pricing the
  arm as safe (the R46 lesson).
- The dtypes-band derailment consumer naming (R46's priced residual)
  remains open; the identity-gated shape makes it moot for table rows,
  but the slot-wrapper extension must re-check it.

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL AttributeError 'type'
  object has no attribute '__ge__'; NUMPY-PAST-CAPSULE True; fresh
  release binary mtime 16:40)
- probe debug **3/3 rc=0 clean** (same stop, same text; fresh debug
  binary mtime 16:33 — the R44-paid debug debt stays paid)
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline; includes
  strdtype_legacy_band_still_registered)
- addtype **10 passed / 0 failed** (baseline)
- dtypes registration band A/B: DTYPES-REGISTERED **17 == 17** against
  the parent-tip binary (both release)
- numpy 2.4.3 stock (site-packages untouched)
- no zombie probes on the host during gates (swept: 0)
- signal-exit rule: zero SIGSEGV/SIGBUS in the final gate
- en-route: /Volumes/tmp disk-full (100%) during the gate — pruned the
  LANDED r44/r45 leaf target dirs (their branches are merged into the
  fix-189 stack); disk back to 76%. No code impact.
