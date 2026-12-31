# R129 landed - the astype copy identity named; the CastDescrToDType
tail-call wall CLEARED; the next seam = the to_value descr-copy handle
(2026-12-30, main @ 404ded69b)

Landed 404ded69b (cherry-picked 02aef7189, linear, fmt-clean, battery
108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the copy identity named; the tail-call wall
CLEARED
THE COPY IDENTITY NAMED WITH BYTES (lldb fault-state reads, first-hand):
the descr numpy walks into _PyArray_CastDescrToDType is a HEAP descr
copy (word0 = the static-immortal tag, +0x1c tnum = 7 CORRECT, +0x10
typeobj = PyLongArrType CORRECT) whose +0x3b0 = 0, +0x3c0 = 0 and
+0x3c8 -> block with +0x10 = 0 - minted by a route no mint-time wire
touches. R128's 'int64 head-read 0x14' CORRECTED: the VOID rows were
the VoidDType singleton descr (rel 0x2f5998, +0x1c = 0x14 CANONICAL for
Void); np.int64 resolves via R103 SCALARCLASS to the LONG band copy.
LIVE dt_slots GROUND TRUTH: 16/17 band metas carry +0x3c8 blocks with
+0x10 == base + _nonparametric_default_descr (V243 @0x108b38); the
FLOAT64 band meta is the 17th (half-applied wrap, +0x10 = a string-pool
word). The R128 re-point was WRONG-BLOCKED: its plausible-pointer
liveness accepted wrap-proto blocks, so br x1 still hit NULL.

## THE FACES (all default-OFF)
numpy_image.rs slot 15 _nonparametric_default_descr + accessor; the R128
dt_slots re-point anchor rewritten to the exact npar fn word at
mint-time; NEW R129_TAILWIRE: crossing-time wire ([+0x3b0] := head tnum
when ours reads 0, [+0x3c0] := ob_type meta's live byte, [+0x3c8]
re-pointed to the first npar-anchored block; probe-before-STORE, never
clobbers a wired word) at the writable_descr_copy_for memo-HIT and the
tpmethod seam; IMAGE-STATIC REFUSE GATE (descr in the static band
refused - a static-band store corrupts the next page, re-learned live).

A/B: OFF = br-NULL at find_descriptor_from_array+100 (the R128 standing
wall); ON = the tail-call CLEARS - the fault moved entirely out of
numpy's CastDescrToDType into our to_value band: the arr.dtype getset on
the astype output returns the minted descr copy and value_of walks it as
a CeObject (CePayload::clone memmove fault address=0x8).

## Named stop + R130 continues
The next seam named with bytes: to_value on a minted descr-copy handle
must answer the descr-instance token instead of walking it as a CeObject
(frames: call_foreign_getset_get -> value_of_pub -> to_value_impl ->
CePayload::clone). R130 (in flight) covers this band's continuation +
the NpyIter copy-out census. Keepdims product-block census deferred
(budget).

dtypes band 24==24 oracle-exact (extended hasattr band incl. np.object
absent on BOTH), 3/3 stock runs; stock NUMPY-OK rc=0 first-hand; 10/10
T5 suites 108 tests GREEN SERIALIZED; .so 700142ac. Gates stay OFF.
