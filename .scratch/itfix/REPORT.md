# itfix REPORT — gh #658 (7 itertools REDs) + gh #659 (3 functools REDs)

Branch: `fix/658-659-itertools-functools` (worktree `/Volumes/tmp/apwt/itfix`, base origin/main @ 3020e8489)
Binary: `/Volumes/tmp/aptarget/itfix/release/antipythony` (sha256 9b7c416b069ac7cb…, rebuilt after final fmt)
Oracle: `/opt/homebrew/bin/python3.14` — Python 3.14.7 (named by absolute path; version printed at each probe head)
Probes: `.scratch/probe-itertools.py`, `.scratch/probe-functools.py` (APX path retargeted to the fresh binary; byte-exact stdout+stderr+rc via fence-run.sh, APX_CE_* scrubbed)
Date: 2026-12-29 (MST)

## Verdict

| Probe | Before | After |
|-------|--------|-------|
| itertools | 17/24 GREEN (7 RED) | **23/24 GREEN (1 RED)** |
| functools | 21/24 GREEN (3 RED) | **24/24 GREEN (0 RED)** |

## itertools fixes (6 of 7 REDs flipped)

| RED | Fix site | Mechanism | Flip |
|-----|----------|-----------|------|
| it05 islice negative stop | `builtins_modules.rs` islice arm | range-validate EVERY index (start AND stop) against `0 <= x <= sys.maxsize` with the oracle's dialect split: negative/oversized START → `Indices for islice() must be None or an integer: 0 <= x <= sys.maxsize.`, negative/oversized STOP → `Stop argument for …`. The old arm mapped negative stop to usize::MAX (unbounded). Byte-exact vs oracle (incl. `islice(range(3), -2, 2)` start-dialect and `10**20` overflow-dialect rows probed live). | GREEN |
| it06 count(float start, step) | `NativeIterState::CountF { cur: f64, step: f64 }` new variant + count ctor float-promotion | a float start OR step promotes the whole sequence to f64 arithmetic (oracle: `count(2.5,0.5)`→2.5, 3.0…; mixed int/float promote; `count(10,0.5)` yields 10 then 10.5). Int-only calls keep the exact Int variant (bit-identical). tee-over-count gained the CountF twin arm. Probed: repr formatting, negative float steps, no `.step` attr. | GREEN |
| it13 groupby key= | groupby ctor | `key=` kwarg read (`kw(kwargs,"key")`) with positional fallback — the old arm read only positional slot 1. | GREEN |
| it15 accumulate initial= | `NativeIterState::Accumulate` + `started: bool` field; ctor reads `initial=` and `func=` kwargs | initial seeds the accumulator and is yielded FIRST (oracle `[10,11,13,16]`; `initial+func` composes `[10,10,20,60]`); `func=` kwarg accepted alongside the positional binop. | GREEN |
| it18 filterfalse(None, …) | `NativeIterState::FilterFalse::next` | pred=None means `bool()` (emit when NOT truthy) — the old arm inverted it into an always-true sentinel and emitted nothing. Oracle: `filterfalse(None,[0,1,0,2])`→`[0,0]`. | GREEN |
| it22 batched strict= | `NativeIterState::Batched` + `strict: bool`/`strict_err: bool` fields; new `PyIterator::pending_err` parked-raise cell | strict=True latches the raise condition at the incomplete-tail pull; the parked `(class,message)` = `("ValueError","batched(): incomplete batch")` converts at the None boundary at every pull site (pull_iter_cached, pull_iter_inner, builtin_next, bytecode GetIter loop, `drain()`/collect_result) — the D1 dict_error contract with a message payload. Semantics byte-exact: same class/text/rc, lazy (consumption-time) raise, unconsumed iterators stay silent (oracle parity — an earlier construction-time variant raised eagerly and was reverted for that). | SEMANTICS GREEN / bytes still RED (see below) |
| it23 iter(c) is c | `builtins.rs` builtin_iter | an Iterator-kind object with a live gen_id returns ITSELF (CPython identity) instead of re-registering under a fresh id. `iter(c) is c` → True for count/repeat. | GREEN |

### it22 — REMAINING RED (named, precision cause)

The strict raise is now semantically exact (class/message/rc/lazy timing; isolation probes bp18/bp23/bp24 — assign/bare-expression shapes — are byte-exact vs oracle). The probe case still REDs on **stderr traceback rendering only**:

- **line attribution**: oracle says `line 3`; we say `line 2`. Isolation: the misattribution requires (a) `print(list(batched(...)))` print-wrapped drain at an earlier line, (b) the raising strict call ALSO print-wrapped, (c) a trailing `try` statement. Removing any ingredient (bp15/bp16/bp17/bp21/bp22/bp23/bp24) gives the correct line. With `APX_NO_MODULE_BC=1` the line becomes 3 → the defect is in the module-bytecode lowering's line attribution for the print-arg call when a Try statement follows (`lower_module_body` line table; the tree tier is correct).
- **caret span**: oracle underlines the inner `list(batched(...))` call (raise surfaces from list's drain); we underline the outer `print(...)` call. Pre-existing render granularity for raises surfacing from iterator drains (bp21 shows it even with the line correct; `print(next(count(2.5,0.5)))` construction-raise carets matched byte-exact pre-fix, so construction-raise spans are fine — this is drain-raise-specific).

Both are Class-X diagnostic-text gaps in the traceback renderer, not itertools semantics. No further itertools semantics work is needed for it22.

## functools fixes (3 of 3 REDs flipped)

| RED | Fix site | Mechanism | Flip |
|-----|----------|-----------|------|
| fu05 lru_cache unhashable TypeError text | `vendored_stdlib/functools.py` `_make_key` | hash every argument part EAGERLY (args order, then kwds values) — mirrors CPython's C `_make_key` eager-hash contract, so an unhashable arg raises the bare `unhashable type: 'list'` naming the first offending element, instead of the deferred dict-get's `cannot use 'tuple' as a dict key` phrasing. Probed: list/dict/set/kwargs/maxsize=2/cache variants — all bare-form. | GREEN |
| fu13 mappingproxy `.keys()` view surface | `interp.rs` attr_get dict-view arm + `__dict_view_*__` BuiltinFn call arm | the dict_keys/values/items Opaque views gain the real method surface: `__len__`/`__iter__`/`__contains__`/`isdisjoint`/`__getitem__`/`__reversed__`/`mapping` computed from the LIVE `<dict>` back-pointer (bound-marker mint; the interned view types already carried the protocol dicts). `registry.keys().__len__()` now answers. | GREEN |
| fu23 registry missing registered types | `vendored_stdlib/types.py` mappingproxy shim | CPython's MappingProxyType is a LIVE view — the shim now holds the wrapped mapping by identity instead of `dict(mapping)` copying it. The singledispatch `registry` closure mutates its dict after `MappingProxyType(registry)`; the old snapshot froze `{object: default}` forever. `sorted(str(k) for k in f.registry)` now lists object + str (dispatch was already live through the closure). Enum `__members__`/Signature params pass the same dict identity — liveness is the CPython contract, existing GREEN rows unaffected. | GREEN |

## Files changed

- `crates/ap-run/src/builtins_modules.rs` — islice validation, CountF, accumulate initial/func+started, groupby key=, FilterFalse bool(), Batched strict/strict_err, tee CountF
- `crates/ap-run/src/iter.rs` — `PyIterator::pending_err` cell + `take_pending_err()`, the Batched strict_err mirror in `next()`, drain() pending-err conversion
- `crates/ap-run/src/interp.rs` — pull-site pending-err conversions (pull_iter_cached, pull_iter_inner); dict-view attr arm + `__dict_view_*__` call arm (fu13)
- `crates/ap-run/src/builtins.rs` — builtin_iter identity (it23); builtin_next pending-err convert/re-park
- `crates/ap-run/src/bytecode_interp.rs` — bytecode GetIter pending-err convert
- `vendored_stdlib/functools.py` — _make_key eager hash (fu05)
- `vendored_stdlib/types.py` — mappingproxy live mapping (fu23)
- `vendored_stdlib/DEVIATIONS.toml` — re-declared deviated sha256 rows for both edited vendored files + note updates (`cargo run -p xtask -- stdlib-provenance --check` → OK: 605 files, 165 deviated declared)

## Gates

- fmt: `cargo fmt --all --check` clean (fmt applied, then binary REBUILT — probes re-run on the rebuilt binary)
- stdlib-provenance: `cargo run -p xtask -- stdlib-provenance --check` → OK (605 files, 165 deviated declared)
- Serialized suites (one cargo test at a time, APX_CE_* scrubbed, release, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/itfix):
  - `gh650_enum_differential` — 15 passed; 0 failed
  - `t5_npband_differential` — 10 passed; 0 failed (first run showed 1 transient failure; serialized re-run ×2 all green — shared-flock cross-suite flake per the AGENTS playbook, failing test moved between runs)
  - `t5_strdtype_differential` — 11 passed; 0 failed
- Both probes re-run to final on the fmt-rebuilt binary: itertools 23/24, functools 24/24.

## Honest caveats

- itertools lands at 23/24, not 24/24: it22's strict semantics are exact but its uncaught-raise traceback (line + caret span) diverges in the probe's print-wrapped shape. Cause class named above (module-bc line attribution + drain-raise caret span) — renderer-side, pre-existing, outside itertools.
- The parked-raise (`pending_err`) machinery is exercised only by batched strict today; the conversion is wired at every pull site, so future parked raisers inherit it.
- The earlier construction-time strict variant was A/B'd and REVERTED (raised on unconsumed iterators where oracle is silent — bp16); the landed lazy form is the oracle-faithful one.
