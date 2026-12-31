# Stdlib differential probe findings — `dataclasses` (28 byte-exact cases)

- Probe: `.scratch/probe-dataclasses.py` (pattern clone of `probe-enum.py`)
- Oracle: `/opt/homebrew/bin/python3.14` → **3.14.7**
- Product: `target-r20/release/antipythony` via `fence-run.sh`, `APX_CE_*` scrubbed per run
- Comparison: byte-exact stdout + stderr + rc per case
- **Verdict: 22 GREEN / 6 RED**, of which 1 RED is an artifact-only false positive (see below).

## Verdict table

| Case | Topic | Verdict | Note |
|---|---|---|---|
| c01_basic_repr | @dataclass + instantiate + repr | GREEN | |
| c02_default_values | plain defaults | GREEN | |
| c03_frozen_basic | frozen read | GREEN | |
| c04_frozen_mutation_error | frozen setattr → FrozenInstanceError | GREEN | |
| c05_default_factory_list | per-instance list factory | GREEN | |
| c06_default_factory_dict | per-instance dict factory | GREEN | |
| c07_post_init | __post_init__ aggregation | GREEN | |
| c08_initvar | InitVar + __post_init__(y) | GREEN | |
| c09_initvar_frozen | InitVar on frozen via object.__setattr__ | GREEN | |
| c10_eq_flag | eq=True vs eq=False identity | GREEN | |
| c11_order_flag | order=True rich cmps | GREEN | |
| c12_order_sort_key | order + init=False sort_index | GREEN | |
| c13_slots_basic | slots=True: __slots__, __dict__ | **RED** | cause R1 |
| c14_slots_attrerror | slots=True setattr rejection | **RED** | cause R1 |
| c15_kw_only | kw_only=True @dataclass param | GREEN | (initial draft wrongly imported a nonexistent module-level `kw_only` — oracle also ImportErrors; fixed to the real parameter) |
| c16_replace | replace() on frozen | GREEN | |
| c17_asdict_astuple | recursive asdict/astuple | GREEN | |
| c18_asdict_deepcopy | asdict deep-copies containers | GREEN | |
| c19_inheritance | field-merging + defaults | GREEN | |
| c20_inheritance_mro_repr | MRO + inherited repr | GREEN | |
| c21_field_metadata | field(metadata=...) | GREEN | |
| c22_repr_false | repr=False field | GREEN | |
| c23_fields_fn | fields(): f.type | **RED** | cause R4 |
| c24_make_dataclass | make_dataclass() | **RED** | cause R2 |
| c25_classvar | ClassVar exclusion from fields | GREEN | |
| c26_default_vs_factory | default vs default_factory | GREEN | |
| c27_nested_repr | nested dataclass repr | GREEN | |
| c28_eq_hash | frozen eq+hash set dedupe | **RED** | cause R3 |

## RED case detail (byte-level)

### R1 — c13_slots_basic / c14_slots_attrerror (slots=True rebuild is inert)

Minimal repro (both REDs reduce to one root):

```python
P = type('P', (), {'__slots__': ('x',)})
print(P.__slots__, hasattr(P(), '__dict__'))
```

- oracle: `('x',) False`
- apx:    `() True` — i.e. the class has NO `__slots__` member and its
  instances still carry a `__dict__`; attribute writes are never rejected
  (c14: `p.zz = 1` silently succeeds, oracle raises
  `AttributeError: 'P' object has no attribute 'zz' and no __dict__ for setting new attributes`).

Cause: `crates/ap-run/src/builtins.rs:12491` — inside `builtin_type_new`
(3-arg `type()` path, starts at `crates/ap-run/src/builtins.rs:12297`) the
`TypeFlags` is hardcoded:

```rust
let flags = ap_obj::classes::TypeFlags {
    slots: None,   // builtins.rs:12491 — ns["__slots__"] is never consulted
    ...
};
```

The class-STATEMENT route (`classes.rs` `make_class` step 5, ~`classes.rs:1817`)
does parse `ns["__slots__"]` and mint member descriptors
(`classes.rs:2300-2313`), which is why plain `class C: __slots__ = ('x',)`
is byte-exact — the missing arm is exclusively the FUNCTIONAL type()
namespace slots parse. This is the exact seam `dataclasses._add_slots`
(`vendored_stdlib/dataclasses.py:1363`) rebuilds through: `type(cls)(name,
bases, cls_dict)` with `cls_dict["__slots__"] = _create_slots(...)`.

Missing arm: in `builtin_type_new`, after `ns` is extracted, mirror
`classes.rs:1817-1913` — parse `ns["__slots__"]` into `TypeFlags.slots` and
let `TypeObject::create` mint the member descriptors it already does at
`classes.rs:2300`.

Secondary (masked but real, also on this path): dynamic classes carry no
`__doc__` — `repr(P.__doc__)` raises `AttributeError` in apx where CPython
yields `None`. `builtin_type_new` never mints `__doc__ = None` into the
class dict; the class-statement route seeds it (`classes.rs:1609-1625`).

### R2 — c24_make_dataclass (AttributeError: type object 'P' has no attribute '__doc__')

```python
from dataclasses import make_dataclass
P = make_dataclass('P', [('x', int)])
```

- oracle: rc 0, prints `P(x=1)`
- apx: rc 1:
  ```
  File "vendored_stdlib/dataclasses.py", line 1242, in _process_class
      if not getattr(cls, '__doc__'):
  AttributeError: type object 'P' has no attribute '__doc__'
  ```

Cause: same R2 family — `make_dataclass` builds the class through
`type(cls_name, bases, ns)` (functional `type()`), and the class dict has
no `__doc__`. The vendored `dataclasses._process_class` then does
`getattr(cls, '__doc__')` without a default
(`vendored_stdlib/dataclasses.py:1242`) — CPython class objects ALWAYS
answer `__doc__` (None when absent). Fix site: mint `__doc__ = None` in
`builtin_type_new`'s class dict (`crates/ap-run/src/builtins.rs`, same seam
as R1's slots arm, ~12490). (The R1 slots fix alone does NOT clear this
case; the `__doc__` mint does.)

### R3 — c28_eq_hash (frozen eq dataclass set/dict keying: identity, not __hash__)

Minimal repro:

```python
from dataclasses import dataclass
@dataclass(frozen=True)
class F:
    x: int
a, b = F(1), F(1)
print(hash(a) == hash(b))   # True in both — the __hash__ FUNCTION is fine
print(len({a, b}))          # oracle: 1 ; apx: 2
d = {a: 'one'}; d[b] = 'two'
print(d)                    # oracle: {F(x=1): 'two'} ; apx: both entries kept
```

Cause: the container layer bypasses the user's `__hash__`. The user
`__hash__` dispatch (called for bare `hash(obj)`) returns equal hashes, but
dict/set KEY hashing goes through `PyDict::hash_key` → `hash_of`
(`crates/ap-obj/src/dict.rs:1511`, `dict.rs:872`) → `py_hash`
(`crates/ap-obj/src/hash.rs:61`), whose `Value::Obj`/`UserInstance` arm
handles only `_value_`/`__ap_int__`/`__ap_str__`/`__ap_bytes__` payloads
and then falls through to the IDENTITY hash:

```rust
// crates/ap-obj/src/hash.rs:317
let h = crate::value::addr_of(o) as i64;
```

Missing arm: `py_hash`'s UserInstance section never looks up the class's
`__hash__` (nor does the eq layer consult `__eq__` for non-identity keys on
hash collision). The set/dict insert layer probes with the identity hash +
identity-or-values_eq equality, so two equal-but-distinct frozen instances
never collide. Fix sites: (a) `crates/ap-obj/src/hash.rs` UserInstance arm —
if the class MRO defines `__hash__` (dataclasses pins `__hash__` via
`object.__setattr__` in `_hash_fn`/`_process_class`), call it (or hash the
`__ap_user_hash__` lane the frozen class already computes); (b) the dict/set
probe terminals must pair that hash with the class's `__eq__` so
`F(1) == F(1)` dedupes.

### R4 — c23_fields_fn (field.type is the raw string, not the evaluated class)

Minimal repro:

```python
from dataclasses import dataclass, fields
@dataclass
class P:
    x: int
print(fields(P)[0].type)
```

- oracle: `<class 'int'>`
- apx: `int` (the raw string annotation)

Cause: the annotation EVALUATION arm of the class-type resolver. CPython
3.14 dataclasses stores the ANNOTATED value via
`annotationlib.Format.VALUE`/`FORWARDREF` semantics — `f.type` on a plain
`x: int` is the class object `<class 'int'>`, only forward references stay
strings. The vendored copy sets `f.type = ann` from whatever the class
dict's `__annotations__` carries
(`vendored_stdlib/dataclasses.py:1437`), and the runtime's class
`__annotations__` face serves RAW STRING rows — see the resolver arm at
`crates/ap-run/src/classes.rs:6673` (`"__annotations__" =>`): the merged
annotate walk returns string annotations for non-forward types instead of
evaluated class objects. Missing arm: evaluate simple single-name
annotations (int/str/float/class objects in scope) to their VALUE form in
the `__annotations__` face (or in `exec_class_def`'s annotation capture),
so `f.type` lands as the class object byte-exactly.

## Notes for the fixer

1. R1+R2 share one seam (`builtin_type_new`, `crates/ap-run/src/builtins.rs:12297-12500`):
   parse `ns["__slots__"]` into `TypeFlags.slots` AND mint `__doc__ = None`.
   Clearing that seam should flip c13, c14, c24 in one commit.
2. R3 is a container-layer fix (hash.rs identity fallthrough at :317 + the
   eq pairing in dict/set probe terminals) — highest blast radius; the enum
   probe never exercised user-`__hash__` classes as dict keys.
3. R4 is the `__annotations__` VALUE-format arm at
   `crates/ap-run/src/classes.rs:6673` — lowest risk, narrowest diff.
4. c15 lesson recorded: `dataclasses` exposes `kw_only` ONLY as a
   `@dataclass`/`field()` parameter, never as a module-level symbol — the
   initial draft's ImportError RED on BOTH interpreters was a probe bug,
   not a product bug (honesty rule: fixed the probe, not the runtime).
