# R60 landed - the _sanity_check SEGV fully named (2026-12-25, main @ 39a58829)

R60's deliverable is the chain's most complete diagnosis yet: the
rewire-ON crash is named end-to-end with fault bytes, disassembly, and
GOT bindings.

**The named mechanism**: with APX_CE_R59_REWIRE=1, from_value answers the
FLOAT_Descr static for np.float32; its Py_TYPE is numpy's wrapped heap
META whose +0x100 (tp_base) / +0x158 (tp_mro) words are ZERO on this image
(the wrap memcpy'd proto+0x100 = 0, read from the .so directly). numpy's
`PyArray_DTypeOrDescrConverterRequired` gates its dtype-TYPE branch on
`Py_TYPE == &PyArrayDTypeMeta_Type || IsSubtype(...)`: our IsSubtype
answers TRUE via the minted arm, but the descr still arrives as Py_None
at array_empty -> `PyArray_NewFromDescr_int(&PyArray_Type, Py_None, ...)`
-> middle load [None->ob_type+0x3c8] = 0 -> third load NULL+0x50 -> SEGV
(pc PyArray_NewFromDescr_int+164, lr PyArray_Empty_int+200). The
timing-sensitivity (traced runs deeper) is slowdown, not a second crash.

**Landed 39a58829** (3 faces, all env-gated diagnostics + identity-gated
answers, battery 108/0 green, fmt-clean, rebased over sibling landings):
1. rewire seed-gate REPAIR: dt_slots seed no longer requires cur_c8==0 -
   the other 20 families' live words carried pre-import garbage and were
   being skipped.
2. converter-gate registry face: PyType_IsSubtype(wrapped_meta,
   PyArrayDTypeMeta_Type)=1 for REGISTERED dtypemeta blocks (CPython-
   faithful; ours differs only because the wrap is half-applied).
3. macro-parity tuple face: args_to_handle mints a REAL CPython-layout
   tuple block (numpy's __npy_parse_arguments reads args through INLINE
   PyTuple_GET_SIZE/GET_ITEM macros - proven from disasm, no call
   boundary).

**The gate stays OFF** (honesty rule): REWIRE=1 still dies 3/3 in the
same band on the final binary. The remaining unknown is the exact
non-store site inside numpy's parse (why the converter's success store
doesn't reach array_empty's descr arg) - priced as R61's first move with
the slot map already disassembled.

Cleanup: fix/t5-r60 branch deleted; worktree KEPT (the R61 continuation
leaf inherits it per the leaf's note); battery 108/0 verified on main.

## R61 priced (in REPORT.md, in order)
1. Pin the exact non-store site: breaktrace the converter (0x101498) +
   Optional early-out (0x1015fc) with the dtype slot address (-0x30 from
   array_empty's fp); candidates = second converter pair overriding the
   slot / npy_parse slot-index mapping / handle identity at the parse
   boundary.
2. If identity: descr-handle assert at the bridge->C boundary for empty().
3. With descr=static reaching NewFromDescr, the landed seed face removes
   the 0x50 fault class; re-price the downstream band.
4. Only after >=10 clean fenced REWIRE-ON probes: flip the gate + full
   #600 chain table.
