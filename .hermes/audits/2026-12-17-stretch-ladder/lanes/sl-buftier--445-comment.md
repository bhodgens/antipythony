# Draft comment — gh #445 (dataclasses field loss / rich ConsoleOptions.max_width)

sl-s2verify reduced the wall. **Finding: this is not a dataclasses bug
at all — it's instance-`__dict__` assignment.** Full ladder:
`.hermes/audits/2026-12-17-stretch-ladder/s2-dataclass-verify.md`,
probes `.scratch/s2verify/probe_qb_*.py`.

Ruled OUT with bytes:
- `dataclasses.fields(ConsoleOptions)` is COMPLETE under antipythony,
  and `con.options.max_width` reads fine (probe_qb_rich: GREEN). No
  field loss at class creation.
- `@dataclass(slots=True)` + default_factory-ish defaults + methods
  walked by `functools.wraps` + positional construction + copy/update:
  all GREEN (probe_qb_dc, probe_qb_dc2).
- The `dataclasses.py:532 _FuncBuilder.add_fns_to_class` terminal frame
  in the S2/S5 traces is F-INTERP-2 stack-scrambling, not causation —
  the minimal repro below never imports dataclasses.

**Stdlib-only minimal repro** (fails antipythony trunk `ce85c1ef`,
passes `/opt/homebrew/bin/python3.14`):

```python
class A:
    pass
a = A()
a.__dict__ = {"x": 1}
print(getattr(a, "x"))
```

CPython: `1` (`__dict__` assignment rebinds the instance dict).
antipythony: `AttributeError: 'A' object has no attribute 'x'` and
`vars(a) == {'__dict__': {'x': 1}}` — the store lands **under the key
`'__dict__'` inside the live instance dict** (ordinary attribute
store), so every copy-by-rebind idiom loses its attributes:
rich `ConsoleOptions.copy()` (`options.__dict__ = self.__dict__.copy()`
after `__new__`) reproduces the exact S5 exception
`'ConsoleOptions' object has no attribute 'max_width'`
(probe_qb_min.py, verbatim), and the same mechanism is what makes a
store-`__dict__` validator shim lose pydantic model fields at S2
instantiation (probe_qb_min5 / ap_s2py.err `'ChatMessage' object has
no attribute 'role'`). A plain class fails too (probe_qb_min2
PLAIN-COPY FAIL) — the bug is interpreter setattr, orthogonal to
dataclasses.

**Proposed re-scope:** retitle to "interp: `instance.__dict__ = d` must
rebind the instance dict (attribute-store semantics)" and fold the
`_FuncBuilder`/`method_annotations` trace-tail evidence into the
F-INTERP-2 attribution issue. Fix site: the instance setattr path
(classes.rs `instance_attr`/setattr arm) should special-case name
`__dict__` on dict-like values: swap the instance dict (respecting
slots classes → AttributeError, per CPython), not store an entry.
