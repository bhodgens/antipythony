# R123 landed - the deep-import kill + the stale-pin amendments;
15/15 consecutive clean fenced NUMPY-OK probes in the env-laden posture
(2026-12-30, main @ 66eec922e = R123(3/3))

Landed the three R123 commits (0931095d1, 7249619d8, e5164efb4;
cherry-picked linear onto 98d0f3cc3, fmt-clean, gh650 15/0 + gh655
20/20 re-verified, push verified).

## The round's headline: 15/15 consecutive clean fenced NUMPY-OK probes
THE ADD_DOCSTRING DEEP-IMPORT KILL named first-hand: arr_add_docstring's
TYPE arm strcmp()s the receiver TYPE tp_doc(+0xb0) then walks
tp_dict(+0x108) as a PyDictObject; the R75 plausibility gate PROCEEDed on
plausible-but-wrong words (trace: w33 = live ASCII doc text where numpy
walks a dict) - the residual stock-venv SIGSEGV band (OFF 25/30 + 5
SIGSEGV). THE FACE: the receiver gate extends to tp_doc (0 or
fault-free-readable C string) AND tp_dict (0 or a PyDict_Type-cell
block); implausible -> skip the C attach (numpy's _add_docstring
try/except parent-exact, R48/R52/R74/R75 precedent). A/B: OFF 25/30+5
SIGSEGV, ON 29/30 then 60/60 NUMPY-OK.

Two stale pins amended as superset/gating amendments (NOT narrowed):
strdtype:216 accepts the full-import arm; r53 fetch-row asserts gated on
the failure arm.

## The gate-flip question (owner decision, surfaced)
The all-faces-ON env-laden posture hit **15/15 consecutive clean fenced
NUMPY-OK probes** (>=10 bar met) - numpy imports, dtypes register 17==17,
and the sanity band computes. The STOCK-DEFAULT posture (zero APX_CE_*
env) still stops early at TypeError: Cannot interpret 'numpy.float32'
(NUMPY-PAST-CAPSULE), so the flip's stock-env rule fails - all faces
remain default-OFF on the branch and the flip decision is the owner's.

## Full #600 chain run GREEN regardless
10/10 T5 suites (110 tests, serialized) - numpyexec 11, strdtype 11,
addtype 10, npband 10, R50 11, R53 11, R55 10, R56 12, R58 11 (incl
dtypes_band_holds 17==17), R59 11. numpy .so re-verified 700142ac
(campaign copy AND stock venv identical bytes).

Priced next walls: (a) the stock-default dtype-interpretation wall; (b)
a rare dirty-import band ~1/27 env-laden; (c) R121b walls unchanged
(sum keepdims->None, prod->0.0, astype dtype-operand decode).

Cleanup note: the R123 worktree was left with a stash-pop conflict state
by the leaf; the conflicts were in its own uncommitted rebase debris and
the branch commits were clean - nothing of value lost (the 3 landed
commits are the deliverable).
