# NEXT — fp-split-ascii leaf (03-rollout) — issue #136 remainder

Branch `fp-split-ascii`, worktree
`/Users/caimlas/.git/worktrees/leaf-fp-split-ascii`, base `570c5028`
(main-lineage-reconcile tip, post fp-ascii-fast merge). Owned files only:
`crates/ap-run/src/builtins_modules.rs` (the `pystr split|rsplit` hot arm —
located via grep for `split` at the `code_points()`/PyString collect sites
fdf6b75f added; `crates/ap-run/src/methods.rs` holds NO str-split arm, only
the bytes route-through), `crates/ap-run/tests/split_ascii_fastpath_differential.rs`
(new), and this note. No bench JSON / charts / gcmod.rs / build.rs /
HANDOFF / ascii-leaf file edits.

## The regression (issue #136 remainder)

fdf6b75f routed the split arms through a full code-point materialization:
`x.code_points()` (one `Vec<u32>`), then per piece a `Vec<u32>` slice copy
plus `PyString::from_code_points` (per-piece `Vec<u8>` + WTF-8 re-encode +
`from_wtf8` classification) — 4 allocations per piece on a byte-at-a-time
window scan for the needle. fp-ascii-fast (9adc87ea) restored
upper/replace/find but explicitly left split out ("issue #132 mis-cite; this
leaf's pins don't cover split"). Post-merge bench (570c5028): str.split
0.079x/0.080x vs pre-regression 0.451/0.471x.

BEFORE measurement (this leaf, 1 MiB pure-ASCII, `ab_split.py` best-of-5,
release binary @ 570c5028 fresh build, `env -u APX_TIER -u APX_TIER_STATS`):

```
cpython: split 0.00064492s   rsplit(None,100) 2.542e-05s
before:  split 0.00796792s   rsplit(None,100) 0.00371071s
ratio:   split 0.081x        rsplit 0.007x
```

## What changed

`("pystr","split") | ("pystr","rsplit")` arm in `builtins_modules.rs`:

- **ASCII fast lane** (fp-ascii-fast guard idiom): `x.is_ascii()` (O(1)
  repr-arm check — an `StrRepr::Ascii` payload is pure ASCII by
  construction) AND the separator is absent/None or an ASCII str. Runs the
  same whitespace/separator state machines over `&str` byte slices — ASCII
  bytes ARE code points, so `ws_byte(b) = (0x09..=0x0D).contains(b) ||
  b == 0x20` is exactly the generic arm's `char::from_u32(c).
  is_whitespace()` restricted to c < 128 (no ASCII char outside that set is
  White_Space), and byte equality == code-point equality. Pieces are minted
  with ONE `PyString::new(&s[a..b])` copy each (zero intermediate
  `Vec<u32>`, zero re-encode). Separator mode hops match-to-match with
  `find_at`/`memchr::memmem::rfind` (fp-ascii-fast's memchr idiom) instead
  of the byte-at-a-time window compare — same offsets.
- **fp-split-fuse single-materialization** applied to the generic lane
  (shape-match confirmed: the old code built `Vec<Vec<u32>>` then mapped
  each through `from_code_points`; pieces now push directly as
  `Value::Str(PyString::from_code_points(...))` into the final
  `Vec<Value>` — one pass, the Vec<String>-vs-Value double hop gone; the
  61bb3cc change itself had green gates but no measured win, so the win
  here comes from the ASCII guard, as instructed).
- **Non-ASCII / surrogate / non-ASCII-separator payloads keep the B2/F1
  code-point walk verbatim** (logic unchanged; only materialization fused),
  so `'a\ud800b'.split('a')`, astral separators, and latin-1 payloads stay
  byte-exact. The non-ASCII-sep-vs-ASCII-receiver combination falls through
  to the generic lane deliberately (sep can never match; keeps the
  empty-sep ValueError + shape identical for free).
- `maxsplit` parsing moved before the guard — the `int` conversion error
  surface is unchanged (identical `as_int_i64` call, same position in the
  argument order).

## Differential pins (new suite, both arms, both tiers)

`crates/ap-run/tests/split_ascii_fastpath_differential.rs` — 9 tests, each
run byte-exact vs CPython 3.14.7 in tree0 AND `APX_TIER=bytecode`:
ascii_split_whitespace_arm, ascii_rsplit_whitespace_arm,
ascii_split_separator_arm, ascii_rsplit_separator_arm,
nonascii_latin1_split_arm, astral_split_arm,
lone_surrogate_split_arm (`'a\ud800b'.split('a')` etc., compared via
`unicode_escape`/`utf-16 surrogatepass` hex so the payload BYTES are the
pin), empty_separator_valueerror_both_arms (`ValueError 'empty separator'`
text on ASCII + surrogate receivers, split + rsplit),
cross_lane_and_roundtrip (fast-lane pieces typed `str`, hash-equal, fed
back through join/split; non-ASCII-sep fallthrough; 2000-piece loops).

KNOWN PRE-EXISTING divergences NOT pinned (verified byte-identical on the
untouched 570c5028 base — recorded, not weakened):
1. CPython treats U+001C–U+001F as split whitespace; the engine's
   code-point walk (`char::is_whitespace`) does not. The ASCII lane
   replicates the GENERIC arm's set exactly, so the lanes cannot diverge
   from EACH OTHER (the property this leaf owns).
2. CPython raises `TypeError: must be str or None, not int` for a
   wrong-type separator; the engine's `_ => None` sep arm treats it as
   whitespace mode (also pre-existing; same on before/after binaries).

## Gates (env `env -u APX_TIER -u APX_TIER_STATS`; absolute CARGO_TARGET_DIR)

Fresh build into
`/Users/caimlas/.git/worktrees/leaf-fp-split-ascii/target-fp-split-ascii`:
release `antipythony` + `ap-conform`, PLUS debug `ap-run-probe` +
`ap-run-eval` (the differential suites resolve `$CARGO_TARGET_DIR/debug/…`
— missing debug bins caused false REDs twice this campaign; both debug
bins rebuilt after the final code edit, mtimes verified newer than
`builtins_modules.rs`). BEFORE binary preserved at
`target-fp-split-ascii/release/antipythony-before`.

| gate | result |
|---|---|
| `cargo test -p ap-run --release --test split_ascii_fastpath_differential` | **9 passed / 0 failed** |
| fdf6b75f surrogate pins `--test bughunt_surrogate_repr` | **29 passed / 0 failed** |
| sibling regression guard `--test ascii_str_fastpath_differential` | **9 passed / 0 failed** |
| pre-existing `--test split_fuse_differential` | **3 passed / 0 failed** |
| `fix_bytecode.py --other target-fp-split-ascii/release/antipythony` | **13 cases / 0 mismatches** |
| `ap-conform values --tier 0` / `--tier bytecode` | **53/53 / 53/53** |
| `ap-conform stdlib --tier 0` | **49 passed / 4 failed** — fail-set byte-identical to the BEFORE binary's run (s016_collections_abc_isinstance, s031_numbers_abc, tb001_traceback_frame_shapes, tb003_struct_os_error_wording; unchanged per NEXT-LINEAGE-VERIFY) |
| `cargo test -p ap-run --release --no-fail-fast` (full) | **347 passed / 0 failed / 1 ignored across 31 suites** (baseline 338/0/1 across 30 + this leaf's 9-test suite; log `target-fp-split-ascii/full-lane.log`) |

## Focused p06_str A/B (str.split row)

Commands (identical legs, best-of-3 outer, probe-internal best-of-5):

```
cd /Users/caimlas/.git/worktrees/leaf-fp-split-ascii
for leg in python3.14 antipythony-before antipythony: \
  env -u APX_TIER -u APX_TIER_STATS $leg \
    tests/bench/primitive/probes/p06_str.py   # take min best_s per row
```

| row | BEFORE /cp | AFTER /cp | target |
|---|---|---|---|
| str.split @49,152 | 0.078x | **0.721x** | ≥0.45x **MET** |
| str.split @1,048,576 | 0.077x | **0.859x** | ≥0.45x **MET** |
| rsplit(None, 100) @1M (scratch probe) | 0.007x | **0.215x** | — |

Raw best-of-3 (probe-internal best-of-5): cpython 30.63us/615.21us;
before 391.04us/7993.25us; after 42.46us/716.17us. The bench row
`_TEXT.split()` (pure-ASCII latin-1 printable text, whitespace-dense)
recovers past the 0.451/0.471x pre-regression baseline. rsplit-with-maxsplit
is the remainder-copy case (one big PyString copy dominates the tail loop —
its residual is `left == 0` remainder allocation, inherent to the CPython
"keep remainder" rule at 100 pieces, not the code-point walk).
