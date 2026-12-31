# R68 landed - the RwLock holder NAMED and Stop-B FIXED (2026-12-25, main @ 67aad1ec)

Landed 5cb7cc39 (the fix, 11 files) + 67aad1ec (report sha correction),
push verified. fmt-clean. Battery 108/0 on the landed tip.

## The holder, named byte-exact
The R68 FAULTPC victim classifier (x0-0x10 -> mint_origin_of + word dump,
fault-free apx_read_words) names the victim CeObject: origin =
**pytuple_block_pack** - the RAW macro-parity args tuple minted by
args_to_handle for the CURRENT empty() call (arg1 = numpy.float32 -> the
R63 writable descr copy handle, matching R67's cross-proof).

**The borrow site is R60's own DIAGNOSTIC arm** (ce_bridge.rs:3364)
taking payload.borrow() directly on the raw block - whose +0x10 word
(ob_size=2) std decodes as WRITE-LOCKED -> lock_contended queues this
thread's stack node -> unlock_queue's one-node backlink walk faults
far=0x8. Every R67 Stop-B run carried R60_ARGS=1 - **the diagnostic was
the constant factor, not a long-lived guard across the C call** (R67's
sweep hypothesis was wrong; the fix is rerouting the diagnostic).

## Fixes landed
1. The R60 diagnostic rerouted through block-gated tuple_payload_handles
   (the gh #100 descfunc lesson shape).
2. Lock-discipline sweep: to_value_impl copy-out inner block (guard
   dropped before re-entrant to_value) + exports_method_mem::method_part
   copy-out.
3. FAULTPC R68 victim classifier + hits-only compaction of the R33/R34
   handler scans (the fence's stderr window was pushing crash lines out
   of captures).

## A/B
Stop B: 3/3 pre-fix -> 0/4 post-fix (zero RwLock faults, zero CONTENDED
lines). The all-faces-ON chain now deterministically reaches STOP A only
(far=0x50, the None-descr NewFromDescr walk) - R67's two stops collapsed
to one.

## R69 priced
STOP A root: a cold first crossing leaves the dtype slot Py_None because
the memoized writable-descr copy is not yet warmed - answer the memoized
copy on the OPAQUE-token path / consult the family->copy map in the
converter band. Then: >=10 clean all-faces-ON probes -> gate flip ->
full #600 chain.
