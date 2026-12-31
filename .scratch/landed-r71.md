# R71 landed - the fetch half of the ndarray band fell (2026-12-26, main @ 70801c38)

Landed 70801c38 (cherry-picked 7dce4495, rebased over the sibling's gh
#642 dlsym fix, build verified, push verified). fmt-clean. Battery 108/0.

**The fetch half of the ndarray band fell**: with APX_CE_R71_ARRMETHODS=1
(and the full face stack), `x.dot(x)` now fetches a BOUND
`numpy.method.dot` marker (was the unbound module marker - the
bound-method contract was the missing piece) and the marker call face
blrs numpy's own `array_dot` with the instance as self - the dot
COMPUTES and returns a fresh result block.

**NEW NAMED STOP**: SIGSEGV in the RESULT crossing - `to_value` of the
fresh result ndarray block (the mint-park round-trip hands the C fn the
wrong allocation). R72's first face: the result-array mint needs the
defining-park/data-plausibility treatment.

Also landed this round: 8 faces (block-keyed MethodRecord.base_block,
defining-type park, name bridge heaptype->numpy.ndarray, eager tp_methods
walk, bound-marker arm, marker call face, from_value mint-park round-trip,
gated __class__ face), plus a regression the battery caught and fixed
(the UserClass match-arm rename) - the battery doing its job.

Verified first-hand on the landed main: default posture unchanged; the
R71-gated run advances past __init__.py:822 (the AttributeError is GONE)
through the whole _add_newdocs_scalars band, SEGV at the result crossing.

Cleanup: branch/worktree/target reclaimed (14G free - aptarget sweep
coming at campaign end).

## R72 priced
Result-array mint face (defining-park + data-plausibility per the R71
report) -> the dot result crosses to Python -> _sanity_check completes ->
the version banner -> NUMPY-OK. The chain: R50-R71 = 22 landings, ~19
named walls retired.
