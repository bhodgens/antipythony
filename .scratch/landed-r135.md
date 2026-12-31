# R135 landed - the gate table (108/0 on the R134 binary), the
garbage-char mint FIXED (registry-first), PRODINIT1 LANDED via
INITDELEG (initial= delegates to numpy's own ufunc reduce entry);
compute flip MEASURED AND HONESTLY REFUSED (2026-12-31, main @
f6ebd67aa)

Landed f6ebd67aa (cherry-picked b389df92a + c1daf80b8 from fix/t5-r135,
linear, fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified).
NOT landed: d5f3c0e96 - the 10-gate default-ON conversion, preserved on
the branch for the OWNER'S POSTURE DECISION ONLY (main stays
default-OFF).

## GATE TABLE (first item from R134, now recorded)
10 T5 suites SERIALIZED on fresh release build of 1d2c04d59: addtype
10/10, npband 10/10, numpyexec 11/11, r50_slotwrap 11/11,
r53_scalarmethod 11/11, r55_cpudispatch 10/10, r56_unionsub 12/12,
r58_issubtype 11/11, r59_rewire 11/11, strdtype 11/11 - 108/0, zero
signal exits. Stock NUMPY-OK rc=0. .so 700142ac pre+post.

## FIX 1 - THE GARBAGE-CHAR SCALARCLASS MINT (APX_CE_R135_REGNAME)
Root: __name__ comes from foreign_type_name (exports_pyfunc.rs:470)
which accepts any printable C string - a garbage single-char ASCII name
passes, and the to_value foreign-type arm (value_conv.rs ~1083) tries
it FIRST, winning over the R53 scalar-family registry (the correct
spelling). No identity cross-check -> R49 violation -> the numpy
dtypemeta registry misses -> AttributeError. FIX: reorder the chain -
consult the R53 registry BEFORE foreign_type_name; garbage-name
divergence impossible by construction. A/B armed 100-run batch: EXACT=96
GARBAGE=0 rc-nonzero=0 (OFF: EXACT=91, rc-nonzero=1).

## FIX 2 - PRODINIT1 (APX_CE_R135_INITDELEG)
Census: kwargs cross the method row (n_kw=1 names=[initial]) but the
seed is inert inside the METHOD-row reduce window - the SAME internal
reduce is oracle-exact with initial via the UFUNC reduce marker seam,
declines via PyArray_Prod (method row): a numpy-internal decline, no
Rust-visible seam in-window. FIX: reduce-family ndarray methods
(prod/sum/min/max; mean excluded - add.reduce/count wrong shape)
carrying explicit initial delegate to numpy's OWN ufunc reduce entry
via the proven UFUNCCALL+KWPASS seams; miss at any step declines.
A/B: ON PRODINIT1 24.0, SUMINIT2 12.0, MININIT0 0.0, MAXINIT9 9.0 ALL
oracle-exact.

## THE FLIP: MEASURED AND HONESTLY REFUSED
Stock streak (fenced, zero env, 25 runs) reached 17 consecutive clean -
the rule LETTER met - but runs 4/5/8 each answered ONE op with
tiny-decode-band garbage (SUM_M 7e-323, MIN_M 1.17e+214, SUMINIT2
2.98e+228): the R121/R134 tiny-decode band is ~12% live AT STOCK
DEFAULT and non-stationary. Flipping with a known-live nondeterminism
band is the R132-refused class. R136 entry: census the stock-default
tiny-decode residual; MULREDUCE/PROD_M no-initial identity wall is the
largest remaining op band; the flip is one build away once that closes.
