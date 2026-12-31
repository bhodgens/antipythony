# gh #473 — g6_dynexc: dynamic exception-class roundtrip identity — CLOSED (already fixed on the tip; this leg now enforces)

## RED capture attempt (pre-work, tip 05f9b0d7)
`APX_INCLUDE=$PWD/include scripts/ce-s1-battery.sh <debug-bin>` with
`CE_S1_LEGS=g6_dynexc` (binary built fresh from 05f9b0d7,
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-typename):

**The leg PASSES at the merge base** — antipythony arm byte-exact against
both committed pins (`expected/g6_dynexc_antipythony_stdout.txt` ==
`expected/g6_dynexc_cpython314_stdout.txt`, diff-verified identical):
all four `roundtrip is cls True`, both shapes' `except cls/ValueError/
Exception MATCHED`, `G6 SURVIVED`, rc=0.

## Why the triage saw red
The known-red row was written when the leg's build-ext step failed / the
heaptype registration state was mid-flight. The identity hole the issue
describes — PyErr_NewException class Value round-tripping through the
bridge coming back as the colliding FromSpec marker type (shape A) or a
fresh same-named mint (shape B) — is closed by the two landed leaves the
triage predates or races:
1. `crates/ap-ce/src/state.rs` to_value UserClass arm: the G6
   `is_exception_class` (BaseException-in-MRO) predicate keeps
   PyErr_NewException classes OFF the spec reverse-lookup, and the
   no-spec arm mints a full PyTypeObject-shaped block.
2. gh #455 FACE 2 (091e10a9): that block parks the ORIGINAL class Value
   in `block_class_values`, so to_value's foreign-type arm returns THE
   SAME runtime class — the roundtrip identity the driver pins
   (`back is cls`). Confirmed in the arm comment at state.rs ~:2980.
3. gh #462 alloc-face posture (c290dcd9) holds the FromSpec side of the
   collision (Box_new cached-instance path untouched).

## Disposition
- **No engine change needed on this leg.** Row REMOVED from
  `scripts/ce-s1-battery.sh` `known_red_reason`; g6_dynexc joins the
  blocking set (CE_S1_ENFORCE_ALL not required).
- Non-regression sweep after the lane's gh #475 edits (same file family —
  state.rs registry zone + PyType_GetName token arm): g6_dynexc re-run
  byte-exact POST-fix, plus ceexc (dual-arm #455 pin) and weakdict
  (#462 type_name family) both byte-exact in the same battery pass.
- The triage hint "state.rs is_exception_class arm not holding post-gh93
  heaptype" is DISPROVEN at the tip binary: the arm holds; the block-
  parking face carries the identity.
