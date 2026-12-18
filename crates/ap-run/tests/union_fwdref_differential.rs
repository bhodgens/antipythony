// gh #467: Union/PEP 604 string args must convert to ForwardRef posture.
// The sl-464 T4-ladder probe measured `Union['Header', Reference]`
// resolving on ours to str | Reference — the raw str riding __args__ and
// later mis-resolving (fastapi/pydantic deferred-model path behind the
// #463 NameError posture). CPython truth (3.14.7, live oracle):
// typing._type_check's _type_convert wraps str args in ForwardRef at
// union-construction time; our engine-built unions (methods.rs BuiltinFn
// "Union" subscript + interp.rs BitOr arms) bypass the vendored
// _type_check entirely — make_union_pub IS the conversion site.
//
// Rows pinned here (all measured against /opt/homebrew/bin/python3.14):
// 1. Union str-arg posture: __args__ member kinds + repr.
// 2. PEP 604 pipe shapes: ForwardRef|int / int|ForwardRef (bare 'X'|int
//    still TypeErrors — oracle).
// 3. Nested/flatten + dedup + single-arm collapse (Union[int,int] IS int).
// 4. get_args/get_origin byte rows.
// 5. _eval_type resolve (ns has X) / defer (empty ns -> NameError).
// 6. isinstance sequential non-type-member TypeError posture.
// 7. equality: Union[int,'X'] == Union[int,ForwardRef('X')].
//
// Differential vs the live python3.14 oracle, same assert_differential
// shape as fwdref_namespace_differential.rs.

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
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.replace("/var/folders", "<TMP>")
        .replace("/tmp", "<TMP>")
        .replace("TEMPDIR", "<TMP>")
}

/// Run `src` through BOTH interpreters from the same CWD and compare
/// normalized stdout. Both sides must exit 0 (every case self-contains its
/// exception handling so a divergence shows as stdout text, never a
/// nonzero exit).
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("ap_gh467_{}_{}", std::process::id(), tag));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let tmp = dir.join("case.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .current_dir(&dir)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(
        Command::new(common::ap_run_eval_bin())
            .arg(&tmp)
            .current_dir(&dir),
    );
    assert!(
        expected.status.success(),
        "[{tag}] oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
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
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn t1_union_str_arg_posture() {
    // Union['X', int]: the str arg CONVERTS to ForwardRef at subscription
    // (measured conversion site make_union_pub); __args__ member kinds,
    // repr, and the not-a-raw-str check are the truth-table rows.
    assert_differential(
        r#"
import typing
u = typing.Union['X', int]
print('args kinds:', [type(a).__name__ for a in u.__args__])
print('repr:', repr(u))
print('args0 is str:', type(u.__args__[0]) is str)
print('arg0 fwd_arg:', getattr(u.__args__[0], '__forward_arg__', 'NOFWD'))
print('get_args kinds:', [type(a).__name__ for a in typing.get_args(u)])
o = typing.Optional['Y']
print('optional kinds:', [type(a).__name__ for a in o.__args__])
print('optional repr:', repr(o))
"#,
        "strposture",
    );
}

#[test]
fn t2_pep604_pipe_shapes() {
    // PEP 604 pipe posture: ForwardRef arms join `|` (annotationlib
    // __or__/__ror__); a BARE 'X' | int still TypeErrors (str is not a
    // type — oracle-pinned); repr of mixed pipes byte-exact.
    assert_differential(
        r#"
import typing
fr = typing.ForwardRef('X')
print('fr|int:', repr(fr | int))
print('int|fr:', repr(int | fr))
print('fr|None:', repr(fr | None))
print('fr|fr2:', repr(fr | typing.ForwardRef('Y')))
for bad in (lambda: 'X' | int, lambda: int | 'X'):
    try:
        bad()
        print('bare pipe: NO RAISE')
    except TypeError as e:
        print('bare pipe TypeError:', 'unsupported operand' in str(e))
print('pipe args kinds:', [type(a).__name__ for a in (int | fr).__args__])
"#,
        "pipe604",
    );
}

#[test]
fn t3_flatten_dedup_collapse() {
    // Union-constructor normalization: nested unions flatten,
    // equal members dedup BY EQUALITY (ForwardRef.__eq__ governs:
    // Union['X','X',int] -> one FR arm), and a single surviving arm
    // COLLAPSES (Union[int,int] IS int; Union['X'] IS the ForwardRef).
    assert_differential(
        r#"
import typing
print('nested:', typing.Union['X', typing.Union['Y', int]].__args__)
print('pipe chain kinds:', [type(a).__name__ for a in (int | str | 'Z').__args__])
print('pipe chain repr:', repr(int | str | 'Z'))
print('dedup:', typing.Union[int, 'X', int].__args__)
print('dedup fr:', typing.Union['X', 'X', int].__args__)
c = typing.Union[int, int]
print('collapse int is int:', c is int)
p = typing.Union['X']
print('collapse str:', type(p).__name__, repr(p))
try:
    typing.Union[()]
    print('empty: NO RAISE')
except TypeError as e:
    print('empty raises:', str(e))
print('opt opt:', repr(typing.Optional[typing.Optional[int]]))
print('opt union kinds:', [type(a).__name__ for a in typing.Optional[typing.Union['X', int]].__args__])
"#,
        "norm",
    );
}

#[test]
fn t4_get_args_origin() {
    // typing.get_args/get_origin ride the converted __args__ (no raw str
    // leaks) and __origin__ stays the Union special form.
    assert_differential(
        r#"
import typing
u = typing.Union['X', int]
print('get_args:', typing.get_args(u))
print('origin is Union:', typing.get_origin(u) is typing.Union)
print('origin repr:', repr(typing.get_origin(u)))
d = dict[str, 'W']
print('pep585 raw str arg kept:', [type(a).__name__ for a in d.__args__])
ld = typing.List[int]['V'] if False else typing.Dict[str, 'V']
print('typing.Dict kinds:', [type(a).__name__ for a in ld.__args__])
print('str repr:', repr(typing.get_args(u)[0]))
print('eq args:', typing.get_args(u) == (typing.ForwardRef('X'), int))
"#,
        "argsorigin",
    );
}

#[test]
fn t5_eval_type_resolve_defer() {
    // _eval_type posture (the #463-closed pydantic chain): empty ns
    // RAISES NameError (model deferral), a ns that defines X RESOLVES the
    // arm, and resolve keeps the union shape.
    assert_differential(
        r#"
import typing
u = typing.Union['X', int]
try:
    r = typing._eval_type(u, {}, {})
    print('empty ns:', repr(r))
except NameError as e:
    print('empty ns NameError:', str(e))
r = typing._eval_type(u, {'X': str}, {})
print('resolved:', repr(r), [type(a).__name__ for a in r.__args__])
print('resolved args:', r.__args__)
v = typing._eval_type(typing.Union[int, str], {}, {})
print('no-fwd passthrough:', repr(v))
try:
    typing._eval_type(typing.List['Q'], {}, {})
    print('list Q: NO RAISE')
except NameError as e:
    print('list Q NameError:', str(e))
"#,
        "evaltype",
    );
}

#[test]
fn t6_isinstance_sequential() {
    // CPython isinstance over a union walks members SEQUENTIALLY and the
    // non-type (ForwardRef) member raises the arg-2 TypeError the moment
    // it is reached: int-first matches before the FR arm (True), str-
    // subject never matches int and hits the FR arm (raises).
    assert_differential(
        r#"
import typing
fr = typing.ForwardRef('X')
u = typing.Union['X', int]
def probe(label, fn):
    try:
        print(label, fn())
    except TypeError as e:
        print(label, 'TypeError:', str(e)[:44])
probe('5 in Union[X,int]:', lambda: isinstance(5, u))
probe('a in Union[X,int]:', lambda: isinstance('a', u))
probe('5 in int|fr:', lambda: isinstance(5, int | fr))
probe('a in int|fr:', lambda: isinstance('a', int | fr))
probe('5 in fr-direct:', lambda: isinstance(5, fr))
print('None in int|None:', isinstance(None, int | None))
print('u isinstance Union:', isinstance(u, typing.Union))
print('tuple (fr,int):', end=' ')
try:
    print(isinstance(5, (fr, int)))
except TypeError:
    print('TypeError')
print('tuple (int,fr):', isinstance(5, (int, fr)))
print('issub int int|fr:', issubclass(int, int | fr))
print('issub str int|fr:', end=' ')
try:
    print(issubclass(str, int | fr))
except TypeError:
    print('TypeError')
print('issub int Union[Q,int]:', end=' ')
try:
    print(issubclass(int, typing.Union['Q', int]))
except TypeError:
    print('TypeError')
"#,
        "isinst",
    );
}

#[test]
fn t7_equality_and_repr_full() {
    // Equality: the str-arg union EQUALS the explicit-ForwardRef union
    // (CPython compares __args__), repr renders ForwardRef('X') (not
    // object-at-0x, not the raw quoted str).
    assert_differential(
        r#"
import typing
u1 = typing.Union['X', int]
u2 = typing.Union[typing.ForwardRef('X'), int]
print('eq:', u1 == u2)
print('eq pipe:', u1 == (typing.ForwardRef('X') | int))
print('repr eq:', repr(u1) == repr(u2))
print('repr:', repr(u1))
print('args eq:', u1.__args__ == u2.__args__)
print('int str eq:', typing.Union[int, str] == (int | str))
print('neq:', typing.Union[int, str] != (int | bytes))
import dataclasses
class Header: pass
u3 = typing.Union['Header', str]
print('model-like kinds:', [type(a).__name__ for a in u3.__args__])
print('model-like repr:', repr(u3))
try:
    typing._eval_type(u3, {}, {})
    print('model defer: NO RAISE')
except NameError:
    print('model defer: NameError (pydantic defers)')
r = typing._eval_type(u3, {'Header': Header}, {})
print('model resolved:', repr(r))
"#,
        "eqrepr",
    );
}

#[test]
fn t8_none_arm_collapse_normalization() {
    // gh #484: CPython's _type_check converts None -> NoneType BEFORE the
    // single-arm collapse decision, so `Union[None]` collapses to the
    // NoneType CLASS (`<class 'NoneType'>`, a real type face), never the
    // raw value None. RED on tip pre-fix: repr answered `None` and
    // `type(Union[None])` answered NoneType (it WAS None). `Union[None,
    // None]` dedups to one NoneType arm and collapses the same way.
    assert_differential(
        r#"
import typing
u = typing.Union[None]
print('repr:', repr(u))
# NOTE: `type(u) is type` stays un-pinned — AP has an engine-wide
# pre-existing type(X) is type identity gap (type(int) is type is
# False on tip pre-fix, unrelated to #484). The type-face check that
# IS in-scope (u is a CLASS, not the value None) rides below.
print('is NoneType:', u is type(None))
print('metaname:', type(u).__name__)
print('nn:', repr(typing.Union[None, None]))
print('nn is NoneType:', typing.Union[None, None] is type(None))
print('nn args:', typing.get_args(typing.Union[None, None]))
print('nested none:', repr(typing.Union[None, typing.Union[int, None]]))
c = typing.Union[int]
print('collapse int is int:', c is int)
f = typing.ForwardRef('X')
print('collapse fr:', type(typing.Union[f]).__name__)
print('get_args single:', typing.get_args(typing.Union[None]))
print('mro visible:', type(typing.Union[None]).__mro__ is not None)
print('None in Union[None]:', isinstance(None, typing.Union[None]))
print('5 in Union[None]:', isinstance(5, typing.Union[None]))
print('opt none:', repr(typing.Optional[None]))
"#,
        "nonecollapse",
    );
}

#[test]
fn t9_dedup_eq_raise_propagation() {
    // gh #485: the dedup-by-== pass must PROPAGATE a member __eq__ raise
    // (CPython exits `Union[int, Weird()]` with the member's exception —
    // measured 3.14.7). Pre-fix, `.unwrap_or(false)` discarded the Flow:
    // the union built silently. Both arm orders are pinned (int-first
    // hits the reflected dispatch; Weird-first hits the direct slot).
    assert_differential(
        r#"
import typing
class Weird:
    def __eq__(self, other): raise ValueError('eq-boom')
    def __hash__(self): return 1
class Weird2:
    def __eq__(self, other): raise TypeError('type-boom')
for label, thunk in (
    ('int-first', lambda: typing.Union[int, Weird()]),
    ('inst-first', lambda: typing.Union[Weird(), int]),
    ('mid-arm', lambda: typing.Union[int, Weird2(), str]),
):
    try:
        u = thunk()
        print(label, 'NO RAISE', repr(u))
    except Exception as e:
        print(label, type(e).__name__, e)
# non-raising dedup posture unchanged (Union[int,int] collapses,
# ForwardRef arms still dedup by equality)
print('dedup stays:', typing.Union[int, 'X', int].__args__)
print('collapse stays:', typing.Union[int, int] is int)
def probe(label, thunk):
    try:
        print(label, thunk())
    except Exception as e:
        print(label, type(e).__name__, e)
class Normal:
    def __eq__(self, other): return isinstance(other, Normal)
    def __hash__(self): return 2
n1, n2 = Normal(), Normal()
probe('normal arms:', lambda: typing.Union[n1, n2])
# bool-arm repr divergence (oracle `int | True` vs AP `int | bool`) is
# PRE-EXISTING engine-wide (arm_repr renders primitives by type_name) and
# out of #485's lane — pin only the dedup SHAPE, not the repr face.
probe('bool arm args:', lambda: typing.Union[int, True].__args__)
"#,
        "eqraise",
    );
}

#[test]
fn t10_optional_vs_union_cross_mint_equality() {
    // gh #491 (regression from the #467 union-eq early return):
    // `typing.Optional[int] == typing.Union[int, None]` answers True on the
    // oracle and on pre-#467 base, but the slice_parts-only union-eq arm
    // compared an Optional-minted marker (arms parked under a different
    // shape) against a marker-minted one and short-circuited to False.
    // RED on tip a85f93c7 release binary (s026 corpus row went NEW-red);
    // the same lane's #484/#485 union-eq work restores the comparison for
    // both park shapes. Rows: cross-mint equality (both operand orders),
    // Optional-vs-PEP604, the s026 discriminating matrix, and repr/args
    // sanity on both mints.
    assert_differential(
        r#"
import typing
x = typing.Optional[int]
y = typing.Union[int, None]
z = int | None
print('x==y:', x == y, 'y==x:', y == x)
print('x==z:', x == z, 'y==z:', y == z)
class C: pass
a = typing.Union[C, None]
b = typing.Optional[C]
print('C rows:', a == b, b == a)
print('opt of opt:', typing.Optional[typing.Optional[int]] == typing.Union[int, None])
print('opt opt eq:', typing.Optional[int] == typing.Optional[int])
print('args eq:', x.__args__ == y.__args__)
print('args iseq:', all(p is q for p, q in zip(x.__args__, y.__args__)))
print('origin eq:', x.__origin__ is y.__origin__)
print('repr eq:', repr(x) == repr(y))
print('repr:', repr(x))
print('neq rows:', typing.Optional[int] == typing.Optional[str], typing.Optional[int] != typing.Union[int, None])
print('get_args:', typing.get_args(x), typing.get_args(y))
print('isinst:', isinstance(None, x), isinstance(None, y))
"#,
        "optunion-eq",
    );
}
