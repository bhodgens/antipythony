# T617 — tuple-subclass instance unpack yields empty sequence

Status: **DONE** — commit `4d9bce20` on branch `fix/617-tuple-unpack`
(worktree /Volumes/tmp/apwt/t617, cut from origin/main `2120f9a3`).
Nothing landed on main. Oracle: `/opt/homebrew/bin/python3.14`
(**Python 3.14.7**), every differential run cites it; every interpreter
run went through `fence-run.sh`; release-only build at
`CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t617` (binary mtime 08:22 MST,
newer than the newest source edit 08:11 — verified before probing).

## Root cause

The issue headline (`class T(tuple): pass; T((1,2,3))` unpack) is
actually **green** on origin/main: the W110 synthesized-base ctor parks
`__ap_tuple__`. The real RED face is a **user `__new__` chain**:

```python
class T(tuple):
    def __new__(cls, a, b, c):
        return super().__new__(cls, (a, b, c))
```

`super().__new__` walks the MRO after the defining class and reaches the
SYNTHESIZED `tuple` base, which carries **no dict `__new__` entry** (only
`str`/`bytes` mint `__<name>__new__` markers at the super scan,
interp.rs:27149). The scan falls through to the `object` arm and mints
`__object_new__`, whose dispatch arm allocates a bare UserInstance and
parks **only str/bytes payloads** — the tuple argument is dropped. The
instance carries an EMPTY `__ap_tuple__`, so UNPACK_SEQUENCE (0 items →
`ValueError: expected 3, got 0`), iteration, `len` (0), subscript, and
repr (the `<T object at 0x...>` default form — gh **#615**'s face) all
answer from the empty backing.

A second face: comprehension-target unpack (`for x, y, z in ts`) went
through `assign_comp_target`, which accepted ONLY literal
`Value::Tuple`/`Value::List` and raised the untyped
`TypeError: cannot unpack non-iterable object` for everything else (the
rich text.py:811 genexpr wall).

## Fix (commit 4d9bce20)

1. **interp.rs super() scan** (both the metaclass-chain arm and the
   subject-MRO c003 arm): tuple/list twin of the str/bytes marker —
   `super().__new__` on a tuple/list-derived class now mints
   `__tuple__new__`/`__list__new__`; the existing dispatch arm
   (interp.rs:12529) builds the payload and parks `__ap_tuple__` /
   `__ap_list__` + `__ap_tuple_payload__` on a real subclass instance.
2. **interp.rs `assign_comp_target`**: comp-target unpack routes
   tuple/list-derived instances through their backing, drains other
   iterables via the iterator protocol, and raises CPython's TYPED
   message (`cannot unpack non-iterable int object`).
3. **interp.rs `default_instance_repr`** (**#615 FIXED**, same payload
   arm): container-derived instances repr through their backing builtin.
   Verified tp_repr semantics against 3.14.7: tuple/list/dict render the
   plain contents form (`(1, 2)` / `[1, 2]` / `{'a': 1}`); **set** is the
   exception and renders the subclass-name form (`S({1, 2})`).
4. **Sibling-base sweep** (W110 family): `set`/`frozenset`-derived
   instances parked NOTHING (`len(S([1,2]))` died `object of type 'S'
   has no len()`). Fix: ctor parks `__ap_set__`; new helpers
   `set_backing` / `is_set_derived_instance` /
   `container_derived_repr_items` / `container_derived_kind`
   (classes.rs); `py_len` / `contains` / `iterable_of` set-derived arms.
   **dict** and **bytearray** were already parked on origin/main and
   verified green (differential probes dict_sub.py / bytearray_sub.py
   byte-identical).

## RED-first differential pin

New suite `crates/ap-cli/tests/gh617_tuple_unpack_differential.rs`
(byte-exact vs 3.14.7 via the shared reference seam, fenced ap-run-eval):

| test | pre-fix (2120f9a3) | post-fix |
|---|---|---|
| gh617_tuple_subclass_user_new_unpack | **FAILED (RED)** | ok |
| gh617_sibling_base_payloads (set len) | **FAILED (RED)** | ok |
| gh617_tuple_subclass_plain_ctor_unpack | ok | ok |
| gh617_namedtuple_unpack | ok | ok |
| gh617_comp_target_unpack_message | ok | ok |

Final: `13 passed; 0 failed` (includes 8 pre-existing common/helper-bin
pins).

## Byte-identical repro evidence (vs 3.14.7)

- **/Volumes/tmp/t7rich/repro24.py** (the issue's exact extended repro):
  pre-fix `genexpr/listcomp FAIL TypeError cannot unpack non-iterable
  object` / `for FAIL ValueError expected 3, got 0`; post-fix stdout
  **byte-identical** to the oracle (`[(1, 2, 'a')]` ×2, `for: 1 2 a`,
  DONE, rc 0).
- 4-line issue repro `class T(tuple): pass; t = T((1,2,3)); a,b,c = t;
  print(a,b,c)` → `1 2 3\n` byte-identical on BOTH arms (pre- and
  post-fix; pinned green by gh617_tuple_subclass_plain_ctor_unpack).
- repr face: `repr(T((1,2)))` → `(1, 2)`, `repr(S([1,2]))` → `S({1, 2})`,
  `repr(D({'a':1}))` → `{'a': 1}`, `repr(L([1,2]))` → `[1, 2]` — all
  byte-identical to the oracle (repr_oracle.py).
- genx.py (loop_last/genexpr family): byte-identical, rc 0.
- Known residual (Class X, pre-existing, A-3 tolerated): traceback
  CARET lines (`^^^`) are missing for comprehension-clause errors on
  origin/main (verified with the unrelated `for x,y in 5` not-iterable
  probe — same missing-caret shape pre-fix). Message text itself now
  matches.

## Gates (release)

- **ap-run full** (`cargo test -p ap-run --release`): **615 passed /
  1 failed**, 37 suites. The one failure (`gh226 locale
  getpreferredencoding` utf-8 vs UTF-8) **reproduces on the pre-change
  main-tree binary** (`target-r20/release/antipythony`, built 07:42
  before any of my edits) → pre-existing, unrelated to #617. Two earlier
  full-run red waves (gh466 helper missing `debug/ap-run-eval`, gh223
  spawn-ENOENT missing `debug/ap-run-probe`) were broken test SETUP in
  the fresh target dir, fixed by building the debug helpers, and the
  re-run is the 615/1 above.
- **stdlib_modules_differential**: **60/60** (`ok. 60 passed; 0 failed`).
- fmt: `cargo fmt --all --check` clean; `cargo fmt -p ap-run -p ap-cli`
  applied before commit.

## Rich gate (T7, /Volumes/tmp/t7rich — READ-ONLY) re-runs

Previously-red cases re-run on the fixed release binary vs the recorded
reference bytes (`out/py/*.out`):

- **02_text_object_no_spans, 03_markup_basic, 04_markup_styles,
  05_table_basic, 06_table_justify, 09_rule, 12_pretty_nested, 13_tree,
  16_columns_align — 9 previously-RED cases now byte-identical GREEN**
  (task asked for 2-3). 01/07/08 were and stay green.
- Still red, UNCHANGED from origin (both arms): 10_syntax_pygments,
  14_progress_fixed_ticks, 15_traceback_fixed (different walls), and
  11_pretty_dataclass (red on both arms; post-fix rc 0 but output
  truncates mid-line — a separate pretty-repr face, pre-existing).

## Files

- `crates/ap-run/src/interp.rs` — super-scan tuple/list markers, comp
  unpack, repr face, set len/contains/iter arms
- `crates/ap-run/src/classes.rs` — `__ap_set__` ctor park + helpers
- `crates/ap-cli/tests/gh617_tuple_unpack_differential.rs` — new pin
- Branch: `fix/617-tuple-unpack` @ `4d9bce20` (parent `2120f9a3`)
