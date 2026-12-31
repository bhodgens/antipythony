## W2 fixer lane RE-LANDED (resumed after the /Volumes/tmp sweep) — branch `perf-dict-w2`, commits `654f9d22` (FB2) + `d92b0850` (FI1)

Prior attempt's worktree was destroyed by the /Volumes/tmp cleaner before push;
this re-land rebuilt on current origin/main (92d7e7ec) at
`/Users/caimlas/git/wt-fixw2`, with the dead attempt's semantics recovered from
its salvaged diff. Both fixes + the corrected `items_tuple_identity` pin are
pushed; NO main merge.

### FB2 — insert_many bulk face (dict.rs / builtins.rs / builtins_modules.rs update / interp.rs run_comp)
`PyDict::insert_many_hashed`: ONE `lock_state_bounded`, ONE `entries.reserve(n)`,
ONE `bump_epoch` per fill; pre-hashed pairs (`hash_key` at element time keeps
unhashable-raise ordering), S-01-23 first-key kept, `probe_safe` abstention ends
the bulk segment and the remainder replays `set_hashed` verbatim (wall-2 /
#172 / #175 guard discipline untouched). Callers: dictcomp store loop (scalar-key
gate; non-scalar keys flush prefix + per-store verbatim), `dict()` copy/pairs
ctor, `update` self-copy + mapping foreach. Kill-switch `APX_DICT_BULK_FACE=0`
verified byte-equivalent (suite pin + probe A/B: OFF 80.7–84.0 ≈ baseline
83.3–87.2 ns/op build_dc).

P09 dict.build rows, committed harness `--only P09`, best-of-3 (fix vs baseline
binaries same-session; bench default = tree route):
- 48KiB row: 80.7 -> **73.2 ns/op** (best-of-3 ratio 0.234 -> 0.234; CPython ref ~17)
- 32k row: 80.3 -> **70.6 ns/op** (best ratio **0.213 -> 0.244**)
- standalone build_dc probe: **83 -> 72 ns/op**; store seam ~34-41 -> ~24-31 ns/store
- FB1 NOT in this lane (W1 owns comp opcodes) — build row remains comp_floor-bound,
  so this lift is FB2-only as specified; no combined-with-FB1 claims.

### FI1 — lazy keys/items cursor (builtins_modules native_iter + iter.rs DictItemsCursor + dict.rs next_pair + pull_iter_cached arms)
keys()/items() views no longer snapshot at call/iter time: keys takes the
DictCursor arm, items a new DictItemsCursor pulling `next_pair` (validation block
byte-identical to next_key/next_value). Mid-iteration mutation now raises the
CPython-exact sticky `RuntimeError: dictionary changed size during iteration` at
the next pull, re-arms fresh on next iter() — locked by the gh359_w2 pins.
Reused result tuple mirrors CPython slot-refcount recycling: cursor parks a
STRONG handle; `Arc::get_mut` succeeds (consumer dropped prev) -> mutate in
place, re-yield SAME object; consumer holds prev -> mint fresh. `list(d.items())`
all-distinct verified; no ref leak (exactly one parked handle per cursor).

CORRECTED pin (the dead attempt's first `items_tuple_identity` asserted
`dropped_prev_never_equals_current` — WRONG direction; that assertion produced
its `distinct_when_dropped: 3` failure): truth re-recorded live on CPython
3.14.7 — keep-prev distinct, **drop-prev SAME object (reused)**, list()/kept
all-distinct. Suite green across tree/bytecode/adaptive + kill-switch A/B.

items_loop / keys_view probes, own harness, best-of-3 fix-vs-base (6144 shape):
- keys_view: adaptive **76.9 -> 23.8 ns/op** (equals the iter floor at tier-1),
  bytecode **84.5 -> 43.7**, tree ~flat (dispatch floor, W1's lane)
- items_tuple (`for k,v in d.items()`): **237 -> 163-169 adaptive / 220-231 -> 157-171 tree**
- **<=60 target NOT met, bounded, not regressed.** Decomposition: cursor+2-clone
  pull is only ~16-43 ns of the row; the rest is the tree-walker floor on the
  list-of-tuples element shape (nop loop over `list(d.items())` = ~105 ns/op at
  adaptive — the boxed pull path) plus ~45 ns of `unpack_into`. Closing to <=60
  needs a `DictItemsCursor` raw arm in `jit_hook.rs` (gh #196's
  RawArm::DictValues precedent — values already rides it: 26 ns) — jit_hook is
  the W1/adaptive-anomaly lane, out of this lane's file scope per the brief.
  RECOMMEND follow-up: RawArm::Items next to RawArm::DictValues.

### Gates (all on the fix build; baseline build in its own target dir, same session)
- gh359_w2 views/bulk suite: 10/10 (all-tiers byte-diff + kill-switch A/B)
- dict differentials: dict_smi_terminal 11, dict_cursor 12, dict_build_region 11,
  dict_store_raw 9, rawpull_nondict 9, issue172 5, issue175b 7, probe_cache ok — ALL GREEN
- gh176 13, tier1_iter_i64 5, iter_i64_differential 9, tier_mode 3 — ALL GREEN
- t5_strdtype band: 11 passed
- stdlib_modules_differential: **60/60** (gh #353 pre-existing reds did not
  reproduce here; baseline build also 60/60 same session — nothing attributable to W2)
- values corpus: 53/53 fix build AND baseline build
- cargo test -p ap-obj --release: all suites green; cargo test -p ap-ce --test-threads=1 green
- diff vs origin/main contains ZERO `unsafe`
