# R17 WIP NOTES — the ArrayMethod DType-identity face DECODED; the passing
# face lands but a repr-side SEGV forces the unlanding (T5 face rule). The
# stop is UNCHANGED from R16 (clean rc=0 TypeError, 3/3). Gate NOT met.

## THE IDENTITY CHECK, DECODED (lldb + objdump, 2026-12-07)

numpy 2.4.3 PyArrayMethod_FromSpec_int (so+0xd7338), per-entry loop
(+0xa4..): x8 = spec.dtypes[i]; entry NULL -> "must provide all
input and output DTypes" (0x2a1875); else x0 = [entry+0x8] (ob_type);
cmp x0, x19 (x19 = &PyArrayDTypeMeta_Type, 0x2a1000+0x6f0);
b.eq PASS; else bl PyType_IsSubtype(x0, x19); cbnz PASS; else
PyErr_Format(0x2a18b8 "ArrayMethod provided object %R is not a
DType.(method: %s)").

THE FAILING OBJECT (the R16 `<foreign object at 0x...>`): the
walk_meta SHELL (numpy_walk_shells().0 — its +0x8 IS descr_type_full,
so %R reprs as our opaque foreign token). The spec entry whose ob_type
is descr_type_full is walk_meta itself: a descr-band static descr's
tail was redirected at the shell by the R14/R16 repair arms, and that
same descr reaches a legacy wrapping ArrayMethod's dtypes tuple
UNWRAPPED (numpy's wrap for it never landed — MapPyTypeToDType's
PyDict_Contains never mapped its PyTypeObject; the __common cache is
anchored but the pytype KEYS are never inserted on our image).

## THE A/B MATRIX (all first-hand, release builds, 3 runs each)

a) IsSubtype shell arm + shell+0x100 = &PyArrayDTypeMeta_Type
   (base+0x302468), +0x8 untouched: STOP UNCHANGED (the check calls
   IsSubtype(a=descr_type_full, b=metatype) — `a` is the ENTRY's
   ob_type WORD, not the entry — so the arm never fires; TypeError
   rc=0 3/3; all six suites >= baseline).
b) shell +0x8 = &PyArrayDTypeMeta_Type (the +0x8 flip): the static
   compare PASSES (entry->ob_type == metatype exactly) and the import
   ADVANCES past every FromSpec registration — then SEGVs 3/3 in
   foreign_type_name (pc=ap_ce::exports_pyfunc::foreign_type_name)
   off PyErr_Format %S inside PyArray_InitializeCasts: the %S
   argument's tp_name word reads 0x73fa06e90 (a plausible-but-unmapped
   heap pointer) and foreign_type_name derefs it raw (the +0x18 >=
   0x1000 gate passes, the byte walk faults). Signal exit => NOT
   landed (the T5 face rule: a signal exit loses the clean stop).

## THE PRICED PATH (next leaf, two faces, in order)

1. HARDEN foreign_type_name: route the +0x18 byte walk through the
   shim's fault-free vm_read_overwrite (apx_cstr_plausible already
   exists — call it instead of the raw deref, or add a vm_read
   wrapper). Byte-exact: a failing read answers None (the existing
   None contract).
2. RE-LAND the +0x8 flip (walk_meta+0x8 = base+0x302468): the static
   compare then passes for every spec entry = walk_meta and the import
   advances past the whole legacy ArrayMethod registration band.
   Watch for: InitializeCasts' [x+0x3a8] singleton face (already
   satisfied — the shell carries the LONG singleton at +0x3a8), and
   any Py_TYPE(x)==descr_type_full consumer reading walk_meta's +0x8
   as a descr-type word (none found in the R13-R16 walk decodes; the
   Pack second walk is descr->+0x8->+0x3c8, one hop, then slots).

## FILES (stashed on fix-t5-r17, stash@{0})

- crates/ap-ce/src/state.rs — numpy_walk_shells: post-init tp_base
  face (shell+0x100 = base+0x302468; refreshed per call; registry is
  empty at mint time so the store lives outside the OnceLock closure).
- crates/ap-ce/src/exports_pydantic.rs — PyType_IsSubtype shell arm
  (a == walk_meta -> 8-hop base-chain walk; byte-inert until the
  +0x8 flip re-lands).
- crates/ap-ce/src/exports.rs — the [self+8]=self Ready face was
  tried FIRST and REVERTED (it broke wrap-class blocks: their
  ob_type is already the metatype; the store made the failing entry
  repr as `<class 'numpy.dtypes.BoolDType'>` — a REGRESSION of the
  stop wording; gone from the tree).
- .cargo/config.toml — target-r17 (this worktree only).
