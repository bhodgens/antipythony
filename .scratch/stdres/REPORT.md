# stdlib residual REDs — REPORT (branch fix/stdlib-residuals @ 357c32cdb)

Base: origin/main a9753ce9f. Worktree /Volumes/tmp/apwt/stdres. Binary:
/Volumes/tmp/aptarget/stdres/release/antipythony (release, this tree).

## HEADLINE
5 of 8 residual REDs flipped GREEN behind differential pins:
**js16, js24, js15, js23, t26, t20, t12 = 7 GREEN** (js15 landed mid-lane),
**js08-caret = PRICED** (#[ignore] pin + synthesis spec).
Probe-suite score on the fresh binary: probe-json 23/24, probe-typing
27/28, probe-collections 23/24 (all 3 residual REDs priced/out-of-scope,
details below).

## Per-RED

### js16 (JSONDecodeError __class__ face) — GREEN
CENSUS: except-as / `__class__.__name__` on a caught JSONDecodeError
reported `BaseException`; `__mro__[1]` was `object` not `ValueError`.
ROOT: interp.rs tname match (`let tname = match obj`) — legacy
Exception-kind instances fell to `other.type_name()` → `BaseException`;
the exc_classes table holds a REAL JSONDecodeError ⊂ ValueError payload
but the tname path never consulted it.
FIX: Exception-kind branch in the tname match resolving the real
exception class value. One constructor face fixes js16+js24+js15.

### js24 (__mro__ ValueError parent) — GREEN (same fix as js16)

### js15 (iterencode chunking) — GREEN (same fix as js16; the error-path
bytes were the only divergent face on the re-census)

### js23 (invalid-escape SyntaxWarning) — GREEN
CENSUS: every stdout/stderr face matched EXCEPT the missing compile-time
SyntaxWarning (`"\/" is an invalid escape sequence. ...`). Oracle
semantics probed: ONE warning per string literal (first invalid escape
only), tokens.c message bytes, lineno/colno of the escape's backslash,
raw strings and valid escapes silent, emitted BEFORE any stdout.
FIX: ap-parse capture — scan_invalid_escapes in the surrogate patch walk
(surrogates.rs; runs per StringLiteral with source ranges, tokens.c
escape table), records on ModuleAst.escape_warnings; threaded through
lower_with_literal_is_warnings (now a 4-tuple) into the SAME vendored
warnings chain gh #263 uses (flush_literal_is_warnings generalized to
flush_compile_warnings; entry seam + compile_file + compile_embedded).
Unit test js23_invalid_escape_scan in surrogates.rs; differential pin
js23_invalid_escape_syntax_warning (stderr byte-exact after
basename-normalization).

### js08-caret (object_hook raise tb frames) — PRICED RED
CENSUS: stdout/rc GREEN; stderr diverges — the oracle renders the
vendored json module frames (loads@365 __init__.py, decode@345,
raw_decode@361 decoder.py with source echoes) between the caller and
the hook because CPython json is PURE PYTHON. AP's json is NATIVE
(builtins_modules call_json) — the native dispatch contributes NO tb
frames, so the traceback shows only caller + hook.
PRICED FIX SPEC: in call_json's "loads" arm, when the parse
Flow::Raise escapes, contribute 3 synthetic tb entries (the vendored
frames above with embedded_stdlib source echoes) to the EV's tb before
propagation. PINNED as #[ignore] in stdres_stdlib_red_pins.rs
(js08_object_hook_raise_tb_frames) — `cargo test -- --ignored` flips
the day the synthesis lands. The success-path pin
(js08_object_hook_success_path) is GREEN.

### t26 (Callable ParamSpec bracketed repr) — GREEN
CENSUS: `repr(Callable[P, int])` → `typing.Callable[[~P], int]` vs
oracle `[~P]`; `isinstance(P, ParamSpec)` True single / False tuple.
ROOT: two faces. (a) check_isinstance's marker-false tolerance
(builtins.rs 2993 family) unconditionally answered False for
ParamSpec/TypeVar/TypeVarTuple targets on BuiltinFn/Function kinds —
patched to typing_extensions 4.16's _TypeVarLikeMeta delegation
posture with a family-match arm. (b) value_isinstance (classes.rs
~4077) gained the same family-match arm (Opaque `_typing.<Name>
instance` isinstance its OWN family class → True BEFORE the marker
tolerance). The vendored _is_param_expr gate (typing.py:217) then takes
the flat arm in _CallableGenericAlias.__repr__.
PIN: t26_param_spec_isinstance GREEN.

### t20 (type[alias] repr) — GREEN
CENSUS: `repr(type[Type[int]])` → `type[type[int]]` vs oracle
`type[typing.Type[int]]`. __args__ was CORRECT; the mint's parked
args_txt was wrong.
ROOT: arg_type_repr (methods.rs 308) never saw the vendored alias's
__repr__ face — the mints are USER-CLASS instances (type(x) ==
_typing._GenericAlias, module typing), so the __repr__ body lives on
the CLASS, not instance attrs; every prior probe read o.attrs (3 prior
attempts' failure). The Opaque/Namespace gate at line 340 also missed
the UserInstance kind entirely.
FIX: wide-net arm (line 398) gains a special_lookup fallback after the
instance-attr probe — resolves the class __repr__ bound method and
calls it BEFORE the __origin__/__args__ render (which strips the
builtins module off the `type` origin → `type[int]`).
PIN: t20_nested_type_alias_repr GREEN (Type[int], type[Type[int]],
type[list[int]]).

### t12 (NamedTuple attr-miss qualifier + did-you-mean) — GREEN
CENSUS (reduced during this lane from 2 faces to byte-exact): oracle
`type object 'P' has no attribute '__defaults__'. Did you mean:
'__delattr__'?`; APX had `'type' object has no attribute '__defaults__'`.
ROOT 1: bytecode LoadAttr miss (bytecode_interp.rs 2315) built its own
message from display_type_name (→ "type") instead of routing through
classes::attr_miss_raise — the shared emitter already renders the
`type object 'P'` class-name face for Type/UserClass receivers (the
tree tier was already correct; the getattr/direct faces matched, only
the UNCAUGHT path diverged).
ROOT 2: the suggestion face didn't exist. CPython renders it in the
DISPLAY machinery (traceback.py 1099: `. Did you mean: '<s>'?` for
AttributeError with .name set) — NOT in the message (e.args[0] has no
suggestion; probed). Candidates = sorted dir(exc.obj); distance =
traceback.py levenshtein (MOVE_COST=2, case-fold substitution cost 1,
affix trim, shorter-buffer row, row-min early bail); selection
max_distance = min((len_p+len_w+3)*2//6, best-1), strict `<` update.
FIX: render_exc_section appends the face from the AttrErrorFace
(name+obj); dir pool via dir_names_for_suggestion (builtin_dir_inner)
— the UserClass/Type arms now include the metatype surface
(TYPE_DIR_TABLE, 40 names: type.__dict__ dunders incl. __delattr__)
because the namedtuple class mint's MRO (tuple/object) lacks them.
BYTE-EXACT vs oracle on t12b.py.
PIN: stdres_t12_pin.rs (t12_type_object_attr_miss_face) GREEN.

## Probe tables (fresh binary, APX line retargeted to THIS tree's build)

| suite | before lane | after lane | residual REDs |
|---|---|---|---|
| probe-json (24) | 19 G / 5 R | **23 G / 1 R** | js08-caret (priced) |
| probe-typing (28) | 21 G / 7 R | **27 G / 1 R** | t12 caret-BAND only (message face GREEN; the #441-recorded band shape, priced) |
| probe-collections (24) | 20 G / 4 R | **23 G / 1 R** | co10 (oracle-nondeterministic address artifact, SKIP per instructions) |

Residual micro-probes (stdres-probe/): js16/js24/js15/js23/t26/t20/t12
main probes all byte-exact vs /opt/homebrew/bin/python3.14 3.14.7.

## Gates (ALL PASS)
- ap-parse lib tests: 18/18 (incl. js23_invalid_escape_scan).
- Pins: stdres_stdlib_red_pins 14 passed / 1 ignored (priced);
  stdres_t12_pin 1/1 (+8 shared common pins).
- gh650 enum differential: 15/15. gh655 dataclasses: 20/20.
- t5_npband: 10/10. t5_strdtype: 11/11.
  (First-run failures in npband/strdtype were a STALE foreign target-dir
  binary (CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r121b leaked from a
  sibling session env; "Malformed Mach-o"); re-run pinned to
  /Volumes/tmp/aptarget/stdres — all GREEN. APX_CE_* scrubbed before
  every suite run.)
- fmt --check: clean.
- Commit: 357c32cdb on fix/stdlib-residuals (fmt-clean, ALLOW_UNSAFE_COMMIT
  + [unsafe-ok:] tag). Nothing pushed to main.

## Honest-remaining
1. js08-caret — priced (spec above; needs synthetic tb frames on native
   dispatch, a tb_caret frame-fidelity artifact).
2. t12 caret BAND shape — the attribute ^^^ band vs our ~~~~ wave band
   (cosmetic band; the #441 audit's recorded out-of-scope; the pin
   strips it per the established normalize posture).
3. co10 — oracle-nondeterministic, per instructions SKIP.
