# R76 landed - the dtype-arg crossing fixed; nine metaface faces (2026-12-27, main @ f54f4653)

Landed f54f4653 (cherry-picked 68db589b, linear, fmt-clean, push
verified). Verified first-hand on the merged tip: with
APX_CE_R76_METAFACE=1 (+ the full face stack), the all-faces-ON chain
dies at the leaf's NAMED stop - the InitOperators/Pack band
(R61/R63-class, fault-free-stores continuation priced). This matches the
leaf's own final state; the R76 nine-face chain is live on main.

## What R66/R76 delivered
- THE BRIEF'S PRICING DISPROVED LIVE: no IsSubtype(ob_type,
  PyArrayDescr_TypeFull) query fires at the x.dot(x) crossing; the real
  wall is numpy's NPY_DT_is_legacy flags check at DTypeMeta+0x3c0 (0 on
  our half-applied-wrap image) - numpy classifies OUR OWN native float32
  descr as a user dtype.
- NINE faces gated on APX_CE_R76_METAFACE in writable_descr_copy_for
  (state.rs): meta flags@0x3c0:=0x9 (probe-first); descr kind/type/
  byteorder; meta type_num@0x3b0; meta word0 immortal tag; meta +0x3a8
  self-singleton; meta +0x3c8 walk_slots seed with the shell words wired
  from numpy's live float32 dt_slots (+0x00 discover, +0x08
  is_known_scalar_type, +0x10 default_descr, +0x18 common_dtype, +0x30
  setitem); the 17-family Pack-band rescan; the static-band +0x3c8
  0x78-overlap mirror; the descr-handout walk.
- A/B PROOF: all-faces-ON, x.dot(x) executes PyArray_ObjectType to
  completion WITHOUT the TypeError, PyArray_PromoteTypes runs its legacy
  fast path, PyArray_CommonDType executes the common-dtype call - three
  bands past the round's wall. Default posture byte-identical.

## NEW NAMED WALL (R77)
InitOperators-band PyArray_Pack setitem transfer
(get_initial_from_ufunc <- PyArray_NewLegacyWrappingArrayMethod <-
InitOperators; .ips 010734 CommonDType pc=0 -> Pack blr-through-tag
0x...c0000000, otool Pack @0xd4ae4). Six completed bisects localize the
early-stop author to the in-block copy faces - priced next wave:
FAULT-FREE STORES (vm_read-backed destination probe; stores currently
probe sources only, and in-image metas can sit on read-only
__DATA_CONST pages) + a tag-vs-seed per-face A/B.

Cleanup: branch/worktree/target reclaimed (59G free after sibling
reclaims).

## R77 priced
Fault-free stores + the tag-vs-seed per-face A/B on the R76 face stack ->
the Pack band -> iterate toward NUMPY-OK. The R76 face infrastructure is
the base R77 extends.
