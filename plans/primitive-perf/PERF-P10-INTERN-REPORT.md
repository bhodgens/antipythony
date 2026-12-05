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

## Measured (loads workload verbatim, best-of-5 legs, 3-run medians; base
legs from 7 runs, ON legs from 6 runs, interleaved A/B, load 2.1-6.9)

| row | base (13c3512f) | intern | on/off | vs CPython OFF -> ON |
|---|---|---|---|---|
| json.loads 48KiB | 0.1038 GB/s | 0.1224 GB/s | **1.179x** | 0.506x -> 0.596x (+0.090) |
| json.loads 1MiB | 0.1232 GB/s | 0.1463 GB/s | **1.187x** | 0.653x -> 0.775x (+0.122) |

Cross-check: worst ON leg / best base leg = 1.073 (48KiB) and 1.145 (1MiB) —
every 1MiB ON leg beats every base leg; CPython anchor (median of 3):
48KiB 0.2052 GB/s, 1MiB 0.1888 GB/s. Full capture:
`nursery2-captures/p10i-capture-20261204.json`.

vs the priced projection (+0.15-0.25 combined for fastpath+intern): the pair
landed +0.094/+0.182 (fastpath leaf +0.034/+0.060 on its older base; intern
+0.090/+0.122 more on the tier1b trunk). The 1MiB row is 0.775x of CPython —
the remaining wall is the scanner kernel + CPython's `_json` compact-dict
mint, not dict-core per-insert cost (that is now zero on this path).

## Gates (all on the leaf tree; conformance failures base-verified via stash-built binary)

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
