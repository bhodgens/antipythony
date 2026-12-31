# R79 landed - the mint-wire face + the FAULTPC catcher; the descr-arg handoff confusion named for R80 (2026-12-27, main @ 5b224902)

Landed 5b224902 (cherry-picked 1021fa57, linear, fmt-clean, push
verified). Verified first-hand: default posture 0/10 crashes on landed
main; battery 108/0; .so stock.

## Landed (env-gated)
- `wire_numpy_mint_products` (APX_CE_R79_MINTWIRE, probe-before-STORE):
  wires [descr+0x10] typeobj := base+pylong_arrtype (shape-gated) and
  [descr+0x8] ob_type := PyArrayDescr_TypeFull on PROVEN descr-shaped
  blocks when the live word is 0 - candidates restricted to the 24 band
  statics (word0 == static-immortal tag) + r63_writable_descr
  mint-origin copies - invoked at the early anchor (pre-PyInit),
  post-exec, and the identity-pack seam.
- APX_CE_R79_FAULTPC: an early SIGSEGV/SIGBUS catcher installed before
  PyInit (R30-pinned mcontext offsets, prints pc/far/esr/x21/x8/x0/x1/lr
  + fault-free x21 word dump, restores SIG_DFL, re-raises).
- LIVE LESSON LANDED IN-SOURCE: the first draft's minted-handle word scan
  wrote a pointer into a minted CeObject payload-lock word ->
  deterministic single-thread RwLock semaphore hang (2/2, sample:
  PyDict_SetItemString+2660 -> borrow_mut -> lock_contended ->
  semaphore_wait_trap) - repaired in the same commit; **a descr wire may
  only touch blocks with a proven descr identity.**

## THE RE-ATTRIBUTION (R79's finding)
The wrap+0x15c fault does NOT clear with mint-product wiring; it is
RE-ATTRIBUTED with live bytes (new FAULTPC catcher, FULL posture):
pc=wrap+0x15c far=0x0 x21=HEAP block with words [0]=base+0xd1038 (the
discover fn) +0x8=0 +0x10=0 - **the descr numpy hands the wrap is a
WRONG-CLASS block (a wrap-meta product), NOT a band static and NOT one
of our registry products**. numpy's own mid-exec mint products cannot be
pre-wired (no seam exists between mint and consume), so the upstream
descr/cell handoff confusion (who passes a meta as the descr arg) is
priced R80.

Ground truth: the mint site is `_dtypemeta_wrap_legacy_descriptor` @ .so
0x108608, EXACTLY 25 callers (otool + LC_SYMTAB, first-hand): 24 in
_set_typeinfo + 1 in _PyArray_RegisterDataType. All 24 band statics
carry their REAL typeobj IN-FILE - a static-band wrap only faults on
zeroed LIVE words. The wrap's own mint products (metas memcpy'd from
prototype+0x80) carry word0=discover/+0x8=0/+0x10=0 by construction.

Also named: A alone (REWIRE only) RC=139 deep _add_newdocs - the rewire
is a live crash author in that posture (also priced R80).

## R80 priced
1. fp-chain walk in the FAULTPC handler to name the caller of the
   wrong-class descr handoff.
2. The descr-slot writer hunt.
3. The A-posture heaptype dot wall (the rewire as a crash author in that
   posture needs its own attribution).
