# R78 landed - the typeobj hole plugged + the R77b proto repair re-enabled (2026-12-27, main @ fd997f57)

Landed fd997f57 (cherry-picked 6b7173aa, linear, fmt-clean, push
verified). Verified first-hand on the merged tip: default posture = the
clean named wall RC=1 (the earlier RC=139 reading was my own shell's
leaked APX_CE_* env - the scrub-and-recheck confirmed clean), three key
pins green on landed main.

## Landed (all env-gated default-OFF)
1. `wire_numpy_band_typeobj` (APX_CE_R78_TYPEOBJ) - pre-PyInit at the
   early anchor, seeds [stat+0x10] -> base+pylong_arrtype for every
   tagged band descr static whose live typeobj word is 0 (shape-gated
   target, probe-before-STORE, never clobbers wired words), re-asserted
   at the identity-pack seam.
2. R63 copy-mint typeobj seed - when a writable descr copy captures
   +0x10==0, wire it from the live static.
3. R77b `repair_wrap_proto_blocks` re-enabled opt-in
   (APX_CE_R77_PROTOBLOCK), sequenced after face 1 so the tag-word0
   heap-block repair never runs against an unwired typeobj band.

## lldb ground truth (R78's contribution)
The wrap+0x15c fault (EXC_BAD_ACCESS address=0x0, `ldr x8,[x21,#0x10]`)
has x21 = a numpy-MINTED HEAP descr (refcnt 2, ob_type AND typeobj both
0, PAC'd +0x18/+0x28) - NOT the band statics, which live-verify non-zero
at anchor and seam. The zero-descr MINTER is priced R79.

Gates on the landed tip: R50/R59/R58 pins green; default posture clean.

## R79 priced
The zero-descr MINTER: numpy-minted heap descrs with ob_type AND typeobj
both 0 (PAC'd +0x18/+0x28) - the mint path needs the same typeobj/base
wiring the band statics got, at numpy's own mint (not our anchor).
