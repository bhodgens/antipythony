# OWNER DECISIONS — consolidated (one reply answers all)

Standing request from the completion campaign: pending owner decisions,
each self-contained (what / options / recommendation). Reply like
"1) A, 2) B, 3) approve, 4) defer". Reference issue: this one.

## 1. memchr dependency (gates P10 json.loads kernel + P09 dict nursery)

- WHAT: add the `memchr` crate (SIMD byte-scan, pure Rust, no unsafe
  transitively beyond the crate's own audited core) to implement the
  json.loads bulk-scan kernel (perf queue item 7, 2 rows / ~8h est.).
- OPTIONS: (A) approve memchr, dispatch the kernel leaf. (B) reject —
  json.loads rows stay at current ratios (audited: the row is scan-bound;
  without SIMD scanning the lever does not exist). (C) hand-roll a NEON
  scan in-repo (~2-3x the effort, no dependency).
- RECOMMENDATION: A. memchr is the Rust-ecosystem standard, MIT/Apache,
  and the row cannot move without it.

## 2. OpenSSL-class sha256 backend (P05, 1-2 rows)

- WHAT: replace the pure-Rust sha2 backend with an OpenSSL/CommonCrypto
  binding for hashlib.sha256 (perf row 0.67-0.91x vs CPython's OpenSSL).
- OPTIONS: (A) CommonCrypto on macOS + OpenSSL elsewhere (system-lib —
  violates the Wasm constraint unless feature-gated: native-target-only
  opt-in behind a feature flag, per the master plan's donor policy which
  explicitly allows this). (B) keep sha2, accept the rows. (C) asm sha2
  variant of the crate (already partially in use; limited headroom).
- RECOMMENDATION: A with the feature gate (master.md explicitly permits
  native-only opt-in system-lib backends behind flags). md5 stays pure
  (no aarch64 asm exists anywhere; documented unfixable).

## 3. Bytecode-default flip timing (#33 + #40)

- WHAT: flip APX_TIER default from tree-walk to the bytecode tier. The
  exit gate (18 walk-bound rows >= 1.0x in bytecode mode, mean >= 1.5x)
  currently measures 0/18 (dict rows 0.18-0.33x, sort 0.85-0.94x, join
  0.55-0.69x).
- OPTIONS: (A) hold the flip until the gate is green (current plan; needs
  the P09 dict tier-1 program — multi-session). (B) flip now behind an
  opt-in preview flag + document (bytecode is correctness-gated; it is a
  PERF question only). (C) descope the 18-row gate to the rows the
  fast-path levers actually landed (sort/join/split) and flip on those.
- RECOMMENDATION: C is tempting but weakens the gate; A stays the plan —
  the dict rows need inline-caches + tier-1 dispatch regardless, and the
  perf dispatch queue already sequences them. No action until P09 lands.

## 4. Transpile backend (#32)

- WHAT: Nuitka-style transpile (lower ap-ir to C/source in another
  language) as an additional backend.
- OPTIONS: (A) in scope after native+Wasm stabilize. (B) out of scope —
  close the issue. (C) research spike only (timeboxed).
- RECOMMENDATION: B for now — AoT (02.06) already delivers the
  single-binary goal; a transpile backend duplicates that value at large
  cost. Revisit only if a concrete user need appears.

## 5. musl static target (Plan 04)

- WHAT: the musl static-binary matrix needs a musl toolchain installed on
  this host (rustup + musl target). 15MB size gate unmeasured (T-09 GAP-2).
- OPTIONS: (A) install the toolchain, gate the matrix in CI only (no
  local builds). (B) CI-gate only, no local install (aarch64-musl builds
  happen in CI; nothing local). (C) descope musl entirely.
- RECOMMENDATION: B — CI-only gating satisfies the packaging contract
  without changing this host.

## 6. Sibling staged revert on main's index (63 files, live)

- WHAT: a sibling session is actively staging a set that deletes just-
  landed content (t17_closures gate committed 30 min prior, DOCSTR band,
  chunks of the fixwave). Snapshot saved at
  .hermes/audits/2026-12-02-sibling-staged-revert-snapshot.diff.
- OPTIONS: (A) you ask the sibling session what it intends (recommended —
  it may be a legitimate rollback of something I cannot see). (B) I
  coordinate by leaving a SIBLING-NOTICE (already done once this arc) and
  wait. (C) treat as abandoned and drop the staged state (DESTRUCTIVE —
  only on your explicit order).
- RECOMMENDATION: A.
