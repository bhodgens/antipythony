# Leaf sl-463 verdict — gh #463 module-class forward-ref eval namespace leak

## Reproduced minimal WITHOUT fastapi/pydantic (.scratch/leakdrv*.py)
Two seams, both engine (not staging):
1. lookup_name final fallback (interp.rs) called exc_class_value, which
   falls through to interp.user_class_values — a PROCESS-WIDE bare-name
   registry every module-level class def registers into (classes.rs step 8).
   => bare `Header` (and eval('Header', ...)) resolved to any imported
   module's class (leakb.Header, email.header.Header) in module, fn, and
   class-body scopes. Oracle: NameError (lexical chain only).
2. builtin_eval explicit-ns arm FOLDED eval(src, g[, l]) dicts into
   interp.globals — every namespace name leaked into every later
   module-scope lookup process-wide (pin: fold.py probe).
Note: the issue's sys.modules/CURRENT_MODULE_GLOBALS suspects were NOT the
cause (module frames skip the CURRENT_MODULE_GLOBALS arm; sys.modules was
never consulted in lookup).

## Fix (general, no fastapi/pydantic special-casing)
- interp.rs lookup_name: the exception fallback now consults ONLY
  interp.exc_classes (S-03-32 `except ValueError` shape preserved) —
  never user_class_values. CPython bare-name resolution is
  locals -> module globals -> builtins.
- builtins.rs builtin_eval: explicit (globals[, locals]) evaluates via NEW
  interp::eval_expr_in_ns over a strict module frame (class_ns=locals so
  locals shadow globals, exactly CPython eval); NO fold. 1-arg eval in a
  fn frame now snapshots the caller frame (eval_expr_pub_frame): globals =
  caller defining globals, class_ns = OWN bound Loc::Slot locals (cell/free
  vars EXCLUDED — oracle p3b: nested eval('outer_var') is NameError).
  Statement source still delegates to builtin_exec (unchanged exec shape).

## Pins — crates/ap-run/tests/fwdref_namespace_differential.rs (live-spawn oracle)
14 tests: module-class bare-name stays in its module (two-file leak shape),
module-global-only eval lookup + transient-ns no-fold, closure-cell arms,
eval(x,g,l) locals-shadows/no-cross-leak, ForwardRef('Header')-late-binding
differential (exact models.py:230 shape), exception names still resolve.
All GREEN post-fix (RED on pre-fix binary for the leak + fold pins).

## Gates (CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-463, release)
ap-run lib 37/0, fwdref_namespace 14/0, gh456 20/0, gh457 16/0,
gh459 12/0, nameerror_attrs 20/0, method_surface 42/0, classes 37/0,
ap-cli stdlib_modules 60/0. Helper-bin debug rebuilt once (SETUP-stale).

## T4 ladder re-run (BIN=sl-463 release, staging .scratch/t4gate copy of
sl-nameerr/.scratch/t4gate, NO APX_EXT_DIR) — 3 runs, byte-identical stdout,
same terminal error: #463 WALL CLOSED (0 'email.header' occurrences, 0
'Expected two type arguments'). NEW S1 STOP (next wall, NOT chain-fixed):
  fastapi/openapi/models.py:236 `class MediaType(BaseModelWithConfig)` ->
  pydantic _generate_schema.py:1534 _typed_dict_schema -> _decorators.py
  DecoratorInfos.build -> mro -> get_bases:301 -> `tp.__orig_bases__` ->
  AttributeError: 'type' object has no attribute '__orig_bases__'.
  i.e. our TypedDict-produced classes carry no __orig_bases__ (pre-existing
  typeddict-face gap, independent of this fix — repro'd on baseline sl-regr
  binary too; it was simply hidden behind the #459/#463 walls).
  Ladder stop: S1 (import fastapi), reached line = models.py:236.
