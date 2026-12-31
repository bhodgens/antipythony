# sl-dictface lane — gate evidence (gh #471/#472/#477/#480), 2026-12-18

Branch sl/sl-dictface @ 05f9b0d7 + working tree (NO commits per brief).
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-dictface.

## Battery (scripts/ce-s1-battery.sh, debug ap-cli bin)
- RED baseline (pre-fix): .scratch/dictface-red-baseline.log — 0/4 legs
- POST-FIX FULL: **28 passed, 0 failed, 5 expected-red**
  (.scratch/dictface-battery-verify.log; final binaries, fmt-restored)
- Four lanes legs enforcing: capsule containers t5mddict t5small → all PASS
- known-red rows REMOVED for all four legs; 6 → 5 rows remain
  (longgc, pydantic_diff, t5efh, t5r4w2, t5r4w3 — siblings' lanes)
- CE_S1_ENFORCE_ALL=1: only the 5 sibling legs fail (their own issues).

## g6_dynexc DISCLOSURE
g6_dynexc (still tabled, sibling lane) now PASSES on this tree AND at base
05f9b0d7 (verified .scratch/base-full-enforce.log: `PASS g6_dynexc` under
ENFORCE_ALL pre-fix) — a stale known-red row, almost certainly closed by
#455's landing. Left in the table: not my leg; its issue owner should
remove the row (or the orchestrator folds it into a wave).

## A/B non-regression (base 05f9b0d7 vs fixed tree, same commands)
- bufferslot + nd: PASS at base → PASS with fixes (a shared-object-root
  __init__ seed variant FAILED them; caught + fixed by making the lookup
  root private — see 480-comment.md row-2 A/B note)
- pydantic_diff divergence rows: byte-IDENTICAL base vs fix (no movement)
- t5small CPython twin: recompiled from changed sources, driver output
  still BYTE-EXACT vs expected/t5small_cpython314_stdout.txt (pin untouched)
- gh226_locale_differential 2 fails (locale_str_and_format_string,
  locale_getencoding_getpreferredencoding): A/B PROVEN PRE-EXISTING at
  base with freshly-rebuilt helpers (identical 20/2) — sibling flake, not
  this lane (helper-registry staleness ruled out separately)

## Cargo gates
- ap-ce --release full: **185 passed / 0 failed** (baseline held)
- ce_s1_containers_units 16/0, ce_t5mddict_units 6/0, ce_t5small_units 4/0
  (unit ASSERTION corrected to the CPython oracle for the bare-object
  GetDictPtr row — corpus honest-fix, documented in the test comment)
- ceexc pin PASS + weakdict pin PASS + build_ext_gate 17/0 incl
  build_ext_weakdict_tier_byte_exact_vs_cpython (err-state family guard)
- gh418_421_cefaces_differential 10/0 (the PyDict_Contains unhashable
  goto-err path: now takes the raise arm, prints step=contains — pin kept?
  NO divergence observed: byte-exact vs CPython 10/0)
- ap-run --release: 1437+ passed; the only failing suites were stale-helper
  SETUP errors (broken-test-setup, self-declaring) + the A/B'd locale flake
- numpy band (R19/R20 Contains posture consumers): strdtype 11/0,
  numpyexec 11/0, numpy189 11/0, addtype 10/0, detach 10/0
- stdlib_modules_differential 60/0; facenames_small 16/0; ic_invalidation 17/0
- cargo fmt: touched files clean (repo-wide interp.rs diff pre-existing)
- clippy -p ap-ce --release: warning count 399 == base 399 (no new lints)
- NEW unsafe: +1 read in value_conv (block tail payload borrow, gated by
  is_type_token — the same posture the mint already documents), +1 atomic
  word bump in exports_containers (block's own refcnt word, non-freeing).
  Both per-site SAFETY comments added. [unsafe-ok disclosure for the leaf
  commit: 2 lines; no new deref surfaces beyond existing registry gates]

## Collision guard
state.rs NOT touched (sl-typename owns its name arms). Files touched:
ap-ce: exports_containers.rs exports_pydantic.rs exports_t5small.rs
slots.rs value_conv.rs tests/ce_t5small_units.rs;
ap-run: classes.rs gcsupport.rs capsules.rs (docs) — classes.rs/gcsupport.rs
beyond the nominal brief list, REQUIRED for the lost-wiring restore (the
arm sites ARE the #471 fix; verbatim from 8d6db7a5, zero overlap with
state.rs name arms);
tests/ce-s1: t5small.c t5small_cpython_compat.h; scripts/ce-s1-battery.sh.
