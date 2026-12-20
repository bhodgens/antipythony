//! gh #445 / #468 / #469 attr-protocol singles — byte-exact differential vs
//! the live CPython 3.14 oracle (attrs_faces_differential.rs harness shape).
//!
//! SINGLE #445 — instance __dict__ assignment REBINDS the instance namespace:
//! `c.__dict__ = d` swaps the store (identity, liveness, old-keys eviction,
//! non-dict TypeError) and `object.__setattr__(c, '__dict__', d)` is the SAME
//! slot write. Divergence family: parking under the '__dict__' attrs key.
//!
//! SINGLE #468 — property (data descriptor) precedence on __slots__ classes:
//! a slot-class property setter runs (CPython routes tp_descr_set BEFORE the
//! slots membership check); the setter body's own stores follow the same
//! discipline (slot member store via object.__setattr__, slot-shadowed
//! class-dict names raise the "'T' object attribute 'n' is read-only"
//! dialect, unknown names the no-__dict__ dialect — with .name/.obj).
//!
//! SINGLE #469 — namedtuple field writes REJECT with AttributeError
//! "can't set attribute" carrying .name/.obj; generated-NT instances have NO
//! __dict__ (read/del/set/delattr dialects all carry the face); class-stmt
//! subclasses keep the plain type() dict.
//!
//! GATE: differential rows, stdout+stderr byte-exact vs the oracle, exit
//! codes equal, live-spawned reference (no baked-in expectations).

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-445s-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("gh445_attr_singles_differential.rs: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("gh445_attr_singles_differential.rs: write");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let (ref_out, ref_err, ref_rc) = run_reference(py, src);
    for tier in ["0", "bytecode"] {
        let (ap_out, ap_err, ap_rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        assert_eq!(
            String::from_utf8_lossy(&ap_out),
            String::from_utf8_lossy(&ref_out),
            "[{name} tier {tier}] stdout diverges from CPython 3.14\n--- source ---\n{src}"
        );
        assert_eq!(
            String::from_utf8_lossy(&ap_err),
            String::from_utf8_lossy(&ref_err),
            "[{name} tier {tier}] stderr diverges from CPython 3.14\n--- source ---\n{src}"
        );
        assert_eq!(
            ap_rc, ref_rc,
            "[{name} tier {tier}] exit code diverges\n--- source ---\n{src}"
        );
    }
}

// ===========================================================================
// SINGLE #445 — __dict__ assignment REBINDS the instance namespace
// ===========================================================================

#[test]
fn gh445_dict_assign_rebinds() {
    common::interpreter_gate();
    check(
        "445-rebind",
        r#"
class C: pass
c = C()
c.a = 1
d = c.__dict__
print("initial:", d)
d['x'] = 1
print("live-through-d:", c.x)
nd = {'y': 2}
c.__dict__ = nd
print("rebound-y:", c.y)
print("identity:", c.__dict__ is nd)
nd['z'] = 3
print("new-dict-live:", c.z)
print("old-evicted:", hasattr(c, 'a'), hasattr(c, 'x'))
print("vars:", vars(c))
try:
    c.__dict__ = 42
except TypeError as e:
    print("non-dict:", e)
class Sub(C): pass
s = Sub()
s.__dict__ = {'q': 7}
print("sub rebind:", s.q)
"#,
    );
}

#[test]
fn gh445_object_setattr_dict_slot() {
    common::interpreter_gate();
    check(
        "445-marker-rebind",
        r#"
class C: pass
c = C()
nd = {'y': 2}
object.__setattr__(c, '__dict__', nd)
print("marker identity:", c.__dict__ is nd)
nd['z'] = 3
print("marker live:", c.z)
try:
    object.__setattr__(c, '__dict__', 5)
except TypeError as e:
    print("marker non-dict:", e)
class S:
    __slots__ = ()
s = S()
try:
    s.__dict__ = {}
except AttributeError as e:
    print("slots set-dict:", e, getattr(e, 'name', 'MISS') == '__dict__', e.obj is s)
try:
    object.__setattr__(s, '__dict__', {})
except AttributeError as e:
    print("slots marker-dict:", e, getattr(e, 'name', 'MISS') == '__dict__', e.obj is s)
"#,
    );
}

// ===========================================================================
// SINGLE #468 — property setter precedence on __slots__ classes
// ===========================================================================

#[test]
fn gh468_property_setter_on_slots() {
    common::interpreter_gate();
    check(
        "468-prop-slots",
        r#"
class P:
    __slots__ = ('_x',)
    @property
    def x(self): return self._x
    @x.setter
    def x(self, v): self._x = v
p = P()
p.x = 1
print("slot-prop set:", p.x)
class S:
    __slots__ = ('n',)
s = S()
s.n = 1
print("plain slot store:", s.n)
del s.n
print("slot del ok")
class Child(S):
    @property
    def n(self): return self._v
    @n.setter
    def n(self, v): self._v = v
c = Child()
c.n = 2
print("child property beats slot:", c.n)
class NoSet:
    __slots__ = ()
    @property
    def p(self): return 1
w = NoSet()
try:
    w.p = 2
except AttributeError as e:
    print("no-setter:", e, getattr(e, 'name', 'MISS'), getattr(e, 'obj', None) is None)
"#,
    );
}

#[test]
fn gh468_setattr_slot_discipline_via_marker() {
    common::interpreter_gate();
    check(
        "468-marker-discipline",
        r#"
class S2:
    __slots__ = ()
    _q = 5
s2 = S2()
try:
    object.__setattr__(s2, '_q', 2)
except AttributeError as e:
    print("shadowed readonly:", e, getattr(e, 'name', 'MISS'), getattr(e, 'obj', None) is None)
class T3:
    __slots__ = ()
t3 = T3()
try:
    object.__setattr__(t3, 'zz', 1)
except AttributeError as e:
    print("no-dict:", e, getattr(e, 'name', 'MISS') == 'zz', getattr(e, 'obj', None) is t3)
class D:
    __slots__ = ('s',)
d = D()
object.__setattr__(d, 's', 9)
print("marker slot store:", d.s)
class Setter:
    __slots__ = ('_x',)
    @property
    def x(self): return self._x
    @x.setter
    def x(self, v): object.__setattr__(self, '_x', v)
st = Setter()
st.x = 5
print("setter-body marker store:", st.x)
"#,
    );
}

// ===========================================================================
// SINGLE #469 — namedtuple field writes reject + no-__dict__ face
// ===========================================================================

#[test]
fn gh469_namedtuple_field_writes() {
    common::interpreter_gate();
    check(
        "469-nt-writes",
        r#"
import collections
NT = collections.namedtuple("NT", "a b")
nt = NT(1, 2)
def show(label, fn):
    try:
        fn()
        print(label, "NO-RAISE")
    except AttributeError as e:
        print(label, repr(str(e)), getattr(e, 'name', 'MISS'), type(getattr(e, 'obj', None)).__name__)
print("read:", nt.a, nt.b)
show("set-field", lambda: setattr(nt, 'a', 5))
show("del-field", lambda: delattr(nt, 'b'))
show("set-nonfield", lambda: setattr(nt, 'foo', 1))
try:
    nt.a = 9
except AttributeError as e:
    print("assign:", repr(str(e)), e.name, e.obj is nt)
print("after:", tuple(nt))
class Sub(NT): pass
sp = Sub(3, 4)
show("sub-set-field", lambda: setattr(sp, 'a', 9))
print("sub read:", sp.a)
"#,
    );
}

#[test]
fn gh469_namedtuple_no_dict_face() {
    common::interpreter_gate();
    check(
        "469-nt-nodict",
        r#"
import collections
NT = collections.namedtuple("NT", "a b")
nt = NT(1, 2)
try:
    nt.__dict__
except AttributeError as e:
    print("plain read:", repr(str(e)), e.name == '__dict__', e.obj is nt)
try:
    object.__getattribute__(nt, '__dict__')
except AttributeError as e:
    print("slot read:", repr(str(e)), e.name, e.obj is nt)
try:
    nt.__dict__ = {}
except AttributeError as e:
    print("assign:", repr(str(e)), e.name, e.obj is nt)
try:
    vars(nt)
except TypeError as e:
    print("vars:", e)
class Sub(NT): pass
sp = Sub(3, 4)
print("sub has dict:", hasattr(sp, '__dict__'))
sp.extra = 9
print("sub extra:", sp.extra, sp.a, sp.b)
"#,
    );
}
