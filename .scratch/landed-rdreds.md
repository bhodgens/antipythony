# RD-REDS landed - the re/datetime tip residuals fixed: dt14 caret band
oracle-exact, dt03 sentinel face converted to ValueError; baseline
correction recorded (probe artifacts were stale-binary)
(2026-12-31, main @ dec1c4937)

Landed dec1c4937 (cherry-picked 7a49b5779 from fix/re-datetime-residual,
linear, fmt-clean, rd_reds pins 12/12 + gh650 15/0 + gh655 20/20
re-verified, push verified).

## BASELINE CORRECTION
The .scratch probe artifacts were built from a stale target-r20 binary @
5b063e4a9. A fresh tip build already answered re 24/24 GREEN (re17 via
ae8290064; re18/re24 via dbcdd7645) and datetime 23/24 GREEN (dt03/08/
10/12/13/15/24 via dbcdd7645+e5204b799). The two REAL tip REDs fixed
below.

## FIX 1 - dt14 CARET BAND (tb_caret.rs + interp.rs)
CPython anchors the caret band on the DEEPER frame's callee when the
frame line nests it (print(datetime.strptime(...)) -> 17-tilde band over
datetime.strptime, ^ paren-to-close, probed 3.14.7). next_frame_callee_band
+ caret_band_for_frame_with_next now take frames[idx+1] qualname from
interp.rs; band bytes oracle-exact (divergence byte 217->288 =
checkout-path only, priced).

## FIX 2 - dt03 SENTINEL FACE (vendored_stdlib/_pydatetime.py)
The _IsoRangeError sentinel leaked through type(e).__name__/__mro__;
the three fromisoformat wrappers convert a caught sentinel to a plain
ValueError with the same args (raise ... from None); structural errors
stay blanket-wrapped ('2024-7-15' wrapper text re-verified).
DEVIATIONS.toml row re-declared.

## Gates
12/12 new pins GREEN (RED-verified pre-fix); re 24/24, datetime 23/24
post-fix; strdtype 11/11; stdlib-provenance 606 files; re_fuzz 12/12;
gh538 18/0; gh451 13/0; zero signal exits.

## Residuals (recorded, owner-visible)
(1) re.DOTALL is re.S False on tip: gh#671 made long flag names Opaque
markers but short aliases stayed plain ints (builtins_modules.rs:2140,
re-engine face - filed-priceable); (2) dt14 priced artifact pair
(pure-Py wrapper frame + multi-line raise source echo) - renderer faces;
(3) embedded_stdlib/data.rs not regenerated for the new _pydatetime.py
bytes (dbcdd7645 chore-commit pattern; AoT serves stale bytes until
then); (4) PROBE-EXT delivered in the same batch: 79 cases, 62 GREEN /
18 RED -> 8 named cause sites (highest risk: zlib wbits ignore corrupts
ZIP_DEFLATED; io ABCs lack IOBase defaults killing tarfile gz paths;
complex Opaque has no numeric protocol; globals().update-in-function ns
gap breaks re.RegexFlag -> decimal/fractions).
