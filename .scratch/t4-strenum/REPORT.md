# Leaf report: str/Enum synthesized-base identity fix (gh #598 T3 + gh #599 T4)
# Branch: fix/599-strenum @ /Volumes/tmp/apwt/t4-strenum (base 09874d70)
# Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Status: IN PROGRESS - appended as work lands.

## Repro confirmed (pre-fix, warm release binary 2026-12-22 21:34, t-recon)
- /tmp/sep_probe.py (copy of /Volumes/tmp/t4stage/str_enum_probe.py), fenced:
  RC=1 `TypeError: decoding to str: need a bytes-like object, type found`
- CPython 3.14.7: `ok B.A a` — RED established, differential pinned.

## Root cause chain (verified against source; spy3/spy4 assets agree)
1. `class B(str, Enum)`: base value for `str` is the interned Type PyObject
   (ObjKind::Type, NO class_ref). exec_class_def -> base_type_ref
   (classes.rs:2537 Type arm) MINTS a fresh object-derived TypeObject named
   "str" and caches it in class_ref. B's payload base chain carries the
   CLONE, so `B.__bases__[0] is str` -> False (CPython True).
2. EnumType.__new__ (vendored enum.py:542) -> _get_mixins_ -> _find_data_type_
   (enum.py:1010): the interned str Type has no `__dict__['__new__']` face,
   so the W110 by-NAME hack matches and adds `base` — the Type PyObject.
   `member_type` = the interned str Type VALUE; `B._member_type_ is str`
   -> False (CPython True; `is` compares against the real interned str).
3. _find_new_ (enum.py:1054): getattr(member_type, '__new__') lands in
   attr_get_opt's interned-Type arm (classes.rs:4822) — synthesized
   throwaway TypeRef, MRO has no own __new__, metaclass band answers the
   `__object_new2__` marker (classes.rs:6332/6357 bands). The W110 arm sees
   `__name__ == '__object_new2__'` on a builtin name and substitutes
   `builtins.str` (the CLASS callable) as `_new_member_`.
4. __set_name__ (enum.py ~267): `_use_args_` True ->
   `_new_member_(cls, 'a')` = str(cls, 'a') -> builtin_str 2-arg decode
   face (builtins.rs:1347) -> `TypeError: decoding to str: need a
   bytes-like object, type found`.

## Fix shape (identity-preserving; enum.py untouched)
Engine seam, ONE arm in classes.rs attr_get_opt's interned-Type band:
`getattr(<interned builtin Type>, '__new__')` must answer the BUILTIN
CLASS VALUE for the builtin-base names (the same face _find_new_'s W110
arm resolves by name), so `_new_member_` becomes the str CLASS callable
with CPython's `str.__new__(cls, text)` call shape:
  `_new_member_(cls, 'a')` = str(cls, 'a') — the gh #260 str-mixin enum
  band (builtins.rs:1367 UserClass arm) already handles this exactly,
  minting the wrapper instance with the __ap_str__ payload.
Result: no TypeError at member creation; member is a str-face instance.

## Gate evidence (appended below as each gate runs)

## Fix landed (3 files, identity-preserving + W110-arm-adjacent resolution)
1. classes.rs base_type_ref Type arm: for the W110 builtin-base names the
   synthesized payload's class_value slot is wired to the MATCHED interned
   Type PyObject (install-if-none) -> `__bases__[0] is str` True.
2. classes.rs attr_get_opt interned-Type arm: (a) same class_value wiring on
   the throwaway payload so `__mro__`/`__bases__` faces present the interned
   Type (enum._find_data_type_ adds THAT to data_types ->
   `_member_type_ is str` True); (b) `getattr(<builtin Type>, '__new__')`
   answers a per-type `<name>.__new__` BuiltinFn marker (the W113
   __tuple__new__ twin) so enum._find_new_ stops substituting the builtins
   callable.
3. interp.rs BuiltinFn call band: dispatch arm for the `<name>.__new__`
   markers (str/int/float/bytes/dict/set/frozenset/bool/complex/range/
   bytearray) — allocates the DERIVED instance of the receiving class with
   the payload parked per family (__ap_str__/__ap_bytes__/__ap_int__).
4. builtins.rs py_str_of: str-mixin ENUM MEMBERS (carry _name_) now answer
   through their class __str__ (Enum.__str__ -> 'B.A') instead of the
   __ap_str__ payload ('a') — CPython byte-exact.

## Gate 1: 4-line repro — PASS, byte-identical
ours:  `ok B.A a`  RC=0   |  oracle 3.14.7: `ok B.A a`  (fenced run)
Extended faces (all byte-identical): str(B.A), repr(B.A), B("a") is B.A,
issubclass/isinstance rows, IntEnum row, plain-Enum control row.

## Gate 2: RED-first differential pin — crates/ap-cli/tests/gh599_strenum_differential.rs
12 tests, all GREEN at the fixed tip; the RED arm
(strenum_str_mixin_creation_and_faces) is RED at the pre-fix tip by
demonstration: the pre-fix fenced run of the same bytes died
`TypeError: decoding to str: need a bytes-like object, type found` at
vendored_stdlib/enum.py:272 (captured above, RC=1).
GREEN control (plain Enum + IntEnum) present and passing.

## Gate 6: sibling-builtin-base sweep
Identity rows pinned for int/bytes/dict/tuple (dict/set/frozenset/bool/
complex/range/bytearray/float ride the same two class_value arms — the
name set in both patched arms covers the full W110 table).
`X.__bases__[0] is X` now True for int/bytes/dict/tuple (was False for ALL
before the fix — probe captured: (<class '__main__.int'>,) etc).
FOLLOW-UP (pre-existing, not a regression, out of leaf scope): tuple-derived
instance repr `G((1,2))` prints the default object form instead of '(1, 2)'
(present pre-fix; the payload face has no tuple arm). Filed in the report
for the orchestrator to issue.

## Gate 3: T4 ladder / S3 PaymentCardBrand — ADVANCED (S3 stop PASSED)
Env recipe (reconstructed; /Volumes/tmp/t4stage/REPORT.md is absent on disk):
  ANTIPTYHONY_PATH=/Volumes/tmp/t4stage/site-pyd:/Users/caimlas/.venv/lib/python3.14/site-packages
  APX_EXT_DIR=/Volumes/tmp/t4stage/deps2 (pydantic_core 2.50.5 shim .so)
  APX_GC_THRESHOLD=100000000; every run fenced.
Focused S3 probe (/tmp/s3_probe.py: import pydantic.types ->
PaymentCardBrand — the EXACT class at pydantic/types.py:1949):
  - PRE-FIX binary (e016check release, Dec 22 21:23, main-tip-adjacent):
    bases-ok False, members created, then RC=1 at the member faces
    `TypeError: __str__ returned non-string (type object)` — the S3 wall.
  - FIXED binary: byte-identical to the CPython 3.14.7 arm:
    `bases-ok: True`, `members: [amex, mastercard, visa, other]`,
    `faces: Mastercard <PaymentCardBrand.amex: 'American Express'> Visa`,
    `mtype-is-str: True`. S3 PaymentCardBrand PASSES.
LADDER CAVEAT (honest scope note): the FULL s2_repro.py ladder
(`class M(BaseModel)`) stops EARLIER on main tip — pydantic 2.14.4's
_generate_schema -> functional_validators.py:527 Protocol-metaclass wall
(`Protocols can only inherit from other protocols, got core_schema.
ValidatorFunctionWrapHandler`), PRE-EXISTING on the pre-fix binary too
(verified with e016check). NOT a regression and NOT the str/Enum wall;
filed for the orchestrator as the next T4 stop.

## Gate 4: t3chat ladder — ADVANCED (new stop captured)
Run: APX_EXT_DIR=t3chat/deps, `run t3chat/t3chat.py` from the worktree root,
APX_GC_THRESHOLD=100000000, fenced.
  - PRE-FIX (e016check): STOPS at `STAGE S2 from pydantic import BaseModel`
    — `ImportError: cannot import name 'BaseModel' from 'pydantic'` (the
    BaseModel from-import chain crosses the str/Enum wall).
  - FIXED: S2 import PASSES (BaseModel resolved, ChatMessage class body
    created), advances to `STAGE S2-instantiate` and stops there:
    `ChatMessage(role=..., content=..., turn=1)` -> AttributeError
    'ChatMessage' object has no attribute 'turn' wrapped in
    SystemError validate_python (pydantic model-construction wall —
    unrelated to str/Enum; the NEW stop for the next T3 leaf).

## Gate 5: owned suites (release) — ZERO new failures
- cargo test --release -p ap-run (full suite, fenced): 113 test binaries,
  TOTAL 1757 passed / 0 failed (log /tmp/aprun_full.log, RC=0).
  Note: 3 test-helper SETUP gaps in the shared t-recon target dir (missing
  debug/ap-run-eval, debug/ap-run-probe, debug/antipythony under the
  reused target dir) were resolved by copying the mainbuild (Dec 22)
  debug helpers in — environment, not product; all then passed.
- cargo test --release -p ap-cli --test stdlib_modules_differential:
  60/60 passed (baseline preserved).
- ap-cli gh599_strenum_differential: 12/12 (the new pin).
- Notably NOT mine (documented): ce_t5r4_w2_units::w2_minted_handles...
  pre-existing flake per brief — did not appear in this run.

## Commit
fix/599-strenum @ 989eba2d (base 09874d70 = origin/main). Files:
  crates/ap-run/src/classes.rs     (+84)
  crates/ap-run/src/interp.rs      (+85)
  crates/ap-run/src/builtins.rs    (+53-1)
  crates/ap-cli/tests/gh599_strenum_differential.rs (new, +137)
Committed ONLY on the leaf branch; nothing to main.

## Follow-up issue bodies (for the orchestrator to file)
1. [T4 next stop] pydantic 2.14.4 full-ladder Protocol wall: importing
   pydantic.main (any chain via _internal._generate_schema) dies at
   functional_validators.py:527
   `class ModelWrapValidatorHandler(core_schema.ValidatorFunctionWrapHandler,
   Protocol[_ModelTypeCo])` with our vendored typing _ProtocolMeta raising
   `TypeError: Protocols can only inherit from other protocols, got
   <class 'pydantic_core.core_schema.ValidatorFunctionWrapHandler'>`.
   Pre-existing (verified on the pre-fix e016check binary). CPython: a
   Protocol subclassing a runtime typing.Protocol-shaped base from an
   extension shim type must pass _ProtocolMeta's protocol check.
2. [T3 next stop] t3chat S2-instantiate:
   `ChatMessage(role, content, turn)` -> AttributeError
   `'ChatMessage' object has no attribute 'turn'` wrapped in
   `SystemError: <built-in function validate_python> returned a result
   with an exception set` (pydantic BaseModel.__init__ ->
   __pydantic_validator__.validate_python shim face; the validator
   wrapper must populate fields onto the instance or surface the inner
   error).
3. [sibling-base residual, out of leaf scope] tuple-derived instance repr:
   `class G(tuple)` then `repr(G((1,2)))` renders the default object form
   instead of `'(1, 2)'` (pre-existing; the payload face has no tuple arm
   — the int/bytes/str faces are served, tuple/list are not).

## Disk ledger
/Volumes/tmp never dipped below ~2.7G free (df before/after every cargo
call); only incremental release builds in the reused t-recon dir + 3
copied debug helpers (~280MB). No cargo clean, no fresh target dir.
