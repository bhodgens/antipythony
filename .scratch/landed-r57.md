# R57 landed - numpy through the C-extension bootstrap into _sanity_check (2026-12-24, main @ db68d3b3)

**The _umath_linalg bootstrap wall is broken - and it was the real-.so
route, no shim needed.** Landed db68d3b3 (rebased over the sibling's
#627/#630 landings, re-verified on the rebased tip, pushed).

Root cause: dlopen + PyInit + multi-phase exec all worked (the gh #444
machinery is sound end-to-end). Inside exec, numpy's generated
`_import_array()` resolves `_ARRAY_API` through our attr walk - but the
to_value mint returned an object whose ob_type is the CeKind kind-cell
word, failing the consumer's INLINE `ob_type == PyCapsule_Type` compare
(otool disasm ground truth @0x13730). Fix: `get_attr_impl`
(exports_objproto.rs) answers _ARRAY_API/_UFUNC_API fetches from the live
ce registry ns by minting a FRESH CPython-layout PyCapsule block (new
`mint_pycapsule_block_pub` in exports_capsule.rs) carrying the same
API-table pointer + NULL name - byte-matching the producer's
`PyCapsule_New(table, NULL, NULL)`.

**TWO named stops advanced**: past the ImportError AND past
_scimath_impl.py:29 `nx.log(2.0)` (the bonus ufunc INSTANCE-CALL face in
interp.rs: scalar-unary via f64 ops, scalar-binary via binop, name
identity from the _multiarray_umath ns rows, APX_CE_R57_UFUNC_CALL_OFF
kill-switch).

**NEW NAMED STOP**: numpy/__init__.py:821 `_sanity_check` ->
`ones(2, dtype=float32)` -> `TypeError: Cannot interpret '<class
'__main__.numpy.float32'>' as a data type`. The dtype-resolution face:
`_convert_from_any` (@0x101654) requires `PyType_IsSubtype(ob_type,
image+0x301510 scalar-class cell)` before DescrFromTypeObject.

Gates on the landed tip (re-verified post-rebase): all seven chain pins
(R50 11, R53 11, R55 10, R56 12, numpyexec 11, strdtype 11, addtype 10),
npband 10/0, chain-smoke 9/9, stdlib 60/60, zero signal exits, fmt-clean,
.so stock.

Cleanup: fix/t5-r57 branch + worktree + target dir reclaimed (35G free).

## R58 priced (in .scratch/t5r57/REPORT.md)
ONE PyType_IsSubtype face for interned scalar-class tokens against the
image's scalar-class cells - the registry mechanism already exists (the
t5-scalar dtypemeta registry answers the zero-arg class-call face). If it
lands, _sanity_check passes and numpy's own version banner prints - likely
NUMPY-OK or one stop from it.
