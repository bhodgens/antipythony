# REPORT: STDLEAF-COLLECTIONS gh#661 (branch fix/661-collections)

## Verdict: COMPLETE — all 5 behavioral collections REDs byte-exact GREEN on
## this branch's own rebuilt release binary. Pin suite landed (15/0).

## Key finding (honesty-first)
The 5 named REDs (co09 defaultdict.setdefault __missing__ bypass, co14 deque
`+=`, co15 deque `d[i]=v`, co18 OrderedDict == on dict subclasses, co19
empty-popitem message) were ALREADY FIXED on origin/main by **53ef2b365**
("fix(661/662/663) stdlib RED fixes behind differential probes") — main moved
past the findings file's snapshot (target-r20 @ a29d62a9a). The findings doc's
cause sites matched the landed fix points one-for-one (interp.rs
`__ap_dict_setdefault__` arm comment now reads "gh #661 co09 ... no
__missing__ consult", methods.rs:2270 "gh #661 co15", builtins_modules.rs
"gh #661 co14", vendored_stdlib/collections.py co09/co19 edits, DEVIATIONS
row re-declared 8a7f8b86 — all present on origin/main).

## What this branch adds
1. **Pin suite** `crates/ap-cli/tests/gh661_collections_differential.rs`
   (15 tests, differential vs reference 3.14, address-normalized; content of
   f7d6ef383, which is NOT on main).
2. **Residual fix** the pin suite caught first-hand:
   `crates/ap-run/src/builtins_modules.rs` — deque iterator arms snapshotted
   `<items>` into a Seq, so `next(it); d[1]='M'; list(it)` answered
   `['b','c']` vs oracle `['M','c']`. Now a live SharedList cursor.
   Before fix: suite 14/1 (deque_setitem RED). After: **15/0**.
   This is f7d6ef383's builtins_modules delta, byte-identical
   (`git diff f7d6ef383 -- crates/ap-run/src/builtins_modules.rs` empty).

## Verification (all on THIS branch's own binary)
- Binary: rebuilt release, sha256 `b62185deed…`, copied to
  `/Volumes/tmp/apwt/661coll/target-release/antipythony` (mtime-verified,
  fenced run clean, zero signal exits).
- Probe `.scratch/661coll/probe-collections.py` (byte-exact, fence-run.sh,
  APX_CE_* scrubbed): **23/24 GREEN, 0 behavioral REDs**. Sole RED = co10
  (function-repr address artifact — the ORACLE ITSELF is non-deterministic
  there; the pin suite addr-normalizes, same policy as gh655).
  co09/co14/co15/co18/co19 all GREEN.
- Gates on the committed tree (57c3d69c7):
  - `cargo fmt --check` clean
  - gh661_collections_differential **15/0**
  - gh650_enum_differential **15/0** (parent gate 15/0 preserved)
  - gh655_dataclasses_differential **20/0** (parent gate 20/20 preserved)
  - `stdlib-provenance --check` OK (606 files, 165 deviated declared;
    collections.py bytes unchanged — no re-declare needed on this branch)
- Commit **57c3d69c7** on `fix/661-collections` (worktree
  /Volumes/tmp/apwt/661coll, off origin/main 1d2c04d59). fmt-clean,
  [unsafe-ok:] tagged, NOTHING pushed, nothing to main.

## Files
- `crates/ap-cli/tests/gh661_collections_differential.rs` (new, 223 lines)
- `crates/ap-run/src/builtins_modules.rs` (deque iterator live-view)
- Probe copy: `.scratch/661coll/probe-collections.py` (untracked scratch)

## Residuals
- co10 default_factory repr address: environmental artifact, not fixable
  byte-exact by construction (oracle non-deterministic); pinned
  addr-normalized in the suite.
- f7d6ef383 (deque iterator live-view + this suite) remains unmerged on
  main's lineage — this branch carries its content; merging fix/661-collections
  would bring it in.
