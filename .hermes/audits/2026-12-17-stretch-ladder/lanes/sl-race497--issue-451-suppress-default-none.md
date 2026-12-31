# [CONFIRMED] gh #451 (F1) seam 4: __suppress_context__ default answers None, CPython is False — touched arm still wrong

## Severity / blast radius
LOW-MED. Every unchained exception instance answers
`e.__suppress_context__ is None` instead of `False`. Anything branching on
truthiness is accidentally fine, but `is False` / `== False` / JSON-ish
serialization of exception dunders diverges, and traceback renderers that
read the flag through the generic attr path get a non-bool type face.
The #451 commit explicitly touched this arm ("Exception-kind
__context__/__cause__/__suppress_context__ arm hard-coded None shadowing
raise-time chain writes") and documented the WRONG default: "Default to
None (CPython: unchained exc)". CPython's unchained default is False
(the flag is a bool, only ever True under `raise ... from None`).

## Symptom bytes (live-probed 2026-12-18, tip sl-verify debug)
```python
e = ValueError('x')
print('suppress:', e.__suppress_context__)   # oracle: False   AP tip: None
print('in-handler:', (lambda: __import__('sys').exception().__suppress_context__)())
   # inside handler after 1/0: oracle False, AP False  (stored path works)
```
Probe: /tmp/auditx/s1.py. Base ce85c1ef also answered None — so the
BEHAVIOR is pre-existing, but this is an ineffective-fix case per the
fix-wave class list: the fix landed on the read arm named in its own
commit message and pinned a value the oracle contradicts. The
bc_tb_propagation_differential suite evidently has no default-face row.

## Seam
crates/ap-run/src/interp.rs — attr_get Exception-kind arm (gh #451 F1):

```rust
"__cause__" | "__context__" | "__suppress_context__" => {
    let stored = o.attrs...get(name);
    Ok(Some(stored.unwrap_or(Value::None)))   // <-- must be per-name:
                                              //     suppress -> Value::Bool(false)
}
```
(`__cause__`/`__context__` defaults of None ARE correct; only
`__suppress_context__` is a bool.) classes.rs instance_attr exception
arm mirrors the same trio — check both.

## Fix shape
Split the or-pattern: `__suppress_context__` defaults `Value::Bool(false)`
(or the interned False), the other two keep None. Add a default-face row
to bc_tb_propagation_differential (RED-first on tip binary) plus the
`raise X from None` -> True row for parity.

## Acceptance
1. `ValueError('x').__suppress_context__` prints `False` byte-exact vs
   3.14.7 on tree AND bytecode tiers.
2. `try: raise ValueError('a') from None / except as e: e.__suppress_context__ is True` row green.
3. traceback_lifecycle 15/0 + tb suites 31/0 unregressed.
