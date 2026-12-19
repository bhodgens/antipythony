// gh #459: PEP 585 alias forward-ref consumption face + tuple(genexp)
// exception propagation — differential vs the live oracle (same
// assert_differential shape as gh456_generic_alias_differential.rs).

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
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
    let tmp = std::env::temp_dir().join(format!("ap_gh459_{}_{}.py", std::process::id(), tag));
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

/// The #459 wall shape: pydantic's exact consumption chain (get_args ->
/// ForwardRef conversion via nested generator expressions) over
/// dict[str, 'X'] must NOT collapse the args tuple.
#[test]
fn gh459_pydantic_args_chain_two_elements() {
    assert_differential(
        r"
import types, typing
from typing import ForwardRef
a = dict[str, 'SchemaOrBool']
raw = typing.get_args(a)
args = (ForwardRef(x) if isinstance(x, str) else x for x in raw)
final = tuple(x if not isinstance(x, ForwardRef) else 'R' for x in args)
print(len(raw), len(final), final[0] is str, final[1])
print(repr(a.__args__), len(a.__args__))
print(repr(a))
",
        "args_chain",
    );
}

/// __unpacked__ / __typing_unpacked_tuple_args__ member face on a minted
/// PEP 585 alias (typing._eval_type reads t.__unpacked__).
#[test]
fn gh459_unpacked_member_face() {
    assert_differential(
        r"
a = dict[str, int]
print(a.__unpacked__, a.__typing_unpacked_tuple_args__)
b = list[int, 'X'].__unpacked__
print(b)
print(getattr(dict[str, int], '__unpacked__', 'MISS'))
",
        "unpacked_face",
    );
}

/// tuple(genexp) with a raising body PROPAGATES (was silently truncated to
/// the pre-raise partial — the collapse that hid #459 behind a
/// "Expected two type arguments" TypeError).
#[test]
fn gh459_tuple_genexpr_raise_propagates() {
    assert_differential(
        r"
def boom(x):
    raise ValueError('boom ' + str(x))
try:
    print(tuple(boom(x) if x == 2 else x for x in (1, 2, 3)))
    print('NO RAISE')
except ValueError as e:
    print('PROP', e)
try:
    print(set(boom(x) if x == 2 else x for x in (1, 2, 3)))
    print('NO RAISE SET')
except ValueError as e:
    print('PROP SET', e)
try:
    print(dict((boom(x) if x == 2 else x, 1) for x in (1, 2, 3)))
    print('NO RAISE DICT')
except ValueError as e:
    print('PROP DICT', e)
try:
    print(''.join(boom(x) if x == 2 else str(x) for x in (1, 2, 3)))
    print('NO RAISE JOIN')
except ValueError as e:
    print('PROP JOIN', e)
try:
    print(sorted(boom(x) if x == 2 else x for x in (3, 2, 1)))
    print('NO RAISE SORTED')
except ValueError as e:
    print('PROP SORTED', e)
# StopIteration from the body stays EXHAUSTION (PEP 479: a bare StopIteration
# inside the generator body becomes RuntimeError at the yield site; here the
# body only stops) — exhaustion must remain silent.
g = (x for x in (1, 2, 3))
print('exhaust', tuple(g), tuple(g))
",
        "genexp_raise",
    );
}

/// List(generator) — the materialized even-id iterator table path — keeps
/// propagating body raises (regression guard for the sibling lane).
#[test]
fn gh459_generator_function_raise_via_tuple() {
    assert_differential(
        r"
def gen():
    yield 1
    raise KeyError('k')
    yield 3
try:
    print(tuple(gen()))
    print('NO RAISE')
except KeyError as e:
    print('PROP KeyError', e)
",
        "genfunc_raise",
    );
}
