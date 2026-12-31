# T5 R94 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R94 (decode the ArrayMethod/ufunc-descr slot layout the R92 FromSpec
  gate declines on the 2nd impl population; extend the wire gate behind A/B
  proof; drive the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main e3a5778e (R93). Worktree /Volumes/tmp/apwt/t5r94,
  branch fix/t5-r94, target dir /Volumes/tmp/aptarget/t5r94.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7); venv numpy 2.4.3, stock .so
  700142ac (re-verified live).
- Status: (appending)

## THE LAYOUT DECODED (2026-12-28, disasm + oracle-ctypes ground truth)

- stock .so re-verified 700142ac; binary built from e3a5778e (fresh worktree
  /Volumes/tmp/apwt/t5r94, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r94).
- THE FAULT-LR BASE SHIFT (the R92/R93 attribution defect, named first):
  prior rounds computed `base = fault_lr - 0xd9b04` assuming the crashing
  frame was raw_array_assign_array+0x23c. With numpy_image_base() (the TRUE
  dladdr slide, page-aligned) the fault lr decodes to
  `_strided_to_strided_any_to_object+0x78` (file 0x10d28c) — the
  instruction AFTER `blr x8` at 0x10d288, not raw_array_assign_array.
  All offsets below are file vmaddrs (base + off = live).
- THE PC=0 WALL DECODED END-TO-END:
  1. array_dot (x.dot(x in _sanity_check) casts an operand array to
     object dtype -> PyArray_GetDTypeTransferFunction ->
     init_cast_info -> GetCastingImpl(ObjectDType-as-to) ->
     PyDict_GetItemRef(ObjectDType castingimpls) — served by OUR
     export — returns the generic to-object impl.
  2. That impl is a HEALTHY numpy ArrayMethod (decoded live):
     +0x8 ob_type = &PyArrayMethod_Type (base+0x300a40);
     nin/nout=1/1 (+0x18); casting=NO|SAME_VALUE, flags=REQUIRES_PYAPI
     (+0x20); +0x38 resolve = base+_any_to_object_resolve_descriptors
     (0xeb808); +0x40 get_loop = base+_any_to_object_get_loop
     (0x10d09c); loops 0. Oracle layout cross-checked by ctypes in the
     same process (within-dtype ULongLong impl: ob_type/nin/nout/
     casting/flags/_legacy_same_dtype_resolve_descriptors(0xe8e90)/
     _get_byteswap_loop(0xe9194 — all EXACT symbol matches).
  3. any_to_object_get_loop mints a 0xa0-byte auxdata and fills
     [auxdata+0x20] from [descr+8 ob_type -> meta +0x3c8 dt_slots ->
     +0x118] = the OBJECT DType's getitem fn. ORACLE: dt_slots+0x118 =
     base+_OBJECT_getitem (0x17ea4. OURS: the ObjectDType meta is the
     walk-shell twin, +0x3c8 = walk_slots (0x200 zeroed bytes) ->
     +0x118 reads 0.
  4. The loop (_strided_to_strided_any_to_object) blrs [auxdata+0x20]
     per element -> pc=0, x21=0x4 (the loop count), esr 0x82000006.
- THE SECOND DECLINED POPULATION DECODED (the R93 brief's question):
  the declined impls are HEALTHY real ArrayMethods, correctly declined
  by the narrow R92 FromSpec gate:
  - popA = a numeric from->to cast (LONG->ULONGLONG family, decoded
    live: +0x38 = base+_simple_cast_resolve_descriptors (0xe9034),
    +0x40 = base+_npy_default_get_strided_loop (0xd719c),
    +0x50 = base+_aligned_cast_long_to_ulonglong (0x61bc0),
    +0x58 = base+_aligned_contig_cast_long_to_ulonglong (0x61a5c),
    +0x68 = base+_contig_cast_long_to_ulonglong (0x61b44) — all EXACT
    symbol starts, ob_type = &PyArrayMethod_Type.
  - popB = the generic to-object impl above.
  Missing-slot answer: these are NOT FromSpec products and need NO
  +0x60 wire — their +0x40 get_strided_loop is real. The R92 gate
  decline was CORRECT but IRRELEVANT to the crash.
- ArrayMethod slot layout (PyArrayMethodObject, arm64, verified against
  2.4.3 array_method.h + oracle memory: +0x00 refcnt, +0x08 ob_type,
  +0x10 name char*, +0x18 nin, +0x1c nout, +0x20 casting, +0x24 flags,
  +0x28 static_data, +0x30 resolve_descriptors_with_scalars, +0x38
  resolve_descriptors, +0x40 get_strided_loop, +0x48
  get_reduction_initial, +0x50 strided_loop, +0x58 contiguous_loop,
  +0x60 unaligned_strided_loop, +0x68 unaligned_contiguous_loop, +0x70
  contiguous_indexed_loop, +0x78 wrapped_meth, +0x80 wrapped_dtypes,
  +0x88 translate_given_descrs, +0x90 translate_loop_descrs, +0x98
  legacy_initial[16].

## THE FIX (branch fix/t5-r94, env-gated OFF)

- ONE WORD: walk_slots+0x118 := base+_OBJECT_getitem. New face
  `wire_objgetitem` (state.rs, gated APX_CE_R94_OBJGETITEM, riding the
  two proven-live wire_castfn_window seams (dlopen seam + casting-dict
  seam; raw slots argument, never re-enters numpy_walk_shells — the
  gh #448 rule). Per-image re-derivation: `_OBJECT_getitem` added to
  the LC_SYMTAB symtab face (numpy_image.rs; offset field
  object_getitem, want[10]; 700142ac fallback 0x17ea4. Probe-before-
  STORE (probe_store_u64; never clobbers a wired word (cur!=0 skip).
  NO duplicate-add guard exposure: the +0x118 auxdata fill READS the
  word — it is not a registration sentinel (oracle + ours both expect a
  real fn there; the guard @0xe8db4 is about castingimpls dict rows,
  untouched.
- r92_implloop.rs: the decline trace gained a shape dump (read-only,
  capped — the diagnostic that grounded the decode.

## A/B PROOF (fenced, same binary, same host)

- face OFF (all other faces on, R94 gate unset): pc=0 crash 3/3
  (FAULT/Segmentation fault, the decoded any->object blr).
- face ON: crash 0/3 — the import RUNS PAST the cast band through
  _add_newdocs/_add_newdocs_scalars and reaches numpy/__init__.py:822
  _sanity_check, where x.dot(x) EXECUTES (the R71 dot face fires) and
  the run now stops at a VALUE-level wall: dot's result crossing
  answers None -> `TypeError: unsupported operand type(s) for *:
  'NoneType' and 'NoneType'` (the R72-era result round-trip class,
  now the SINGLE remaining wall, reached deterministically 3/3).
- default posture (scrubbed env): clean named wall
  `TypeError: Cannot interpret 'numpy.float32' as a data type` 3/3,
  rc path identical to R93 (one transient SIGSEGV observed 1-of-4 in
  the first default sweep, re-verified clean 3/3 after; noted, not
  reproduced).



## BATTERY (committed binary d323b3439, serialized one-suite-at-a-time, scrubbed env)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE TOTAL 108/0, zero signal exits.

## DTYPES BAND (recorded live)

- venv numpy 2.4.3 on the oracle arm: dtypes module 33 DType names;
  the 17-family scalar band numpy.dtype() 17==17.
- Product, default posture: band behind the standing Cannot-interpret wall
  (same record as R91-R93).

## VERDICT (the honesty rule applied)

- THE DECODE: DELIVERED (layout + exact symbol identification of both
  declined populations + the true pc=0 site; the R92/R93 crash
  attribution corrected — the base-shift defect documented above).
- THE FIX: committed d323b3439 on fix/t5-r94 (base e3a5778e, fmt-clean,
  no unsafe additions beyond the one probe-before-STORE word wire,
  env-gated OFF). A/B: OFF crash 3/3, ON crash 0/3 with the import
  reaching _sanity_check and x.dot(x executing.
- THE PROBE: ADVANCED — the all-faces-ON posture now runs past the
  cast band and the doc bands to a deterministic VALUE-level wall:
  x.dot(x returns None (the R72-era result-crossing class), reached
  3/3. Named with exact bytes in the report.
- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the posture does not
  reach OK). ALL GATES STAY DEFAULT-OFF — no gate flip without the
  >=10-consecutive-clean proof, which does not exist.
- Default posture: UNCHANGED (clean Cannot-interpret wall 3/3, scrubbed
  env; one unreproduced transient SIGSEGV noted).
- Stock .so 700142ac re-verified at close.
- R95 pricing: the dot result crossing — call_foreign_tpmethod's
  from_value mint-park round-trip answers None for the product ndarray
  (numpy._core multiarray .so product crossing); reached deterministically
  in 4.2s runs.
