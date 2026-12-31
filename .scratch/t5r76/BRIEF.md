# Leaf brief: T5 R76 - the dtype-arg crossing at PyArray_ObjectType (gh #600, continues from R75)

## STATE (orchestrator-verified live on pushed tip e83bc366)
With all faces ON (APX_CE_R59_REWIRE=1 APX_CE_R62_METACLASS=1 APX_CE_R63_WRITABLE_DESCR=1 APX_CE_R65_METACLASS_TYPE=1 APX_CE_R66_WRAPPROTO_BASEMRO=1 APX_CE_R66_PROPER_MRO=1 APX_CE_R69_DISPATCHER=1 APX_CE_R69_CTORPARK=1 APX_CE_R69_CTXVAR=1 APX_CE_R71_ARRMETHODS=1), the clean stock-venv chain now:
- passes _sanity_check's ones(2, dtype=float32) CONVERTER gate (the R63 writable copy fires, `[r63] singleton-answer WRITABLE COPY`)
- and dies at PyArray_ObjectType's own decline: `TypeError: This function currently only supports native NumPy dtypes and old-style user dtypes, but the dtype was <foreign>.` (from x.dot(x) -> array_dot -> PyArray_MatrixProduct2 -> PyArray_ObjectType).

## THE NAMED QUESTION
PyArray_ObjectType calls PyArray_DTypeOrDescrConverterRequired on the dtype arg (the x.dot(x) dtype crossing). The converter needs to recognize the R63 writable descr COPY as a descr: its ob_type word must chain to PyArrayDescr_TypeFull (PyType_IsSubtype(ob_type, &PyArrayDescr_TypeFull)). The copy's ob_type word after the R63 mint + R66 proper-MRO + R65 metaclass arms: verify with APX_CE_R58_TRACE whether the IsSubtype(copy, PyArrayDescr_TypeFull) query reaches our face and what it answers. If it answers 0 (the copy's ob_type is our heap meta whose tp_base/tp_mro are 0 - the R60 finding), the fix is the R58 face answering TRUE for the copy (the copy IS a descr by construction - we minted it as one), or wiring the copy's ob_type to PyArrayDescr_TypeFull at mint time.

## Prior art
- R58 PyType_IsSubtype face (crates/ap-ce/src/exports_pydantic.rs) - answers TRUE for registered scalar-class tokens vs PyArrayDescr_TypeFull/PyArrayDTypeMeta_Type. R65/R62 metaclass arms extend it.
- R63 writable_descr_copy_for (crates/ap-ce/src/state.rs) - the per-family copy mint + memoization.
- The x.dot(x) fetch face: APX_CE_R71_ARRMETHODS (landed) - the call path INTO array_dot is live.
- R60 finding: the wrapped meta's tp_base(+0x100)/tp_mro(+0x158) are ZERO on this image (half-applied wrap).

## YOUR MISSION (R76)
1. Diagnose: run the x.dot(x) probe with APX_CE_R58_TRACE + APX_CE_R64_TRACE and capture the IsSubtype queries at PyArray_ObjectType. Determine: does the copy's ob_type chain to PyArrayDescr_TypeFull? Does our IsSubtype face see the query? What does it answer?
2. Fix: make PyArray_ObjectType's converter recognize the copy as a descr - either the R58 face answering TRUE for registered copy blocks, or wiring the copy's ob_type at mint time (state.rs writable_descr_copy_for).
3. A/B: `x = empty(2, float32); x.dot(x)` must complete without the TypeError; the probe must advance past numeric.py:233.
4. Iterate wave-by-wave toward NUMPY-OK; every new wall NAMED with exact bytes; land faces as needed.
5. On NUMPY-OK: >=10 consecutive clean fenced all-faces-ON probes; flip ALL gates default-ON; run the FULL #600 chain (all 10 T5 suites: numpyexec 11, strdtype 11, addtype 10, npband 10, R50 11, R53 11, R55 10, R56 12, R58 11, R59 11 + t5_npband 10/0 + the NUMPY-OK version banner) and report the complete table. If budget ends first: a named-progress stop with exact bytes is valid.

## Non-negotiables
- BuiltinFn-kind markers only for foreign faces, probe-before-deref (R52 rule), NO TypeRef synthesis, R49 short-__name__ contract, all R58 A/B hazards (never answer TRUE for the runtime metaclass face without descr-shape; never wire whole-band tails blindly; never clobber wired words).
- Band gates per wave: the 10 T5 suites, dtypes band 17==17 (venv numpy 2.4.3; record), zero signal exits in default posture, numpy .so stock 700142ac re-verified.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7) absolute.
- Fence every antipythony run (bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh); mtime-verify binaries; SCRUB leaked APX_CE_* env vars before every probe/test run (for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done); export CARGO_TARGET_DIR explicitly in EVERY cargo invocation.
- Load skill software-development/antipythany first.

## Logistics
- Fresh worktree /Volumes/tmp/apwt/t5r76 from origin/main (fetch first; tip >= 373a3f1b), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r76 (absolute, fresh, 61G free), branch fix/t5-r76, commit on YOUR branch only (fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag if hook demands), nothing to main.
- Report EARLY and APPEND: /Users/caimlas/git/antipythony/.scratch/t5r76/REPORT.md
- Budget: 3h wall.
- HONESTY RULE: no gate flip without >=10 consecutive clean fenced all-faces-ON probes; a named-progress stop is a valid deliverable.
