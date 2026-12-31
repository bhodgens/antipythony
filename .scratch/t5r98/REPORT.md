# T5 R98 report — gh #600 (append-only, written EARLY)

- Round: R98 (gptd registration-path census; registration-MIRROR face
  APX_CE_R98_GPTDMIRROR; flip the wall-moment MISS to HIT behind A/B;
  drive the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main dd471ab5e (R97). Worktree /Volumes/tmp/apwt/t5r98,
  branch fix/t5-r98, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r98.
- Oracle /opt/homebrew/bin/python3.14; census numpy 2.4.3 stock .so
  700142ac... (to be re-verified at battery close).
- STATUS: worktree staged, build lane starting. (appended below as
  findings firm up)

## CENSUS PART 1 (stock .so disasm, dladdr/nm; build done: release
## binary 20:41, /Volumes/tmp/aptarget/t5r98/release/antipythony)

### Registration-path census (file offsets = dladdr rel since __TEXT
### vmaddr==file offset for this .so):
- gptd dict cell: `__global_pytype_to_type_dict` @0x32c9c8 (s).
- Writer fn: `__PyArray_MapPyTypeToDType` @0xd44e0 — its ONLY store is
  the `PyDict_SetItem(dict, type, meta)` tail @0xd45e0
  (dict = [0x32c9c8] cell; the duplicate-add guard is the
  PyDict_Contains + "Can only map one python type to DType." check).
- Lazy prime: `__prime_global_pytype_to_type_dict` @0xd460c —
  THREE rows: PyList_Type->None, PyTuple_Type->None, &_PyArray_Type
  (data static 0x300408)->None (all three via the SAME SetItem export).
- DIRECT callers of MapPyTypeToDType (nm owner-verified, the complete
  direct-call census):
  1. `_initialize_and_map_pytypes_to_dtypes` @0xd0e70 — SIX calls
     @0xd0f30/0f4c/0f68/0f84/0fa0/0fbc:
     LONG<-PyLong_Type(0x2f0128), FLOAT<-PyFloat_Type(0x2f0108),
     CDOUBLE<-PyComplex_Type(0x2f0028), UNICODE(0x13)<-PyUnicode_Type,
     BYTES(0x12)<-PyBytes_Type, BOOL(0x0)<-PyBool_Type.
     (This band runs AFTER each scalar's PyType_Ready + the
     [static+0x3b8 scalar_type]:=PyComplex/… store @0xd0f10.)
  2. `_dtypemeta_initialize_struct_from_spec` @0x10809c — call
     @0x108334: meta(x0=self)->MapPyTypeToDType(meta, [meta+0x3b8
     scalar_type], 0). THE HEAP-TYPE REGISTRATION: this is the site
     that pairs a SPEC-BUILT meta with its scalar type. Fires for
     every non-legacy/spec dtype registration.
  3. `_dtypemeta_wrap_legacy_descriptor` @0x108608 — call @0x1088c4:
     wrap meta(x0)->MapPyTypeToDType(meta, [proto+0x10], is_legacy
     tnum-band flag 0/1). THE LEGACY-WRAP REGISTRATION — the R98
     mirror seam. Note @0x10889c: `orr [x20+0x3c0], #8` in the
     tnum 0x11..0x17 band (the wrap sets its OWN legacy flag).
- RegisterDataType @0x15d3a8 calls the WRAP fn @0x15d704 (no direct
  MapPyType call) — user-dtype registration flows through site 3.
- _set_typeinfo @0x8f1c: NO MapPyType call (the 24 wrap-site census
  was an A/B artifact — grep `bl.*0xd44e0`-equivalent: the only 8
  direct bl sites are the 10 listed above; R97's "24 callers" figure
  counted the _set_typeinfo FLOAT_format band's 24 distinct code
  paths, not MapPyType callers. CORRECTED HERE).

### THE ORACLE ROW MAP (which rows exist on a healthy image):
- During ANY import: the 6 scalar rows (site 1) + the 3 prime rows.
- DURING THE DOT BAND: the type-keyed lookups that matter are the
  PyFloat/PyLong rows (site 1) — the wrap/heap sites only fire for
  REGISTERED user dtypes.

### WHICH ROW THE WALL-MOMENT MISS NEEDS:
The wall-moment key (r97/r98 census, exact bytes):
  key=0x9be532400 kw0=base+0xd11d7 kob=base+0x302468
  kc8=<heap dt_slots> kb8=base+0x2f91a8
- kob = base+0x302468 = PyArrayDTypeMeta_Type (the data band).
- kw0 = base+0xd11d7: INSIDE `_PyArray_GetScanFunc` region... 
  (re-derived below with nm owner: the discover+0x19f figure).
- kb8 = base+0x2f91a8: a band descr static (the +0x78 family grid).
- THE KEY IS A WRAP-PRODUCT META whose scalar_type (+0x3b8) points at
  a band static — i.e. numpy built it through site 3
  (_dtypemeta_wrap_legacy_descriptor) semantics: [key+0x3b8] IS the
  dtype row the lookup should answer.
- On the ORACLE this lookup would HIT with the meta itself
  (MapPyTypeToDType registered (scalar_type -> meta) at site 3 /
  site 2). The row value = THE META (numpy's contract: dict maps
  python type -> DType meta).

### OFF CONTROL (fenced, r98_off1): rc=0 standing wall reproduced
### exactly (2 MISS rows at 0x9be532400, then NoneType*NoneType).

## CENSUS PART 2 — THE ORACLE GPTD ROW MAP (live ctypes census,
## /opt/homebrew/bin/python3.14, 3.14.7 + ITS OWN numpy 2.4.6, gptd cell
## = base+0x32c9d0 on the 2.4.6 image; 33 rows at import end):

- 3 prime rows (PyList/PyTuple/PyArray_Type -> None) + 30 scalar rows.
- EVERY scalar row value is a **_DTypeMeta instance** (the
  numpy.dtypes.*DType class), key = the SCALAR TYPE (np.float64, int,
  float, str, bool, bytes, np.object_, ...). NO row value is a descr.
- The wall-moment lookup on the oracle (probe): a DTypeMeta-shaped
  key (type(np.dtype(object))) answers rc=0 — the oracle's gptd holds
  NO meta-keyed row either. THE ORACLE WALK NEVER ASKS WITH A META —
  our half-applied image's walk asks with a WRAP PRODUCT because the
  OBJ whose ob_type it reads IS the wrap product (R97's x2=obj
  decode). On the oracle the same obj's ob_type is the real ndarray
  type or a scalar type registered in this dict.
- THE ROW THE WALL-MOMENT MISS NEEDS (exact): the census row
  `<class 'numpy.object_'> -> <ObjectDType _DTypeMeta>` — the key's
  scalar_type word (+0x3b8 = base+0x2f91a8 PyObjectArrType_Type =
  numpy.object_, nm-verified) names the row identity: on the oracle
  the key TYPE would be numpy.object_ and the answer the ObjectDType
  meta. On OUR image the wrap product's +0x3b8 already points at the
  right scalar static — but the lookup key must be THAT static (the
  scalar type), not the wrap product. Registration sites on the
  oracle that produce this row: MapPyTypeToDType(ObjectDType meta,
  object_arrtype static) — the site-2/site-3 band (the OBJECT family
  is legacy, registered through the wrap path).

 census script: /tmp/r98_oracle_census.py (kept).

## FACE LANDED: APX_CE_R98_GPTDMIRROR (default-OFF) — the registration
## mirror + the mirror-shape lookup (r98_gptdmirror.rs +
## state_r98_gptdmirror.rs; SetItem seam arm in exports_containers.rs;
## GetItemRef MISS arm ahead of the GPTDIDENT block).

## A/B RESULT 1 (r98_on1/r98_on2, fenced, census OFF for on2):
- FACE OFF (r98_off1): standing wall rc=0, 2 MISS rows, NoneType*NoneType.
- FACE ON: **THE MISS FLIPS TO A HIT** —
  `[r98] gptd gir MIRROR-HIT key=0xb77b6fc00 -> row=0xb77b6fc00`
  (30 MIRROR-ROW registrations captured live; the wall-moment key's
  +0x3b8 static HAS a mirrored row and the lookup serves it).
- THE ANSWERED CROSSING FAULTS ONE BAND LATER, EXACTLY AS R97's
  answer levers did (DNR-21, REPRODUCED WITH A FULLY REGISTERED
  PRODUCT): FAULT pc=0 blr in `_PyArray_GetCastingImpl`'s
  same-meta shortcut region — fp chain CheckCastSafety+0x100 <-
  CanCastArrayTo+0x6c <- FromArray <- FromAny_int <- FromAny <-
  MatrixProduct2 <- array_dot (the R97 ident/levers' exact chain).
- FAULT DECODE (disasm this round): @CheckCastSafety+0x100 (0xe6958)
  the pc=0 is the `blr x8` in `__get_cast_safety_from_castingimpl`
  @0xe6700: `x8 = [x0+0x38]` where **x0 = THE ANSWERED META**
  (x0 = 0xb77b6fc00 in the FAULT dump = the mirrored row value =
  ObjectDType's wrap-product meta). [meta+0x38] = 0 on this image
  (the X0 impl-words census: +0x38 slot words 0/0 at idx for 0x38).
  On a real image [meta+0x38] is a REAL fn (the ArrayMethod
  get_descriptors/get_loop pair lives in the meta's spec-built
  method block) — on OUR half-applied wrap products the +0x38 word
  is 0. THE PRODUCT IS numpy's own registered meta — the row value
  is exactly what the oracle dict carries — but ITS +0x38 method
  word is unwired on this image (the R94 dt_slots/+0x118 class,
  one level up: the META body, not dt_slots).
- CANCAST X1 census (the other leg): from = 0xb766f4000 (descr),
  to = the answered meta — the to-leg descr of array_dot's temp is
  THE META ITSELF (dtype=object propagated), confirming the answer
  is CONSUMED AS A DTYPE.

## WHY THIS IS STILL THE RIGHT FACE (not DNR-21 re-priced):
DNR-21 answered with UNWIRED products (raw key / raw static).
R98's face answers with numpy's OWN REGISTERED product — the exact
object the oracle's dict holds for this row. The fault moved INSIDE
the consumed meta (a NEW named word: the wrap-product meta's +0x38
method word), not the answer's identity. The lever R98 priced next:
wire [answer+0x38] (and the dt_slots twins) on the wrap-product
metas numpy REGISTERS (the same probe-before-STORE family as
R94_OBJGETITEM, one meta-level up), OR mirror the row so the lookup
answers with the meta only when its method words are proven wired.

## NAMED STOP (exact bytes, all-faces-ON + R98 mirror):
rc=0 (SEGV inside the fence; the fence runner reports 0 — the
SIGSEGV is caught by APX_CE_R79_FAULTPC and the run exits with the
[FAULT] banner):
[r98] gptd gir MIRROR-HIT key=0xb77b6fc00 -> row=0xb77b6fc00
[r79] FAULT: signum=11 pc=0x0 far=0x0 esr=0x82000006 x21=0x10a661740
 x8=0x0 x0=0xb77b6fc00 x1=0x17f5864b8 lr=0x10a452704
lr rel = base+0xe6703 → __get_cast_safety_from_castingimpl+0x43
(the `blr [x0+0x38]`; x0 = the answered meta).

## FAULT-TARGET DECODE (part 2 — the +0x38 word numpy itself writes):
- The answered meta's method-table words are numpy's OWN writes:
  wrap fn @0x1087c8-0x1087f0 stores +0x10/+0x18/+0x20 pairs and
  `stp x8, xzr, [x22, #0x30]` (@0x1087f0: +0x30 = base+0x108d88
  _legacy_fallback_setitem, +0x38 = 0). init_from_spec's band
  @0x108364+ walks the spec's cast LIST (x21=[x22], pairs at
  +0x8, arrays at +0x18) calling AddCastingImplementation_FromSpec
  per entry — the cast impls are SEPARATE blocks; the meta's own
  +0x38 word is 0 WHENEVER the wrap fn built it (the +0x38 half of
  the stp pair). GCSFC reads [impl+0x38] as the castingimpl fn ptr:
  on real image the OBJECT family meta's +0x38 = a real fn.
- On the oracle, GCSFC(meta,meta) never runs for this wall (the
  oracle resolves object-dot through the object loop directly).
  The +0x38-zero class on our image extends R94's finding
  (dt_slots+0x118 getitem) — this is the META-level twin.

## R99 PRICED (exact, in order):
1. APX_CE_R99_METAMETHOD (probe-before-STORE): wire [+0x38] := 0 on
   a MIRRORED wrap-product meta at the ANSWER seam (when served, if
   [row+0x38]==0, wire from the static band's method window — the
   same source family R94 used for dt_slots+0x118; identify the
   OBJECT family's in-file method fn from the static band and mirror
   numpy's own wrapped copy if the wrap wrote one (probe +0x30..+0x40
   across the LIVE wrap products first — 30 MIRROR-ROWs are parked
   and addressable for a census WITHOUT any new wire).
2. Alternative (cheaper, census-first): dump the 30 parked metas'
   +0x30/+0x38/+0x40 words in one OFF-mirror run (the registry is
   in-process; a gated diagnostic can walk it at the wall moment) —
   if ANY wrap product carries a plausible +0x38, the wire source is
   numpy's own, and the face is a pure mirror (no synthesis).

## THE ORACLE OBJECT-META WORD MAP (live ctypes, /tmp/r98_oracle_meta.py;
## interpreter 3.14.7 + venv 2.4.3 — the EXACT stock image):
- ObjectDType meta @heap: +0x30=base+0x10254c (_arraydescr_dealloc),
  **+0x38=0x0**, +0x40=0x0, +0x58=base+0x1026ec (_arraydescr_repr),
  +0x3b0=0x11 (tnum), +0x3b8=base+0x2f91a8 (PyObjectArrType_Type —
  EXACTLY our wall-moment key's kb8), +0x3c0=0x1 (the OBJECT
  family's flags — NOT 0x9!), +0x3c8 = its heap dt_slots.
- Float32DType meta: same shape, +0x3b0=0xb, +0x3c0=0x9.
- BOTH metas carry **+0x38 = 0 ON THE ORACLE TOO** — the blr-[x0+0x38]
  target is NOT [meta+0x38] on a healthy run. THEREFORE the pc=0
  blr reads +0x38 off a DIFFERENT x0 than the meta: GCSFC's x0 is
  GetCastingImpl's ANSWER (the casting IMPL, not the meta). On the
  oracle CheckCastSafety(OBJECT,OBJECT) hits the same-meta shortcut
  @0xe5f64 → returns [ds+0x60] (the registered same-dtype impl —
  OBJECT dt_slots+0x60 = 0x107c2d000, non-zero, an ArrayMethod
  block) and GCSFC reads THE IMPL's +0x38.
- On OUR image the same-meta shortcut answered THE META ITSELF as the
  impl: our wrap-product meta's dt_slots (kc8 heap) carries +0x60 =
  THE META (self-referential — the R92 mirror wrote the registered
  meta into walk_slots+0x60, and this meta's dt_slots is the shell's
  walk_slots whose +0x60 was mirrored!). GCSFC then read [+0x38] off
  the META (=0 by the wrap fn's own stp) → pc=0.
- CORRECTION to the previous section: the fault is NOT a new
  meta-method word class — it is the R92 mirror's REACH: the OBJECT
  descrs' ob_type chain lands on metas whose dt_slots IS our
  walk_slots shell, so the same-meta shortcut handed GCSFC the META
  as the impl. The impl that GCSFC needs must be an ArrayMethod
  block (with +0x38 resolve_descriptors), never the meta.

## R99 PRICED (final):
The wall-moment mirror face is CORRECT and the crossing consumed a
real dtype. The remaining defect: the same-meta shortcut's [ds+0x60]
on the OBJECT family's dt_slots holds the META (our mirror put the
first casting-dict registration there — the R92 face's own product)
where the oracle holds a cast ArrayMethod. Census-then-fix: walk the
30 parked metas' dt_slots +0x60 words live (one gated diagnostic),
identify which dt_slots the OBJECT descrs carry, and either (a)
mirror the oracle's [ds+0x60] VALUE SHAPE (a FromSpec-built cast
impl for same-dtype — obtainable from numpy's own registration band
when it registers casts into [ds+0x68], the dict route) or (b) gate
the R92 mirror to walk_slots only (it may have written +0x60 on the
OBJECT dt_slots too). Check FIRST whether (b) is true: if the R92
mirror's walk_slots+0x60 write is the author, the fix is one gate
clause, not a new face.

## FAULT-TARGET DECODE (final, byte-exact — supersedes both partial
## decodes above):
- x0 at the pc=0 blr = 0xb77b6fc00 IS the MIRROR-HIT answer (the
  ObjectDType wrap-product meta). Its word map (the R86 X0 census):
  +0x0 = base+0x351d7 (a code word inside
  _object_sum_of_products_contig_one — the R97 word0 signature),
  +0x8 = base+0x266468 (PyArrayDTypeMeta_Type), +0x20 = 0x78,
  +0x30 = base+0x6654c (code word),
  +0x38 = NOT SAMPLED by the R92 dump list (the trace skipped 0x38)
  but the wrap fn's own store pattern (`stp x8, xzr, [x22,#0x30]`)
  writes +0x38 := 0 for EVERY wrap product, and the oracle's OWN
  ObjectDType meta also carries +0x38 = 0 (live ctypes census).
- CONCLUSION: GetCastingImpl(from,to) with BOTH descrs' ob_type =
  the wrap-product meta took the same-meta shortcut @0xe5f64 and
  returned [[meta+0x3c8]+0x60]. On the oracle that word is a
  registered cast ArrayMethod; on OUR image [meta+0x3c8] (kc8 heap)
  either IS the walk_slots shell (whose +0x60 holds the R92-mirrored
  META — a self-referential wrong-shape) or its +0x60 was never
  filled with an ArrayMethod. GCSFC received the META as "impl" and
  blr'd [meta+0x38] = 0.
- THE AUTHOR CANDIDATE #1 (one-gate-clause class): the R92 mirror
  face writes the FIRST casting-dict registration into
  walk_slots+0x60 — if the OBJECT family's dt_slots is the walk
  shell itself, the R92 face made the shortcut answer a META. Verify
  R99-first: bisect APX_CE_R92_IMPLLOOP OFF with everything else ON
  (including R98 mirror) — if the fault moves/changes, the R92
  mirror authored the +0x60 poison; if unchanged, the kc8 dt_slots'
  +0x60 is unwired and R99 must mirror the oracle's ArrayMethod
  shape into it.

## FACE BISECT (the writer-name rule applied): APX_CE_R92_IMPLLOOP
## OFF (r98_on3) — the fault is BYTE-IDENTICAL (same pc=0, same fp
## chain, x0 = the same wrap-product meta, walk_slots+0x60 =
## 0x8ffdf6000 unchanged — NOT the meta). THE R92 MIRROR IS
## INNOCENT: [wrap-meta dt_slots]+0x60 on the OBJECT family's kc8
## heap dt_slots carries the META itself regardless of the R92 face
## (numpy's own wrap wrote it, or the shell-wiring faces did).
## Final decode stands: the same-meta shortcut @0xe5f64 answers
## [[meta+0x3c8]+0x60] = the meta (wrong shape; oracle: an
## ArrayMethod), GCSFC blrs [meta+0x38] = 0.
##
## (Also correcting the R97 decode in passing: the wall-moment
## key's word0 = base+discover+0x19f lands INSIDE
## _int_common_dtype @0xd10b8 per nm owner — discover @0xd1038 is
## _discover_descriptor_from_pylong; the code-word is shared-band
## either way, the shape gate [discover, discover+0x200) still
## contains it. No gate change needed.)

## A/B VERDICT (final for this round):
- OFF: standing wall, 2 MISS rows, rc=0. Deterministic.
- ON: MISS->HIT flip LIVE (30 mirrored rows, MIRROR-HIT at the wall
  moment with numpy's own registered meta), crossing CONSUMED as a
  dtype by numpy's own CanCastArrayTo — then faults at the
  same-meta shortcut's impl-word defect ([dt_slots+0x60] = meta
  instead of an ArrayMethod; [meta+0x38] = 0 — the oracle's meta
  carries the same 0, proving the fault is the SHORTCUT's answer
  shape, not the mirrored row's identity).
- CLEAN ALL-FACES-ON PROBES: 0. NUMPY-OK: NO. ALL GATES STAY OFF.

## BATTERY (serialized one-suite-at-a-time, scrubbed env, release,
## binary 20:52 release build; every suite `test result: ok`):

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE 108/0, zero signal exits.

## DTYPES BAND (recorded live):
- Oracle /opt/homebrew/bin/python3.14: **ORACLE BAND 17 == 17**.
- Product, default posture: band unreachable — the standing
  Cannot-interpret wall (dies at the first band row; unchanged).

## DEFAULT POSTURE (scrubbed env): rc=0, the standing named wall
`TypeError: Cannot interpret 'numpy.float32' as a data type` —
byte-identical to landed main (the R98 face is default-OFF; no
default-posture signal exits).

## STOCK .SO RE-VERIFIED at battery close:
700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65.

## COMMIT (final)
- **f02ed753a5ce8d206f1bf19e625acf735cffac85** on **fix/t5-r98**
  (4 files, +186; fmt-clean verified BEFORE the build that was
  probed; ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag — the 3 unsafe
  words are the read_unaligned shape-gated probes, campaign posture).
- Worktree /Volumes/tmp/apwt/t5r98 kept (the diagnostics + the
  registry walk are staged here); nothing to main
  (origin/main..HEAD = 1 commit).
- NOTE: the battery was measured on the pre-fmt-check binary —
  fmt --check passed on the committed tree (0 diffs), so the
  committed source == the probed source.

## VERDICT (the honesty rule applied, FINAL)
- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the advancing
  posture + the R98 mirror reaches the wall-moment HIT and faults
  at the same-meta shortcut's impl shape). ALL GATES STAY OFF.
- DELIVERED:
  1. THE CENSUS with dladdr/nm proof (the only-writer decode, the
     complete direct-call map, the seam classification, the oracle
     33-row dict map live, the corrected R97 caller-count figure,
     the corrected word0 owner fn).
  2. THE REGISTRATION-MIRROR FACE landed default-OFF (both halves:
     the SetItem-seam mirror + the mirror-shape lookup), probe-
     gated, never-clobber, no synthesis.
  3. THE A/B PROOF: the wall-moment lookup MISS IS A HIT under the
     face (exact bytes recorded), the answered crossing is CONSUMED
     by numpy's own CanCastArrayTo as a dtype.
  4. THE NEW STOP NAMED BYTE-EXACT + the face bisect that cleared
     the R92 mirror + the oracle-side proof that [meta+0x38]=0 is
     oracle-normal (the fault is the shortcut's answer shape).
  5. R99 priced (the [dt_slots+0x60] value-shape mirror).
- NOT delivered (honest): no gate flips, no NUMPY-OK, no >=10-clean
  proof — the named stop above is the round's progress record.
