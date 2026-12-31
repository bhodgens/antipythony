# R59 landed - the rewire face works gated; two crash fixes in (2026-12-25, main @ 4b9d4dff)

**The singleton-tail REWIRE face is landed (env-gated OFF) and with
APX_CE_R59_REWIRE=1 the _sanity_check wall FALLS**: descr->typeobj
identity rewires 21 scalar families' registry tails, from_value answers
band statics for float16/32/64/longdouble/clongdouble, and numpy proceeds
past `ones(2, dtype=float32)` into the dtype-attr faces (~625MB traced).
The gate stays OFF until an intermittent downstream SEGV is named.

Landed 4b9d4dff (cherry-picked 57c748f8, linear, fmt-clean). Verified
first-hand: default posture on the merged tip = the R58 wall unchanged,
RC=1 clean, no signal; R59 pin 11/11.

**Two real crash fixes rode this round** (live crash-report bytes):
1. PyArray_NewFromDescr_int NULL+0x50 walk: descr->ob_type needs a
   readable dt_slots at +0x3c8 - solved by seeding the R16 walk_slots
   shell on heap registry blocks.
2. descr_singleton_plausible took a PAC-bits word through an unguarded
   ob_type deref (.ips 015120) - hardened with a both-ends range gate.
3. Plus a third byte REMOVED: the self-singleton store [stat+0x3a8]=stat
   lands at descr_{k+7}+0x60 inside the NEXT descr's body (0x78-stride
   overlap - the R15 rule extended to +0x3a8).

Gates on the landed tip: full battery 108 passed / 0 failed (all nine T5
suites + the new R59 pin), default-posture probe 6/6 RC=0, .so stock
700142ac, fmt-clean.

## R60 priced (next leaf)
1. NAME the intermittent downstream SEGV (traced runs reach 625MB,
   untraced die ~14MB - timing-sensitive; the face is OFF until this
   consumer is named).
2. Fix it; flip APX_CE_R59_REWIRE default-ON behind proof.
3. Expected: _sanity_check passes -> the version banner -> NUMPY-OK.
