# R117 landed - the word0 census complete; the tuple-fill wall FELL via
the args-array base fix; the loop-promotion band is the new wall
(2026-12-29, main @ a9753ce9f)

Landed a9753ce9f (cherry-picked 1d993b37f, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the R116 tuple-fill wall FELL via the
args-array base fix
THE WORD0 CENSUS (complete): the write sites are typelayout 525/616/723
+ pyfunc/ce_bridge mints; oracle ndarray w0=0x1; the 0x1c8c30 loop's
lsr/cmp #2 is the CPython 3.12+ refcnt-band INCREF guard accepting BOTH
encodings - our tag is INERT there. THE R116 WORD0 PRICING DISPROVED
LIVE: the fault's far tracked the word0 only because the R115 wire's
one-level deref bug handed numpy item0 AS the args array (CPython tuples
carry items inline, no ob_item pointer).

THE FIX: the VECWIRE arm passes the ADDRESS of the minted tuple's inline
ob_item storage (tuple+0x20) instead of the loaded item0 word. A/B:
pre-fix the tuple-fill loop faults 5/5 (far=0x50000c0000000); post-fix
it walks clean 5/5 and the compute path ADVANCES into numpy's own
loop-promotion band with shape-correct tagged operands (np.matmul AND
np.dot both; PEAK ~600MB of real promotion work).

## New deterministic wall + R118 priced
pc=so+0x1c2bec in __ZL34promote_and_get_info_and_ufuncimpl: `ldr
x22,[x25,#0x20]` with x25=NULL (far=0x20) - an out-operands item is NULL
in the loop-promotion walk. R118 priced: census the out-operands
sequence construction at the generic_fastcall seam (nout=1 slots,
out=None crossing) and mirror the oracle's out-item shape (DNR-21:
registration-mirror, never a patched answer).

Also landed: APX_CE_R117_WORD0 (oracle-exact word0 parity face,
proven inert-negative on the advance - kept as the parity option);
x25 added to the R30 fault-handler dump.

## OPEN FLAG
1/16 default-posture SIGSEGV flake on this round's binary vs pristine
0/16 (all edits gate-inert by construction; armed runs 8/8 clean) -
re-verify >=30 default runs before any gate flip.

Battery 108/0 serialized; stock .so 700142ac; dtypes band 17==17; fmt
clean. Gates stay OFF (honesty rule).
