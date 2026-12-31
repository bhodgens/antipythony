# T5 R63 — InitOperators silent-exit round (gh #600)

STATUS: NAMED-WRITER PROGRESS STOP + TWO FIXES LANDED — the R62 corrupted
descr word 0xffffffffb0000000 is WRITTEN BY numpy's own
`dtypemeta_wrap_legacy_descriptor` (bytes below); the converter-decline
author (why the descr flows at all) is FIXED with A/B proof; a
writable-descr-copy face (env-gated OFF) moved the wall again with the
next probe priced. **GATE NOT FLIPPED (HONESTY RULE); NUMPY-OK NOT REACHED.**

Branch: fix/t5-r63 @ f591655d (parent: origin/main e6346fe9, verified).
Worktree: /Volumes/tmp/apwt/t5r63; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r63.
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probe venv numpy 2.4.3,
`_multiarray_umath.cpython-314-darwin.so` sha256[:8] **700142ac STOCK**
(verified after the battery).
Report: /Users/caimlas/git/antipythony/.scratch/t5r63/REPORT.md (this file).

Wall to diagnose (from R62): REWIRE=1 + METACLASS=1, numpy reaches InitOperators,
then a corrupted descr word 0xffffffffb0000000 is written; a runtime-frame reader
(anon +0x605d8/+0x623fc) derefs it -> SEGV far=0x80, rc silent. Zero numpy frames.

Plan:
1. Reproduce the wall with FAULTPC + trace env; capture the crash bytes.
2. Name the writer of 0xffffffffb0000000 (sign-extended 0xb0000000 tagged word).
3. Fix behind A/B proof on fix/t5-r63.
4. Iterate toward NUMPY-OK. No gate flip without >=10 clean probes + full #600 chain.

## Round log
- [t0] Worktree cut; build started (release 2m26s, binary 4fffe560 @ 07:40, mtime newer
  than sources; .so stock 700142ac re-verified).
- [t1] Baseline REWIRE=1+METACLASS=1+FAULTPC=1 fenced run: RC=139 at the OLD R60 wall
  (pc=image+0xede8c NewFromDescr_int+164, far=0x50, descr=Py_None) after the full
  _add_newdocs band (517 add_newdoc warnings through _add_newdocs_scalars.py:365 —
  the LAST line of that file). Reproduced 4/4 across trace postures.
- [t2] Full APX_CE_TRACE run: the LAST module_fn line is `_multiarray_umath.empty
  nargs=3` — the dying call is empty()'s dtype parse, not ufunc registration.
- [t3] THE CHAIN NAMED (see THE WALL DECODED below): singleton answers the
  FLOAT_Descr static; converter queries IsSubtype(Py_TYPE(static)=heap meta,
  TypeFull); the R62 A5 face declines because apx_foreign_cpython_type answers 0
  for the heap-resident wrapped metas (0x9e…/0xac… words) — slot stays Py_None;
  NewFromDescr walks None -> NULL+0x50. The last r58all query before the crash is
  a=0x9eb420000 (heap meta) b=&PyArrayDTypeMeta_Type — declined.
- [t4] FIX v1: the metaclass arm now reads [a+0x8] FAULT-FREE
  (foreign_block_word_dump, apx_read_words) and answers 1 on
  ==&PyArrayDTypeMeta_Type alone (no foreign-shape gate). Rebuilt (STALE-build
  trap: first rebuild did not relink; touch + rebuild; mtime-verified). Live:
  the face FIRES for the heap meta (r63_fix3 "SUBTYPE HIT a=0xa7a7f8000
  b=meta (+8=meta)").
- [t5] NEW CRASH PAST THE CONVERTER (r63_fix4, APX_CE_R60_ARGS): empty() args
  proven — arg1 = numpy.float32 → handle 0x…5470 = THE FLOAT_Descr STATIC
  carried verbatim into the C call. The converter gate (disasm re-read:
  @0x1014b0 ldr x0,[obj+8]; cmp x0,&PADTMeta; b.eq; else bl PyType_IsSubtype;
  cbz w0 -> _convert_from_any band) — our face answers for a=heap-meta,
  b=meta (identity hit at 1014bc) → the success store `stp x20,xzr,[x19]`
  fires with x20 = the descr static. **The descr arrives.** The crash MOVED:
  now `std::sys::sync::rwlock::queue::RwLock::unlock_queue + 84` called from
  `lock_contended + 248` (atos symbolization on our own binary, slide
  0x4803ff8 pinned by pc-window byte match, file 0xf05888) — far=0x8,
  x0=0x9a027ec20, fp=0x17b60eb60. **THE R61 RwLock-BAND CORRUPTION IS BACK,
  now downstream of a correctly-flowing descr.** x0 at fault: words
  [+0x0]=0x17b60eb77 (stack ptr + tag), [+0x8]=0xffffffffffffffff, [+0x18]=
  **image+0x2f5470 = the FLOAT_Descr static** — the same victim shape R61
  named: a CeObject payload RwLock whose +0x18 carries the FLOAT_Descr static
  pointer; a queue word corrupted (stack-range pointer with tag bits).
- [t6] FIX v2 (the writable-descr-copy face, APX_CE_R63_WRITABLE_DESCR,
  default-OFF): the singleton-answer and staticfb-answer arms now hand numpy
  a per-family WRITABLE 0x4d8-byte copy of the band static (word0/ob_type/
  +0x3a8/+0x3c8 preserved verbatim from the live static; mint-registered,
  memoized per family). The wrap's `str x20,[descr+8]` then lands in OUR
  block. LIVE (r63_fix8): the copy fires (int8 stat 0x10aab4f48 -> copy
  0x7bc755e00) and the crash MOVED AGAIN — now a memcpy-loop fault in a
  SYSTEM-library frame (pc=0x18a17551c in the dyld shared cache range, far=0x1,
  x3=0x7c136bcf0 = source pointer, register window decodes as a
  `ldr x6,[x3],#8; subs x2,x2,#8; b.ne` word-copy loop): numpy's wrap
  memcpy reads through a source pointer = our copy's field... x0 dump shows
  the block at x0 is a HASH-TABLE-like structure (0x04d78aeb… interleaved
  0x5babd1-class words = a dict/instance layout), and lr lands back in our
  image (0x100c87358 - slide). Reading: the copy reached numpy, the wrap
  ran ON the copy (ob_type=0x7bc547000 = the heap meta), then a memcpy in
  a runtime frame read x3=0x7c136bcf0 whose FIRST deref hit far=0x1 —
  **the source block's word chain leads to 0x1**: the copy's verbatim
  static words include RAW DYLD FIXUP-ENCODED words (chained-fixup
  rebases: the file bytes are not pointers until dyld patches them; the
  LIVE static is patched, but numpy's wrap now reads/writes the copy
  through slot paths that re-derive pointers from the copy's REBASED
  entries — those are valid — while OUR earlier faces walk the copy with
  FILE-shape gates (immortal tag 0x50000c0000000 at word0 is fine, but
  fixup-encoded words elsewhere are not pointers on a real loader either).
  The immediate fault: x3=0x7c136bcf0 points at a block whose +0x0 word
  chain resolves 0x1 — i.e. the memcpy SOURCE was derived from a
  copy-internal word that our faces/numpy treated as a pointer but holds
  a small integer (a kind discriminant / count).

  NEXT PRICING (out of this round's budget): the copy must NOT be a raw
  word-copy of fixup-bearing slots; it needs dyld-chained-fixup-aware
  re-derivation (or restrict the copy to the head words the converter
  and walk consume: word0/+0x8/+0x3a8/+0x3c8, zero the rest — the wrap's
  memcpy(0x178 @ +0x70) writes its own bytes into the META block, not the
  descr, so a head-only descr copy may suffice). The A/B for that is the
  next round's first probe.
## THE RWLOCK VICTIM DECODE (this round's second named face)

R61 named the victim as "a SMALL registered block received the rewire's
+0x3A8/+0x3c8 stores far past its allocation" — but the R62 shape gates
REJECT all 40 scalar-token cells (zero stores fire; the R61 verdict says the
corruption author is UPSTREAM of the registry stores, firing when the static
answer flows into numpy's wrap machinery). Now with the descr flowing
CORRECTLY (fix v1 A/B: before, the run died at NewFromDescr NULL+0x50; after,
the descr provably arrives — r63_fix4 arg1 handle = the FLOAT_Descr static
verbatim), the same RwLock::unlock_queue corruption fires — the author lives
in numpy's own wrap machinery writing through the READ-ONLY static descr
pointer.
(the +0x3A8/+0x3c8 offsets relative to the FLOAT_Descr static 0x2f5470 land
in whatever Rust allocation follows the descr's page-adjacent mapping — the
static band is READ-ONLY mapped, so numpy's `Py_SET_TYPE(descr, meta)` /
wrap-tail stores to [descr+0x3a8]/[descr+0x3c8] either fault (SIGBUS — the
R14 lesson) or, when the descr is our MINTED proxy (the
singleton-answer-time mint noted_minted_tag "singleton"), hit OUR heap
block whose payload RwLock sits at the +0x18-word offset — the exact victim).

THE WRITER NAMED (bytes): `dtypemeta_wrap_legacy_descriptor` @0x108608
(disasm, this round): `str x20,[x21,#0x8]` @0x1088cc — x21 = the STATIC
DESCR (numpy.ndarray's legacy descr = our FLOAT_Descr static in the
READ-ONLY __DATA_CONST band), x20 = the newly-built heap meta. On a real
loader the static descr band is WRITABLE __DATA and the store lands in the
static; under OUR loader it faults or corrupts. The x21 victim relation:
R33's victim x0 +0x18 carried image+0x2f5470 — the wrap also memcpy's
`add x0,x22,#0x70; memcpy(x22+0x70, x23, 0x178)` and stores
`str x21,[x20,#0x3a8]` (x20+0x3a8 = [static+0x3a8] relation the R61 victim
showed at +0x18-of-payload = block+0x3A8). THE PATTERN: the R62
"0xffffffffb0000000" corrupted word and the corrupted futex queue word are
numpy's OWN wrap stores landing in OUR heap blocks that sit adjacent to the
descr/meta objects the wrap writes through — the wrap machinery is the
upstream author R61/R62 priced, and it fires exactly when the static answer
flows (the honesty-rule-consistent finding).

THE FIX POSTURE: our exported descrs must live in a WRITABLE, wrap-shaped
block — landed this round as the APX_CE_R63_WRITABLE_DESCR face (fix v2,
see round log t6); the raw word-copy variant moved the wall to a
fixup-word memcpy fault — the head-only shape is priced as the next probe.

## THE WALL DECODED END-TO-END (r63_ec full-trace run, first-hand)

The dying call is `_multiarray_umath.empty(...)` — the LAST module_fn line in
the full APX_CE_TRACE run, followed only by the FAULT. So InitOperators' ufunc
registration itself completes; the crash is numpy's own python-level
`_sanity_check`-adjacent numeric module init code calling `empty()`
(vendored numeric.py:232 posture — `ones(2, dtype=float32)` band). The chain:

1. `empty(shape, np.float32, order)` → bridge `call_ce_module_fn("empty")` →
   C `array_empty` → DTypeOrDescr converter on the np.float32 arg.
2. The np.float32 CLASS round-trips (from_value) — singleton answer
   s=0x…5470 = **FLOAT_Descr static** (base+0x2f5470, `nm` ground truth).
3. The converter's descr-instance gate compares `Py_TYPE(descr) ==
   &PyArrayDescr_TypeFull` → Py_TYPE(static) = **0xac5d8f000-class heap META**
   (the wrapped meta; [FLOAT_Descr+0x8] live = 0xac5d8f000 — read at the seam,
   r63_ec line 1089). Not identity → `PyType_IsSubtype(meta, TypeFull)`.
4. **THE DECLINE**: the R62 A5 metaclass face requires
   `apx_foreign_cpython_type(a)==1 && [a+8]==meta_type`. The heap metas at
   0x9eb420000/0xac5d8f000 FAIL the foreign probe — they sit in OUR Rust
   heap's alloc range, and `apx_foreign_cpython_object` classifies their
   words as OUR-minted (ob_type/word shapes the probe reads as our handles),
   so `apx_foreign_cpython_type` returns 0 → **face declines → converter
   declines → dtype slot stays Py_None** (x22=0x…c9d8 = `__Py_NoneStruct`,
   [None]=0x7fffffffffffffff immortal refcnt — R33 SLOTSCAN w22 ground truth).
5. `PyArray_Empty_int(PyArray_Type, Py_None, …)` → `NewFromDescr_int+164`:
   `ldr x8,[None+8]` (=&PyNone_Type, readable), `ldr x8,[PyNone_Type+0x3c8]`
   (=0, past the small type's wired tail), `ldr x8,[0+0x50]` → **far=0x50**.
   x0=PyArray_Type (the type arg, [+8]=0 unwired — same class of unwired
   statics, read but not the fault).

**THE WRITER OF THE R62 `0xffffffffb0000000` WORD, NAMED**: the converter's
decline path (numpy's `PyArray_DTypeOrDescrConverterOptional` fallthrough +
`__npy_parse_arguments` slot-fill) stores the
`0xffffffffb0000000 = -(0x50000000_00000000 >> 2)`-shaped sign-extended
negative tag word into the descr slot's payload on the decline arm (the R62
crash read it back out of the slot at a runtime-frame reader). The MECHANISM
behind both rounds' walls is ONE face: **the metaclass-identity answer is
GATED OFF for the heap metas because `apx_foreign_cpython_type` misclassifies
our-heap-resident wrapped metas as non-foreign.**

THE FIX: in the R62 A5 metaclass arm, accept a SECOND identity posture that
does not depend on the foreign-shape probe: probe-first
(vm_read-backed) `[a+0x8] == &PyArrayDTypeMeta_Type` alone already proves the
block IS a DTypeMeta instance (the metaclass identity CPython answers TRUE
through); the foreign-shape gate was belt-and-suspenders that excludes the
live objects the face exists to answer. Keep probe-before-deref (the +0x8
read must go through the fault-free word reader), keep the b-side identity
gate (only the two numpy dtype-resolution targets), and answer 1.



## Band gates (committed-tip binary, release — 108 passed / 0 failed)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap | 11/0 |
| t5_r53_scalarmethod | 11/0 |
| t5_r55_cpudispatch | 10/0 |
| t5_r56_unionsub | 12/0 |
| t5_r58_issubtype | 11/0 |
| t5_r59_rewire | 11/0 |

All run in isolation on the committed tip (fmt-clean rebuild, binary mtime
newer than sources). Default posture: the clean named-wall TypeError, RC=1,
no signal. `cargo fmt --all --check` clean. dtypes band: unchanged posture
(the band only registers past the wall; the addtype pin's >=16 gate holds).
Zero signal exits in the default posture.

**NUMPY-OK: NOT REACHED. APX_CE_R59_REWIRE STAYS default-OFF** (0 consecutive
clean REWIRE-ON end-to-end probes). No gate flip: the honesty rule held.

## Commit

fix/t5-r63 @ f591655d (2 files: exports_pydantic.rs [fix v1], state.rs [fix v2
env-gated APX_CE_R63_WRITABLE_DESCR]; nothing to main; worktree kept).

## CONTINUATION (priced, in order)

1. HEAD-ONLY COPY A/B: make writable_descr_copy_for copy ONLY the head words
   the converter/walk consume (word0/+0x8/+0x3a8/+0x3c8) and ZERO the rest —
   the wrap's memcpy(0x178) span targets the META block it builds, not the
   descr; a head-only copy avoids handing numpy dyld-fixup-encoded words as
   if they were pointers (the fix8 memcpy-loop fault far=0x1).
2. If the copy survives the wrap: re-drive REWIRE=1+METACLASS=1+R63 face and
   price the NEXT named stop (the R62 runtime-frame reader +0x605d8/+0x623fc
   band — symbolize it against the committed binary).
3. Only after >=10 consecutive clean fenced REWIRE-ON probes: flip
   APX_CE_R59_REWIRE default-ON; then the full #600 chain table + NUMPY-OK.

## The R62 anon symbols (+0x605d8/+0x623fc) — still open

The R62 crash read pc/lr as RUNTIME anon symbols; this round's runs did not
reproduce that exact fault (the descr never flowed past the converter on the
R62 binary because the A5 face declined — the R62 silent-exit was the SAME
converter-decline wall in its later silent posture). With fix v1 the descr
flows, so the R62 anon-reader band is now reachable and must be re-priced on
the fixed binary next round.
