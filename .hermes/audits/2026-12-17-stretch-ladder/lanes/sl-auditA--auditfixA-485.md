# gh #485 — union dedup swallows member __eq__ raise — FIXED (lane sl-auditA)

## Fix (two coupled sites)
1. **make_union_pub** (crates/ap-run/src/interp.rs): signature eroded
   `Value` -> `EResult` (per the issue's option (a) — propagate through
   the engine Flow channel). The dedup walk is now an explicit sequential
   loop (`for u in unique`) with `compare_values_pub(...)?` — a member
   `__eq__` raise returns Err(Flow) out of the seam, exactly like the
   removed `.unwrap_or(false)` drop site. All three call sites updated:
   private `make_union` wrapper (both BitOr arms return the EResult
   through), methods.rs `Union` subscript arm.
2. **user_compare_value** (interp.rs ~21619): the A-1 type-vs-anything
   identity guard answered `False` WITHOUT dispatching the instance side's
   reflected `__eq__` — so even after propagation was wired, `int == w`
   returned False instead of raising (the oracle dispatches
   `w.__eq__(int)` after `type.__eq__` yields NotImplemented). The guard
   now first tries the INSTANCE-side `__eq__`/`__ne__` slot when exactly
   one side is a class face (raise propagates; NotImplemented falls back
   to the identity answer). Plain `int == some_type` (no instance slot)
   keeps the A-1 identity posture untouched.

## Oracle pins (live 3.14.7)
`union_fwdref_differential.rs`:
- **t9_dedup_eq_raise_propagation** (new): `Union[int, Weird()]`,
  `Union[Weird(), int]`, and a mid-arm `Union[int, Weird2(), str]` all
  exit with the member's exception (ValueError('eq-boom') /
  TypeError('type-boom')) — RED pre-fix on tip: all three built the union
  silently. Non-raising posture rows stay pinned in-suite (dedup
  `Union[int,'X',int]`, collapse `Union[int,int] is int`, normal-__eq__
  instance arms).

## Disclosed divergence (pre-existing, out of lane)
`Union[int, True]` arm repr: oracle `int | True` vs AP `int | bool`
(arm_repr renders primitive arms by type_name). t9 pins the dedup SHAPE
through the exception-safe probe, not that repr face; it fails identically
on tip pre-fix. Suggest a follow-up issue against arm_repr repr(member).

## Gates
union_fwdref 17/17, gh456 20/20, gh459 12/12, identity 13/13,
nameerror 20/20 (compare-guard touch surface), lib 37/37, full ap-run
sweep green — see lane report.
