## Progress (2026-12-22, staging leaf complete)

**Version-coherence wall CLEARED by staging.** Staged pydantic 2.14.4
(METADATA pins pydantic-core==2.50.5, matching the t3chat ce shim) + rebuilt
ce shim (one line: `ValidatorFunctionWrapHandler` added to the eager
core_schema type list - built with the prebuilt binary's build-ext verb, no
cargo). Engine arm now advances: S1 import pydantic_core (2.50.5) GREEN,
S2 import pydantic (2.14.4) GREEN, S2b `from pydantic import BaseModel`
GREEN - past the recorded wall. CPython 3.14.7 arm on the same staged set:
full ladder GREEN.

**New wall: engine gap - `class B(str, Enum)` creation.**
Ladder dies at pydantic/types.py:1949 (`class PaymentCardBrand(str, Enum)`)
with TypeError: decoding str is not supported.

Minimal 4-line repro (/Volumes/tmp/t4stage/str_enum_probe.py): CPython prints
`ok B.A a`; antipythony raises the TypeError. Localized via spy-patched
enum._proto_member.__set_name__: the W110 synthesized-builtin-base route
MINTS A NEW str face instead of reusing the builtin (`B.__bases__[0] is str`
-> False vs CPython True), so enum.py `_find_new_` takes its W110 substitution
arm and resolves `_new_member_` to the CALLABLE `builtins.str` instead of
`str.__new__`; member creation then calls 2-arg `str(cls, value)` which hits
builtin_str's decode-face TypeError (builtins.rs:1347, gh #537 face).

Fix shape: preserve native-base identity in the synthesized-base route
(reuse the builtin type object) and/or resolve `_find_new_`'s W110 arm to
`str.__new__`. Gate probe: `class B(str, Enum): A = "a"` byte-identical vs
oracle. Class S (wrong exception) - engine leaf dispatched.

Staging assets preserved at /Volumes/tmp/t4stage/ (site-pyd/, deps2/, wheels/,
probes, both arms' reference bytes) - the engine leaf inherits them.
