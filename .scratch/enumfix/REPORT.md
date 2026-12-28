# gh #650 — enum fix leaf REPORT (fix/650-enum-reds @ a0614fc0)

Worktree: /Volumes/tmp/apwt/enumfix (fresh from origin/main @ 315c6d84, tip verified >= 315c6d84).
Target dir: CARGO_TARGET_DIR=/Volumes/tmp/aptarget/enumfix (own build; probe points at the
leaf's own release binary, mtime-verified post-build). Nothing pushed to main.

## Per-site fixes

### Site 1 — builtins.rs print-path StrEnum arm (RED-1 c03)
`py_str_of`'s UserInstance `__str__` dispatch had TWO stacked defects for class-defined
StrEnum members (`class E(StrEnum)` — the non-`_simple_enum` band):
1. The `payload_instance` gate (`__ap_str__` parked on every member by the gh #260
   `__new__` route) SKIPPED the whole marker-dispatch block, so print fell to the
   wrapper-repr fallback.
2. Even without the skip, the object-virtual `__str__` MARKER call answered the default
   object form (no `__ap_int__` numeric payload for a str payload).

Fix: enum members (the `_name_` instance attr is the discriminator) are EXEMPT from the
`payload_instance` skip, and the `__object_virtual_` marker arm answers the str `_value_`
payload directly (the interp.rs builtin_str 1-arg arm's face) before the marker dispatch.
`print(E.A, E.B.value, f"{E.A}/{E.B}")` -> `apple banana apple/banana` byte-exact.

### Site 2 — interp.rs binop primitive-side unwrap ~8803 (RED-2 c04 + RED-3 c19)
Three arms added around the existing gate (all classified by an MRO-carries-"Flag"
predicate, `mro_has_flag`; a `bitwise` predicate splits the op families):

- **IntEnum-vs-IntEnum delegation (c04)**: a member-vs-member pair where the classes are
  NOT Flag (plain IntEnum, both sides), or ARE both Flag but the op is ARITHMETIC
  (+ - * / // % ** << >>), delegates BOTH payloads and answers a PLAIN int
  (`E.A + E.B` == 3; `Q.R + 1` == 5; `Q.R - Q.W` == 2 — CPython's int.__add__ has no
  Enum/Flag override). Previously raised `TypeError: unsupported operand type(s) for
  +: 'E' and 'E'`.
- **Flag bitwise member-vs-member keeps the s024 composite dispatch** (IF.C | IF.A) —
  untouched.
- **Flag member | primitive slot face (c19)**: a flag member on either side of a BITWISE
  op routes the WHOLE expression through the vendored `Flag.__or__/__and__/__xor__` slot
  with the ORIGINAL Values (the vendored slot unwraps its own int-wrapper payloads via
  `_get_value` and re-wraps through the class call face). In-range results alias to
  canonical members (`Q.R | 0` == `<Q.R: 4>`), composites mint (`Q.R | 3` ==
  `<Q.R|W|1: 7>`), and a rejected partner raises the ENUM-class-named TypeError
  (`'P' and 'int'` / `'Q' and 'str'`) via the slot's NotImplemented -> refusal face.
  Previously returned a raw int / named `'int'` in the message.

En-route regression caught and fixed before landing: the flag-arm gate initially
excluded IntFlag member+int ARITHMETIC from the delegation gate (`Q.R + 1` regressed to
TypeError) — the final gates exclude flag members from bare delegation ONLY for bitwise.

### Site 3 — vendored types.py mappingproxy shim (RED-4 c22)
Added CPython's `mappingproxy_str` face (`def __str__(self): return str(self._mapping)`)
— str(mp) is the dict spelling `{}`, repr(mp) keeps `mappingproxy({...})` — and pinned
`mappingproxy.__module__ = "builtins"` post-definition (post-class-body, module level).
`Base.__members__` print path now renders `{}` byte-exact.

## Probe: 28-case table (post-fix, leaf's own release binary)

| Case | Verdict | Note |
|------|---------|------|
| c01_auto_range | GREEN | — |
| c02_auto_callable | GREEN | — |
| c03_str_enum | **GREEN (was RED)** | print(StrEnum member) == `apple` |
| c04_int_enum_ops | **GREEN (was RED)** | `E.A + E.B` == `3 True True 2` |
| c05_flag_basic | GREEN | no regression |
| c06_intflag | GREEN | no regression |
| c07_flag_boundary (CONFORM) | GREEN | — |
| c08_flag_strict_invert (KEEP) | GREEN | no regression |
| c09_lookup_by_value | GREEN | — |
| c10_dunder_members | GREEN | — |
| c11_member_lookup | GREEN | — |
| c12_duplicates_alias | GREEN | — |
| c13_unique_rejects_dupes | GREEN | — |
| c14_str_enum_intlike | GREEN | — |
| c15_repr_str | GREEN | — |
| c16_missing_override | GREEN | — |
| c17_base_class_meta | GREEN | — |
| c18_reuse_value_no_alias | GREEN | — |
| c19_flag_zero_member | **GREEN (was RED)** | TypeError `'P' and 'int'`, caret `~~~~^~~` |
| c20_flag_iter | GREEN | no regression |
| c21_property_descriptors | GREEN | — |
| c22_mixin_hierarchy | **GREEN (was RED)** | `Base.__members__` prints `{}` |
| c23_value_errors | GREEN | — |
| c24_intflag_repr_str | GREEN | — |
| c25_verify_decorators | GREEN | — |
| c26_member_vs_nonmember | GREEN | — |
| c27_enum_dict_order | GREEN | — |
| c28_global_enum_repr | GREEN | — |

**TOTAL: 28/28 GREEN** (baseline 24/4; all four flips verified, zero sibling regressions).

Additional 16-row A/B matrix (reg1.py + c19probe.py, byte-compared vs oracle): IntFlag
delegation arithmetic, composites, `Q(6)`, `in`, hash, bool, plain-Flag member|member,
IntEnum ordering/`E(2)`/`E.A | E.B` == 3 — all byte-exact. The `P.R.__or__(0)` ->
NotImplemented identity face preserved.

## Pin suite
`crates/ap-cli/tests/gh650_enum_differential.rs` — 7 differential rows (byte-exact
stdout+rc vs 3.14.7, the t5_* pattern): strenum_print_member_value,
intenum_member_vs_member_arithmetic, plain_flag_member_primitive_refusal,
intflag_member_primitive_rewrap, intflag_member_arithmetic_delegates,
flag_composite_member_vs_member_keeps_dispatch, mappingproxy_str_face_and_module.
**15 passed, 0 failed** (7 pins + 8 harness self-tests).

## Suites (APX_CE_* scrubbed; serialized)
- `cargo test -p ap-cli --release enum` — 86 suites ok, 0 failed
- `cargo test -p ap-cli --release --test t5_npband_differential` — 10/10 ok
- `cargo test -p ap-cli --release --test t5_strdtype_differential` — 11/11 ok
- `cargo test -p ap-cli --release --test gh599_strenum_differential` — 13/13 ok
- `cargo test -p ap-run --release enum` — 116 ok incl. classx3_enum_format_str_edges +
  io19_counter_cacheinfo_enum_warnings_argparse (initial 2 SETUP failures were the
  missing debug `ap-run-eval` helper — built DEBUG+RELEASE, re-ran green, 0 failed)
- `cargo test -p ap-run --release --test metaclass_enum_differential` — 14/14 ok
- `cargo fmt --all --check` — clean

## Files changed (commit a0614fc0 on fix/650-enum-reds)
- crates/ap-run/src/builtins.rs (+54/-12: the member-exemption + _value_ arm)
- crates/ap-run/src/interp.rs (+128: the three binop arms + predicates)
- vendored_stdlib/types.py (+13: __str__ face + __module__ pin)
- crates/ap-cli/tests/gh650_enum_differential.rs (new, 7 pins)
- .scratch/enumfix/probe-enum.py (leaf copy of the probe, APX path -> leaf target dir)

## Issues encountered
- The persistent shell's cwd pointed at a deleted dir (/Volumes/tmp/apwt/t4-stage),
  breaking every terminal call until a `workdir` was passed explicitly.
- Pre-existing fmt style in the new code (matches! guard vs let-else) — fixed with
  cargo fmt.
- The flag arm needed THREE iterations to get the CPython slot semantics exactly:
  (1) pre-unwrapping payloads broke _get_value's own member-partner isinstance probe
  (5 sibling GREENs went RED), (2) plain-Flag members were still caught by the bare
  delegation gate (c19 stayed RED), (3) excluding flag members from delegation for ALL
  ops regressed IntFlag arithmetic (`Q.R + 1`) and Flag bitwise composites (c05/06/08/20
  went RED) — the final shape gates the exclusion on `bitwise` and the delegation
  exclusion on `!bitwise || !a_flag`.
- The `NotImplemented` check needed the Opaque-kind + name shape (the runtime's
  NotImplemented singleton), verified by identity probes against builtins.NotImplemented.
