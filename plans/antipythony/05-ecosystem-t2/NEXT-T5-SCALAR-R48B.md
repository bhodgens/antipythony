# T5 SCALAR ROUND 48B — SESSION RECORD (the R47 consumer-naming trace)

Date: 2026-12-15 (MST). Worktree: **fix-t5-r48b** branched at e808cfdc
(the R47 tip = the fix-189 stack tip). CARGO_TARGET_DIR
/Volumes/tmp/aptarget/fx-t5r48b, CARGO_BUILD_JOBS=4. numpy 2.4.3 stock
(.so sha d9c3921b — same as R46/R47; site-packages untouched).

VERDICT: **NO WALL ADVANCE — the R46-priced residual is CLOSED (the
dtypes-band derailment consumer is NAMED and its safe contract proven
live).** The probe stays 3/3 release + 3/3 debug rc=0 clean at the
R47 stop:

    AttributeError 'type' object has no attribute '__ge__'

Suites at baseline (numpyexec 11/0, strdtype 11/0, addtype 10/0).
Band A/B byte-identical: DTYPES-REGISTERED 17 == 17 gate-off AND with
the new arm live, on BOTH binaries. Zero signal exits anywhere in the
final gate. This round deliberately took the sibling's OTHER angle:
fix-t5-r48 (running concurrently) owns the slot-wrapper rich-compare
face and never started the consumer-naming trace; per coordination,
R48B did not touch the __ge__ face.

## THE R46-PRICED RESIDUAL, ANSWERED

R46's regression fight left one unnamed consumer: the foreign-class
class-protocol ANSWERING (class_ref population + protocol routing in
attr_get_opt) derailed the numpy.dtypes C registration band 25 → 2,
and nobody knew WHO fetched what. Named this round:

1. **RECREATED the reverted first-wave posture behind
   APX_CE_R48B_CLASSPROTO** (synthesize the object-derived TypeRef,
   NO cache write, route through class_attr_get, trace every fetch).
   The derailment REPRODUCED: DTYPES-REGISTERED 17 → 8, deterministic
   2/2. The exact missing set: BoolDType (wrap 1) + wraps 10..25
   (LongLong, ULongLong, Half, Float, Double, LongDouble, CFloat,
   CDouble, CLongDouble, Object, Datetime, Timedelta, String, Void,
   Bytes, Unicode); wraps 2..9 (Byte..UInt64) survive.

2. **THE CONSUMER IS THE `__name__` FETCH ON THE DTYPE META TOKENS.**
   Trace (50/50 events): `FOREIGN-CLASSPROTOCOL-FETCH
   t=numpy.dtypes.<X>DType name=__name__` — 25 tokens × 2 fetches,
   ZERO __base__/getset-family traffic. The consumer sits in
   dtypemeta's wrap path (the Python-visible class name check), not
   the getset doc band: the fetch happens right after each token
   mint, and the count dies at wrap boundaries.

3. **THE CONTRACT IS CPython-SHORT-NAME.** The recreated posture's
   synthesized TypeRef carries the DOTTED tp_name
   ('numpy.dtypes.BoolDType'); answering __name__ with it derails the
   band. Adding an arm that answers the SHORT tail ('BoolDType' —
   what CPython's type.__name__ gives) PRESERVES the band: 17 == 17,
   2/2, probe stop unchanged. So R46's mystery is not "any answering
   is toxic" — it is a NAME-SHAPE contract: the wrap consumer compares
   __name__ against the short class tail, and a dotted answer misses,
   after which the registration path diverges (mechanism of the
   post-miss divergence NOT yet traced — priced below).

4. **THE R46 ENTANGLEMENT REPRODUCED AND DISPOSITIONED.** The
   transient-TypeRef recreation itself (answering via class_attr_get
   over a fresh object-derived TypeRef) went SIGSEGV nondeterministic
   ~1/5 on the DEBUG binary with the arm live (gate-off clean 10/10
   dbg; release clean throughout). This is the same face R46 reported
   ("reverting the population alone SIGSEGV'd with the other faces
   live"). Signal-exit rule applied to my own WIP: the TypeRef-synth
   recreation is STRIPPED from the landed shape; only the direct
   short-tail __name__ answer (gated APX_CE_R48B_CLASSPROTO, trace
   APX_CE_R48B_TRACE, zero persistent state — o.class_ref stays None,
   the parent-exact early return is otherwise byte-identical) is
   kept. The transient-synth hazard is itself a finding: ANY
   object-derived TypeRef mint reachable mid-band can crash the debug
   build; R49 must not synthesize TypeRefs on foreign tokens during
   the C band.

## WALL LEDGER THIS ROUND

(no advance — the __ge__ slot-wrapper stop is owned by fix-t5-r48)

## R49 PRICED (for the round that lands the slot-wrapper face)

- The slot-wrapper face (tp_richcompare dunders for registry-bearing
  class tokens) can now be priced with the consumer knowledge: the
  ONLY foreign-token class-attr traffic in the whole band is the
  __name__ family (this round's trace), so an identity-gated
  slot-wrapper answer carries no known in-band consumer risk — but
  the R48 sibling's live SIGBUS (arr_add_docstring/CStr::from_ptr
  per their transcript) says the DOC-ATTACH side of a slot-wrapper
  marker is the hazard to design against, not the fetch.
- The post-miss divergence mechanism (why a dotted __name__ answer
  kills wraps 10..25 but not 2..9) is UNTRACED — the wrap fn's name
  compare + its followup dict insert would name it; small, and it
  gates any future "answer __name__ dotted" temptation permanently.
- The debug-binary transient-TypeRef SIGSEGV needs no fix while no
  landed face synthesizes TypeRefs on foreign tokens mid-band; it is
  a landmine for any future class-protocol population attempt (the
  third such entanglement after R46's two).

## GATE

- probe release **3/3 rc=0 clean** (fresh mtime-verified binary)
- probe debug **3/3 rc=0 clean** (fresh binary; the earlier ~1/5 dbg
  SIGSEGV was the STRIPPED synth arm, re-gated clean 3/3 + 5/5
  gate-off after the strip)
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline)
- addtype **10 passed / 0 failed** (baseline)
- dtypes band A/B: **17 == 17** gate-off AND arm-live, release AND
  debug binaries
- numpy .so sha d9c3921b stock before AND after
- signal-exit rule: zero SIGSEGV/SIGBUS in the final gate
- coordination: fix-t5-r48 sibling's transcript read first; their
  traced ground (slot offsets, table walks, the MISS distribution)
  reused, their wedge (sleep-polling since ~18:33) avoided, their
  face work untouched/not duplicated
