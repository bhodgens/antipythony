# stdlib-itertools findings — differential probe vs oracle (Python 3.14.7)

- Probe: `.scratch/probe-itertools.py` (24 cases; byte-exact stdout+stderr+rc via fence-run.sh)
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7); Product: `target-r20/release/antipythony`
- Env discipline: APX_CE_* scrubbed before every fenced run.
- Date: 2026-12-29 (MST) · repo main @ a36209c60 · read-only lane, no code changes

## Verdict table

| # | Case | Verdict | Divergence |
|---|------|---------|-----------|
| it01 | chain (lists/str/empty) | GREEN | — |
| it02 | chain.from_iterable | GREEN | — |
| it03 | islice basic (stop/start/step) | GREEN | — |
| it04 | islice over count/cycle (infinite) | GREEN | — |
| it05 | islice negative stop | RED | missing ValueError |
| it06 | count(float start, float step) | RED | float args rejected |
| it07 | cycle | GREEN | — |
| it08 | repeat (+aliased mutable) | GREEN | — |
| it09 | combinations | GREEN | — |
| it10 | permutations | GREEN | — |
| it11 | product (incl. repeat=) | GREEN | — |
| it12 | groupby (no key) | GREEN | — |
| it13 | groupby(key=…) | RED | key kwarg dropped |
| it14 | tee | GREEN | — |
| it15 | accumulate(initial=…) | RED | initial kwarg dropped |
| it16 | zip_longest | GREEN | — |
| it17 | starmap | GREEN | — |
| it18 | filterfalse(None, …) | RED | None pred mis-handled |
| it19 | compress | GREEN | — |
| it20 | pairwise | GREEN | — |
| it21 | batched (+ n<1 ValueError) | GREEN | — |
| it22 | batched(strict=True) | RED | strict kwarg dropped |
| it23 | iterator protocol (iter identity) | RED | iter(c) is c → False |
| it24 | module surface (17 names) | GREEN | — |

**TOTAL: 24 cases · GREEN 17 · RED 7**

## RED detail + named causes

### it05_islice_edge — negative stop silently accepted
- oracle: `ValueError: Stop argument for islice() must be None or an integer: 0 <= x <= sys.maxsize.`
- apx: no error; `islice(range(3), -1)` behaves as unbounded.
- Cause: `crates/ap-run/src/builtins_modules.rs:6539` (islice arm, `stop.map(|st| if st < 0 …)` maps negative stop to `usize::MAX`/None instead of raising). Missing arm: negative-stop range validation (`0 <= stop <= sys.maxsize`). Note the step arm DOES validate (`Step for islice() must be a positive integer…` at :6521) — the stop arm lacks its counterpart.

### it06_count — float start/step rejected
- oracle: `count(2.5, 0.5)` yields `2.5`; apx raises `TypeError: 'float' object cannot be interpreted as an integer` (rc 1).
- Cause: `crates/ap-run/src/builtins_modules.rs:6330-6334` (count arm) — `as_int_big` / `as_int_i64` coerced-or-reject float args. CPython count accepts arbitrary numbers (int or float start/step). Missing arm: float start/step (NativeIterState::Count stores Int/i64 only).

### it13_groupby_key — `key=` keyword dropped
- oracle: `[(1, 2), (2, 1), (3, 1)]` / `[1, 0, 1]`; apx: `[((1, 10), 1), …]` / `[1, 2, 3]` — raw elements grouped, key never applied.
- Cause: `crates/ap-run/src/builtins_modules.rs:6617` (groupby arm) — `let keyf = match args.get(1)` reads only the POSITIONAL key; kwargs are not consulted (`kwargs.iter().find(|(k,_)| k == "key")` arm missing). The groupby next() machinery (builtins_modules.rs:664, :864) is fine once the key resolves.

### it15_accumulate — `initial=` keyword dropped
- oracle: `accumulate([1,2,3], initial=10)` → `[10, 11, 13, 16]`; apx: `[1, 3, 6]` (initial ignored, positionally fine otherwise).
- Cause: `crates/ap-run/src/builtins_modules.rs:6357-6365` (accumulate arm) — reads only positional binop `args.get(1)`; no `initial` kwarg arm; `NativeIterState::Accumulate` (builtins_modules.rs:~630) has no initial field.

### it18_filterfalse — `filterfalse(None, …)` emits nothing
- oracle: `filterfalse(None, [0,1,0,2])` → `[0, 0]` (None pred = bool()); apx: `[]`.
- Cause: `crates/ap-run/src/builtins_modules.rs:784` (FilterFalse next() arm) — `None => true` makes pred=None always-select → never emits. CPython treats None as `bool` (emit when `not truthy(x)`). The sibling Filter arm at :791 has the correct `None => truthy(&x)` shape; FilterFalse inverted it into an always-true sentinel instead.

### it22_batched_strict — `strict=True` dropped
- oracle: `ValueError: batched(): incomplete batch` (rc 1); apx yields the ragged `(3,)` tail silently (rc 0).
- Cause: `crates/ap-run/src/builtins_modules.rs:6445-6456` (batched arm) — no strict kwarg read; `NativeIterState::Batched` (builtins_modules.rs:~640) has no strict field. Note CPython's strict message is exactly `batched(): incomplete batch`.

### it23_iterator_protocol — `iter(c) is c` False for count
- oracle: `True`; apx: `False` (the StopIteration.value part is byte-exact GREEN).
- Cause: `crates/ap-run/src/iter.rs:491` (ObjKind::Iterator arm of `iter()`) — the gen_id reconstruction path comment promises `iter(it) is it` identity, but count objects created via `register_shared_iter` (builtins_modules.rs:6337) do not round-trip to the same object; suspected missing arm in the odd/even gen_id routing for count-registered iterators (iter.rs:~505). Lowest-confidence attribution of the ten; the failing observable is solid.

## Cause-file summary (gh #655 format)

| RED | file:line | missing/wrong arm |
|-----|-----------|-------------------|
| it05 | crates/ap-run/src/builtins_modules.rs:6539 | negative-stop ValueError arm |
| it06 | crates/ap-run/src/builtins_modules.rs:6330 | float start/step arm |
| it13 | crates/ap-run/src/builtins_modules.rs:6617 | `key=` kwarg arm |
| it15 | crates/ap-run/src/builtins_modules.rs:6357 | `initial=` kwarg arm + state field |
| it18 | crates/ap-run/src/builtins_modules.rs:784 | pred=None → bool() arm |
| it22 | crates/ap-run/src/builtins_modules.rs:6445 | `strict=` kwarg arm + state field |
| it23 | crates/ap-run/src/iter.rs:491 | count iterator identity arm |

Cross-module theme: six of seven REDs are the same class as gh #650/#655 — a
**kwargs arm missing** on a native itertools face (key/initial/strict) or a
**missing validation/type arm** (float count, negative islice stop, None
filterfalse pred). Only it23 is a different class (iterator identity).
