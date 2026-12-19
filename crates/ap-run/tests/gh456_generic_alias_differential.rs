//! gh #456 — PEP 585 builtin generic aliases (types.GenericAlias),
//! byte-exact differential vs the live CPython 3.14 oracle.
//!
//! The wall (T4, behind #457): `type.__getitem__` minted an alias that
//! WRAPPED the multi-arg subscript tuple as ONE `__args__` element
//! (`dict[str,int].__args__ == ((str,int),)`), typed it `_GenericAlias`
//! (CPython: GenericAlias), and fell to the generic object-at-0x repr.
//! pydantic's `_get_first_two_args_or_any` then died with
//! "Expected two type arguments for <class 'dict'>, got 1" on
//! fastapi/openapi/models.py. Fix at the methods.rs Type arm: FLATTEN the
//! args, name the mint "GenericAlias", park repr `dict[str, int]`, carry
//! __parameters__ (empty when concrete). The typing.Dict path is
//! untouched (typing._GenericAlias placeholder preserved).
//!
//! GATE: >=8 differential cases, stdout byte-exact vs the oracle.

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    // Mask 0x… addresses on both sides (legacy inert shapes).
    let s = String::from_utf8_lossy(b).into_owned();
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && bytes[i + 1] == b'x' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xADDR");
                i = j;
                continue;
            }
        }
        out.push(s[i..].chars().next().unwrap());
        i += s[i..].chars().next().unwrap().len_utf8();
    }
    out
}

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh456_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

#[test]
fn gh456_args_flatten_1_arg() {
    assert_differential(
        r"
a = list[int]
print(len(a.__args__), a.__args__)
print(type(a).__name__, repr(a), str(a))
print(a.__origin__)
",
        "one_arg",
    );
}

#[test]
fn gh456_args_flatten_2_arg() {
    assert_differential(
        r"
a = dict[str, int]
print(len(a.__args__), a.__args__)
print(type(a).__name__, repr(a))
print(a.__origin__)
",
        "two_arg",
    );
}

#[test]
fn gh456_args_flatten_3_arg() {
    assert_differential(
        r"
import collections
a = tuple[int, str, float]
print(len(a.__args__), a.__args__, repr(a))
b = collections.abc.Callable[[int], str] if False else dict[str, int, list[int]]
print(len(b.__args__), repr(b))
",
        "three_arg",
    );
}

#[test]
fn gh456_nested_alias() {
    assert_differential(
        r"
a = dict[str, list[int]]
print(repr(a), len(a.__args__))
print(repr(a.__args__[1]), a.__args__[1].__args__)
print(a.__origin__ is dict, a.__args__[1].__origin__ is list)
",
        "nested",
    );
}

#[test]
fn gh456_type_name_and_origin_face() {
    assert_differential(
        r"
a = dict[str, int]
t = type(a)
print(t.__name__, repr(t))
print(a.__parameters__)
import types
print(t is types.GenericAlias if hasattr(types, 'GenericAlias') else 'skip')
",
        "typeface",
    );
}

#[test]
fn gh456_get_args_origin_typing_surface() {
    assert_differential(
        r"
import typing
a = dict[str, int]
print(typing.get_args(a))
print(typing.get_origin(a) is dict)
b = typing.Dict[str, int]
print(len(b.__args__), repr(b), type(b).__name__)
print(typing.get_args(b), typing.get_origin(b) is dict)
",
        "typing_surface",
    );
}

#[test]
fn gh456_isinstance_rejects_parameterized() {
    assert_differential(
        r"
for expr in ('isinstance({}, dict[str, int])', 'issubclass(dict, list[int])'):
    try:
        eval(expr)
        print(expr, 'NO RAISE')
    except TypeError as e:
        print(type(e).__name__ + ':', e)
",
        "isinstance",
    );
}

#[test]
fn gh456_alias_call_constructs_origin() {
    // CPython: dict[str,int]() constructs a plain dict (origin call).
    assert_differential(
        r"
a = dict[str, int]
inst = a()
print(type(inst).__name__, inst)
l = list[int]
print(l([1,2]))
",
        "alias_call",
    );
}

#[test]
fn gh456_equality_and_hash() {
    assert_differential(
        r"
a = dict[str, int]
b = dict[str, int]
print(a == b, a is b)
print(hash(a) == hash(b))
print(a != list[int])
print(a == list[int])
",
        "eqhash",
    );
}

#[test]
fn gh456_pep604_union_still_works() {
    // The alias mint must not have broken the `X | Y` union face.
    // (type(int|None).__name__ == 'UnionType' is the pre-existing tip face
    // — the oracle's vendored-types name is a separate, documented skew;
    // this pin guards the REPR face only, which the alias change touched
    // nothing of.)
    assert_differential(
        r"
u = int | None
print(repr(u))
v = dict[str, int]
print(repr(v | None))
print(repr(None | int))
",
        "union",
    );
}

/// gh #459 (leaf sl-t4fwd): string forward-ref args ride the PEP 585 alias
/// AS-IS (CPython generic_alias.c stores non-type args verbatim — the
/// issue's convert-at-mint hypothesis was DISPROVEN against the live 3.14
/// oracle). The wall was the __unpacked__ member (typing._eval_type:470
/// reads it unguarded) + the silently-truncating tuple(genexp) collector
/// that hid the raise. Pins here lock the alias FACE; the consumption
/// behavior is pinned in gh459_fwdref_alias_differential.rs.
#[test]
fn gh459_str_arg_rides_raw() {
    assert_differential(
        r"
a = dict[str, 'X']
print(a.__args__, len(a.__args__), type(a.__args__[1]).__name__)
print(repr(a))
import typing
print(typing.get_args(a))
b = list[int, 'Y', str]
print(b.__args__, len(b.__args__))
print(a.__unpacked__, a.__typing_unpacked_tuple_args__, a.__parameters__)
",
        "fwd_raw",
    );
}

/// gh #459: types.GenericAlias(origin, args) ctor (typing._eval_type
/// re-mints through it) mints the identical face as origin[args].
#[test]
fn gh459_types_generic_alias_ctor() {
    assert_differential(
        r"
import types
g = types.GenericAlias(dict, (str, 'X'))
print(repr(g), g.__args__, g.__unpacked__)
s = dict[str, 'X']
print(repr(s) == repr(g), s.__args__ == g.__args__, type(g).__name__)
h = types.GenericAlias(list, int)
print(repr(h), h.__args__)
",
        "ga_ctor",
    );
}
