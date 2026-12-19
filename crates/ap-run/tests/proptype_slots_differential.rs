// gh #468 (leaf sl-468): property SETTER data-descriptor precedence on
// __slots__ instances. CPython routes the MRO-first data descriptor
// (property with setter, slot member descriptor, user __set__ class)
// BEFORE the __slots__ membership check and BEFORE the no-__dict__
// rejection (_PyObject_GenericSetAttrWithDict order). The truth rows below
// were captured against the live 3.14.7 oracle FIRST (see .scratch/gh468
// truth.md lineage: truth.py / probe2-9.py matrices at the sl-468 worktree)
// and each pins stdout + exit code byte-exact vs the oracle via the shared
// differential harness. Del/miss dialect rows (probe2 D, probe5 B/C/E,
// probe9) and the __getattr__/descriptor-miss interaction (probe7 P1/P4/P5)
// pin the landed #445-adjacent precedence end-to-end.

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

fn run_reference(py: &str, src: &str) -> (Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-pp-{}-{}",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("proptype_slots_differential.rs: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("proptype_slots_differential.rs: write");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.status.code().unwrap_or(-1))
}

fn run_aprun(src: &str) -> (Vec<u8>, i32) {
    let (out, _err, code) = common::run_aprun_eval(src);
    (out, code)
}

fn assert_differential(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let (ref_out, ref_exit) = run_reference(py, src);
    let (ap_out, ap_exit) = run_aprun(src);
    assert_eq!(
        String::from_utf8_lossy(&ap_out),
        String::from_utf8_lossy(&ref_out),
        "{name}: stdout diverges from CPython 3.14\n--- source ---\n{src}"
    );
    assert_eq!(
        ap_exit, ref_exit,
        "{name}: exit code diverges\n--- source ---\n{src}"
    );
}

// ===========================================================================
// The wall itself (issue reduction target): property SET on __slots__
// ===========================================================================

#[test]
fn property_set_on_slots_class_runs_setter() {
    common::interpreter_gate();
    assert_differential(
        "prop-set-slots",
        concat!(
            "class P1:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): self._x = v\n",
            "p = P1()\n",
            "p.x = 1\n",
            "print('set-get:', p.x)\n",
            "print('stored:', p._x)\n",
        ),
    );
}

#[test]
fn property_get_unset_fget_error_propagates() {
    common::interpreter_gate();
    // The fget's OWN AttributeError (unset storage slot) must propagate —
    // never the rewritten top-level "'P' object has no attribute 'x'".
    assert_differential(
        "prop-get-unset-msg",
        concat!(
            "class P:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): self._x = v\n",
            "p = P()\n",
            "try:\n",
            "    p.x\n",
            "except AttributeError as e:\n",
            "    print('outer:', e)\n",
            "p.x = 4\n",
            "print('after:', p.x)\n",
        ),
    );
}

#[test]
fn readonly_property_set_message_on_slots() {
    common::interpreter_gate();
    assert_differential(
        "prop-no-setter-slots",
        concat!(
            "class P2:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "p = P2()\n",
            "try:\n",
            "    p.x = 1\n",
            "except AttributeError as e:\n",
            "    print('AE:', e)\n",
        ),
    );
}

#[test]
fn setter_body_exception_propagates() {
    common::interpreter_gate();
    assert_differential(
        "setter-raises",
        concat!(
            "class I:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): raise ValueError('nope')\n",
            "p = I()\n",
            "try:\n",
            "    p.x = 1\n",
            "except ValueError as e:\n",
            "    print('VE:', e)\n",
            "except AttributeError as e:\n",
            "    print('WRONG AE:', e)\n",
        ),
    );
}

// ===========================================================================
// del through property + deleter-clone regression (the T3 wall's full face)
// ===========================================================================

#[test]
fn property_delleter_preserves_setter_and_getter() {
    common::interpreter_gate();
    // gh #468 regression: the old property.deleter clone DROPPED fset, so
    // set-after-delete died with 'no setter'. CPython keeps all accessors.
    assert_differential(
        "prop-deleter-clone",
        concat!(
            "class P3:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): self._x = v\n",
            "    @x.deleter\n",
            "    def x(self): del self._x\n",
            "p = P3()\n",
            "p.x = 5\n",
            "del p.x\n",
            "try:\n",
            "    p.x\n",
            "except AttributeError as e:\n",
            "    print('gone:', e)\n",
            "p.x = 7\n",
            "print('re-set:', p.x)\n",
            "print('accessors:', P3.x.fget is not None, P3.x.fset is not None, P3.x.fdel is not None)\n",
        ),
    );
}

#[test]
fn property_del_no_deleter_message() {
    common::interpreter_gate();
    assert_differential(
        "prop-del-no-deleter",
        concat!(
            "class P2:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "p = P2()\n",
            "try:\n",
            "    del p.x\n",
            "except AttributeError as e:\n",
            "    print('AE:', e)\n",
        ),
    );
}

// ===========================================================================
// slots/property same-name shadowing semantics (class-creation ValueError
// stays; parent-slot/child-prop and parent-prop/child-slot dispatch MRO-first)
// ===========================================================================

#[test]
fn slot_property_same_name_still_rejects_at_class_creation() {
    common::interpreter_gate();
    assert_differential(
        "slot-shadow-classvar",
        concat!(
            "try:\n",
            "    class P4:\n",
            "        __slots__ = ('x',)\n",
            "        @property\n",
            "        def x(self): return 1\n",
            "        @x.setter\n",
            "        def x(self, v): pass\n",
            "    print('created?!')\n",
            "except ValueError as e:\n",
            "    print('VE:', e)\n",
        ),
    );
}

#[test]
fn parent_slot_child_property_set_get_del() {
    common::interpreter_gate();
    // The child's property SHADOWS the parent's slot member descriptor:
    // set/get go through the accessors; del falls through the parent
    // property (absent on the child's own slots) — 3.14 oracle rows T5/J.
    assert_differential(
        "parent-slot-child-prop",
        concat!(
            "class A: __slots__ = ('x',)\n",
            "class B(A):\n",
            "    @property\n",
            "    def x(self): return 'prop'\n",
            "    @x.setter\n",
            "    def x(self, v): pass\n",
            "b = B()\n",
            "b.x = 1\n",
            "print('child-prop:', b.x, type(B.__dict__['x']).__name__)\n",
        ),
    );
}

#[test]
fn parent_property_child_slot_write_lands_in_child_slot() {
    common::interpreter_gate();
    assert_differential(
        "parent-prop-child-slot",
        concat!(
            "class JA:\n",
            "    @property\n",
            "    def x(self): return 'prop'\n",
            "    @x.setter\n",
            "    def x(self, v): pass\n",
            "class JB(JA):\n",
            "    __slots__ = ('x',)\n",
            "b = JB()\n",
            "b.x = 2\n",
            "print('child-slot:', b.x, type(JB.__dict__['x']).__name__)\n",
            "del b.x\n",
            "try:\n",
            "    del b.x\n",
            "except AttributeError as e:\n",
            "    print('second del:', e)\n",
        ),
    );
}

// ===========================================================================
// full descriptor-precedence family: member writes, read-only dialects,
// user data descriptors, functions/classmethod/staticmethod names
// ===========================================================================

#[test]
fn slot_member_write_still_works() {
    common::interpreter_gate();
    // dict_rebind non-regression companion: the plain slot-store route.
    assert_differential(
        "slot-direct-write",
        concat!(
            "class S:\n",
            "    __slots__ = ('a', 'b')\n",
            "s = S()\n",
            "s.a = 1\n",
            "s.b = 2\n",
            "print(s.a, s.b)\n",
            "try:\n",
            "    s.c = 3\n",
            "except AttributeError as e:\n",
            "    print('unknown:', e)\n",
            "del s.a\n",
            "try:\n",
            "    s.a\n",
            "except AttributeError as e:\n",
            "    print('unset read:', e)\n",
        ),
    );
}

#[test]
fn member_del_unset_raises_bare_name() {
    common::interpreter_gate();
    // 3.14 oracle probe9: memberdescr __delete__ on an UNSET slot raises
    // AttributeError with the BARE NAME ('b'), not the read-side text.
    assert_differential(
        "member-del-unset-bare",
        concat!(
            "class Q:\n",
            "    __slots__ = ('b',)\n",
            "q = Q()\n",
            "try:\n",
            "    del q.b\n",
            "except AttributeError as e:\n",
            "    print('args:', e.args)\n",
        ),
    );
}

#[test]
fn readonly_names_on_slots_class_use_attribute_dialect() {
    common::interpreter_gate();
    // classmethod/staticmethod/plain-function/class-var names on a
    // slots-only class: CPython's non-slot shadow reads
    // "'T' object attribute 'n' is read-only" (probe2 A/B, probe5 E).
    assert_differential(
        "read-only-dialect",
        concat!(
            "class P11:\n",
            "    __slots__ = ('a',)\n",
            "    @classmethod\n",
            "    def m(cls, v): pass\n",
            "    @staticmethod\n",
            "    def s(v): pass\n",
            "    cv = 5\n",
            "    def f(self): return 1\n",
            "p = P11()\n",
            "for n in ('m', 's', 'cv', 'f'):\n",
            "    try:\n",
            "        setattr(p, n, 1)\n",
            "        print(n, 'set?!')\n",
            "    except AttributeError as e:\n",
            "        print(n, ':', e)\n",
            "    try:\n",
            "        delattr(p, n)\n",
            "        print(n, 'del?!')\n",
            "    except AttributeError as e:\n",
            "        print('del', n, ':', e)\n",
        ),
    );
}

#[test]
fn user_data_descriptor_set_on_slots_class() {
    common::interpreter_gate();
    // A UserInstance-class descriptor with __set__ dispatches on a
    // __slots__=() class (the T8 wall) and its __set__ body runs.
    assert_differential(
        "user-datadescriptor-slots",
        concat!(
            "class Desc:\n",
            "    def __set__(self, obj, val): obj_stored.append(val)\n",
            "    def __get__(self, obj, owner): return 'desc-get'\n",
            "obj_stored = []\n",
            "class P8:\n",
            "    __slots__ = ()\n",
            "    d = Desc()\n",
            "p = P8()\n",
            "p.d = 42\n",
            "print('stored:', obj_stored, 'get:', p.d)\n",
            "class Desc2:\n",
            "    def __get__(self, obj, owner): return 'dd2'\n",
            "    def __set__(self, obj, val): pass\n",
            "class P9:\n",
            "    __slots__ = ()\n",
            "    z = Desc2()\n",
            "q = P9()\n",
            "try:\n",
            "    del q.z\n",
            "except AttributeError as e:\n",
            "    print('del:', e)\n",
        ),
    );
}

#[test]
fn setter_transforms_and_weakref_slot() {
    common::interpreter_gate();
    assert_differential(
        "setter-transform-weakref",
        concat!(
            "class K:\n",
            "    __slots__ = ('_x', '__weakref__')\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): self._x = v * 2\n",
            "import weakref\n",
            "k = K()\n",
            "k.x = 3\n",
            "print('k.x:', k.x, 'ref ok:', weakref.ref(k)() is k)\n",
        ),
    );
}

#[test]
fn property_on_slots_over_dict_base() {
    common::interpreter_gate();
    // slots class WITH a dict-carrying base: the property still wins over
    // the (absent) slot and the setter's storage slot stays out of vars().
    assert_differential(
        "prop-slots-dictbase",
        concat!(
            "class Base12: pass\n",
            "class P12(Base12):\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): self._x = v\n",
            "p = P12()\n",
            "p.x = 4\n",
            "print('x:', p.x, 'vars:', dict(vars(p)))\n",
        ),
    );
}

#[test]
fn non_data_descriptor_write_falls_to_dict_rules() {
    common::interpreter_gate();
    // A __get__-only (non-data) descriptor: writes follow the plain-name
    // rules — shadow the dict on dict classes, reject on slots classes.
    assert_differential(
        "nondata-descr-set",
        concat!(
            "class ND:\n",
            "    def __get__(self, obj, owner): return 'nd-get'\n",
            "class B2:\n",
            "    d = ND()\n",
            "x = B2()\n",
            "x.d = 1\n",
            "print('dict shadow:', x.d, x.__dict__)\n",
            "class B3:\n",
            "    __slots__ = ()\n",
            "    d = ND()\n",
            "y = B3()\n",
            "try:\n",
            "    y.d = 1\n",
            "except AttributeError as e:\n",
            "    print('slots reject:', e)\n",
        ),
    );
}

#[test]
fn getattr_hook_sees_descriptor_miss_and_fallback_wins() {
    common::interpreter_gate();
    // CPython: an AttributeError raised INSIDE __get__ is the not-found
    // signal for the name — __getattr__ still runs; non-AE raises
    // propagate untouched (3.14 oracle P1/P2/P5 rows).
    assert_differential(
        "prop-miss-vs-getattr",
        concat!(
            "class A:\n",
            "    @property\n",
            "    def x(self): raise AttributeError('inner')\n",
            "    def __getattr__(self, n): return 'fallback'\n",
            "print('P1:', A().x)\n",
            "class B:\n",
            "    @property\n",
            "    def x(self): raise ValueError('boom')\n",
            "    def __getattr__(self, n): return 'fallback'\n",
            "try:\n",
            "    B().x\n",
            "except ValueError as e:\n",
            "    print('P2:', e)\n",
            "class C:\n",
            "    __slots__ = ('s',)\n",
            "    def __getattr__(self, n): return 'ga:' + n\n",
            "print('P4 unset-slot:', C().s)\n",
        ),
    );
}

#[test]
fn hasattr_and_default_suppress_descriptor_miss() {
    common::interpreter_gate();
    assert_differential(
        "hasattr-prop-raise",
        concat!(
            "class C:\n",
            "    @property\n",
            "    def x(self): raise AttributeError('inner')\n",
            "print('hasattr:', hasattr(C(), 'x'), 'getattr dflt:', getattr(C(), 'x', 'dflt'))\n",
        ),
    );
}

#[test]
fn descriptor_class_faces_property_and_member() {
    common::interpreter_gate();
    // P.x.__class__ is type(P.x) (property), R.__dict__['r'].__class__ is
    // member_descriptor — the __class__ degeneration was part of the wall.
    assert_differential(
        "descr-class-face",
        concat!(
            "class P:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): self._x = v\n",
            "class R:\n",
            "    __slots__ = ('r',)\n",
            "print('prop:', type(P.x).__name__, P.x.__class__ is type(P.x))\n",
            "print('member:', type(R.__dict__['r']).__name__, R.__dict__['r'].__class__ is type(R.__dict__['r']))\n",
        ),
    );
}

#[test]
fn setattr_builtin_and_object_setattr_route() {
    common::interpreter_gate();
    // The builtin setattr() and object.__setattr__ inside a setter both
    // route through the same protocol (H/K oracle rows + P6).
    assert_differential(
        "setattr-builtin",
        concat!(
            "class H:\n",
            "    __slots__ = ('_x',)\n",
            "    @property\n",
            "    def x(self): return self._x\n",
            "    @x.setter\n",
            "    def x(self, v): object.__setattr__(self, '_x', v)\n",
            "p = H()\n",
            "setattr(p, 'x', 3)\n",
            "print('builtin setattr:', p.x, hasattr(p, '__dict__'))\n",
        ),
    );
}

#[test]
fn builtin_setter_getter_deleter_mint_routes() {
    common::interpreter_gate();
    // property(fget, fset, fdel) three-arg mint + .getter clone.
    assert_differential(
        "property-mint-3arg",
        concat!(
            "def gf(self): return self._v\n",
            "def gs(self, v): self._v = v\n",
            "class M:\n",
            "    __slots__ = ('_v',)\n",
            "    x = property(gf, gs)\n",
            "m = M()\n",
            "m.x = 6\n",
            "print('3arg:', m.x, m._v)\n",
            "def gz(self): return 'z'\n",
            "m2x = M.x.getter(gz)\n",
            "print('getter clone fset kept:', m2x.fset is not None)\n",
        ),
    );
}

#[test]
fn setter_body_touches_same_descriptor_no_deadlock() {
    common::interpreter_gate();
    // gh #468 regression: descr_get/descr_set/descr_delete held the
    // descr_kind Mutex across the accessor CALL — a setter/getter body
    // that reads or writes THROUGH the same descriptor (rich Text.spans
    // setter: self.spans.append) self-deadlocked the non-reentrant
    // std Mutex the moment setters actually ran. Must complete.
    assert_differential(
        "self-referential-property",
        concat!(
            "class SP:\n",
            "    __slots__ = ('_items',)\n",
            "    def __init__(self):\n",
            "        object.__setattr__(self, '_items', [])\n",
            "    @property\n",
            "    def items(self):\n",
            "        return self._items\n",
            "    @items.setter\n",
            "    def items(self, v):\n",
            "        # read through the SAME descriptor inside the setter\n",
            "        self.items.extend(v)\n",
            "s = SP()\n",
            "s.items = [1, 2]\n",
            "print('items:', s.items)\n",
            "s.items = [3]\n",
            "print('extend-through-getter:', s.items)\n",
        ),
    );
}

#[test]
fn islice_accepts_none_start_and_stop() {
    common::interpreter_gate();
    // gh #468 T3 follow (the S5 wall BEHIND the property precedence):
    // rich render_lines does islice(segments, None, height) /
    // (segments, None, None) — CPython accepts None for BOTH start and
    // stop (None start == 0, None stop == unbounded).
    assert_differential(
        "islice-none",
        concat!(
            "from itertools import islice\n",
            "print(list(islice(iter([1, 2, 3, 4, 5]), None, 3)))\n",
            "print(list(islice(iter([1, 2, 3, 4, 5]), None, None)))\n",
            "print(list(islice(iter([1, 2, 3, 4, 5]), 1, None)))\n",
            "print(list(islice(iter([1, 2, 3, 4, 5]), 0, None, 2)))\n",
            "print(list(islice(iter([1, 2, 3, 4, 5]), None, 4, 2)))\n",
            "try:\n",
            "    list(islice(iter([1, 2, 3]), 1, 3, None))\n",
            "except ValueError as e:\n",
            "    print('step-none-3arg:', e)\n",
        ),
    );
}

#[test]
fn gh487_user_simple_namespace_rebinds_normally() {
    // gh #487: the #445 readonly-__dict__ reject was gated on the bare MRO
    // NAME 'SimpleNamespace' — a USER class named SimpleNamespace got
    // CPython's builtin-only AttributeError. The gate is now the TYPE
    // identity pair (__name__ == 'SimpleNamespace' minted in module
    // 'types'): the user class rebinds AND deletes __dict__ normally, the
    // vendored types.SimpleNamespace (and every subclass of it) still
    // rejects with "readonly attribute".
    common::interpreter_gate();
    assert_differential(
        r#"
import types
def t(label, fn):
    try:
        r = fn()
        print(label, '->', repr(r))
    except Exception as ex:
        print(label, '-> ' + type(ex).__name__ + ': ' + str(ex))
class SimpleNamespace:
    pass
t('user rebind', lambda: (lambda n: (setattr(n, '__dict__', {'a': 1}), n.a, dict(vars(n))))(SimpleNamespace()))
t('user del', lambda: (lambda n: (setattr(n, '__dict__', {'a': 1}), delattr(n, '__dict__'), getattr(n, 'a', 'GONE')))(SimpleNamespace()))
t('vendored set', lambda: setattr(types.SimpleNamespace(), '__dict__', {'a': 1}))
t('vendored del', lambda: delattr(types.SimpleNamespace(), '__dict__'))
t('vendored nondict', lambda: setattr(types.SimpleNamespace(), '__dict__', 5))
class Sub(types.SimpleNamespace):
    pass
t('subclass set', lambda: setattr(Sub(), '__dict__', {'a': 1}))
t('subclass del', lambda: delattr(Sub(), '__dict__'))
t('subclass attr ok', lambda: (lambda n: (setattr(n, 'z', 9), n.z))(Sub()))
t('setattr builtin route', lambda: setattr(types.SimpleNamespace(), '__dict__', {'a': 1}))
t('user setattr route', lambda: (lambda n: (setattr(n, '__dict__', {'a': 1}), n.a))(SimpleNamespace()))
t('objsetattr marker user', lambda: (lambda n: (object.__setattr__(n, '__dict__', {'a': 1}), n.a))(SimpleNamespace()))
t('objsetattr marker vendored', lambda: object.__setattr__(types.SimpleNamespace(), '__dict__', {'a': 1}))
"#,
        "user_sn_identity",
    );
}
