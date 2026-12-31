Dispatch-map notes from the 2026-12-19 fix attempt (stopped after repeated no-op landings - the face has at least SIX separate answering routes and the probe only reaches two of them).

**Current wrong answer** (main 35be7fac, oracle 3.14.7):
```
type(tb).__name__  -> '<traceback>'   (oracle: 'traceback')
type(tb).__module__ -> '__main__'     (oracle: 'builtins')
tb.__class__       -> <class 'object'> (oracle: <class 'traceback'>)
```

**Routes inventoried (all verified in source, interp.rs/builtins.rs):**
1. `builtins.rs` `builtin_type` name-fallthrough match (~:3445) - `<code>` has a gh #275 arm; traceback/frame missing.
2. `interp.rs` `call_value_inner_impl` BuiltinFn "type" block (~:9414) - only runs when the callee is a BuiltinFn; our `type` is NOT.
3. `interp.rs` opcode fast-path "type" arm (~:20574) - same-shape twin of (2); did not fire for the probe.
4. `interp.rs` UserClass callee arm (~:13403): `if t.name == "type" && args.len()==1` - **this is the LIVE route** (verified by instrumentation: callee kind=UserClass name=type; it answers Type("<traceback>")). Its generic fallthrough at ~:14005 (`let tn = match subject ... o.name.as_str().to_string()`) emits the raw mint name.
5. `classes.rs` `make_class_value` (~:2100) stamps `__module__ = ap_obj::MODULE_NAME` ("__main__") on any payload-less class - the __module__ source.
6. `interned_type` (builtins.rs:6660) generic mint seeds no `__module__` on the Type PyObject attrs; the read path does not consult them.

**Fix shape (next attempt, all in route 4+5):**
- In the `tn` match chain (interp.rs ~14019, next to the `implementation` -> "module" arm): Namespace `<traceback>`/`<frame>` -> strip brackets.
- Seed `__module__ = "builtins"` on the synthesized class payload for these names in `make_class_value` (classes.rs ~2105) or interned_type's generic mint.
- The name-half alone was implemented and verified working (type names became 'traceback'/'frame') in a scratch build; it was reverted with the rest because the module-half did not land and half-landing the face leaves the probes red.

**Also observed:** `tb.__class__` answers `<class 'object'>` (separate face; oracle returns the traceback type).