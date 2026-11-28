# M3 F9/A9 verification addendum (2026-11-28)

## F9 (del-local keeps unbound slot) — VERIFIED GREEN on this tree
- STALE-BINARY GOTCHA AGAIN: the antipythony debug bin at 02:22 predated the
  cherry-pick (02:31); fresh build at 02:40 flips the probe:
  `x=1; def f(): x=2; del x; return x` -> cls=UnboundLocalError (byte-exact
  vs CPython 3.14). The earlier "cls=NameError" reads were the stale bin.
- f9 pin in bughunt_interpfix: GREEN.

## A9 (lambda-in-comp free-var wiring) — RED on this tree, root-caused
- `[(lambda: x)() for x in range(3)]` still NameError after a FRESH build.
- Root cause (APX_CLOSURE_DEBUG evidence): the lambda's scope classification
  lookup MISSES (`BIND ... known=false`), so `entry_scope` is None and the
  A9 arm (nested inside `if let Some(scope) = entry_scope`) never executes.
  - The runtime builds lambda_scope as "{frame.scope_path}.<locals>.<lambda>".
    For the comp case the eval frame is the comp pseudo-frame (new_child
    clones the parent's scope_path, no <listcomp> segment), producing
    "maker.<locals>.<lambda>"; the lowering's table key is
    "maker.<locals>.<listcomp>.<locals>.<lambda>" (lowering opens a real
    scope for the comp). At module level: key "<lambda>" vs lookup
    ".<locals>.<lambda>". Both miss.
- The fixwave tree reported this pin GREEN; on this base the lookup shape
  differs (the fixwave branch carries additional frontend commits). This is
  a PRE-EXISTING classification gap, not a regression of this wave.
- Disposition: the A9 half of the cherry-pick is inert on this tree (harmless
  — it only fires when the lookup hits). The comp-lambda scope-path modeling
  (add the comp segment to the runtime lambda_scope construction, or thread
  the lowering path through) is frontend work outside M3 scope; filed in
  NEXT-M3.md as a known gap with the exact lookup strings for the owner.

## bughunt_interpfix suite disposition
- 7/8 RED on main+644bfed: f2/a8/a5b/a7/f5 encode fixes from OTHER fixwave
  commits (1395545 builtins, e116519 gc, 6008f59 wasm) not present on main.
  The suite is the fixwave branch's regression battery, not a gate for this
  leaf. The pin FILES stay landed (they're main-bound with the fixwave
  merge); this leaf's gates are the repo suites + probes.
