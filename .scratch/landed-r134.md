# R134 landed - the tiny-decode flake band FIXED (100% oracle-exact on
200+ final-binary runs, was ~4%); the method-seam kwargs stage +
keepdims (1,) re-wrap landed (2026-12-31, main @ 1d2c04d59)

Landed 1d2c04d59 (cherry-picked 83358de3f from fix/t5-r134, linear,
fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified).

## THE TINY-DECODE FLAKE BAND: FIXED
TINYPLAUS arm (r134_tiny_plaus_decode in state.rs, gated
APX_CE_R134_TINYPLAUS+TRACE): after the R121 structural decode declines,
a probe-gated read of the tiny signature (w0/w8 readable, +0x10 finite
f64, +0x18/+0x20/+0x28 zero) answers the f64 - decode-by-shape of
numpy's own bytes, NO synthesis, declines byte-identical when the shape
does not match. A/B: x.max/x.mean/x.sum foreign-repr flake ~4% ->
100% oracle-exact on 200+ final-binary runs across ~30 batches.

## THE METHOD-SEAM FACES LANDED (default-OFF)
- APX_CE_R134_METHODKW: the R131 kwargs stage extended to ndarray
  TPMETHOD rows at the interp.rs method seam (stage before
  call_foreign_tpmethod, FASTCALL|KEYWORDS 0x82, stale-guard clear).
- APX_CE_R134_KEEPDIMS_REWRAP: in-flight keepdims answers re-wrapped as
  a (1,) ndarray UserInstance (park=[scalar]); surface answers from the
  park at four attr seams + the numpy.method marker-call pre-empt.
  A/B: KEEPDIMS answers ndarray (1,) / SUMKD ndarray vs R133's
  float 10.0 / AttributeError.

## Named walls remaining (R135 entry)
(1) PRODINIT1 (x.prod(initial=1.0)) answers 0.0 deterministically - the
kwargs now cross into numpy's parser but the explicit initial is
dropped by the R126-named inert-store on the identity/seed path; the
wall is the R126 seed/result transfer, NOT the kwargs crossing.
(2) the garbage-char scalarclass mint (~1/30-60 runs): R103 seed-ns
mints a garbage short __name__ -> typeinfo AttributeError; violates the
R49 short-__name__ contract in the R103 seed mint; outside the decode
path.
(3) First items for R135: the 17==17 dtypes band record + the 10-T5-
suite serialized gate on the new binary (not run to completion this
round - budget went to the flake census + the keepdims/prodinit1 legs).

Compute flip NOT taken per honesty rule (no >=10 clean streak possible
with PRODINIT1 0.0). Gates stay OFF by default. numpy .so stock
700142ac; zero signal exits in all stock-posture runs.
