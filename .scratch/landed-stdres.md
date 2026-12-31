# stdlib residuals landed - 7 of 8 residual REDs flipped GREEN (2026-12-30,
main @ 7bf09544d)

Landed 7bf09544d (cherry-picked 357c32cdb from fix/stdlib-residuals,
linear, fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The 7 flips (all byte-exact differential A/B vs 3.14.7)
- js16 JSONDecodeError __class__ face + js24 __mro__ ValueError parent +
  js15 iterencode error-path (one constructor face: the interp tname
  match resolves the real exc_classes payload instead of BaseException).
- js23 invalid-escape SyntaxWarning (scan_invalid_escapes threaded
  through the vendored warnings chain, byte-exact stderr).
- t26 ParamSpec isinstance gate (family-match arms in builtins.rs
  marker-tolerance + classes.rs value_isinstance; the vendored
  _is_param_expr gate now takes the flat arm).
- t20 type[alias] repr (arg_type_repr special_lookup fallback; the root
  cause of 3 prior failures was reading o.attrs on UserInstance mints).
- t12 NamedTuple attr-miss qualifier + did-you-mean (bytecode_interp.rs
  routes through classes::attr_miss_raise; the suggestion face ported
  from traceback.py levenshtein).

## Probes on the landed tree
probe-json 23/24, probe-typing 27/28, probe-collections 23/24.

## Remaining (priced, not landed)
- js08-caret: needs 3 synthetic tb entries in the call_json loads arm on
  Flow::Raise (the oracle emits vendored json module tb frames because
  CPython json is pure Python; AP json is native). Pinned #[ignore]
  js08_object_hook_raise_tb_frames flips when synthesis lands.
- t12 caret BAND shape: attribute ^^^ band vs our ~~~ wave band
  (cosmetic, #441-recorded out-of-scope; message face GREEN).
- co10: oracle-nondeterministic address artifact (SKIP).

## Gates
Pins 14+1ignored & 1/1, ap-parse lib 18/18, gh650 15/15, gh655 20/20,
t5_npband 10/10, t5_strdtype 11/11 (SERIALIZED, scrubbed), fmt clean.
