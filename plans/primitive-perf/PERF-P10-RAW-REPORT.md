# perf-p10-raw — parse-local `insert_raw` for json.loads (report)

Branch `perf-p10-raw`, worktree `/Users/caimlas/git/.wt/perf-p10-raw`,
base origin/main `0924b938` (re-dispatch after the storage crash; fresh
tree, no prior work to resume). Leaf spec:
`plans/primitive-perf/leaves/P10-INSERT-RAW.md`. One heavy cargo lane
(CARGO_BUILD_JOBS=4 via the repo-default shared `target-0304c`).

## What landed

The fastpath leaf (ParseLocalDict) removed the per-insert lock+probe;
this leaf removes the remaining insert terminal cost. `insert` still
paid, per insert, the `key_eq` equality machinery: Arc `ptr_eq`, then a
FULL PyString bytes compare on every ptr-miss (i.e. every probe-chain
collision), plus the defensive total-`values_eq` branch for non-Str
residents. `insert_raw` replaces that with a **pure address compare**:

### Design: `ParseLocalDict::insert_raw(key, value, h)` (ap-obj/src/dict.rs)

Table-building machinery is byte-identical to `insert` (growth check
first, same `(used+1)*3 > cap*2` policy, same CPython probe recurrence
`i = (i*5 + perturb + 1) & mask`, `perturb >>= 5`, same stored hashes,
same `grow()` on resize, dup semantics LAST-value-wins / FIRST-key-
object-kept = S-01-21/23 = CPython). The ONLY change is the dup
terminal: `Arc::ptr_eq` and nothing else.

**Why the address compare is EXACT** (the safety argument, composed
from two landed facts):

1. *Parse-tree DAG* (fastpath leaf's argument, unchanged): the dict
   under construction is built by ONE thread, is a node of a cycle-free
   DAG whose edges are all internal to the root, and NO user code runs
   mid-parse (object hooks resolve at object CLOSE, nursery AND classic
   modes). No concurrent access, no re-entrancy, no state guard held —
   the #172 lock-taking-terminal class has no foothold.
2. *Interned-key uniqueness* (intern leaf's pool): `JsonParser.key_memo`
   keys on the POST-DECODE bytes and serves the SAME PyString handle for
   every occurrence of a key within one parse. Therefore, within one
   parse: equal bytes ⇒ identical Arc pointer, and distinct pointers ⇒
   distinct bytes. Duplicate detection collapses to an address compare
   with NO false negatives (same bytes always same handle) and NO false
   positives (different keys never share a handle). The pool is
   parser-owned and outlives every ParseLocalDict it feeds, so the
   invariant holds for the table's whole life.
3. Escaped keys go through the decode path first; the pool keys on the
   DECODED bytes, so `"\u0061"` and `"a"` dedupe identically (smoke
   gate covers both orders). The fast path covers the escape-free
   majority; escape-heavy keys pay the decode but STILL get the raw
   insert once decoded.
4. Contract (documented in-code): a caller feeding two DISTINCT Str
   handles with EQUAL bytes gets two entries — that is documented
   misuse; the parser's pool is what upholds the discipline. Non-Str
   incoming keys (unreachable: the parser mints Str keys exclusively)
   fall back to the total-compare `insert`. Non-Str RESIDENTS (also
   unreachable) fall to `values_eq` — safe, no guard held.

**APX_JSON_NURSERY composability**: unchanged — the nursery flag acts
at the seal (registration) exactly as before; `insert_raw` is
orthogonal to it (same code path both modes; fix_json gates run all
three modes green).

### Wiring (crates/ap-run/src/builtins_modules.rs)

One line: the default (no object_pairs_hook) path calls
`d.insert_raw(key_v, v, kh)` instead of `d.insert(...)`. Hook mode
keeps `insert` (the pairs tuple needs both handles; correctness first).

### Tests (crates/ap-obj/src/dict.rs, `mod p10_insert_raw`, 6 tests)

- `insert_raw_table_shape_matches_insert` — 200 collision-heavy keys:
  index tables BIT-IDENTICAL, entries equal, used/mask equal.
- `insert_raw_dup_interned_last_wins` — same handle twice: one entry,
  last value wins.
- `insert_raw_post_decode_identity` — `insert` dedupes distinct
  handles with equal bytes (bytes-eq); documents the insert_raw
  contract delta.
- `insert_raw_non_str_key_falls_back` — defensive fallback stores the
  non-Str key verbatim.
- `insert_raw_wide_growth_parity` — 20k keys, grow() parity (identical
  index tables).
- `insert_raw_cloned_handle_still_address_eq` — Arc-clone shares the
  allocation: ptr_eq hits across a cloned handle.

## Measured (3-run interleaved medians, load 4.4-4.7, p10n_loads_ab probe = bench rows verbatim)

Provenance: leaf binary = leaf tree (2 files modified, diff above);
base binary = SAME tree with the two leaf files stashed (verified by
`git stash push -- <files>` + rebuild into `target-p10raw-base`).
Interleaved leaf→base pairs so host drift cancels.

| row | base (verified) | leaf | on/off per-pair | pooled on/off |
|---|---|---|---|---|
| json.loads 48KiB | 0.1194-0.1256, med 0.1221 GB/s | 0.1220-0.1284, med 0.1228 GB/s | 0.999-1.028 | **1.006x** |
| json.loads 1MiB | 0.1446-0.1512, med 0.1449 GB/s | 0.1434-0.1473, med 0.1454 GB/s | 0.974-1.006 | **1.003x** |

vs CPython (same-window anchor, intern report's conservative lows
0.1983/0.1722): 48KiB 0.616 -> **0.619**; 1MiB 0.841 -> **0.844**.

Isolated insert-path shapes (5 paired runs each, same binaries):

| shape | leaf wins | pooled on/off |
|---|---|---|
| key-heavy (18x13k-pair objects over a 40-key set, 234k inserts, ~578 dup-key inserts/object) | 3/5 | 0.993x (parity) |
| WIDE 100k DISTINCT keys (zero dups, pure insert+grow path) | **5/5** | **1.105x** |

A load-15.6 capture earlier in the session read 48KiB on/off 0.930
(base won) and 1MiB 1.008; a quiet-window re-capture (above) flipped
48KiB to 1.006 — the 48KiB row is host-load sensitive at this delta
size and single legs at load >10 are not evidence (fleet rule).

## Honest verdict: NEUTRAL-to-marginal on the bench rows; WIN on the isolated insert path

The priced projection (+0.15-0.25 on the loads ratios, 48KiB
0.51 -> 0.66-0.76) did NOT materialize: measured on/off is
**1.006x / 1.003x** (+0.003 / +0.003 vs CPython). The projection
assumed the probe+equality terminal was a material share of the loads
floor on the bench shapes; after the fastpath + intern leaves, the
p10_json workload's residual is dominated by the scanner + value mint
(40KB blob values, nested arrays), not the key-insert terminal. The
mechanism works and is real — the isolated 100k-key wide doc
(no values to mint, pure insert path) shows **1.105x, 5/5 paired
wins**, and the key-heavy doc is at parity because its dup-key inserts
were ALREADY hitting `insert`'s ptr_eq fast terminal (the memo serves
the same handle; the bytes compare only fired on ptr-miss, i.e.
collisions, which the 40-key shape's load factor mostly avoids).

What this leaf buys that is still worth keeping: the equality
machinery on the insert path is now structurally GONE (address compare
only), the wide-object path is 10% faster, and the dup-key semantics
are now enforced by an invariant (interning) rather than a bytes
compare — strictly less work per insert on every json.loads object.
Keep as the final P10 insert-path lever; the loads rows' next wall is
value minting + scanner, per the intern report's own analysis.

## Gates (all on the leaf tree)

| gate | result |
|---|---|
| fix_json corpus (146), default | 146/146, 0 mismatches |
| fix_json with APX_JSON_NURSERY=0 | 146/146, 0 mismatches |
| fix_json with APX_JSON_NURSERY=1 forced | 146/146, 0 mismatches |
| smoke vs CPython 3.14.7 | dup-key last-wins, `\u0061`/`a` dedupe BOTH orders, escaped-triple-dup (`ab`/`\u0061b`/`a\u0062`), unicode+surrogate keys, 100k-key wide object + sprinkled dups, nested: **byte-identical output** |
| cargo test -p ap-obj --release | 133 passed / 0 failed (incl. 6 new) |
| cargo test -p ap-gc --release | 41 passed / 0 failed |
| cargo test -p ap-run --release serial | **732 passed / 0 failed / 1 ignored** (43 suites) |
| rustfmt | leaf hunks clean (dict.rs lint-checked at each edit) |

## Files

- `crates/ap-obj/src/dict.rs` — `ParseLocalDict::insert_raw` + 6 unit tests
- `crates/ap-run/src/builtins_modules.rs` — one-line rewire at the default insert site
- this report

## Setup gotchas (for the next leaf)

- `cargo test -p ap-run` requires the DEBUG `ap-run-eval` helper in the
  SAME absolute target dir (`cargo build -p ap-cli --bin ap-run-eval`);
  12 SETUP panics otherwise (fix_pass_differential).
- The 48KiB loads row swings ±6% between legs at load ~5; at load 15+
  it can INVERT (base won by 7%). Only quiet-window interleaved pairs
  count.
