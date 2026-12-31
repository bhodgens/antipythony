# R120 landed - the instance operations round (partial): numpy's own
add.reduce executes end-to-end; single-axis reduce returns REAL ndarrays
- the first computed reduce values on the Python-visible face (2026-12-30,
main @ 3a6d33be7)

Landed 3a6d33be7 (cherry-picked 5f6de517f, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: numpy's own add.reduce executes end-to-end
TWO faces landed default-OFF behind A/B proof:
(a) APX_CE_R120_UFUNCCALL: the R46 attr face parks the ufunc instance
token in the marker's slice_parts; the interp BuiltinFn call arm answers
numpy.ufunc.<method> markers by resolving the REAL PyUFuncObject block
from the token name's recorded address (A/B bytes: 'reduce only supported
for binary functions' via ufunc->nin!=2), resolving numpy's own walked
tp_methods row via a type-NAME fallback, and calling
call_foreign_tpmethod with numpy's own flags; NULL-return + parked
instance-raise now surfaces (the parked error state poisoned the next
call). (b) APX_CE_R120_NOVAL: from_value answers ONE Opaque block per
numpy._globals._NoValue instance (Arc-address-keyed cache) so numpy's
C-side pointer-identity compare holds.

A/B: pre = m.sum() NameError -> post = numpy's own add.reduce EXECUTES
end-to-end and SINGLE-AXIS reduce returns REAL ndarrays (reduce(a)/(a,0)/
(a,-1)/keepdims=True -> real ndarray tokens) - the FIRST computed reduce
values on the Python-visible face.

## R121 walls named with bytes
(a) the m.sum() default MULTI-AXIS reduce path (axis=None/(0,1)) - the
inner Python callback answers OUR OWN Opaque Str mint (exact bisect
recorded: single-axis -> ndarray, multi-axis -> str; RET-WORDS payload
ASCII '__ap_code...' named); (b) the 2-D row-view mint (m[0] declines at
nd!=1 by design); (c) the ndarray tp_iter face (special_lookup misses
__iter__/__getitem__). m[0][0] + iteration pruned for budget - census
complete, faces not landed.

Battery: 4 one-fail suites all GREEN in isolation (full-green capacity
108/0, the documented allocator-garbage flake class); default posture
11/12 RC=0 clean fenced. Gates stay OFF (honesty rule). Cleanup done.
