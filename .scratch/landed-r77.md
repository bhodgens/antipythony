# R77 landed - probe-before-STORE on every R76 face; the Pack band re-attributed to import time (2026-12-27, main @ f3021c56)

Landed f3021c56 (cherry-picked 15696e81, linear, fmt-clean, push
verified). Verified first-hand on the merged tip: default posture =
the named wall (unchanged, correct); all-faces-ON = rc=139 (the leaf's
named InitOperators/Pack stop). R50 pin green on isolated rerun (the
batched failure was the documented flock-contention flake); stdlib 60/60.

## Landed
Fault-free destination probes (probe-before-STORE, the R52 rule's store
half) on every R76 store:
1. `apx_dest_writable` shim face - Apple mach_vm_region
   (VM_REGION_BASIC_INFO_64) answers the destination region's CURRENT
   protection (VM_PROT_WRITE + no region straddle); Linux
   /proc/self/maps +w scan. A map query that never faults (a __DATA_CONST
   page reads fine, so read probes could never classify it - the plain
   store was the fault).
2. `apx_foreign_dest_writable` dlsym face (gh #642 posture).
3. `probe_store_u64`/`probe_store_u32` - read-back idempotence (current
   word == want => success without touching the page) then the
   writability probe; store only when verified writable;
   APX_CE_R77_TRACE names every skip.
ALL in-image R76 stores routed. LIVE VERIFIED: zero skipped stores across
every trace run (the metas sit in writable heap - the read-only-
destination class is PROVEN INERT as the early-stop author), 17/17
family mints + both warm passes, 6/6 deterministic, default posture
byte-identical.
Plus the opt-in R77b repair_wrap_proto_blocks face, default-inert after
its A/B.

## The Pack band RE-ATTRIBUTED to import time
Fresh .ips (022103/022331): pc=0x50000c0000000 (the immortal tag low
half), lr=PyArray_Pack+0x74, called from get_initial_from_ufunc <-
PyArray_NewLegacyWrappingArrayMethod <- InitOperators <- initumath <-
_multiarray_umath_exec. **x.dot(x) never executes under faces ON** - the
earlier rounds' "dot advances" were import-depth advances; InitOperators
runs inside import. otool first-hand: Pack @0xd49a0 blr's slots[0]; the
tag got into a slots block via dtypemeta_wrap_legacy_descriptor memcpy'ing
proto+0x80 whose file word0 IS the tag. The R77b repair A/B moved the
wall EARLIER to a second, previously-masked hole:
dtypemeta_wrap_legacy_descriptor+0x15c (descr->typeobj = 0, the INCREF
walk) - the band statics' typeobj word is 0 on this image.

## R78 priced
1. Wire descr->typeobj (+0x10) to a block whose word0 passes the wrap's
   refcnt probe.
2. Re-enable the opt-in R77b tag-word0 repair.
3. The Pack band should clear to the next wall.

Cleanup: branch/worktree/target reclaimed (59G free).
