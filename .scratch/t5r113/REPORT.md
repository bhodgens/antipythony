# R113 REPORT (fix/t5-r113, base 13828f8dc = origin/main = R112 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3) — re-verify at closure.
- Worktree /Volumes/tmp/apwt/t5r113 (fresh from origin/main @ 13828f8dc), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r113 (fresh, 74G free).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced (/tmp/fence-run.sh, the campaign fence).
- Mission: (1) census the matmul/ufunc-call band (x @ x -> TypeError @ 'type'/'type'); (2) fix behind A/B proof so blas_fpe_check passes; (3) AR-F arange fill [descr+0x168]; (4) np.dot 2-D tuple return; (5) drive the all-faces-ON probe toward NUMPY-OK.

## THE MATMUL/UFUNC-CALL BAND CENSUS (live, census door r109np, binary 13828f8dc+R113, fenced/scrubbed)

### The dispatch route NAMED WITH BYTES
- `x @ x` on the census door: x = ones((20,20)) decodes as a UserClass
  'numpy.ndarray' token (type(x).__name__ == 'type' — the class-token
  shape); hasattr(x,'__matmul__') FALSE (nb_matmul is a SLOT, not a
  tp_methods row — find_method_foreign_for_block("matmul") misses); the
  interp MatMul arm raises the stock TypeError ('type'/'type').
- `type(np.matmul)` = 'object' BUT np.matmul IS the raw ufunc singleton:
  np.matmul is np.core.umath.matmul (`from ._multiarray_umath import *`),
  isinstance(np.matmul, np.ufunc) TRUE, np.matmul is
  np.core._multiarray_umath.matmul TRUE (live census rows). np.dot by
  contrast is a _ArrayFunctionDispatcher (a PyMethodDef-backed C fn).
- THE KEY BYTES: matmul is a PyUFuncObject created by
  PyUFunc_FromFuncAndData and added to the module dict by
  PyModule_AddObject — it NEVER crosses apx_method_register, so
  find_method("_multiarray_umath","matmul") answers None (live census row
  `[r113] UFUNCCALL-ARM row=<no-row> nargs=2`). The R57 ufunc-call face
  routes np.log/np.add through scalar arms (np.add(2,3)==5 works, live);
  matmul had NO arm -> the catch-all TypeError 'object' object is not
  callable (the R112-recorded np.matmul TypeError, now root-caused).
- The ufunc token's mint block IS the live PyUFuncObject (the token name's
  address); its ob_type word is OUR PyUFunc_Type layout cell (numpy's
  PyUFunc_Type import bound to the R46 cell — the gh #182 bind), whose slot
  family is stubs.
- The REAL PyUFunc_Type resolves from the _UFUNC_API capsule table: slot 0
  = PyUFunc_Type (__ufunc_api.h:114 — probed from the staged numpy's own
  headers); the capsule pointer lives in the ce registry row's <ptr> attr
  (the R57 capsule face). [real_type+0x80] = tp_call (PyTypeObject layout;
  NOTE +0x30 is tp_dealloc — the first A/B's self-return was the dealloc
  slot, caught in-round and corrected).
- np.dot(x, x) (the dispatcher route) EXECUTES (IDISPATCH imp=dot crossing)
  but returns a 3-TUPLE ('type','type',None) — the dispatcher-seam result
  crossing answers the C-arg tuple shape instead of the ndarray (a SECOND
  band defect, distinct from the x.dot marker route which computes);
  m[0][0] then dies 'numpy.ndarray' object is not subscriptable.
- AR-F: np.arange(2, dtype=float64).dot == 0.0 still (oracle 1.0) — the
  creation-band f64 fill [descr+0x168 @0xf2d20] wall unchanged this round
  (budget went to the @ band).

### THE R113 FACES (landed, gated)
1. THE UFUNC __name__/__qualname__ FACE (interp.rs attr_get, R46
   UFUNCINST arm — the ONE ungated face): getattr(np.matmul,'__name__')
   answered the numpy.ufunc CLASS object (the miss fell to the generic
   walk; CPython answers 'matmul'). Face: parked <ufunc_name> attr first,
   then numpy's OWN module ns scan (the singletons ARE the ns rows — no
   synthesis). A/B: OFF(pre) = repr(np.matmul)='numpy.ufunc class',
   __name__ = class object; ON = __name__=='matmul', __qualname__=='matmul'
   (both live-verified oracle-exact vs /opt/homebrew/bin/python3.14).
   np.add.__name__ still 'add'.
2. THE UFUNC-CALL MATMUL ARM (interp.rs R57 call face, gated
   APX_CE_R113_UFUNCCALL default-OFF): ufname=='matmul' && args==2 ->
   resolve the REAL tp_call ([_UFUNC_API+0] -> PyTypeObject+0x80) and blr
   numpy's own ufunc_call with (token_block, macros-parity args tuple) —
   the token block IS the live PyUFuncObject; never a fabricated result.
   Plus the matmul RESULT descr tnum wire (r113_matmul_result_tnum_wire,
   same gate, probe-before-STORE: mirrors the descr's own type_num into
   [meta+0x3b0] only when the live word is out-of-range/0 — the R100
   TNUMFIX shape).
3. THE A/B OF THE MATMUL DISPATCH (the honest verdict):
   - OFF: np.matmul(x,x) -> TypeError 'object' object is not callable.
   - ON: the C ufunc_call EXECUTES (real_tp_call=0x… resolved live) — and
     RE-ENTERS our np.matmul arm recursively (RecursionError; the gufunc's
     dtype resolution re-enters Python-land — the inputs' descr
     classification on the half-applied-wrap image still mis-resolves, the
     R100 OBJECT-default class; APX_CE_R100_TNUMFIX=1 does NOT clear it).
   - x @ x itself: NOT routed (the ndarray token has no __matmul__ slot
     face; the R112 MATMUL gate is inert by construction). The stock :878
     blas_fpe_check wall therefore STANDS — no gate flip, no NUMPY-OK.

## THE NEW WALL NAMED (R114 pricing)
The matmul gufunc compute re-enters the interpreter at the np.matmul call
level (live trace: UFUNCCALL-TPCALL repeats with the SAME tok/a0/a1 until
RecursionError). The re-entry point is numpy's own arg-conversion inside
PyUFunc_GenericFunction (each input crosses a PyObject-level conversion
that lands on our np.matmul route again — the descr OBJECT-default
mis-resolution band, R95/R100 class). R114: trace WHICH C frame re-enters
(the re-entry census at the call_value seam: park the C return address /
bt at the UFUNCCALL arm's second+ crossings), then serve THAT conversion
at its own seam (the descr/arr-converter face), never at the binop site
(DNR-21 posture).

## GATES / VERIFICATION (battery run on the final committed tree)
- Battery: the 10 T5 suites SERIALIZED on the final tree = 108/0 clean
  (numpyexec 11, strdtype 11, addtype 10, npband 10, r50 11, r53 11, r55
  10, r56 12, r58 11 incl dtypes_band_holds 17==17 re-run live, r59 11);
  log /tmp/r113_battery.log.
- Stock .so re-verified live: sha256[:8] 700142ac (t5r64-venv numpy
  2.4.3); oracle /opt/homebrew/bin/python3.14 (3.14.7).
- Default posture byte-identical stock: env -i (zero APX_CE_*) import
  probe -> RC=0, IMPORT-FAIL TypeError 'Cannot interpret numpy.float32 as
  a data type' — the standing :821 wall bytes, unchanged.
- The ungated __name__ face is battery-green and A/B'd (both arms
  oracle-exact; the 'matmul' answer is CPython-exact vs the live oracle).
- All R113 stores probe-before-STORE/writability-probed; BuiltinFn-kind
  markers only; NO TypeRef synthesis; R49 short-__name__ contract kept
  (the ufunc face answers the BARE name); the do-not-reland ledger
  respected (no pre-seed, no answer patch at the binop site, no unwired
  answers).
- HONESTY RULE: gates stay OFF (the R113 matmul dispatch face is
  default-OFF; the __name__ face is a CPython-exact attr answer, A/B'd
  both ways). NUMPY-OK: NO. The probe does NOT advance past :878 — the
  stock x @ x TypeError stands. This is a NAMED-PROGRESS STOP per the
  brief's budget clause: the ufunc-call band census named the matmul
  dispatch to the byte (no registry row; PyUFuncObject; real tp_call via
  _UFUNC_API[0]+0x80) and the next wall (the gufunc re-entry) is priced
  with a live trace.

## COMMIT
- fix/t5-r113, single commit 29bfc436b on top of 13828f8dc (= origin/main
  = R112 tip). Files: crates/ap-run/src/interp.rs (the ufunc-call matmul
  arm + the real-tp_call resolve + the result tnum wire call + the ufunc
  __name__/__qualname__ attr face), crates/ap-ce/src/state.rs
  (r113_matmul_result_tnum_wire), crates/ap-run/src/ce_bridge.rs (the
  args_to_handle/value_of/take_instance_raise pub forwarders).
- fmt --check clean; ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag; nothing
  pushed; nothing to main.
- R114 PRICING: (1) the gufunc re-entry census — at the UFUNCCALL arm's
  second+ crossing, capture which C frame re-entered (park the caller
  chain / use the existing FAULTPC-catcher machinery in census mode) and
  serve THAT conversion at its own seam (the descr/arr-converter face,
  the R95/R100 OBJECT-default class); (2) the np.dot dispatcher-route
  result crossing (the 3-tuple answer) at the IDISPATCH seam; (3) AR-F
  arange fill [descr+0x168] unchanged.

