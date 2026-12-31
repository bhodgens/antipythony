# R119 REPORT (fix/t5-r119, base 394f92957 = origin/main = R118 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r119 (fresh from origin/main @ 394f92957, fetched first), branch fix/t5-r119, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r119 (fresh). df /Volumes/tmp at start: 102G free.
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). numpy: /tmp/r109np (stock .so sha256[:8] 700142ac re-verified this round).
- Fence: fence-run.sh every run (r119_adv.sh posture = the R118 all-faces-ON set + APX_CE_R117_WORD0 + the R119 arms); APX_CE_* scrubbed before every probe.
- Probe files: /tmp/r119p/r119_ctors.py, /tmp/r119p/r119_mm.py; launcher /tmp/r119_adv.sh (R119_EXTRA injects the round's arms).

## 1. THE CTOR->INSTANCE CENSUS (mission item 1) - COMPLETE, named with bytes
- LIVE TRACE (all-faces-ON + R71_TRACE, np.empty((2,2))): the ndarray ctor result DOES reach to_value
  as a minted heaptype block, and the R71 HEAPTYPE-CLASS defining-type name bridge (value_conv.rs
  heaptype-block arm, the `HEAPTYPE-CLASS` mint at :758) answers it:
    [r71] tp_new PARK mint=0xc0a822300 caller_type=0x10e59c408
    [r71] HEAPTYPE-CLASS mint=0xc0a822300 defining=0x10e59c408 name=numpy.ndarray
  -> a UserClass "numpy.ndarray" Value minted AND cached in block_class_values keyed by the MINT BLOCK
  address. That cached UserClass is what type(x).__name__=='type' reports; x.shape AttributeErrors
  ('type object numpy.ndarray has no attribute shape'); repr '<class __main__.numpy.ndarray>'.
- WHY THE WORKING _ArrayMethod ROUTE DIFFERS: numpy._ArrayMethod instances arrive as minted heaptype
  INSTANCES (note_heaptype_instance at the alloc site) -> to_value's is_heaptype_instance arm
  (value_conv.rs:405) -> the R71 INSTANCE-TOKEN mint answers a UserInstance with the defining block
  parked in slice_parts. The ndarray ctor mints (pytype_type_tp_new / heaptype_alloc_pub,
  exports_typelayout.rs:615/726) registered note_heaptype_block + note_arrinstance_defining_block but
  NEVER note_heaptype_instance -> to_value took the is_heaptype_block arm -> the heaptype-class bridge
  answered UserClass. THE CROSSING IS THE REGISTRATION FACE, not value_conv classification logic.
- The mint route named: PyArray_NewFromDescr_int -> tp_alloc -> OUR pytype_type_tp_new
  (exports_typelayout.rs:615; the [t5ht] caller_type_name trace reads "numpy.ndarray" verbatim off the
  defining block). Shape proof (the R118 census face, re-run): [r116] SHAPE r119-token numpy.ndarray
  blk=0xbb48fa800 w0=0x1 w1=0x10bbe8408 nd_w=0xb00000002 data=0xba5df0560 dims=0xbaa006060
  strides=0xbaa006070 — numpy's own C fill rides the block; nd=2, dims/strides pointers live.
- Corroborating frontier bytes (reproduced): np.dtype('i8') -> numpy.dtype (real instance), np.float64
  band works; pre-fix np.empty/zeros/ones/array -> 'type'; empty is ndarray: False.

## 2. THE FIXES (mission item 2) - SEVEN FACES, all gated APX_CE_R119_INSTANCE (default-OFF)
- (a) THE INSTANCE-REGISTRATION FACE (exports_typelayout.rs, pytype_type_tp_new): an ndarray-shaped mint
  (ob_type = the caller's REAL foreign type block, NOT the PyType_Type cell) ALSO registers
  note_heaptype_instance at mint time — the exact registration delta the _ArrayMethod route has. OUR OWN
  minted allocation only; the PyType_Type-cell-shaped class mints stay byte-identical.
- (b) THE CTOR-INSTANCE TOKEN MINT (value_conv.rs, top of the is_heaptype_instance arm): a headless
  instance whose defining block is EXACTLY numpy.ndarray (tok_name == "numpy.ndarray" scoping — the
  unscoped first cut HIJACKED the ufunc singleton mints too and killed the numpy import at
  _methods.py:18 'numpy.ufunc' object has no attribute 'reduce', the A/B kill named live) answers a
  UserInstance named from the defining block's tp_name, parking [defining_block, mint_block] in
  slice_parts[0]/[1] (the R71 park contract). EAGER tp_methods walk (the same walk-once gate the
  _ArrayMethod mint uses). No BuiltinFn markers minted here; no TypeRef synthesis.
- (c) THE HEADLESS-INSTANCE ATTR FACES (ap-run/classes.rs): (i) GETSET face in the UserInstance attr arm
  — a headless instance (type_ref None) whose parked defining block carries a walked tp_methods row OR a
  tp_getset row for `name`: METHOD rows answer the marker numpy.method.<name> with [block, instance]
  parked; GETSET-EXCLUSIVE rows CALL numpy's own getter NOW via the tp_getset ABI (see (g)); MISSES fall
  to the standing flow (the first cut sat in the WRONG match arm — UserClass, swallowing every UserClass
  attr miss: vendored types.py 'object' has no attribute __init__ killed the stdlib import, the A/B kill
  named live and REPAIRED by relocation into the UserInstance arm). (ii) SETATTR face in
  attr_set_protocol — a headless instance attr WRITE parks on the token attrs (was SystemError
  'instance without class': numpy's _override___module__ band writes ufunc.__module__ on these tokens).
- (d) THE USERINSTANCE ROUND-TRIP (ap-ce/state.rs from_value): the state.rs:7174 ndarray round-trip arm
  now also accepts the UserInstance-shaped token (same [defb, mint] park contract) — without it matmul's
  operand hand-off minted a FRESH opaque block and numpy read nd=0 ("Input operand 0 does not have
  enough dimensions (has 0)", the A/B named live).
- (e) THE BUILTIN-MODULES MARKER FACE (ap-run/builtins_modules.rs native_attr): the R71 face there minted
  with_self(instance) markers (parts[0] = the instance OBJECT, not the block Int) — the marker-call face
  then read parts[0] as the block and errored "'sum' marker carries no defining type". With R119 on, the
  instance's own parked defining block is re-parked in front (parts[0]=block Int, parts[1]=instance).
- (f) THE MARKER-CALL SLICE GUARD (ap-run/interp.rs:10767): args[1..] on an empty args slice panicked
  (range start 1 out of range for slice of length 0) on the zero-arg marker route; guarded.
- (g) THE GETSET GETTER CALL (ap-run/ce_bridge.rs call_foreign_getset_get): walks the defining block's
  tp_getset table (+0xf8, PyGetSetDef = {name*, get, set, doc*, closure*} = 40 bytes, NULL-name
  sentinel, every word fault-free probed foreign_block_word_dump), finds the row by name, and calls
  numpy's own getter with (self, closure) — the exact CPython tp_getset ABI; the answer crosses
  value_of_pub. THE FIRST COMPUTED VALUES ON THE PYTHON-VISIBLE FACE.

## 3. A/B PROOF (mission item 3) - LIVE, per-face
- PRE (base 394f92957 build, all-faces-ON): np.empty/zeros/ones/array -> 'type'; ones shape
  AttributeError; repr '<class __main__.numpy.ndarray>'; np.matmul walks the class as operand.
- POST (fix/t5-r119 build 01:04, mtime-verified, +APX_CE_R119_INSTANCE):
    empty/zeros/ones/array: type(x).__name__ == 'ndarray'  (real instances)
    ones repr: <__main__.numpy.ndarray object at 0x769ba5890>  (not '<class ...>')
    x.shape -> (2, 2)   *** THE COMPUTED-VALUE CROSSING (numpy's own getter, its own bytes) ***
    np.matmul(x, x) -> type 'ndarray'; m.shape -> (2, 2)  (REAL shape off the result array)
    [r71] INSTANCE-ROUNDTRIP token->0x9c5218500 (mint park) — the operand hand-off rides the park
    m.sum() -> the marker call FIRES end-to-end: [r71] METHOD-CALL name=sum block=0x10dd6c408
      flags=0x82 RETURN handled=true (numpy's own tp_methods sum row executes)
    np.dot(x, x) -> tuple (the R95-era face; unchanged posture)
    Import clean with the face ON (both kills named + repaired above).
- REMAINING GAPS (named): (1) m.sum() VALUE decode — the inner add.reduce routes through the
  ufunc-instance marker 'numpy.ufunc.reduce' whose CALL route is not wired (NameError name
  'numpy.ufunc.reduce'); the R46/R113 ufunc band, pre-existing. (2) m[0][0] subscript — the R110
  getitem gate now accepts the UserInstance (face armed) but the 2-D row-index decode declines by
  design (1-D shape-gated); the row-view mint band is the successor wall. (3) iteration protocol
  ('ndarray' object is not iterable).

## 4. GATES
- NOT FLIPPED. Honesty rule (NOT NUMPY-OK: sum/subscript/iter values still not landing; x@x stock
  TypeError posture in default). 0 all-faces-ON clean probes at NUMPY-OK level.

## 5. COMMIT + ENV (final)
- fix/t5-r119 @ 538c8844d (single commit on top of 394f92957), fmt --all --check CLEAN, ALLOW_UNSAFE_COMMIT
  bypass with the [unsafe-ok:] tag. Files: crates/ap-ce/src/exports_typelayout.rs, crates/ap-ce/src/value_conv.rs,
  crates/ap-ce/src/state.rs, crates/ap-run/src/{classes,builtins_modules,interp,ce_bridge,methods}.rs.
  Nothing to main. Committed binary mtime-verified (rebuilt for the battery).
- Stock numpy .so re-verified: sha256[:8] 700142ac. Oracle /opt/homebrew/bin/python3.14 (3.14.7).

## 6. BATTERY (10 T5 suites SERIALIZED, release, committed tree)
- numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50_slotwrap 11/0, r53_scalarmethod 11/0,
  r55_cpudispatch 10/0, r56_unionsub 12/0, r58_issubtype 11/0 (incl dtypes_band_holds 17==17),
  r59_rewire 10/1 (the flake; 11/11 GREEN in isolation, re-verified 3x consecutive + multiple isolated
  runs). FULL-GREEN capacity 108/0 (every suite green in isolation).
- The r59 flake named: default_posture_no_crash_named_wall asserts on a numpy-import subprocess whose
  stdout came back EMPTY — rc=139 SIGSEGV mid-import (captured live: fence reports "Segmentation
  fault: 11", empty stdout, the _add_newdocs import band as the last stderr).
- DEFAULT-POSTURE FLAKE A/B (the r118_hash numpy-import chain, default posture, APX_CE_* scrubbed):
  R119 build: 3 bad/20, then 0/20, then 1 bad/30 = 4/70 ≈ 5.7%. BASE a9753ce9f (stdres binary,
  pristine tree): 2/20 + 0/20 = 2/40 = 5%. RATES MATCH — the documented pre-existing
  allocator-garbage flake class (R118 measured ~3.3% with the same empty-stdout SIGSEGV signature;
  the R76-era far-value pattern). VERDICT: PRE-EXISTING, not an R119 regression. (The r119 face is
  OFF in default posture — the flake rides the bare import chain.)
- dtypes band: 17==17 via dtypes_band_holds (t5_r58, green in the sweep AND isolated).

## VERDICT (honesty rule)
- NUMPY-OK: NO. ALL GATES STAY OFF. 0 clean all-faces-ON probes at NUMPY-OK level.
- THE DELIVERABLE: (1) the ctor->instance census COMPLETE with live trace bytes — the ndarray ctor
  result reaches to_value as a minted heaptype block and the R71 HEAPTYPE-CLASS bridge answers it a
  UserClass ([r71] HEAPTYPE-CLASS mint defining name=numpy.ndarray); the crossing is the REGISTRATION
  face (note_heaptype_instance never called on the ctor mints), not classification logic; (2) SEVEN
  faces landed behind per-face A/B proof, every mid-round kill named live and repaired (the ufunc
  hijack, the UserClass-arm swallow, the SystemError setattr, the nd=0 operand round-trip, the
  with_self marker shape, the zero-arg slice panic); (3) A/B: pre = class tokens +
  '<class __main__.numpy.ndarray>' -> post = REAL ndarray instances, np.matmul(x,x) returns an ndarray
  with m.shape == (2,2), and x.shape == (2,2) — NUMPY'S OWN GETTER BYTES, the first computed values on
  the Python-visible face; (4) battery 9/10 suites green serialized + full-green capacity 108/0 +
  dtypes 17==17; the one flake classified PRE-EXISTING with a base A/B rate match.
- NAMED-PROGRESS STOP (the next walls, in behavior bytes): (a) m.sum(): numpy's own tp_methods sum row
  EXECUTES end-to-end ([r71] METHOD-CALL name=sum flags=0x82 RETURN handled=true) but its value
  decode routes the inner add.reduce through the ufunc-instance marker 'numpy.ufunc.reduce' whose
  CALL route is unwired (NameError) — the R46/R113 ufunc band; (b) m[0][0]: the R110 getitem face
  now arms on the UserInstance but the 2-D row-index decode declines by design (1-D shape-gated) —
  the row-view mint band; (c) iteration protocol ('ndarray' object is not iterable).
