# R88 landed - the @0xe9914 census + the NULL source named to the input (2026-12-28, main @ babf1a87)

Landed babf1a87 (cherry-picked 814709ba, rebased over the sibling's unsafe-baseline landing, build verified, push verified). fmt-clean.

## The census + the NULL source named
The @0xe9914 "table walk" is the casting-impl REGISTRATION arm, keyed by descr->kind bytes (+0x18) + elsize words (+0x28); the 24x24 byte table @0x28afac parsed from the stock 700142ac .so contains {0,1} ONLY - it NEVER nulls a pair. Three candidate NULL sources DISPROVED live: the dedupe dict (numpy's actual chain is [x9,#0x3c8]; ldr [x8,#0x68] with x9=THE META - landing on walk_slots whose +0x68 is the R84 CASTDICT dict, dict ops SUCCEED mid-exec), the f-table words (R87), and settled type_nums (R86).

**THE NULL SOURCE NAMED**: at InitializeCasts time the pair-leg metas' [meta+0x3b0] type_num words read POINTER-CLASS GARBAGE (0x10a09be10-class; meta word0 = ob_type-class pointer, NOT the static tag), so GetStridedNumericCastFn's entry guard declines EVERY WSR fill for such a leg - including the k=21..23 STRING legs whose dt_slots walk crosses the unwired [meta+0x3c8]=0 - the numeric_cast spec's strided slot stays 0, and FromSpec_int's unaligned check raises the TypeError. The oracle shows none of this: its metas carry in-range type_nums and a real dt_slots tail.

## Landed (all env-gated default-OFF)
(a) wire_meta_casting_dicts - mint ONE layout-true PyDict per static-band meta, probe-before-STORE into [meta+0x68]; live: stores 23-24 metas, all read-back idempotent, but the import still dies at the IDENTICAL TypeError (A/B v1: dict wire alone does NOT clear the wall - the dict was never the wall). (b) wire_meta_dt_slots_seed - probe-before-STORE the walk-shells word into [meta+0x3c8]; inert live. (c) +0x3b0 seed via four export seams - ALL proven INERT live (numpy never crosses a our-export carrying the metas between wrap-mint and InitializeCasts; numpy itself writes the pointer-class value post-memcpy). All shipped default-OFF with the honest inert results.

## R89 priced (in bytes)
Live watchpoint on [meta+0x3b0] (the R12/R14 method) to name the writer of the pointer-class garbage (suspects: our own R14 tail wire writing a descr-band word through the 0x78-stride overlap, or numpy's wrap storing a pointer post-memcpy), then seed each wrap-mint meta's +0x3b0 with its family's IN-RANGE type_num at the mint seam. MUST be PER-FAMILY (bool=0..float16=0x17): a constant in-range seed would fill WRONG cast-fn pairs (Class-X value divergence, do-not-land blind).

Battery: 10 T5 suites SERIALIZED 108/0; fmt clean; default posture clean; cleanup done.
