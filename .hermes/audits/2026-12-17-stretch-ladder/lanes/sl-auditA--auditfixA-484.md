# gh #484 — Union[None] collapse normalization — FIXED (lane sl-auditA)

## Fix
`make_union_pub` (crates/ap-run/src/interp.rs) now normalizes every
`Value::None` arm to the interned **NoneType Type object at ENTRY** —
before the single-arm collapse and before dedup — mirroring CPython's
`_type_check(None) -> NoneType` ordering. Consequences:

- `Union[None]` collapses to the NoneType CLASS (was: raw `None`).
- `Union[None, None]` dedups to one NoneType arm and collapses the same way.
- The `__args__` mapping at the marker build is now a no-op for None arms
  (kept as a defensive floor for the interp-less path).

## Cascade checks (why downstream stays green)
- **repr**: `arm_repr` already renders a `Type`-kind `NoneType` object as
  `"None"` — `Union[None, int]` reprs `None | int` unchanged (t2/t3 rows).
- **isinstance walks**: all three union member walks (interp `_Union` arm,
  interp `__union__` arm, classes.rs `value_isinstance`) already recognized
  a NoneType TYPE-object arm against a `Value::None` subject (the 02.08f
  posture), so `isinstance(None, int|None)` stays True; `Union[None]`'s
  collapsed value is now just NoneType, and `isinstance(None, NoneType)`
  is True / `isinstance(5, NoneType)` False — oracle-exact (pinned live).
- **issubclass walks**: `m_is_none` already covers both shapes; skipped arm
  behavior unchanged.
- Bare `X | None` PEP-604 arms flatten through slice_parts; a NoneType arm
  re-entering make_union_pub is already the type face (idempotent).

## Oracle pins (live-spawn /opt/homebrew/bin/python3.14, 3.14.7)
`crates/ap-run/tests/union_fwdref_differential.rs`:
- **t8_none_arm_collapse_normalization** (new): repr rows `Union[None]`,
  `Union[None, None]` (both `<class 'NoneType'>`), `u is type(None)`,
  `type(u).__name__ == 'type'`, `get_args` empty, nested-None flatten,
  `Optional[None]`, plus the non-None collapse arms (`Union[int] is int`,
  `Union[ForwardRef]` stays ForwardRef) — RED pre-fix (`repr: None`,
  `is NoneType` TypeError-probe shape), GREEN post-fix.

## Disclosed divergence (pre-existing, NOT #484, not pinned)
`type(x) is type` is False engine-wide on AP (interned type objects are
not the same object as the `type` class face — `type(int) is type` fails
on tip pre-fix too). t8 comments record this; only `type(u).__name__`
is pinned. File a separate issue if the identity face matters downstream.

## Gates
union_fwdref 17/17 (15 pre-existing + 2 new), gh456 20/20, gh459 12/12,
identity 13/13, lib 37/37 — see lane report for the full battery.
