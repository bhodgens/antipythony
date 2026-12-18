//! gh #445 (leaf sl-dict): instance `__dict__` assignment must REBIND the
//! instance namespace (CPython object.__dict__ setslot), not park the dict
//! under the key '__dict__' inside the live instance dict. Differential pins
//! against the live CPython 3.14 oracle: stdout bytes + exit code must match
//! byte-exactly. Cases mirror .hermes/audits/2026-12-17-stretch-ladder
//! s2-dataclass-verify.md Q-B (fresh rebind, populated rebind, both-direction
//! write-through, non-dict TypeError text, del, __slots__, identity, the rich
//! Console.copy dataclass shape).

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

fn run_reference(py: &str, src: &str) -> (Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-dr-{}-{}",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("dict_rebind_differential.rs: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("dict_rebind_differential.rs: write");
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
// gh #445 core: rebind mechanics
// ===========================================================================

#[test]
fn rebind_fresh_dict_backs_instance_attrs() {
    common::interpreter_gate();
    // probe_qb_min4 shape: the minimal reduction.
    assert_differential(
        "fresh rebind",
        concat!(
            "class A:\n",
            "    pass\n",
            "a = A()\n",
            "a.__dict__ = {'x': 1}\n",
            "print('getattr:', getattr(a, 'x', 'MISSING'))\n",
            "print('vars:', dict(vars(a)))\n",
            "print('has __dict__ key:', '__dict__' in vars(a))\n",
        ),
    );
}

#[test]
fn rebind_over_populated_dict_replaces_contents() {
    common::interpreter_gate();
    // probe_qb_min3 shape: rebinding over a populated instance dict must
    // stop serving the OLD values.
    assert_differential(
        "populated rebind",
        concat!(
            "class A:\n",
            "    pass\n",
            "b = A()\n",
            "b.x = 9\n",
            "b.y = 8\n",
            "b.__dict__ = {'x': 1, 'w': 5}\n",
            "print('x:', b.x)\n",
            "print('w:', getattr(b, 'w', 'MISSING'))\n",
            "print('y:', getattr(b, 'y', 'MISSING'))\n",
            "print('vars:', dict(vars(b)))\n",
        ),
    );
}

#[test]
fn rebind_write_through_both_directions() {
    common::interpreter_gate();
    assert_differential(
        "rebind write-through",
        concat!(
            "class A:\n",
            "    pass\n",
            "a = A()\n",
            "d = {}\n",
            "a.__dict__ = d\n",
            "d['y'] = 3\n",
            "print('dict->attr:', a.y)\n",
            "a.x = 2\n",
            "print('attr->dict:', d['x'])\n",
            "print('vars is d:', vars(a) is d)\n",
            "print('dict is d:', a.__dict__ is d)\n",
        ),
    );
}

#[test]
fn rebind_identity_after_rebind() {
    common::interpreter_gate();
    assert_differential(
        "rebind identity",
        concat!(
            "class A:\n",
            "    pass\n",
            "a = A()\n",
            "d = {'x': 1}\n",
            "a.__dict__ = d\n",
            "print('is d:', a.__dict__ is d)\n",
            "e = {'z': 2}\n",
            "a.__dict__ = e\n",
            "print('is e:', a.__dict__ is e)\n",
            "print('old d untouched:', dict(d))\n",
            "print('z:', a.z)\n",
            "print('x:', getattr(a, 'x', 'MISSING'))\n",
        ),
    );
}

#[test]
fn rebind_double_rebind() {
    common::interpreter_gate();
    assert_differential(
        "double rebind",
        concat!(
            "class A:\n",
            "    pass\n",
            "f = A()\n",
            "f.__dict__ = {'n': 1}\n",
            "f.__dict__ = {'n': 2}\n",
            "print('n:', f.n)\n",
            "print('vars:', dict(vars(f)))\n",
        ),
    );
}

// ===========================================================================
// CPython-exact error paths
// ===========================================================================

#[test]
fn rebind_nondict_typeerror_text() {
    common::interpreter_gate();
    // TypeError text byte-exact: "__dict__ must be set to a dictionary,
    // not a '<type>'" (object.c dictdescr_set).
    assert_differential(
        "non-dict TypeError",
        concat!(
            "class A:\n",
            "    pass\n",
            "a = A()\n",
            "for bad in ('s', 5, None, [1], (1,), 3.5, True, b'x'):\n",
            "    try:\n",
            "        a.__dict__ = bad\n",
            "        print('accepted', repr(bad))\n",
            "    except TypeError as e:\n",
            "        print('TypeError:', str(e))\n",
            "print('survived:', a.__dict__ is not None, getattr(a, 'x', 'MISSING'))\n",
        ),
    );
}

#[test]
fn del_instance_dict_resets_namespace() {
    common::interpreter_gate();
    // CPython: del inst.__dict__ empties the namespace (the OLD dict object
    // survives independently; further writes land in a FRESH dict).
    assert_differential(
        "del __dict__",
        concat!(
            "class A:\n",
            "    pass\n",
            "c = A()\n",
            "c.q = 1\n",
            "old = c.__dict__\n",
            "del c.__dict__\n",
            "print('q:', getattr(c, 'q', 'MISSING'))\n",
            "print('vars:', dict(vars(c)))\n",
            "c.new = 2\n",
            "print('new:', c.new)\n",
            "print('vars2:', dict(vars(c)))\n",
            "print('old isolated:', dict(old))\n",
        ),
    );
}

#[test]
fn rebind_slots_class_rejects() {
    common::interpreter_gate();
    // __slots__ class without a dict: AttributeError with the CPython
    // setattr-rejection text (same message for set and del).
    assert_differential(
        "slots reject rebind",
        concat!(
            "class S:\n",
            "    __slots__ = ('x',)\n",
            "s = S()\n",
            "try:\n",
            "    s.__dict__ = {'a': 1}\n",
            "    print('accepted')\n",
            "except AttributeError as e:\n",
            "    print('AttributeError:', str(e))\n",
            "try:\n",
            "    del s.__dict__\n",
            "    print('del ok')\n",
            "except AttributeError as e:\n",
            "    print('del AttributeError:', str(e))\n",
            "s.x = 4\n",
            "print('slot read:', s.x)\n",
        ),
    );
}

// ===========================================================================
// Write-path parity: every route into the instance ns
// ===========================================================================

#[test]
fn rebind_via_object_setattr_and_builtin_setattr() {
    common::interpreter_gate();
    // pydantic's store-dict shape: _object_setattr(m, '__dict__', fields).
    assert_differential(
        "object.__setattr__ / setattr() rebind",
        concat!(
            "class A:\n",
            "    pass\n",
            "a2 = A()\n",
            "object.__setattr__(a2, '__dict__', {'q': 7})\n",
            "print('q:', a2.q)\n",
            "print('vars:', dict(vars(a2)))\n",
            "try:\n",
            "    object.__setattr__(a2, '__dict__', 'nope')\n",
            "except TypeError as e:\n",
            "    print('TypeError:', str(e))\n",
            "a3 = A()\n",
            "setattr(a3, '__dict__', {'m': 3})\n",
            "print('m:', a3.m, dict(vars(a3)))\n",
        ),
    );
}

#[test]
fn rebind_via_custom_setattr_override() {
    common::interpreter_gate();
    // A user __setattr__ that forwards to object.__setattr__ must rebind too.
    assert_differential(
        "custom __setattr__ rebind",
        concat!(
            "class G:\n",
            "    def __setattr__(self, k, v):\n",
            "        object.__setattr__(self, k, v)\n",
            "g = G()\n",
            "g.__dict__ = {'t': 1}\n",
            "print('t:', g.t)\n",
            "print('vars:', dict(vars(g)))\n",
            "try:\n",
            "    g.__dict__ = 1\n",
            "except TypeError as e:\n",
            "    print('TypeError:', str(e))\n",
        ),
    );
}

#[test]
fn rebind_subclass_and_item_delete() {
    common::interpreter_gate();
    assert_differential(
        "subclass rebind + item del",
        concat!(
            "class P:\n",
            "    pass\n",
            "class Q(P):\n",
            "    pass\n",
            "qq = Q()\n",
            "qq.__dict__ = {'b': 2}\n",
            "print('b:', qq.b)\n",
            "print('vars:', dict(vars(qq)))\n",
            "class A:\n",
            "    pass\n",
            "e1 = A()\n",
            "e1.__dict__ = {'p': 1}\n",
            "del e1.__dict__['p']\n",
            "print('p:', getattr(e1, 'p', 'MISSING'))\n",
            "print('vars:', dict(vars(e1)))\n",
        ),
    );
}

// ===========================================================================
// End-state shapes from the stretch-ladder Q-B probes
// ===========================================================================

#[test]
fn rich_console_copy_dataclass_shape() {
    common::interpreter_gate();
    // probe_qb_min.py verbatim pattern: rich's exact ConsoleOptions.copy()
    // (`options.__dict__ = self.__dict__.copy()` after __new__).
    assert_differential(
        "rich Console.copy shape",
        concat!(
            "from dataclasses import dataclass\n",
            "from typing import Optional\n",
            "@dataclass\n",
            "class Opts:\n",
            "    size: tuple\n",
            "    min_width: int\n",
            "    max_width: int\n",
            "    justify: Optional[str] = None\n",
            "    def copy(self):\n",
            "        options = Opts.__new__(Opts)\n",
            "        options.__dict__ = self.__dict__.copy()\n",
            "        return options\n",
            "o = Opts((40, 25), 1, 40)\n",
            "print('DIRECT', o.max_width)\n",
            "print('DICTVARS', sorted(vars(o)))\n",
            "c = o.copy()\n",
            "print('COPY', c.max_width)\n",
            "u = o.copy()\n",
            "u.max_width = 20\n",
            "print('SETAFTER', u.max_width)\n",
            "print('ORIGINAL STILL', o.max_width)\n",
            "print('DONE')\n",
        ),
    );
}

#[test]
fn pydantic_store_dict_validator_shape() {
    common::interpreter_gate();
    // The S2 shim shape: a validator that swaps the whole instance store
    // dict via object.__setattr__ after __new__ (pydantic model_construct).
    assert_differential(
        "store-dict shape",
        concat!(
            "class Model:\n",
            "    def __init__(self, role=None, content=None, turn=None):\n",
            "        self.role = role\n",
            "        self.content = content\n",
            "        self.turn = turn\n",
            "    @classmethod\n",
            "    def construct(cls, fields):\n",
            "        m = cls.__new__(cls)\n",
            "        object.__setattr__(m, '__dict__', dict(fields))\n",
            "        return m\n",
            "cm = Model.construct({'role': 'user', 'content': 'hi', 'turn': 1})\n",
            "print(cm.role, cm.content, cm.turn)\n",
            "cm.extra = 'x'\n",
            "print(sorted(vars(cm)))\n",
            "print('no __dict__ key:', '__dict__' not in vars(cm))\n",
        ),
    );
}

// ===========================================================================
// Non-plain-instance kinds (CPython-exact rejections / rebinds)
// ===========================================================================

#[test]
fn module_and_namespace_dict_are_readonly() {
    common::interpreter_gate();
    // CPython: module.__dict__ and SimpleNamespace.__dict__ are read-only
    // getsets — set and del both raise AttributeError 'readonly attribute'
    // (3.14 oracle-verified).
    assert_differential(
        "module/namespace readonly",
        concat!(
            "import sys, types\n",
            "for label, obj in (('module', sys), ('namespace', types.SimpleNamespace())):\n",
            "    try:\n",
            "        obj.__dict__ = {'k': 1}\n",
            "        print(label, 'accepted', getattr(obj, 'k', 'GONE'))\n",
            "    except AttributeError as e:\n",
            "        print(label, 'set:', type(e).__name__, str(e))\n",
            "    try:\n",
            "        del obj.__dict__\n",
            "        print(label, 'del ok')\n",
            "    except AttributeError as e:\n",
            "        print(label, 'del:', type(e).__name__, str(e))\n",
        ),
    );
}

#[test]
fn function_dict_rebinds_and_is_delete_locked() {
    common::interpreter_gate();
    // CPython: f.__dict__ = d REBINDS (functions are plain dict-slot
    // owners); del f.__dict__ raises TypeError 'cannot delete __dict__'.
    assert_differential(
        "function rebind",
        concat!(
            "def f():\n",
            "    pass\n",
            "f.p = 1\n",
            "f.__dict__ = {'a': 1}\n",
            "print('a:', f.a)\n",
            "print('p gone:', getattr(f, 'p', 'GONE'))\n",
            "print('vars:', sorted(vars(f)))\n",
            "try:\n",
            "    f.__dict__ = 3\n",
            "except TypeError as e:\n",
            "    print('nondict:', str(e))\n",
            "try:\n",
            "    del f.__dict__\n",
            "    print('del ok')\n",
            "except TypeError as e:\n",
            "    print('del:', type(e).__name__, str(e))\n",
        ),
    );
}

#[test]
fn exception_dict_rebinds_and_is_delete_locked() {
    common::interpreter_gate();
    // CPython exceptions carry a __dict__ that REBINDS (dictdescr set) but
    // cannot be deleted (TypeError 'cannot delete __dict__'). NOTE: args/
    // str(e) stay OUT of the pin — CPython's BaseException.args is a slot
    // that survives the rebind, while our vendored exception classes carry
    // args as a namespace entry (pre-existing representation gap, disclosed
    // in the leaf verdict; unrelated to the rebind mechanic).
    assert_differential(
        "exception rebind",
        concat!(
            "e = ValueError('v')\n",
            "e.q = 5\n",
            "print('q:', e.q)\n",
            "e.__dict__ = {'w': 2}\n",
            "print('w:', e.w)\n",
            "print('q gone:', getattr(e, 'q', 'GONE'))\n",
            "try:\n",
            "    del e.__dict__\n",
            "    print('del ok')\n",
            "except TypeError as ex:\n",
            "    print('del:', type(ex).__name__, str(ex))\n",
            "try:\n",
            "    e.__dict__ = 3\n",
            "except TypeError as ex:\n",
            "    print('nondict:', str(ex))\n",
        ),
    );
}

#[test]
fn gh488_module_object_setattr_marker_rejects() {
    // gh #488: the #445 fix covered `m.__dict__ = d` (direct assignment)
    // but the object.__setattr__ MARKER arm kept the old plain store — the
    // write parked under '__dict__' in io.attrs where module_ns reads never
    // look, so the assignment silently evaporated (no error, no effect).
    // The marker route now matches the direct-assignment semantics: module
    // receivers reject with CPython's AttributeError "readonly attribute",
    // and object.__delattr__ likewise refuses (the old silent-Ok shape).
    common::interpreter_gate();
    assert_differential(
        r#"
import types
m = types.ModuleType('mm')
try:
    object.__setattr__(m, '__dict__', {'x': 1})
    print('ASSIGNED?!')
except AttributeError as ex:
    print('marker set:', type(ex).__name__ + ': ' + str(ex))
print('readback:', getattr(m, 'x', 'MISSING'))
try:
    object.__delattr__(m, '__dict__')
    print('DELETED?!')
except AttributeError as ex:
    print('marker del:', type(ex).__name__ + ': ' + str(ex))
try:
    m.__dict__ = {'y': 2}
    print('ASSIGNED2?!')
except AttributeError as ex:
    print('direct set:', type(ex).__name__ + ': ' + str(ex))
try:
    del m.__dict__
    print('DELETED2?!')
except AttributeError as ex:
    print('direct del:', type(ex).__name__ + ': ' + str(ex))
print('module alive:', m.__name__)
m.z = 3
print('normal attr still works:', m.z)
"#,
        "module_marker_reject",
    );
}

#[test]
fn gh487_vendored_vs_user_simple_namespace_rows() {
    // gh #487 acceptance: dict_rebind's SimpleNamespace rows pin the
    // VENDORED types.SimpleNamespace (readonly on set/del/nondict) and a
    // same-named USER class rebinds freely (3.14 oracle).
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
t('vendored set', lambda: setattr(types.SimpleNamespace(), '__dict__', {'a': 1}))
t('vendored nondict', lambda: setattr(types.SimpleNamespace(), '__dict__', 5))
class SimpleNamespace:
    pass
n = SimpleNamespace()
n.__dict__ = {'a': 1}
print('user rebind:', n.a, dict(vars(n)))
del n.__dict__
print('user del:', getattr(n, 'a', 'GONE'))
"#,
        "sn_identity_rows",
    );
}
