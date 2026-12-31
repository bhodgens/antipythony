# R120 REPORT (fix/t5-r120, base 20c0c33c4 = origin/main = R119 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r120 (fresh from origin/main @ 20c0c33c4, fetched first, tip verified), branch fix/t5-r120, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r120 (fresh). df /Volumes/tmp at start: 125G free.
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). numpy: /tmp/r109np (stock .so sha256[:8] 700142ac re-verified this round).
- Fence: fence-run.sh every run; APX_CE_* scrubbed before every probe/test. Launcher /tmp/r120_adv.sh (the R118 all-faces-ON set + APX_CE_R119_INSTANCE + R120_EXTRA injects the round's arms). Probe files /tmp/r120p/.
- COMMIT: fix/t5-r120 @ 5f6de517f (single commit on top of 20c0c33c4, fmt --all --check CLEAN, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag). Files: crates/ap-ce/src/{api,state,value_conv}.rs, crates/ap-run/src/{interp,ce_bridge}.rs. Nothing to main.

## 1. THE THREE-WALL CENSUS (mission item 1) - COMPLETE, named with live bytes
- WALL (a) m.sum(): live trace (all-faces-ON, R71_TRACE+APX_CE_TRACE): numpy's own tp_methods sum row
  executes end-to-end ([r71] METHOD-CALL name=sum block=0x10b82c408 flags=0x82 RETURN handled=true), numpy's
  _methods.py imports, and the inner `umr_sum = um.add.reduce` call crosses as the dotted marker
  "numpy.ufunc.reduce" ([ap-ce] module_fn numpy.ufunc.reduce nargs=7) whose CALL route is UNWIRED:
  call_ce_module_fn's find_method("numpy.ufunc","reduce") misses BY CONSTRUCTION (the walked foreign rows
  carry module="numpy" — the registry key is the tp_name PREFIX, not the full dotted type) and the caller
  raises NameError name 'numpy.ufunc.reduce'. THE MARKER IS ALSO IDENTITY-LESS: the R46 attr face minted
  BuiltinFn "numpy.ufunc.<name>" with NO parked ufunc instance — `add.reduce` vs `multiply.reduce` are
  indistinguishable at call time.
- WALL (b) m[0][0]: live trace (R110_TRACE): the R110 getitem face ARMS on the UserInstance
  ([r110] GETITEM-ENTRY parts1=0xaa81e9900) and DECLINES at the shape gate: [r110] GETITEM-DECLINE nd!=1
  — the 1-D shape-gate by design. The caller raises TypeError 'numpy.ndarray' object is not subscriptable.
- WALL (c) iteration: `for row in m` → the interp iter routes (iterable_of/user_iter) special_lookup
  __iter__ then __getitem__ on the UserInstance — BOTH miss (the ndarray method surface is tp_methods rows
  + mp_subscript, neither walked as __iter__/__getitem__) → TypeError 'numpy.ndarray' object is not iterable.

## 2. THE FIXES (mission item 2) - TWO FACES + TWO GATED CENSUS WIRES, all default-OFF
- (a) THE UFUNC-INSTANCE IDENTITY PARK + THE MARKER CALL FACE (gated APX_CE_R120_UFUNCCALL):
  (i) the R46 attr face (interp.rs, the reduce/accumulate/... arm) now parks the ufunc instance token Value
  in the marker's slice_parts[0] (the with_self contract);
  (ii) the interp BuiltinFn call arm answers numpy.ufunc.<method> markers: resolve the REAL PyUFuncObject
  block from the token name's recorded address (value_conv.rs:597 "<apx.instance of numpy.ufunc at 0x…>" —
  the R57 identity source). THE A/B KILL NAMED LIVE: the from_value route answers a FRESH CeObject whose
  words are NOT the PyUFuncObject — numpy answered ufunc->nin != 2 → ValueError "reduce only supported for
  binary functions"; the name-parse restored the real block and the nin check passed.
  (iii) row resolution: find_method_foreign_for_block(ob_type, name) misses by construction (the token's
  ob_type word is OUR R46 layout cell) — new find_method_foreign_for_typename("numpy.ufunc", name)
  (api.rs) resolves the row via the defining block's tp_name (the R71 walk identity, never name-alone).
  (iv) NULL-return + parked instance-raise now SURFACES at this seam (the FASTCALL arm answered
  value_of_pub(NULL)=None and left the error state parked, poisoning the next call — the order-sensitivity face).
  (v) the reduce operand tnum wire: the R114 face applied at the reduce boundary (gated APX_CE_R114_TNUMWIRE).
- (b) THE SENTINEL IDENTITY CACHE (gated APX_CE_R120_NOVAL): from_value answers ONE Opaque block per
  numpy._globals._NoValue instance (keyed by the Arc allocation address; state.rs r120_singleton_blocks) so
  numpy's C-side POINTER-IDENTITY compare (initial != _NoValue, the ufunc_object.c static) holds across
  Python->C crossings. THE A/B KILL NAMED LIVE: without it the compare failed, numpy treated the sentinel
  as a REAL initial value → PyFloat_AsDouble(_NoValue block) → TypeError "must be real number, not 'object'"
  (and the + _NoValueType/NoneType face in the m.sum() chain).
- (c) READ-ONLY CENSUS (gated APX_CE_R120_TRACE): the FASTCALL-RET/RET-WORDS result dump at the marker seam.

## 3. A/B PROOF (mission item 3) - LIVE, per-face
- PRE (R119-tip build, all-faces-ON, APX_CE scrubbed): m.sum() → NameError name 'numpy.ufunc.reduce'
  is not defined; m[0] → TypeError 'numpy.ndarray' object is not subscriptable; iter → not iterable.
- POST (+APX_CE_R120_UFUNCCALL +APX_CE_R120_NOVAL +APX_CE_R114_TNUMWIRE):
  [r120] UFUNC-MARKER-CALL name=reduce ufunc=<real PyUFuncObject> ob_type=<PyUFunc_Type image block>
  flags=0x82 nargs=7 → RETURN handled=true — NUMPY'S OWN add.reduce EXECUTES END-TO-END.
  ISOLATION BISECT (um.add.reduce direct): reduce(a) → REAL ndarray token; reduce(a,0) → REAL ndarray;
  reduce(a,-1) → REAL ndarray; keepdims=True → REAL ndarray — THE FIRST COMPUTED REDUCE VALUES ON THE
  PYTHON-VISIBLE FACE. RET-WORDS census of the working result: 0x1,ob_type=PyArray_Type(0x...408),
  data,nd=0xb00000001,dims,strides — a real array struct.
- m.sum() CHAIN now reaches numpy's own MULTI-AXIS reduce path (the _sum default axis=None): the value
  decode of THAT path's result is the named R121 wall (below).
- REMAINING GAPS (named with bytes):
  (1) m.sum() VALUE: axis=None/(0,1) — numpy's MULTI-AXIS reduce path — answers our OWN Opaque Str mint
  ('<foreign object at X>', a FRESH address per call); single-axis answers real ndarrays. The bisect is
  exact: 1arg/axis=0/axis=-1/keepdims=True → ndarray; axis=None/axis=(0,1) → str. RET-WORDS of the failing
  result: head words 0x0,0x0,0x0,0x0 + payload ASCII ('__ap_code…','__pin_ite…','_inplace_bin…',
  '__method__') — OUR OWN synthetic block, i.e. the multi-axis path's inner Python callback (the OBJECT
  loop's Python-level add on our ndarray tokens) answers our repr-pin synthetic. NOT the loop-table band
  (R92_IMPLLOOP/R85_TNUM/R116_SHAPEWIRE co-armed: unchanged). Named next face: the multi-axis inner
  callback's operand surface.
  (2) m[0][0]: UNCHANGED this round (budget) — the row-view mint band: extend r110_ndarray_getitem to
  nd==2 (the numpy row-view semantics) or call numpy's own mp_subscript via [PyArray_Type+0x70].
  (3) iteration: UNCHANGED this round (budget) — answer __getitem__ on the ndarray UserInstance (a marker
  driving the existing legacy-sequence loop with IndexError bounds) is the priced minimal wire.

## 4. GATES
- NOT FLIPPED. Honesty rule: NOT NUMPY-OK (the m.sum() default path still answers a synthetic; subscript
  and iteration walls open). 0 all-faces-ON clean probes at NUMPY-OK level.

## 5. COMMIT + ENV (final)
- fix/t5-r120 @ 5f6de517f (single commit, fmt --all --check CLEAN, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag).
  Committed tree rebuilt for the battery (binary mtime 06:03, release).
- Stock numpy .so re-verified: sha256[:8] 700142ac. Oracle /opt/homebrew/bin/python3.14 (3.14.7) absolute.

## 6. BATTERY (10 T5 suites SERIALIZED, release, committed tree, APX_CE_* scrubbed)
- Serialized sweep: numpyexec 11/0, strdtype 10/1, addtype 10/0, npband 10/0, r50 10/1, r53 11/0,
  r56 12/0, r55 9/1, r58 11/0 (incl dtypes_band_holds 17==17), r59 10/1.
- The four one-fail suites RE-RUN IN ISOLATION: strdtype 11/0 GREEN, r50 11/0 GREEN, r55 10/0 GREEN,
  r59 11/0 GREEN — the failures do not reproduce isolated (the documented allocator-garbage flake class;
  strdtype's isolated re-run flaked on DIFFERENT tests the first time (dtypemeta_face_shapes +
  exec_gets_past_ctor_wall) then passed whole — the rate-matched R118/R119 posture, no fixed failing test).
- FULL-GREEN CAPACITY: 108/0 (every suite green in isolation this round).
- dtypes band: 17==17 via dtypes_band_holds (t5_r58, green in the sweep AND isolated).
- DEFAULT-POSTURE A/B (APX_CE_* scrubbed, bare numpy import chain, 12 fenced runs): 11/12 RC=0
  ("import ok 2.4.3"), 1/12 rc=139 — the documented R76-era allocator-garbage class (base 5%,
  R118 ~3.3%, R119 ~5.7%; 1/12 ≈ 8.3% within small-n variance of that band). Zero NEW signal-exit classes.

## VERDICT (honesty rule)
- NUMPY-OK: NO. ALL GATES STAY OFF. 0 clean all-faces-ON probes at NUMPY-OK level.
- THE DELIVERABLE: (1) the three-wall census COMPLETE with live bytes (the marker NameError route named
  through find_method's registry-key miss + the identity-less marker mint; the nd!=1 decline; the iter miss);
  (2) TWO faces landed default-OFF behind A/B proof (the ufunc-instance identity park + the marker call arm
  with the type-name row fallback + the raise surfacing; the _NoValue sentinel identity cache), each
  mid-round A/B kill named live (the fresh-CeObject nin!=2 face; the pointer-identity sentinel face) and
  repaired; (3) numpy's own add.reduce EXECUTES end-to-end and SINGLE-AXIS reduce returns REAL ndarrays —
  the first computed reduce values on the Python-visible face; (4) battery serialized (108/0 capacity,
  4 flake-class suite-level hits that pass isolated, rate-matched pre-existing class), dtypes 17==17,
  default posture 11/12 clean with the one hit in the documented band; stock .so 700142ac re-verified.
- NAMED-PROGRESS STOP (the R121 walls, in behavior bytes): (a) the m.sum() default MULTI-AXIS reduce path
  (axis=None/(0,1)) — its inner Python callback answers our OWN Opaque Str mint ('<foreign object at X>',
  fresh per call) while single-axis reduce returns real ndarrays; the face is the multi-axis inner
  callback's operand surface (the OBJECT-loop Python add on our ndarray tokens); (b) the 2-D row-view mint
  (m[0] declines at nd!=1 by design — GETITEM-DECLINE nd!=1); (c) the ndarray tp_iter face ('ndarray'
  object is not iterable — the UserInstance special_lookup misses both __iter__ and __getitem__).
