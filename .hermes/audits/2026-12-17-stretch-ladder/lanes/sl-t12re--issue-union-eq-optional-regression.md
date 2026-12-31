# [T1/T2 RE-GATE] typing.Optional[X] == typing.Union[X, None] regressed to False at stretch-ladder tip (gh #467 slice_parts-only union eq)

Severity: conformance regression — stdlib corpus row s026_typing_runtime.py NEW-red
at campaign tip `a85f93c7` (green on base `ce85c1ef`). Introduced by the
gh #467 union-equality arm (commit `eeb66b83`).

## Symptom (release binaries, same machine, same corpus case)

```
$ /Volumes/tmp/aptarget/sl-t12re/release/antipythony run tests/corpus/stdlib/s026_typing_runtime.py
# stdout line 2:  int | str int | None False    (oracle+base: True)
```

Minimal repro (`.scratch/t12re/u13.py`):

```python
import typing
x = typing.Optional[int]
y = typing.Union[int, None]
print(type(x), type(y))   # both <class 'typing.Union'> on tip AND base
print(x == y)             # base: True   tip: False   oracle(3.14.7): True
print(y == x)             # base: True   tip: False
```

Discriminating matrix (tip binary):

| expression | tip | base ce85c1ef | oracle 3.14.7 |
|---|---|---|---|
| `typing.Union[int,None] == (int\|None)` | True | True | True |
| `(int\|None) == (int\|None)` | True | True | True |
| `typing.Union[int,str] == typing.Union[int,str]` | True | True | True |
| `typing.Optional[int] == typing.Union[int,None]` | **False** | True | True |
| `hash(Optional[int]) == hash(Union[int,None])` | **False** | (True) | True |

Both operands report identical `__args__` (same objects, `is`-equal, tuple ==
tuple True), identical `__origin__`, identical repr. So the divergence is NOT
in the arms — it is in how the new equality arm *finds* the arms.

## Root cause hypothesis (high confidence)

`crates/ap-run/src/interp.rs` `eval_compare_body` (~line 6068+, landed in
`eeb66b83`): the union-vs-union `==` arm compares the two operands'
`slice_parts` elementwise and **returns early**:

```rust
if is_union_marker(a) && is_union_marker(b) {
    let pa = a.slice_parts.lock()...clone();
    let pb = b.slice_parts.lock()...clone();
    let eq = pa.len() == pb.len() && pa.iter().zip(...)...;
    return Ok(...);
}
```

`is_union_marker` accepts any Namespace named `_Union`. But unions minted
through **different paths populate arms differently**: the PEP-604 `X | Y`
and direct `typing.Union[...]` native-marker mints put the arms in
`slice_parts` (they compare True with each other), while the
`typing.Optional[int]` route (which goes through the vendored
`typing._Union`/`Optional` machinery and its own dedup/None-normalization)
lands its arms in the parked attrs/`__args__` (slice_parts empty or
partial). With one operand's `pa` empty and the other populated, `len()`
mismatch => False. The generic values_eq fallthrough (which the old code
reached and which answered True on base — it compared parked `__args__`)
is now bypassed by the early return whenever BOTH names match `_Union`.

Supporting evidence: `__args__` reads work on both operands at tip
(`x.__args__ == y.__args__` -> True in `.scratch/t12re/u7.py`), repr is
byte-identical, and the failure is directional in *construction path*, not
value: any Optional-vs-Union compare is False; any two same-path mints are
True.

## Why corpus gates didn't catch it

`union_fwdref_differential` (15/0) and `union_member_identity` (13/0) pins
all compare same-mint-path pairs (`X|Y` vs `X|Y`, marker vs marker). The
cross-path row `Optional[X] == Union[X, None]` only exists in the stdlib
corpus (s026), and per integration-10 the conform corpus is REPORT-ONLY in
the battery — never an enforcing gate.

## Proposed fix (one candidate, needs owner call)

In the `is_union_marker(a) && is_union_marker(b)` arm, obtain arms via the
same accessor `__args__` uses (slice_parts if non-empty ELSE the parked
`__args__` tuple elements), instead of slice_parts only; OR restrict the
early-return to pairs where BOTH operands actually carry slice_parts arms,
falling through to generic values_eq otherwise (restores base behavior for
mixed-representation pairs). Add pins: Optional-vs-Union, Optional-vs-`|`,
and the s026 row as an enforcing stdlib-corpus case.

## Provenance

- Measured 2026-12-18, lane sl-t12re, worktree /Volumes/tmp/apwt/sl-t12re @ a85f93c7.
- A/B binaries: /Volumes/tmp/aptarget/sl-t12re/release (tip), /Volumes/tmp/aptarget/docsperf/release (base).
- Corpus diff artifacts: .scratch/t12re/conform-ours-stdlib.json vs conform-base-stdlib.json.
