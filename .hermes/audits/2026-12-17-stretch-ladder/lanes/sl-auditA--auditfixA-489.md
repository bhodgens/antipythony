# gh #489 — __suppress_context__ default None -> False — FIXED (lane sl-auditA)

## Fix (three read arms, default is now per-name)
CPython's unchained default for `__suppress_context__` is **False** (a
bool flag, only True under `raise X from None`); the trio arms answered
None for all three names. `__cause__`/`__context__` None defaults are
correct and stay. Split sites:

1. interp.rs ~25540 — Exception-kind attr_get trio arm (the #451 F1 arm
   named in its own commit message): `stored.unwrap_or(Bool(false))` for
   `__suppress_context__`, None for the other two.
2. interp.rs ~25680 — UserInstance (real exception-class instance) trio
   arm: same per-name default.
3. classes.rs ~5327 — type/metaclass-side instance_attr trio arm: same.

Stored-value precedence is untouched (raise arms materialize True into
attrs before any read), so the render gate (`is_context_suppressed`,
`matches!(b, Value::Bool(true))`) and the traceback section hiding for
`raise X from None` are behaviorally unchanged; only the never-STORED
default face moved None -> False.

## Oracle pins (live 3.14.7)
`crates/ap-run/tests/bc_tb_propagation_differential.rs` (new
`check_suppress_case` helper: stdout + normalized stderr across the
default/tree/bytecode legs + exit codes):
- **suppress_context_default_is_false** (new): fresh instance, caught
  exception, and `sys.exc_info()[1]` all print False with
  `is False == True`; pins `__cause__ is None` / `__context__ is None`
  siblings to hold the correct trio defaults. RED pre-fix (printed
  `None False`).
- **suppress_context_transitions** (new): `raise X from None` -> True
  (context hidden), implicit chain -> False (context set),
  `raise X from Y` -> True with cause — all three legs + print_exc
  stderr shapes byte-exact vs the live oracle.

## Gates
tb suites now 33 (bc_tb 18 + traceback_lifecycle 15; was 31 pre-pins),
add_note 22, nameerror 20, lib 37, full ap-run sweep green — see lane
report. gh428 (adaptive chain) rides the sweep.
