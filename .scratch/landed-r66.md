# R66 landed - mint site located, R60 premise corrected, proper-MRO face (2026-12-25, main @ 3c942da8)

Landed 3c942da8 (cherry-picked 86ce9400 with the probe files moved to
.scratch/t5r66/ per repo convention, fmt-clean, push verified).

## The corrections and findings

- **THE MINT SITE LOCATED**: dtypemeta_wrap_legacy_descriptor memcpy's
  its 0x3e8-byte META block from proto+0x80 - so the wrap-copy SOURCE
  words for tp_base/tp_mro are proto+0x180/proto+0x1d8 (both file-zero).
  The R60/R65 "+0x100/+0x158" figures were the DESTINATION offsets.
- **THE R60 PREMISE CORRECTED**: the A/B named the REAL defect - every
  foreign type's MRO our faces produced was a DEGENERATE size-1 tuple;
  the CPython host answers real 4-6-entry MROs. FACE 2 rebuilds the
  single-inheritance MRO by tp_base chain walk, host-exact (numpy.Int64 =
  6 entries), gated on ours-wrote. A/B: 31 families, OFF all size-1, ON
  host-exact.
- **CRASH MOVED FOR THE FIRST TIME off the Py_None wall**: all-faces-ON
  now passes the converter gate and dies at the R61-named
  RwLock::unlock_queue-class store - re-reached and re-named byte-exact.

## Environment-leak lesson (cost the verification an hour)

My orchestrator shell carried leaked APX_CE_* env vars from earlier fence
commands. Every subsequent "main tree" probe ran with faces accidentally
ON, producing crashes that looked like regressions - and made suite runs
flaky. R66's commit message documents it; the battery verdict below is
from a scrubbed-env run.

## Verification (scrubbed-env, serialized, on landed main)

- Full 10-suite T5 battery: 108 passed / 0 failed (all GREEN).
- Default posture probe: the clean named-wall TypeError, no crash.
- fmt-clean, .so stock 700142ac.

## R67 priced
With proper MROs live, continue the all-faces-ON drive: the RwLock-band
crash author should now be reachable with real MROs in the wrap products.
Name it, fix it, drive to NUMPY-OK.
