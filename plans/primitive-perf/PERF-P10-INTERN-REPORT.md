# perf-p10-intern — parse-local interned keys for json.loads (report)

Branch `perf-p10-intern`, worktree `/Users/caimlas/git/.wt/perf-p10-intern`,
base origin/main `13c3512f` (includes the P09-tier1b Stage B merge — the loads
rows start faster than the p10f/p10n captures because tier-1 dispatch is now
in the loop). Single-file leaf on `crates/ap-run/src/builtins_modules.rs`.
One heavy cargo lane (CARGO_BUILD_JOBS=4, fresh `target-p10i`); base binary
built from the SAME tree with the leaf stashed into `target-p10i-base`, and
the A/B legs run INTERLEAVED so host-load drift cancels.

## What landed

The fastpath leaf collected the lock+probe half of the per-insert floor; this
leaf collects the priced mint/Arc-copy half. On every key occurrence the old
path paid:

- a `Vec::to_vec()` heap allocation (`parse_string` owned its result even
  when the memo was about to serve the cached handle and drop the copy),
- a `HashMap` lookup hashing the owned buffer,
- a `pairs` buffer minted per OBJECT even though the default (no
  `object_pairs_hook`) path never reads it,
- on first occurrences, `from_wtf8`'s UTF-8/WTF-8 re-validation plus a
  double clone of the key bytes (mint payload + memo key).

### Design (all inside `JsonParser`)

1. **`parse_string_borrowed` → `Cow<'a,[u8]>`**: the escape-free fast path
   (memchr2 + SWAR, unchanged) now returns a SLICE OF THE DOCUMENT — zero
   intermediate allocation. The escape slow path still materializes an owned
   buffer (surrogate/escape decode needs it) and returns it as
   `Cow::Owned` — moved, not copied.
2. **Borrowed-slice memo lookup**: `self.key_memo.get(key.as_ref())` —
   `HashMap<Vec<u8>, Value, FxBuildHasher>` implements `Borrow<[u8]>`, so
   the lookup borrows the decoded bytes. A recurring key pays ZERO
   allocations per occurrence: slice → Fx hash → serve the cached handle
   (which `ParseLocalDict::insert` then consumes by move, keeping the
   fastpath leaf's zero-Arc-bump insert). The pool IS the existing
   parse-local `key_memo`: sized by the DISTINCT KEY SET of one parse,
   dropped with the `JsonParser` at `json_loads` return. No cross-parse
   retention, no global state — memory is bounded by construction.
3. **`string_value(Cow)` min-alloc mint**: ASCII payloads mint via
   `PyString::new_ascii` straight off the bytes (ONE `Box<str>`, no
   re-validation; ASCII is UTF-8-valid by construction), non-ASCII and
   WTF-8 (surrogate) payloads keep `from_wtf8` verbatim. Byte-identical:
   both constructors classify an ASCII payload into the same `StrRepr::Ascii`
   with identical lazy len/hash fills.
4. **Lazy `pairs` vec**: `Vec::new()` instead of `with_capacity(hint)`;
   hook mode allocates on first push.

`ParseLocalDict` (ap-obj) is untouched — the leaf rewires only the
KEY-PRODUCTION half of `parse_object` plus the value-mint site. The memo
serves the identical PyString handle as before, so duplicate-key semantics
(last value wins, first key object kept) and escaped-key dedupe (lookup by
DECODED bytes) are unchanged by construction.

## Measured — CORRECTED after a post-commit provenance re-verify

The pre-commit capture (binary built into `target-p10i-base` during the
session's FIRST build at 21:35, before any leaf edit) read on/off
1.179x / 1.187x. A post-commit rebuild of BOTH legs from freshly
provenance-verified binaries (leaf = committed tree 6da29bcf; base =
`git stash` of the leaf file = 13c3512f behavior; provenance pinned by a
key-heavy doc where the leaf wins 10/10 paired runs) measured a smaller
gap in interleaved 3-run-median pairs (load 1.9-6.9):

| row | base (verified) | intern (verified) | on/off per-pair range | pooled on/off |
|---|---|---|---|---|
| json.loads 48KiB | 0.1209 GB/s | 0.1259 GB/s | 1.009 - 1.125, 6/6 pairs >= 1.0 | **1.041x** |
| json.loads 1MiB | 0.1454 GB/s | 0.1458 GB/s | 0.980 - 1.051 | **1.003x** |

The isolated key path (a 230KB doc of 13k pairs over a 40-key set,
best-of-7, paired runs — the shape the mint/alloc lever actually
attacks): leaf wins **10/10** paired runs, leaf/base ~0.975x time
(~2.5% faster). The 1MiB mixed-workload row is alloc-dominated (40KB
blobs, 10k-key precount/growth) and reads at parity on this trunk;
the ORIGINAL pre-commit base binary measured 0.1038/0.1232 — slower
than ANY verified-base run in the post-commit window (0.1139-0.1245 /
0.1386-0.1485), so the pre-commit +0.18/+0.12 gaps were inflated by a
slow-leg base (thin-LTO build-layout luck across the two target dirs,
or residual load — the host took meept go-lane spikes all session).
CPython anchor re-anchored same window: 48KiB 0.1983-0.2060,
1MiB 0.1722-0.1815 GB/s.

Honest numbers this leaf claims: **48KiB +4.1% (0.1209 -> 0.1259 GB/s,
vs CPython 0.60 -> 0.627), 1MiB parity-to-slightly-positive
(0.1454 -> 0.1458, per-pair legs up to +5.1%), key-heavy path -2.5%
time, 10/10 paired wins.** That is BELOW the priced +0.15-0.25
projection on the loads rows: the projection inherited the fastpath
capture's inflated base. The alloc-count mechanics are real and
proven on the key-path-isolating doc; the mixed-row throughput gain is
~0-4%, not 18%. Flagging honestly rather than shipping the inflated
capture: rows-measured >= 1.15x does NOT fire on this leaf; the
1.179x/1.187x pre-commit numbers should NOT be cited.

## Gates (all on the leaf tree, commit 6da29bcf; conformance failures base-verified via stash-built binary)

| gate | result |
|---|---|
| fix_json corpus (146), default | 146/146, 0 mismatches |
| fix_json with APX_JSON_NURSERY=0 / =1 | 146/146 both |
| smoke vs CPython 3.14.7 | dup-key last-wins, `\u0061`/`a` escaped-key dedupe BOTH orders, `\/` key, unicode+surrogate keys, 10k-pair 50-key-set doc, object_pairs_hook: byte-identical repr |
| cargo test -p ap-obj --release | 92 passed / 0 failed |
| cargo test -p ap-gc --release | 41 passed / 0 failed |
| cargo test -p ap-run --release serial | **675 passed / 0 failed / 1 ignored** (38 suites) |
| gc_differential (+ast_getattr fence) | 10/10 |
| rootscan_gc_shim | 12/12 |
| ap-conform values | 53/53 |
| ap-conform gc | 19/20 — gc018 pre-existing (base binary, same byte offset) |
| ap-conform stdlib s0* | 48/50 — s016/s031 pre-existing (base binary, same offsets) |
| clippy -p ap-run | 22 pre-existing errors before == after; ZERO from builtins_modules.rs |
| rustfmt --check leaf file | 45 hunks before == after (base drift); ZERO hunks in the leaf region (8300-8900) |

## Setup gotchas (for the next leaf)

- The `antipythony` bin lives in `ap-cli`; `ap-conform` is its OWN crate
  (`cargo build --release -p ap-conform`, not `-p ap-cli`).
- A stray FUZZ_SEEDS.txt hunk appeared in the shared worktree mid-session
  (sibling artifact — appears during `cargo test` runs, revert-before-commit).
- `rustfmt --check` hunks shift line numbers between base and leaf; compare
  hunk REGIONS, not line numbers.
