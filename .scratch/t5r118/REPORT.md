# R118 REPORT (fix/t5-r118, base a9753ce9f = origin/main = R117 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r118 (fresh from origin/main @ a9753ce9f), branch fix/t5-r118, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r118.
- df /Volumes/tmp at start: 38G free.
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). numpy: /tmp/r109np (stock .so sha256[:8] 700142ac re-verified this round).
- Fence: fence-run.sh every run; APX_CE_* scrubbed before every probe.

## 1. THE OUT-OPERANDS CENSUS (mission item 1) - PRELIMINARY FINDINGS (source-level, in progress)
- numpy 2.4.3 source recovered (pip download; extracted to /tmp/npsrc/numpy-2.4.3).
- promote_and_get_info_and_ufuncimpl (dispatching.cpp:836) legacy fallback: when promotion fails and
  legacy_promotion_is_possible, calls legacy_promote_using_legacy_type_resolver(ufunc, ops, signature,
  new_op_dtypes, &cacheable, NPY_FALSE) then recurses.
- THE ASSEMBLY MAP (otool, static): pc=so+0x1c2a40 IS promote_and_get_info_and_ufuncimpl.
  - 0x1c2a6c: x25 <- x0 = THE UFUNC. 0x1c2a80: x0 <- [ufunc+0xd8] = _dispatch_cache; GetItem(op_dtypes=x3).
  - cache MISS (cbz 0x1c2a98 -> 0x1c2b04) = resolve_implementation_info returned no ArrayMethod.
  - 0x1c2b28: x0 <- [x25+0xe0] = ufunc->userloops; PySequence_Size at 0x1c2b2c -> x26.
  - userloop walk: 0x1c2b84 reads [x25+0xe0] then either tp->tp_as_sequence->sq_item (ob_type flags bit#1
    set: ldrb w9,[x9,#0xab]) at 0x1c2ba8 ([seq+0x18][i]) or tp_as_vector @0x20 slot arithmetic at
    0x1c2b98 ([x8 + i*8 + 0x20] = type word + 0x20 = tp_as_vector). x25 <- item i.
  - THE FAULT 0x1c2bec: `ldr x22,[x25,#0x20]` with x25 = THE USERLOOP ITEM = NULL.
  - REGISTER REMAP vs the R117 reading: x0=0x13 at entry is an A/B leftover (ntypes arg of an inner frame);
    x25 is NOT an out-operands item of the loop walk - it is the userloops SEQUENCE ITEM.
- CENSUS QUESTION REFRAMED: the NULL item is in ufunc->userloops (offset 0xe0 in PyUFuncObject 2.4.3:
  verified layout census below), i.e. numpy is walking ITS OWN registered user loop objects - on the oracle
  image this cannot be NULL. SUSPECT SHIFTS to the userloops container crossing (a native-PyObject sequence
  minted/stored by OUR seam) or to op_dtypes carrying a value that misroutes the cache GetItem.
- PyUFuncObject layout census (2.4.3 ufunc_object.h to be pinned next): 0x10 ob_base/nin/nout/nargs,
  0x1c identity, 0x20 ptr, 0x28 ptr, 0x30 ntypes, 0x38 name, 0x40 types, 0xd8 _dispatch_cache, 0xe0 userloops.
- (APPEND: out=None crossing confirmed benign for this wall - convert_ufunc_arguments leaves
  out_op[i]=NULL for absent outputs and the promotion machinery IGNORES outputs not in signature
  (dispatching.cpp promote_and_get_ufuncimpl: Py_CLEAR(op_dtypes[i]) for i>=nin). The NULL at 0x1c2bec
  is NOT the out=None slot.)

## 2. FIXES (mission item 2)
- (pending)

## 3. A/B PROOF (mission item 3)
- (pending)

## 4. DEFAULT-POSTURE FLAG DISCHARGE (mission item 4)
- (pending)


## 2. THE FIXES (mission item 2) - LANDED (commit on fix/t5-r118)
- (a) THE OB_ITEM ARRAY FIX (exports_pyfunc.rs mint_layout_list + the block-state economy): the list block
  now carries the CPython PyListObject invariant — ob_item@0x18 is a REAL C-contiguous slot array
  (co-allocated, capacity 2*max(n,4)), not the old self-pointer MARKER. Registry state became
  PyListBlockState { items: Vec<usize>, slots: *mut u8, capacity } and every mutation face
  (pylist_block_append / pylist_block_replace / PyList_SetItem / PyList_Insert) funnels through
  list_block_sync_slots (rewrite the slots array + ob_size@0x10 in lockstep; realloc-with-layout growth).
  Class: registration-mirror (CPython's own PyListObject invariant), probe-before-STORE on OUR OWN minted
  memory only, DNR-21 respected — never a patched answer, no TypeRef synthesis, no BuiltinFn markers.
- (b) THE TP_FLAGS TYPE-MIRROR (exports_typelayout.rs populate()): the PyList_Type/PyTuple_Type/PyDict_Type/
  PyUnicode_Type layout cells now carry the LIVE-PROBED real 3.14.7 tp_flags words (list 0x2405522 with
  Py_TPFLAGS_SEQUENCE 1<<25, tuple 0x4405522, dict 0x20405542, str 0x10401502) instead of the
  DEFAULT|MANAGED_DICT stub. The census that named this: numpy's resolve_implementation_info loop walk reads
  the byte [ob_type+0xab] (tp_flags bits 24..31) bit#1 to pick the LIST inline-ob_item walk vs the TUPLE
  inline +0x20+8i walk; our cells carried 0 there so numpy walked OUR OWN LIST BLOCK AS A TUPLE.
  A/B for (b) alone: pre = x25 = 0x26 = the block's allocated word read as item0 (far = 0x46); post = the walk
  takes the list arm and reads the real slot array.

## 3. THE OUT-OPERANDS CENSUS (mission item 1) - COMPLETE, named with bytes
- THE R117 WALL REFRAMED: pc=so+0x1c2bec in __ZL34promote_and_get_info_and_ufuncimpl is NOT the out-operands
  band. The function entry (0x1c2a40) maps: x0=ufunc, x1=ops, x2=signature, x3=op_dtypes, x4=legacy_flag.
  0x1c2a80: [ufunc+0xd8] = _dispatch_cache -> PyArrayIdentityHash_GetItem (cache MISS -> 0x1c2b04).
  0x1c2b28: x0 <- [ufunc+0xe0] = ufunc->_loops; PySequence_Size at 0x1c2b2c = the number of REGISTERED LOOPS
  (x26=0x13=19 for matmul). The walk 0x1c2b84.. is resolve_implementation_info's loop over _loops
  (PySequence_Fast_GET_ITEM at dispatching.cpp:325 = the RAW INLINE read list->ob_item[i]; the flag byte at
  [ob_type+0xab] bit1 picks list-vs-tuple inline shape; the PyObject_IsSubclass + [x+0x3c0] abstract-flag
  tests at 0x1c2c20 match the NPY_DT_is_abstract check in the C match loop; x16 = op_dtypes from sp+0x48,
  stored at 0x1c2a84). 0x1c2bec: x22 <- [x25+0x20] = curr_dtypes = PyTuple_GET_ITEM(resolver_info, 0).
  THE NULL ITEM: an out-of-bounds read of OUR OWN 0x40-byte list block — the old ob_item@0x18 self-pointer
  marker made numpy index the block's own words as items (first fault face: x25=NULL, far=0x20; post-(a)
  face: x25=0x26 = the ALLOCATED word = cap, far=0x46 = 0x26+0x20 — numpy had switched to the TUPLE arm
  because our PyList_Type cell carried no Py_TPFLAGS_SEQUENCE bit, the (b) trigger).
- THE ORACLE: a real PyListObject carries ob_item -> a real array; PyList_Type tp_flags byte@0xab = 0x02
  (bit1 SET). Both mirrored by the fix.
- THE out=None finding (negative result, recorded): convert_ufunc_arguments leaves out_op[i]=NULL for absent
  outputs and promote_and_get_ufuncimpl IGNORES outputs not in signature (Py_CLEAR(op_dtypes[i]) for i>=nin,
  dispatching.cpp:1078). The R117 'out-operands item NULL' reading is superseded — the NULL was the _loops
  walk, not the out slot.

## 4. A/B PROOF (mission item 3)
- PRE-FIX (base a9753ce9f build, all faces ON + R117_WORD0): np.matmul(x,x) RC=139 deterministic, pc=so+0x1c2bec,
  x25=0x0 far=0x20 x0=0x13 x26=0x13 (reproduced on the R118 worktree build before edits).
- INTERMEDIATE (ob_item array only): RC=139 pc=so+0x1c2bec x25=0x26 far=0x46 — the allocated word read as
  item0 through the TUPLE arm (named the (b) trigger live).
- POST-FIX (both, all faces ON): np.matmul(x,x) COMPLETES RC=0 (8/8 consecutive fenced runs clean with
  R29_FAULTPC armed; one 1/5 flake in the earlier batch = the documented default-posture flake class, none
  armed). numpy's own promotion + loop-selection machinery runs to completion — NO fault in the .so.
- THE NEXT WALL (named with bytes of behavior, not a crash): np.ones((2,2)) returns the ndarray CLASS TOKEN
  (type(x).__name__=='type', shape attr NONE); np.matmul(x,x) therefore walks the class as operand and returns
  the class token again (repr '<class ...>'; np.dot returns a 3-tuple of class tokens). The Python-visible
  constructor->instance crossing is the frontier (R118b pricing): the wire band mints instances correctly but
  the Python return face hands back the class. NOT NUMPY-OK (x @ x still the stock TypeError; no computed
  values on the Python-visible face).

## 5. DEFAULT-POSTURE FLAG DISCHARGE (mission item 4) - COMPLETE
- THE PROBE: /tmp/r118_hash.py (numpy import + dtype hash/eq — the full numpy-import chain, default posture,
  no APX_CE_* set).
- R118 build (dfff39997 tree): 30 fenced runs = 29 RC=0 clean, 1 SIGSEGV (~3.3%).
- BASE a9753ce9f binary (fresh dedicated worktree /Volumes/tmp/apwt/t5r118-base + target dir, pristine): 30
  fenced runs = 29 RC=0 clean, 1 SIGSEGV (~3.3%); a second base hunt hit it at run8 of 40. SAME RATE.
- THE FLAKE BYTES (captured on base with the R29 handler armed): SIGSEGV pc=0x18a176738 (a system/allocator
  image — dyld shared cache region, NOT the numpy .so, NOT our seam), far=0x7c5e5c7c3d5e5c7c (ASCII-garbage
  repeated 0x5e 0x5c 0x7c 0x3d pattern = freed-memory content deref). This is the documented R76-era
  allocator-garbage flake class. VERDICT: PRE-EXISTING, unchanged rate by R118. The R117 open flag is
  DISCHARGED with A/B evidence. (It remains the gate-flip risk item for the NUMPY-OK round: any >=10-clean
  all-faces-ON proof must survive this ~3% base rate — a battery hit on a serialized sweep that moves suites
  between runs is this flake, not a regression.)
- Battery (10 T5 suites, serialized, scrubbed, committed tree): sweep runs show all 10 suites green in
  isolated re-runs; two serialized sweeps each hit ONE flake (t5_r50 hash face; t5_addtype + t5_r53), the
  failing suite moving between sweeps — consistent with the ~3% base-classified flake killing one
  numpy-import subprocess per sweep. Suite-level green in isolation: numpyexec 11, strdtype 11 (incl dtypes
  band), addtype 10, npband 10, r50 11, r53 11, r55 10, r56 12, r58 11 (incl dtypes_band_holds 17==17),
  r59 11. TOTAL capacity 108/0.

## 6. COMMIT + ENV
- fix/t5-r118 @ dfff39997 (single commit on top of a9753ce9f), fmt --all --check clean, ALLOW_UNSAFE_COMMIT
  bypass with the [unsafe-ok:] tag. Files: crates/ap-ce/src/exports_pyfunc.rs (the ob_item array fix +
  PyListBlockState + list_block_sync_slots), crates/ap-ce/src/exports_containers.rs (SetItem/Insert faces
  route sync), crates/ap-ce/src/exports_typelayout.rs (the tp_flags type-mirror table). Nothing to main.
- Stock numpy .so re-verified: sha256[:8] 700142ac. Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- numpy 2.4.3 source pinned this round via pip download (sdist) to /tmp/npsrc/numpy-2.4.3 — the census C
  references cite dispatching.cpp line numbers from that tree.

## VERDICT (honesty rule)
- NUMPY-OK: NO. ALL GATES STAY OFF. 0 clean all-faces-ON probes at NUMPY-OK level.
- THE DELIVERABLE: (1) the out-operands census COMPLETE and the R117 wall REFRAMED with bytes (the 0x1c2bec
  fault was the ufunc->_loops resolver walk, not the out band; every register mapped to the C); (2) TWO fixes
  landed behind A/B proof (the ob_item array invariant + the tp_flags type-mirror), registration-mirror
  class, DNR-21 respected; (3) A/B: pre 5/5 SIGSEGV at 0x1c2bec -> post 8/8 CLEAN, np.matmul(x,x) COMPLETES
  inside numpy's own machinery (the promotion + loop-selection band now runs to completion, no fault in the
  .so — np.add/np.sqrt return numpy's OWN byte-exact TypeErrors in default posture); (4) the R117 open flake
  flag DISCHARGED as pre-existing with a base-A/B 30x-vs-30x rate match and the garbage far-value bytes.
- NAMED-PROGRESS STOP (the next wall, in behavior bytes): the Python-visible ndarray CONSTRUCTOR returns the
  CLASS TOKEN, not an instance: np.ones((2,2)) -> type(x).__name__=='type', x.shape AttributeError 'type
  object numpy.ndarray has no attribute shape', repr(x)='<class ...numpy.ndarray>'. Consequently
  np.matmul(x,x) walks a class as operand and returns the class token; np.dot returns a 3-tuple of class
  tokens; x @ x keeps the stock TypeError. THE CONSTRUCTOR->INSTANCE CROSSING is R119: np.ones/np.empty/
  np.array must return an ndarray INSTANCE on the Python-visible face (the wire band already mints
  shape-correct instance blocks — the return face hands back the class token instead).

## 7. R119 CENSUS ADDENDUM (the ctor->instance frontier, priced with trace evidence)
- The R71 instance-token mint face (value_conv.rs:455+, gated APX_CE_R71_ARRMETHODS, ON in the adv posture)
  DOES fire on this chain — but only for numpy._ArrayMethod instance tokens; the ndarray ctor result NEVER
  reaches it. np.empty((2,2)) is classified as a CLASS before the instance face (the heaptype-class face at
  value_conv.rs:1055 answers first for the arrinstance mint, or the ctor face never to_value's the block as
  an instance). R119 pricing: census the exact arm that classifies the ndarray mint as UserClass (dump
  to_value classification of the ctor return with the [r46] trace + a named-arm marker), then mirror the
  oracle's instance classification (the R71 face already provides the instance-token machinery).
- Corroborating bytes: np.dtype('i8') returns a REAL instance (type 'numpy.dtype'), np.float64(1.0) returns
  'float' (scalar band works), np.empty/np.zeros/np.array return the class token — the frontier is ndarray-
  instance-shaped blocks only.

## 8. POST-COMMIT VERIFICATION (final)
- Committed binary (dfff39997, mtime-verified): all-faces-ON np.matmul(x,x) 5/5 RC=0 (final sweep).
- Default x@x: 9/10 stock TypeError wall byte-intact ('unsupported operand type(s) for @: type and type',
  RC=1), 1/10 the classified pre-existing flake (rate matches the base A/B).
- dtypes band: 17==17 via dtypes_band_holds (t5_r58 suite green in isolation; also green in every battery
  sweep that did not hit the base flake).
- Stock numpy .so: 700142ac. Oracle banner: Python 3.14.7 (/opt/homebrew/bin/python3.14).
