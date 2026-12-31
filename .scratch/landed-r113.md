# R113 landed - the matmul/ufunc-call dispatch named; the ufunc __name__
face + the real ufunc_call call face landed; the gufunc re-entry priced
(2026-12-29, main @ 5b063e4a9)

Landed 5b063e4a9 (cherry-picked 29bfc436b, linear, fmt-clean, battery
108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the matmul dispatch named with bytes
- x @ x routes NOWHERE (ndarray nb_matmul is a slot, not a tp_methods
  row); np.matmul is a RAW PyUFuncObject (PyUFunc_FromFuncAndData +
  PyModule_AddObject) that NEVER crosses apx_method_register - find_method
  answers None (the R57 ufunc-call face had no matmul arm; np.add(2,3)==5
  works, matmul hit the not-callable catch-all = the R112 TypeError
  root-caused).
- np.dot IS a dispatcher and EXECUTES (IDISPATCH imp=dot) but its result
  crossing answers a 3-tuple ('type','type',None) - a second band defect.
- The ufunc token block IS the live PyUFuncObject; its ob_type is OUR
  PyUFunc_Type layout cell; the REAL PyUFunc_Type resolves from
  _UFUNC_API slot 0 with tp_call at PyTypeObject+0x80 (+0x30 is
  tp_dealloc - the first A/B's self-return was the dealloc slot, caught
  in-round).

## THE FIXES
(1) THE UFUNC __name__/__qualname__ FACE (battery-green):
    getattr(np.matmul,'__name__') answered the numpy.ufunc CLASS object;
    now answers 'matmul' via parked <ufunc_name> attr then numpy's OWN
    module ns scan (no synthesis, R49 contract); A/B oracle-exact.
(2) THE UFUNC-CALL MATMUL ARM (gated APX_CE_R113_UFUNCCALL, default-OFF):
    resolves the real ufunc_call from _UFUNC_API[0]+0x80 and blrs it with
    the token's live PyUFuncObject block + macros-parity args tuple, plus
    r113_matmul_result_tnum_wire (probe-before-STORE, mirrors the descr's
    own type_num only when out-of-range/0). A/B: OFF = TypeError; ON =
    the C ufunc_call EXECUTES but the gufunc arg-conversion RE-ENTERS the
    np.matmul route recursively (RecursionError) - the R114-priced wall
    named with a live trace.

## Named stop + R114 priced
Stock :878 blas_fpe_check STANDS; probe did not advance; no gate flip,
NUMPY-OK NO (0 clean stock all-faces-ON probes). R114 pricing: (1) the
gufunc re-entry census - capture which C frame re-enters at the arm's
second+ crossing and serve THAT conversion at its own seam (the
R95/R100 descr OBJECT-default class); (2) the np.dot dispatcher-route
result crossing (3-tuple) at the IDISPATCH seam; (3) AR-F arange fill.

Battery 108/0 serialized; dtypes band 17==17; stock .so 700142ac; fmt
clean. Cleanup done.
