//! gh #569 — the collections.deque + collections.namedtuple face families
//! from the vendored-stdlib sweep3 divergence list, byte-exact vs the live
//! CPython 3.14.7 oracle.
//!
//! Deque faces (native Opaque face in builtins_modules.rs call_collections):
//! - extendleft: LEFT-prepend in iteration order (first item ends up
//!   rightmost), maxlen trim drops from the RIGHT, kwargs rejected.
//! - insert: out-of-range index CLAMPS to either end (negative beyond-len
//!   -> 0, beyond-len -> len), bool indices coerce, a FULL maxlen deque
//!   raises IndexError('deque already at its maximum size'), kwargs rejected,
//!   arity dialect "insert expected 2 arguments, got N".
//! - copy(): fresh deque, same items AND same maxlen, independent storage,
//!   positional-arg + kwarg rejection dialects.
//! - ctor: the 2-positional maxlen form deque(iter, maxlen), negative bound
//!   ValueError('maxlen must be non-negative'), float bound
//!   TypeError('an integer is required').
//! - index(x[, start[, stop]]) slice-bounded search + miss wording
//!   'deque.index(x): x not in deque'; clear/count arity dialects;
//!   reverse(); eq/ordering elementwise over <items>; type(deque)
//!   .__module__ == 'collections'.
//!
//! Namedtuple faces (native factory marker; the vendored 200-line body's
//! generated-class shape remains the disclosed structural remainder):
//! - rename= fallback ('_N' substitution incl. leading-underscore rows),
//! - defaults= (rightmost-field mapping, str-iterable acceptance, the
//!   >fields TypeError, instantiation fill + _field_defaults),
//! - validation walk (duplicate/keyword/identifier/underscore dialects,
//!   typename + non-str field rows),
//! - instantiation arity/kw error wording + CPython binding ORDER
//!   (overflow -> kw walk -> missing),
//! - _make length validation, _replace TypeError dialect,
//! - class-body rows: __doc__/__slots__/__match_args__/_fields repr/
//!   _field_defaults/__module__ (module= kwarg + auto '__main__').

use std::process::Command;

mod common;

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh569_{}_{}.py", std::process::id(), tag));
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
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

// ---------------------------------------------------------------------------
// Face D1: extendleft ordering + maxlen trim + kwargs rejection
// ---------------------------------------------------------------------------

#[test]
fn gh569_deque_extendleft() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
d = collections.deque([1, 2, 3])
d.extendleft([10, 20, 30])
print('unbounded:', repr(d))
d2 = collections.deque(maxlen=3)
d2.extendleft([1, 2, 3, 4, 5])
print('maxlen:', repr(d2))
d3 = collections.deque()
d3.extendleft('ab')
print('str iter:', repr(d3))
try:
    collections.deque().extendleft(5)
except TypeError as e:
    print('noniter:', repr(str(e)))
try:
    collections.deque().extendleft(it=[1])
except TypeError as e:
    print('kwarg:', repr(str(e)))
try:
    collections.deque().extendleft()
except TypeError as e:
    print('arity:', repr(str(e)))
"#,
        "d1_extendleft",
    );
}

// ---------------------------------------------------------------------------
// Face D2: insert index semantics (clamp, negative, beyond-len, maxlen-full)
// ---------------------------------------------------------------------------

#[test]
fn gh569_deque_insert() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
d = collections.deque([1, 2, 3])
d.insert(1, 'x')
print('mid:', repr(d))
d.insert(99, 'x')
print('beyondlen:', repr(d))
d.insert(-99, 'x')
print('neg beyond:', repr(d))
d.insert(-1, 'x')
print('neg1:', repr(d))
d.insert(0, 'x')
print('zero:', repr(d))
e = collections.deque()
e.insert(5, 'x')
print('empty pos:', repr(e))
e.insert(-5, 'y')
print('empty neg:', repr(e))
f = collections.deque([1, 2, 3], maxlen=3)
try:
    f.insert(1, 'x')
except IndexError as ex:
    print('maxlen full:', repr(str(ex)))
g = collections.deque([1, 2], maxlen=3)
g.insert(0, 'x')
print('maxlen nonfull:', repr(g))
h = collections.deque([1, 2])
h.insert(True, 'x')
print('bool idx:', repr(h))
try:
    collections.deque([1]).insert(1.0, 'x')
except TypeError as ex:
    print('float idx:', repr(str(ex)))
try:
    collections.deque([1]).insert()
except TypeError as ex:
    print('arity 0:', repr(str(ex)))
try:
    collections.deque([1]).insert(0, 'x', 'y')
except TypeError as ex:
    print('arity 3:', repr(str(ex)))
try:
    collections.deque([1]).insert(0, value=2)
except TypeError as ex:
    print('kwarg:', repr(str(ex)))
"#,
        "d2_insert",
    );
}

// ---------------------------------------------------------------------------
// Face D3: copy() type/content/maxlen + arity dialects
// ---------------------------------------------------------------------------

#[test]
fn gh569_deque_copy() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
c = collections.deque([1, 2], maxlen=5)
cc = c.copy()
print('type:', type(cc).__name__, type(cc).__module__)
print('items maxlen:', repr(cc), cc.maxlen)
print('independent:', cc is not c, cc == c)
c.append(3)
print('after append:', repr(cc), repr(c))
print('empty:', repr(collections.deque().copy()))
print('maxlen carried:', collections.deque(maxlen=4).copy().maxlen)
print('maxlen0:', repr(collections.deque(maxlen=0).copy()))
try:
    c.copy(1)
except TypeError as e:
    print('pos arg:', repr(str(e)))
try:
    collections.deque().copy(x=1)
except TypeError as e:
    print('kwarg:', repr(str(e)))
"#,
        "d3_copy",
    );
}

// ---------------------------------------------------------------------------
// Face D4: ctor maxlen forms + index/count/clear/reverse + eq/ordering
// ---------------------------------------------------------------------------

#[test]
fn gh569_deque_ctor_and_rest() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
print('ctor 2pos:', repr(collections.deque([1, 2], 3)))
try:
    collections.deque([1], maxlen=-1)
except ValueError as e:
    print('neg maxlen:', repr(str(e)))
try:
    collections.deque([1], maxlen=1.5)
except TypeError as e:
    print('float maxlen:', repr(str(e)))
print('module:', collections.deque.__module__)
d = collections.deque([1, 2, 1, 2])
print('index start:', d.index(2, 2))
print('index startstop:', d.index(1, 1, 3))
try:
    d.index(9)
except ValueError as e:
    print('index miss:', repr(str(e)))
try:
    collections.deque([1]).count(1, 2)
except TypeError as e:
    print('count extra:', repr(str(e)))
try:
    collections.deque().clear(1)
except TypeError as e:
    print('clear extra:', repr(str(e)))
r = collections.deque([1, 2, 3])
r.reverse()
print('reverse:', repr(r))
print('eq:', collections.deque([1, 2]) == collections.deque([1, 2]))
print('eq lens:', collections.deque([1]) == collections.deque([1, 2]))
print('lt:', collections.deque([1]) < collections.deque([2]))
"#,
        "d4_ctor_rest",
    );
}

// ---------------------------------------------------------------------------
// Face N1: rename= fallback + validation walk dialects
// ---------------------------------------------------------------------------

#[test]
fn gh569_namedtuple_rename_validation() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
print('rename dup:', repr(collections.namedtuple('R', 'a b a', rename=True)._fields))
print('rename num:', repr(collections.namedtuple('R2', 'abc 0def', rename=True)._fields))
print('rename underscore:', repr(collections.namedtuple('U', '_x 0y', rename=True)._fields))
try:
    collections.namedtuple('U2', '_x')
except ValueError as e:
    print('underscore:', repr(str(e)))
try:
    collections.namedtuple('R4', 'if x')
except ValueError as e:
    print('keyword:', repr(str(e)))
try:
    collections.namedtuple('R5', 'x 1y')
except ValueError as e:
    print('ident:', repr(str(e)))
try:
    collections.namedtuple('1bad', 'x')
except ValueError as e:
    print('typename:', repr(str(e)))
try:
    collections.namedtuple('T', [1, 2])
except ValueError as e:
    print('nonstr field:', repr(str(e)))
try:
    collections.namedtuple('Bad2', 'a b a')
except ValueError as e:
    print('dup:', repr(str(e)))
"#,
        "n1_rename_validation",
    );
}

// ---------------------------------------------------------------------------
// Face N2: defaults= kwarg (mapping, iterables, >fields, instantiation fill)
// ---------------------------------------------------------------------------

#[test]
fn gh569_namedtuple_defaults() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
PD = collections.namedtuple('PD', 'x y z', defaults=[8, 9])
try:
    PD()
except TypeError as e:
    print('missing x:', repr(str(e)))
print('fill1:', repr(PD(1)), repr(PD(1, 2, 3)))
print('kw skip:', repr(PD(x=1, z=3)))
print('field_defaults:', repr(PD._field_defaults))
try:
    collections.namedtuple('B1', 'x y', defaults=[1, 2, 3])
except TypeError as e:
    print('more:', repr(str(e)))
print('str iterable:', repr(collections.namedtuple('B5', 'x y', defaults='ab')(1)))
try:
    collections.namedtuple('B4', 'x', defaults=5)
except TypeError as e:
    print('noniter:', repr(str(e)))
PointD = collections.namedtuple('PointD', 'x y', defaults=[9])
try:
    PointD(1, 2, 3)
except TypeError as e:
    print('range form:', repr(str(e)))
print('rightmost:', repr(PointD(1)), repr(PointD(1, 2)))
"#,
        "n2_defaults",
    );
}

// ---------------------------------------------------------------------------
// Face N3: instantiation arity/kw error wording + CPython binding order
// ---------------------------------------------------------------------------

#[test]
fn gh569_namedtuple_arity_errors() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
Point = collections.namedtuple('Point', ['x', 'y'])
try:
    Point(1)
except TypeError as e:
    print('few:', repr(str(e)))
try:
    Point(1, 2, 3)
except TypeError as e:
    print('many:', repr(str(e)))
try:
    Point(a=1, c=2)
except TypeError as e:
    print('unknown kw:', repr(str(e)))
try:
    Point(c=3)
except TypeError as e:
    print('unknown only:', repr(str(e)))
try:
    Point()
except TypeError as e:
    print('empty:', repr(str(e)))
try:
    Point(1, a=2)
except TypeError as e:
    print('multiple:', repr(str(e)))
print('mixed ok:', repr(Point(1, y=2)))
PointD = collections.namedtuple('PointD', 'x y', defaults=[9])
try:
    PointD(1, 2, 3)
except TypeError as e:
    print('range form:', repr(str(e)))
"#,
        "n3_arity_errors",
    );
}

// ---------------------------------------------------------------------------
// Face N4: _make validation + _replace dialect + class-body rows
// ---------------------------------------------------------------------------

#[test]
fn gh569_namedtuple_make_replace_rows() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
P3 = collections.namedtuple('P3', ['a', 'b'], defaults=[1, 2])
print('make:', repr(P3._make([7, 8])))
try:
    P3._make([1])
except TypeError as e:
    print('make arity:', repr(str(e)))
try:
    P3._make(5)
except TypeError as e:
    print('make noniter:', repr(str(e)))
Point = collections.namedtuple('Point', ['x', 'y'])
print('replace:', repr(Point(1, 2)._replace(y=9)))
try:
    Point(1, 2)._replace(z=1)
except TypeError as e:
    print('replace bad:', repr(str(e)))
print('fields repr:', repr(Point._fields))
print('asdict:', repr(Point(1, 2)._asdict()))
print('match args:', repr(Point.__match_args__))
print('doc:', repr(Point.__doc__))
print('module kw:', collections.namedtuple('MK', 'x', module='mymod').__module__)
print('module auto:', collections.namedtuple('MK2', 'x').__module__)
print('typename attrs:', Point.__name__, Point.__module__, Point.__mro__[1].__name__)
print('tuple eq:', Point(1, 2) == (1, 2))
"#,
        "n4_make_replace_rows",
    );
}
