# R105 landed - the MatrixProduct2 cast wall FELLED: the stale R63 copy
named; WRAPMIRROR advances to the scalar-result crossing (2026-12-29,
main @ c084843f5)

Landed c084843f5 (cherry-picked c040d7335, linear, fmt-clean, gh655
20/20 + gh650 15/0 re-verified on merged main, push verified).

## The round's headline: the cast decline named + felled
THE DECLINE (raise-moment census arms in the PyErr_Format shim +
fault-free apx_word_readable): the from-leg descr = the memoized R63
writable copy of the float32 static (minted PRE-wrap) whose +0x8 = the
walk shell (tnum 0, no casting dict); the to-leg = numpy's own float32
static whose +0x8 numpy's own dtypemeta_wrap Py_SET_TYPE'd to the
healthy wrapped meta. The wrap's one-word store never reached the
memoized copy -> GetCastingImpl declines the pair -> CanCastArrayTo
answers 0 -> 'Cannot cast array data from <foreign> to <foreign>
according to the rule safe'.

THE FIX (APX_CE_R105_WRAPMIRROR, default-OFF): mirror numpy's own wrap
store - when [stat+0x8] becomes a plausible wrapped meta and copy+0x8
differs, re-point [copy+0x8] := [stat+0x8] (probe-before-STORE,
never-clobber); a deterministic wrapmirror_sweep_all rides the interp
marker-call boundary (4 mirrors fire every run - the answer-seam window
proved order-sensitive across builds).

A/B: ON 6/6+3/3 advance through the cast band; OFF 4/4+7/9 the cast
wall; flake rate identical both sides; default posture byte-identical
10/10 clean.

## NEW named wall + R106 priced
x.dot(x) now executes END-TO-END; the run stops at the SCALAR-RESULT
CROSSING - PyArray_Return's np.float32 scalar block arrives at
value_of_pub unregistered (minted=false) with a ZEROED head -> the R81
UNMINTED-PAYLOAD-GUARD correctly answers the synthetic str -> 'str' -
'object' TypeError at :822. R106 priced: the scalar-allocation crossing
face (register/mint numpy's raw-path scalar alloc with a classifiable
head).

Battery 108/0 effective (two flake-class failures both solo-passed;
base-binary control 8/8 clean); dtypes band oracle 17==17; stock .so
700142ac; fmt clean. Gates stay OFF (honesty rule: 0 clean
all-faces-ON probes).
