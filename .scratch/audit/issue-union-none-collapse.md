# [CONFIRMED] gh #467 make_union_pub single-arm collapse returns raw None before NoneType normalization

## Severity / blast radius
MED. Every `Union[None]` / `Union[None, None]` mint answers the literal
`None` value instead of the NoneType class face. Downstream consumers that
dispatch on `isinstance(arg, type)` over `__args__` (pydantic
`_type_check`/get_args walks) silently see a non-type member; repr faces
diverge from CPython. `Optional[int]` is unaffected (it rides the
two-arg path); the marker `__args__` normalization is correct — only the
collapse returns before it.

## Symptom bytes (live-probed 2026-12-18, tip debug binary
/Volumes/tmp/aptarget/sl-verify/debug/antipythony vs CPython 3.14.7 oracle)

```python
import typing
print('a:', repr(typing.Union[None]))          # oracle: <class 'NoneType'>   AP: None
print('c:', repr(typing.Union[None, None]))    # oracle: <class 'NoneType'>   AP: None
print('d:', typing.get_args(typing.Union[None]))  # oracle: ()  AP: ()  (collapsed, so agree)
print(typing.Union[None].__class__.__name__)   # oracle: type   AP: NoneType (it IS None)
```

Probe file: /tmp/auditx/q4.py, u1.py — same bytes on sl-470, sl-dictface,
sl-minigc, sl-typename, sl-t5efh debug binaries (every post-#467 lane tip).

## Seam
crates/ap-run/src/interp.rs — `make_union_pub`, the gh #467 block:

```rust
    if args.len() == 1 {
        return args.pop().unwrap();          // <-- raw Value::None escapes
    }
```

The `Value::None -> interned_type(i, "NoneType")` normalization happens
ONLY later, in the `arg_values` mapping (~interp.rs:7136) for the
multi-arm marker. CPython `_type_check(None)` converts None to NoneType
BEFORE the collapse decision, so `Union[None]` collapses to the NoneType
CLASS. `Union[int]`/`Union[str]` collapse correctly (classes round-trip);
None is the only arm whose raw Value form is not the type face.

## Provenance
Pre-fix base (ce85c1ef, /Volumes/tmp/aptarget/docsperf/release/antipythony)
was also wrong here (`Union[None] -> None`) but via the un-normalized
single-arm marker; #467 introduced the collapse arm that returns BEFORE
its own normalization stage, so the seam rewrite preserved the divergence
while adding a fresh wrong-shape exit (Value::None, not a marker at all —
`Union[None].__class__` is now NoneType's value-side `None.__class__`).

## Fix shape
Normalize each arm at entry (None -> interned_type("NoneType")) exactly as
the arg_values mapping does, then dedup/collapse on the normalized arms.
Keep the str->ForwardRef wrap before normalization (order matches
_type_convert then _type_check).

## Acceptance
1. `repr(typing.Union[None])`, `repr(typing.Union[None, None])` byte-exact
   `<class 'NoneType'>` vs live 3.14.7 in a union_fwdref-style differential.
2. `type(typing.Union[None]) is type` and `.mro()`-visible type face.
3. `isinstance(x, Union[None])` behavior unchanged vs oracle.
4. union_fwdref_differential 15/0 stays green; add the two None-collapse
   rows (RED-first on tip binary).
