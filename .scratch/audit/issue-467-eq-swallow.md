# [CONFIRMED-NEW] gh #467: make_union_pub dedup swallows member __eq__ exceptions (unwrap_or(false))

## Severity / blast radius
MED-LOW, error-state-leak class. The new interp-level dedup pass compares
union arms with Python `==` and does
`compare_values_pub(...).unwrap_or(false)` — a member whose `__eq__`
raises turns the raise into "not a duplicate" and the union builds
successfully. CPython propagates the exception out of the Union
constructor. Silent error swallow inside a type-construction seam.

## Symptom bytes (live-probed 2026-12-18)
```python
import typing
class Weird:
    def __eq__(self, other): raise ValueError('eq-boom')
    def __hash__(self): return 1
u = typing.Union[int, Weird()]      # oracle: ValueError('eq-boom') propagates
                                   # tip (sl-verify debug): builds int | <Weird ...>
```
Base (ce85c1ef) also built the union without raising — but via a path
that NEVER called `__eq__` (no dedup pass existed). #467 introduced the
eq call AND the swallow in the same commit, so the divergence changed
mechanism: today a raise is actively discarded (Flow::Raise dropped),
which can also strand engine-internal error state depending on where the
raise was recorded.

## Seam
crates/ap-run/src/interp.rs, `make_union_pub` dedup loop (gh #467 block):

```rust
(Some(i), _, _) => {
    crate::interp::compare_values_pub(i, u, ap_ir::expr::CmpOp::Eq, &v)
        .unwrap_or(false)     // <-- swallows Err (incl. member __eq__ raise)
}
```

## Fix shape
`match compare_values_pub(...) { Ok(b) => b, Err(f) => return <propagate> }`
— the seam returns Value (not Result), so either (a) make the eq-error
park into the same error channel the engine raise path uses, or (b) fall
back to pointer-identity dedup ONLY when compare errors are impossible
and propagate otherwise. At minimum do not treat Err as False silently;
log/propagate per the repo Flow convention (may require make_union_pub
signature erosion to Result<Value, Flow> at the 3 call sites).

## Acceptance
1. `typing.Union[int, Weird()]` above propagates ValueError byte-exact
   (message + type) vs live 3.14.7 in a differential.
2. Non-raising dedup rows unchanged (union_fwdref_differential 15/0 green).
3. A ForwardRef arm whose __eq__ is normal keeps collapsing duplicates.
