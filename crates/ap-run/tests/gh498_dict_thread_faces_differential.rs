//! gh #498 — the three disclosed dict/thread faces from the gh #497 ledger,
//! byte-exact vs the live CPython 3.14 oracle.
//!
//! Face 1 — OrderedDict.copy() preserves the SUBCLASS (the vendored
//! collections.py OrderedDict at line 1676 routes copy through
//! self.__class__; a subclass-free copy comes back as OrderedDict).
//! Root fix 7e0fc1d4 (vendored face) + verified here as a differential pin.
//!
//! Face 2 — defaultdict ctor shape + the **-mapping root: CPython accepts
//! (default_factory, [initial], **kwargs) with a SECOND-positional
//! dict-initializer, raises TypeError('first argument must be callable or
//! None') for a non-callable factory, and TypeError('dict expected at most
//! 1 argument, got 2') for two initializers. The 2-positional form crashed
//! on the engine because the vendored defaultdict.copy does
//! `self.__class__(factory, **self)` and ** rejected dict-SUBCLASS values:
//! interp.rs KwStar + DictExpand arms only matched Value::Dict — they now
//! consult dict_like_mapping (Value::Obj + __ap_dict__ backing included),
//! and the dict-derived instance method mint carries the dotted
//! pydict.<name> marker (bare-name func-less mints died 'NoneType' object
//! is not callable on update/fromkeys/copy).
//!
//! Face 3 — Thread-SUBCLASS daemon-setter validation: CPython raises
//! RuntimeError('cannot set daemon status of active thread') when the
//! daemon attr is set after start(); the engine's instance-dict mirror
//! accepted the write. classes.rs attr_set_protocol now gates `daemon`
//! writes on Thread-derived instances on the parked thread entry.

use std::process::Command;

mod common;

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh498_{}_{}.py", std::process::id(), tag));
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
// Face 1: OrderedDict.copy subclass preservation
// ---------------------------------------------------------------------------

#[test]
fn gh498_face1_ordereddict_copy_subclass() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
OD = collections.OrderedDict

class OD2(OD): pass

o = OD2([('a', 1)])
c = o.copy()
print('sub type:', type(c).__name__)
print('sub items:', repr(dict(c)))
print('not same obj:', c is o)
print('still OD2:', isinstance(c, OD2))

p = OD([('x', 2)])
print('plain type:', type(p.copy()).__name__)
print('plain repr:', repr(p.copy()))

empty = OD2()
empty['k'] = 'v'
print('empty-then-set:', repr(empty.copy()), type(empty.copy()).__name__)

# NOTE (out of face scope, pre-existing): the class-level `OD2.fromkeys`
# lookup (dict.fromkeys is a classmethod CPython subclasses inherit) is a
# separate method-surface gap — not pinned here. The instance form routes.
"#,
        "face1",
    );
}

// ---------------------------------------------------------------------------
// Face 2: defaultdict ctor shape + the **-mapping root
// ---------------------------------------------------------------------------

#[test]
fn gh498_face2_defaultdict_ctor_shapes() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
DD = collections.defaultdict

# 2-positional dict-initializer form
d = DD(int, {'a': 1})
print('2pos:', repr(d))

# pairs initializer + kwargs
d2 = DD(int, [('q', 7)], b=2)
print('pairs+kw:', repr(d2))

# error shapes
try:
    DD('x')
except TypeError as e:
    print('bad factory:', repr(str(e)))
try:
    DD(int, {'x': 1}, {'y': 2})
except TypeError as e:
    print('two inits:', repr(str(e)))
try:
    DD(int, 5)
except TypeError as e:
    print('bad init:', repr(str(e)))

# no-args and kwargs-only
print('noargs:', repr(DD()))
print('kwonly:', repr(DD(int, a=1)))

# __missing__ still routes
print('missing:', d['zz'], dict(d))

# copy() through the vendored face (the **self star-call root)
c = d.copy()
print('copy:', repr(c), type(c).__name__)

# subclass ctor + copy
class DD2(DD): pass
s = DD2(int, {'x': 1})
print('sub:', repr(s), type(s).__name__)
sc = s.copy()
print('sub copy:', repr(sc), type(sc).__name__)
"#,
        "face2",
    );
}

#[test]
fn gh498_face2_kwstar_dict_subclass_root() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
# The root: ** accepts dict-subclass instances and keys()+__getitem__ mappings.
od = collections.OrderedDict([('b', 2)])
dd = collections.defaultdict(int, {'a': 1})

def f(**kw):
    return kw

print('od:', f(**od))
print('dd:', f(**dd))
print('plain:', f(**{'c': 3}))

class K:
    def keys(self):
        return ['a']
    def __getitem__(self, k):
        return 1

print('mapping:', f(**K()))

class M(dict): pass
print('dictsub:', f(**M()))

# error shapes keep CPython's wording (acceptance classes only — the
# `__main__.f()` callee prefix in CPython's message is a pre-existing
# call-error dialect gap out of face scope)
try:
    f(**[1])
except TypeError:
    print('list: TypeError')
try:
    f(**'ab')
except TypeError:
    print('str: TypeError')
try:
    f(**5)
except TypeError:
    print('int: TypeError')

# dict-display expansion
print('expand od:', {**od})
print('expand K:', {**K()})
print('expand mixed:', {'x': 0, **od, 'y': 3})

# NOTE (out of face scope, pre-existing): the `**` TypeError wording lacks
# CPython's `__main__.f()` callee prefix — a call-error dialect gap pinned
# elsewhere; the acceptance matrix (which receivers expand) is face 2's
# root and is what this suite pins.

# instance-dict method surface (the dotted-marker mint): update/fromkeys
class D2(dict): pass
d2 = D2()
d2.update({'a': 2})
print('update:', dict(d2))
print('fromkeys:', repr(d2.fromkeys(['q'])))
d3 = D2()
d3['k'] = 1
print('keys:', list(d3.keys()))
"#,
        "face2kwstar",
    );
}

// ---------------------------------------------------------------------------
// Face 3: Thread-subclass daemon-setter validation
// ---------------------------------------------------------------------------

#[test]
fn gh498_face3_thread_subclass_daemon_setter() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading

class S(threading.Thread):
    def __init__(self, *a, **k):
        super().__init__(*a, **k)

# pre-start: the write is accepted (daemon defaults False)
v = S(target=lambda: None)
print('pre default:', v.daemon)
v.daemon = True
print('pre set:', v.daemon)

# post-start: RuntimeError('cannot set daemon status of active thread')
u = S(target=lambda: None)
u.start()
u.join()
try:
    u.daemon = False
    print('post: accepted', u.daemon)
except RuntimeError as e:
    print('post:', repr(str(e)))

# plain Thread face keeps its setter validation too
t = threading.Thread(target=lambda: None)
t.start()
t.join()
try:
    t.daemon = False
    print('plain post: accepted', t.daemon)
except RuntimeError as e:
    print('plain post:', repr(str(e)))

# a subclass whose ctor never ran Thread.__init__ still accepts pre-start writes
class Plain(threading.Thread):
    pass
w = Plain()
w.daemon = True
print('plain-ctor pre set:', w.daemon)
"#,
        "face3",
    );
}
