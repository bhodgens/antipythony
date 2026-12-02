# NEXT — fp-ascii-fast leaf (03-rollout) — issue #136

Branch `fp-ascii-fast`, worktree
`/Users/caimlas/.git/worktrees/leaf-fp-ascii-fast`, base `8dc0906c`
(main-lineage-reconcile tip). Owned files only:
`crates/ap-run/src/methods.rs` (fdf6b75f's Str arms),
`crates/ap-run/src/builtins_modules.rs` (the pystr hot sites fdf6b75f
rewrote), `crates/ap-run/tests/ascii_str_fastpath_differential.rs` (new),
and this note. No gcmod.rs / build.rs / bench JSON / charts /
unsafe-baseline / HANDOFF edits.

## The regression (issue #136)

fdf6b75f ("route every surrogate consumer to CPython-exact byte handling")
made every str case/search/replace call materialize a `Vec<u32>` of code
points (plus a per-char `Vec<u32>` collect inside flat_map) even for pure
ASCII payloads: `upper` 4.12x -> 0.017x, `replace` 1.79x -> 0.033x,
`find` 4.45x -> 0.22x (2026-11-28 pre-regression bench vs the
post-lineage bench). The B2/F1 walk exists ONLY to serve lone surrogates
(a `char` cannot hold U+D800..U+DFFF) and astral pairs; ASCII inputs never
need it.

## What changed

Pure-ASCII guard = "payload bytes all < 0x80". `PyString::is_ascii()` is
the O(1) repr-arm check (an `StrRepr::Ascii` payload is pure ASCII by
construction — the same guard idiom the D3 index/slice fast paths use);
every non-ASCII input (latin-1, astral, WTF-8 surrogate) falls to the
UNCHANGED B2/F1 code-point walk, so exactness cases (ß -> SS expansion,
lone-surrogate self-mapping, astral 4-byte pass-through) are untouched.

- `methods.rs` `str_case_fast(s, upper)` — the `Value::Str` upper/lower
  arms: ASCII -> `to_ascii_uppercase`/`to_ascii_lowercase` direct into
  `PyString::new` (no Vec<u32> at all); else the fdf6b75f walk verbatim.
- `methods.rs` `find_first_bytes` (partition): memchr single-byte/
  `memmem::find` instead of the byte-at-a-time window scan (same offsets).
- `builtins_modules.rs` `find_bytes` (ALL pystr/pybytes find/rfind/
  index/rindex/count/partition callers): memchr `memchr`/`memrchr`/
  `memmem::find`/`memmem::rfind`; `None`/offset semantics identical, and
  WTF-8 self-synchronization means a byte match never starts
  mid-code-point, so surrogate payloads keep exact answers.
- `builtins_modules.rs` `replace_bytes`: non-empty needle now hops
  match-to-match via `find_at` (memchr) instead of testing every offset;
  empty-needle CPython boundary-insert rule preserved (ASCII byte pass,
  code-point walk for non-ASCII).
- `pystr` `replace` arm: all-ASCII receiver + ASCII non-empty old/new +
  no count limit -> the pre-#136 `str::replace` lane (std, memchr-backed
  internally); anything else stays on `replace_bytes`.
- `pystr` `find`/`rfind`/`index`/`rindex` + `count` + `partition`:
  ASCII payloads answer the byte offset directly (byte index == code-point
  index); the prefix `cp_len` walk stays for surrogate payloads.
- `pystr` `casefold`/`swapcase`/`title`/`capitalize`: ASCII byte-map arms
  (ASCII never case-expands and no ASCII char is uppercase-of-a-lowercase
  pair beyond the 32-bit flip for letters; is_alphabetic for ASCII ==
  is_ascii_alphabetic, so title's word-boundary rule is byte-exact).

## Gates (env `env -u APX_TIER -u APX_TIER_STATS`; absolute CARGO_TARGET_DIR)

Fresh build (mtime verified newer than every source):
`CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR=/Users/caimlas/.git/worktrees/leaf-fp-ascii-fast/target-fp-ascii cargo build --release -p ap-cli -p ap-conform -p ap-run --bins`
-> `target-fp-ascii/release/antipythony` mtime 2026-12-01 18:38:35,
49,384,512 B (BEFORE baseline binary preserved at
`target-fp-ascii/release/antipythony-before` @ 18:19:23, 49,366,592 B).

| gate | result |
|---|---|
| `cargo test -p ap-run --release --test ascii_str_fastpath_differential` | **9 passed / 0 failed** (1462s — the suite serialized behind a sibling workspace lane on the global interpreter lock) |
| fdf6b75f surrogate pins `cargo test -p ap-run --release --test bughunt_surrogate_repr` | **29 passed / 0 failed** (needs `$CARGO_TARGET_DIR/debug/ap-run-probe` built — the suite spawns that path; first attempt failed 0/29 with `spawn fenced cmd: No such file or directory`, green after `cargo build -p ap-run --bin ap-run-probe`) |
| V048-surrogate-strings corpus (`ap-conform run --corpus .../V048-surrogate-strings.py`) | **1/1 PASS** |
| `fix_bytecode.py --other target-fp-ascii/release/antipythony` | **13 cases / 0 mismatches** |
| `ap-conform values --tier 0` / `--tier bytecode` | **53/53 / 53/53** |
| `cargo test -p ap-run --release --no-fail-fast` (full) | **338 passed / 0 failed / 1 ignored** (30 suites, RC 0). NOTE: the first full run failed 44 tests purely on missing debug bins (`spawn fenced cmd: No such file`, `ap-run-eval binary missing` — the suites resolve `$CARGO_TARGET_DIR/debug/...`); after `cargo build -p ap-cli --bins -p ap-run --bin ap-run-probe` (debug) into the same target dir, the whole lane is green including `tier_seam_differential` 3/3 and `re_fuzz`. |

## Focused p06_str A/B (before → after)

Commands (identical legs, best-of-3 outer runs, probe-internal best-of-5):

```
cd /Users/caimlas/.git/worktrees/leaf-fp-ascii-fast
env -u APX_TIER -u APX_TIER_STATS python3.14 target-fp-ascii/ab_p06.py 3 \
  cpython=python3.14 \
  before=target-fp-ascii/release/antipythony-before \
  after=target-fp-ascii/release/antipythony
```

(`ab_p06.py` runs `tests/bench/primitive/probes/p06_str.py` per leg and
takes the min best_s per row.)

| row | BEFORE /cp | AFTER /cp | after-vs-before |
|---|---|---|---|
| str.upper @49,152 | 0.016x | **4.81x** | ~302x |
| str.upper @1,048,576 | 0.017x | **9.50x** | ~571x |
| str.replace @49,152 | 0.033x | **1.51x** | ~45x |
| str.replace @1,048,576 | 0.032x | **4.23x** | ~115x |
| str.find @49,152 | 0.229x | **5.50x** | ~24x |
| str.find @1,048,576 | 0.234x | **7.91x** | ~34x |
| str.join @49,152 / 1M | 0.51 / 0.61x | 0.48 / 0.58x | unchanged (not owned) |
| str.split @49,152 / 1M | 0.079 / 0.079x | 0.076 / 0.076x | unchanged (issue #132 owns split) |

Target upper >= 2x: **MET** (4.8x/9.5x vs CPython; pre-regression was
4.12x). replace/find restored past their pre-regression 1.79x/4.45x.

## Honest gaps

1. `str.split` rows unchanged — split's regression is the code-point
   collect in the pystr split arm; a sibling leaf owns it (issue #132
   shape). This leaf's pins cover find/replace/upper/lower/casefold/
   swapcase/title/capitalize/count/partition only.
2. PRE-EXISTING non-ASCII conformance gaps found while pinning (present
   on the untouched 8dc0906c base; before/after binaries byte-identical
   on them; deliberately NOT pinned, not weakened — recorded for follow-up):
   - `"ﬀ".casefold()` -> ours keeps "ﬀ", CPython folds to "ff"
     (casefold's multi-char ligature table is absent).
   - `"ßAB".capitalize()` -> ours "SSab", CPython "Ssab" (capitalize must
     use the SIMPLE case map, not full).
   - `"ǅ".title()` -> ours "Ǆ", CPython "ǅ" (title needs the TITLE-case
     map).
3. A/B ran under sibling cargo load (loadavg 7-9); absolute times shift
   with host noise but both legs alternated through the same host window
   and the before-baseline reproduced issue #136's exact rows (0.016/
   0.032/0.22x), so the ratios are sound.
4. Lane contention: a sibling `leaf-t5-poison` workspace lane held the
   global interpreter lock for much of this session (cross-process
   single-tenancy by design); every suite above eventually acquired the
   lock and ran green on this branch's binaries.
