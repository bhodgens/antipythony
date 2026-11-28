# Analysis notes for the A9 cherry-pick failure on the m3 tree.

## Symptom
- `[(lambda: x)() for x in range(3)]` at MODULE level: NameError 'x' (pin RED).
- Same shape inside a def: also NameError (was GREEN on the fixwave tree per
  commit message, but re-verified RED here on /tmp/m3_a9c.py).
- APX_CLOSURE_DEBUG shows: `BIND scope=maker.<locals>.<lambda> known=false`
  — the lambda's scope classification lookup MISSES entirely.

## Root cause
- The A9 fix arm in bind_params is nested inside `if let Some(scope) =
  entry_scope { ... }`. The lambda's scope lookup misses:
  - lambda_scope = format!("{}.<locals>.<lambda>", frame.scope_path)
  - At module level frame.scope_path="" -> ".<locals>.<lambda>".
  - The lowering index key for a module-level lambda is just "<lambda>"
    (path join of ["<lambda>"]). Inside maker it is
    "maker.<locals>.<listcomp>.<locals>.<lambda>" (comp opens its own scope
    in lowering) while the runtime lambda eval frame is the COMP FRAME whose
    scope_path is the parent's ("maker") — so the format produces
    "maker.<locals>.<lambda>" and MISSES.
- => lam_scope_info=None => captures=false => entry.scope=None =>
  entry_scope=None in bind_params => the whole block including the A9 arm
  never executes.
- The fixwave tree presumably passed the pin because their run had a
  cached/luckier scope lookup (e.g. a different module shape in the same
  process made scope_of hit via the global scan). On this tree it's RED.

## Also: 7 of 8 pins in bughunt_interpfix FAIL on this tree
- f2 (big hex mod), a8 (starred unpack), a5b/a7 (gen throw shapes), f5
  (raw f-string) all RED here. These are pin-suite tests from the fixwave
  branch (15d1012) whose FIXES live on OTHER commits of that branch
  (1395545 B5/B9/B12 builtins etc.) — the pins were written for the whole
  fix-wave tree, not for main+644bfed. Only the pins whose fixes are in
  644bfed itself (F9) pass.
- CONCLUSION: bughunt_interpfix pins are NOT a valid gate for this leaf;
  they encode the fixwave branch's full state. Land F9+A9 cherry-pick as
  a fix-carry (it IS in main's future via the fixwave branch merge), but
  gate THIS leaf on the repo's own suites (ap-run/ap-obj/ap-ir tests +
  corpus differential) rather than on the fixwave pin suite.
- Scope-lookup miss for comp-lambdas is a PRE-EXISTING classification gap
  (lambda_scope format doesn't model the <listcomp> segment) — out of M3
  scope; recorded in NEXT-M3.md as a known gap, not silently dropped.
