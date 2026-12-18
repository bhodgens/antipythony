//! gh #469 (leaf sl-469): three attribute/descriptor faces, byte-exact
//! differential vs the live CPython 3.14 oracle.
//!
//! FACE A — namedtuple field writes REJECT. CPython's generated namedtuple
//! class body mints one `_tuplegetter(index, doc)` per field: a READ-ONLY
//! data descriptor (__get__ present, no __set__/__delete__). `p.x = 5` dies
//! with AttributeError "can't set attribute" and `del p.x` with "can't
//! delete attribute" (3.14 oracle — see .scratch/469-truth.md); reads stay
//! intact, and an unknown-name write answers the no-__dict__ dialect.
//!
//! FACE B — AttributeError instances carry CPython 3.14's `.name`/`.obj`
//! getsets. Truth matrix (oracle-pinned): the builtin attribute-lookup
//! misses (instance/class/module, setattr/delattr no-dict dialects, unset
//! slot reads) carry BOTH the failing identifier and the subject; the
//! descriptor rejects ("can't set attribute"), property no-setter/deleter
//! texts, the bare member-del AttributeError(name), and instance delattr
//! misses carry NEITHER (None/None). A manual `AttributeError('m')` is
//! None/None; `name=`/`obj=` ctor kwargs land WITHOUT joining args;
//! `.name`/`.obj` are writable from Python. Same family as gh #458.
//!
//! FACE C — attribute-miss messages use the QUALIFIED name where CPython
//! prints it: the unset-slot read miss and the property no-setter/deleter
//! texts render `mk.<locals>.WQ` / `Outer.Inner` (tp_qualname, rewrite-
//! visible), while the generic instance miss and the no-__dict__ dialect
//! keep the BARE name (3.14 oracle split, pinned below). NOTE: rows whose
//! truth needs the MINTED <locals> chain ride this leaf's qualname-for
//! fix; the __name__-stickiness seam stays #470's — rows there are pinned
//! against OUR current behavior where the oracle's answer depends on it.
//!
//! GATE: >=15 differential rows, stdout+stderr byte-exact vs the oracle,
//! exit codes equal, live-spawned reference (no baked-in expectations).

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-af-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("attrs_faces_differential.rs: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("attrs_faces_differential.rs: write");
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
// FACE A — namedtuple field-write rejection (read/write/del matrix)
// ===========================================================================

#[test]
fn namedtuple_field_write_rejects() {
    common::interpreter_gate();
    check(
        "nt-write-reject",
        r#"
import collections
Point = collections.namedtuple("Point", "x y")
p = Point(1, 2)
def show(label, fn):
    try:
        fn()
        print(label, "NO-RAISE")
    except AttributeError as e:
        print(label, type(e).__name__, repr(str(e)))
    except Exception as e:
        print(label, type(e).__name__, repr(str(e)))
print("read:", p.x, p.y)
show("set-field", lambda: setattr(p, "x", 5))
show("del-field", lambda: delattr(p, "x"))
show("set-nonfield", lambda: setattr(p, "foo", 1))
show("del-nonfield", lambda: delattr(p, "foo"))
try:
    p.x = 5
except AttributeError as e:
    print("assign-raise:", repr(str(e)))
print("after:", tuple(p), p.x)
"#,
    );
}

#[test]
fn namedtuple_subclass_and_tuplegetter_face() {
    common::interpreter_gate();
    check(
        "nt-subclass",
        r#"
import collections
Point = collections.namedtuple("Point", "x y")
class Sub(Point): pass
sp = Sub(3, 4)
def show(label, fn):
    try:
        fn()
        print(label, "NO-RAISE")
    except AttributeError as e:
        print(label, type(e).__name__, repr(str(e)))
print("sub read:", sp.x)
show("sub set-field", lambda: setattr(sp, "x", 9))
show("sub del-field", lambda: delattr(sp, "x"))
show("nt del field", lambda: delattr(Point(1,2), "x"))
print("type(Point.x).__name__:", type(Point.x).__name__)
print("doc:", Point.x.__doc__)
print("get on instance ok:", Point(8, 9).x)
"#,
    );
}

#[test]
fn namedtuple_field_doc_and_descriptor_read() {
    common::interpreter_gate();
    check(
        "nt-docface",
        r#"
import collections
_Instruction = collections.namedtuple("_Instruction", "opname argval")
# dis.py decorates: _Instruction.opname.__doc__ = "..." — the Descriptor
# attr-write face must stay (02.03b seam, unchanged by #469).
_Instruction.opname.__doc__ = "name of opcode"
print(_Instruction.opname.__doc__)
i = _Instruction("LOAD", 1)
print(i.opname, i.argval)
try:
    i.opname = "X"
except AttributeError as e:
    print("reject:", str(e))
"#,
    );
}

// ===========================================================================
// FACE B — AttributeError .name/.obj matrix
// ===========================================================================

#[test]
fn attrerror_name_obj_miss_matrix() {
    common::interpreter_gate();
    check(
        "ae-name-obj-miss",
        r#"
class I: pass
def outer():
    class J: pass
    return J
def show(label, fn):
    try:
        fn()
        print(label, "NO-RAISE")
    except AttributeError as e:
        print(label, repr(str(e)), repr(e.name), e.obj is not None)
inst = I()
show("getattr-miss", lambda: getattr(inst, "x"))
try:
    inst.q
except AttributeError as e:
    print("dot-miss", repr(str(e)), repr(e.name), e.obj is inst)
show("cls-miss", lambda: getattr(I, "x"))
show("cls-dot-miss", lambda: I.x)
import sys
show("mod-getattr", lambda: getattr(sys, "nope_attr"))
try:
    sys.nope_attr2
except AttributeError as e:
    print("mod-dot", repr(str(e)), repr(e.name), e.obj is sys)
show("mod-del-miss", lambda: delattr(sys, "nope_attr3"))
show("inst-del-miss", lambda: delattr(inst, "zzz"))
o = I(); o.y = 1
try:
    del o.zzz
except AttributeError as e:
    print("inst-dot-del", repr(str(e)), repr(e.name), e.obj is not None)
show("cls-del-miss", lambda: delattr(I, "zz"))
show("int-miss", lambda: getattr(5, "foo"))
show("none-miss", lambda: getattr(None, "foo"))
try:
    None.bar
except AttributeError as e:
    print("none-dot", repr(str(e)), repr(e.name), repr(e.obj))
"#,
    );
}

#[test]
fn attrerror_name_obj_descriptor_matrix() {
    common::interpreter_gate();
    check(
        "ae-name-obj-descriptor",
        r#"
import collections
Point = collections.namedtuple("Point", "x y")
class P:
    @property
    def x(self): return 1
def show(label, fn):
    try:
        fn()
        print(label, "NO-RAISE")
    except AttributeError as e:
        print(label, repr(str(e)), repr(e.name), e.obj is not None)
show("set-field", lambda: setattr(Point(1,2), "x", 5))
show("del-field", lambda: delattr(Point(1,2), "x"))
show("prop-noset", lambda: setattr(P(), "x", 2))
show("prop-nodel", lambda: delattr(P(), "x"))
class S:
    __slots__ = ("a",)
show("slot-unset-read", lambda: getattr(S(), "a"))
show("slot-nodict-set", lambda: setattr(S(), "b", 1))
show("slot-nodict-del", lambda: delattr(S(), "b"))
try:
    del S().a
except AttributeError as e:
    print("member-del-unset", repr(str(e)), repr(e.name), repr(e.obj))
"#,
    );
}

#[test]
fn attrerror_ctor_and_writability() {
    common::interpreter_gate();
    check(
        "ae-ctor-write",
        r#"
e = AttributeError("m")
print("manual", repr(e.name), repr(e.obj), hasattr(e, "name"), hasattr(e, "obj"))
e2 = AttributeError("m", name="n")
print("name-kw", repr(e2.name), repr(e2.args), repr(str(e2)), repr(e2.obj))
e3 = AttributeError("m", obj=5)
print("obj-kw", repr(e3.name), repr(e3.obj), repr(e3.args))
e4 = AttributeError("m", name="n", obj=[1])
print("both", repr(e4.name), repr(e4.obj), repr(e4.args))
e5 = AttributeError("plain")
e5.name = "w"
e5.obj = 7
print("wrote", e5.name, e5.obj, str(e5))
class SubAE(AttributeError): pass
s = SubAE("z")
print("subclass", repr(s.name), repr(s.obj))
try:
    raise AttributeError("raise-me", name="r")
except AttributeError as ex:
    print("raised", repr(str(ex)), repr(ex.name), repr(ex.obj))
"#,
    );
}

// ===========================================================================
// FACE C — qualified names in attribute-miss messages
// ===========================================================================

#[test]
fn qualname_in_miss_messages() {
    common::interpreter_gate();
    check(
        "qual-miss",
        r#"
def mk():
    class WQ:
        __slots__ = ("s",)
        @property
        def p(self): return 1
    return WQ
WQ = mk()
def show(label, fn):
    try:
        fn()
        print(label, "NO-RAISE")
    except AttributeError as e:
        print(label, str(e))
show("slot-unset", lambda: WQ().s)
show("prop-noset", lambda: setattr(WQ(), "p", 1))
show("prop-nodel", lambda: delattr(WQ(), "p"))
class Outer:
    class Inner:
        __slots__ = ("q",)
    @property
    def pr(self): return 1
show("nested-slot", lambda: Outer.Inner().q)
show("nested-prop", lambda: Outer().pr2 if False else setattr(Outer(), "pr", 2))
try:
    Outer().pr = 3
except AttributeError as e:
    print("nested-prop2", str(e))
"#,
    );
}

/// XFAIL-documented (#470): CPython's message emitter reads tp_qualname
/// LIVE, so `Cls.__qualname__ = "REWRITTEN"` changes the unset-slot text.
/// Our UserClass __qualname__ write parks in the class dict without
/// rewriting the TypeRef qualname slot — the __name__/__qualname__
/// stickiness seam owned by the sl-470 lane (gh #470). Pinned against OUR
/// current answer so the flip is visible the moment #470 lands; the
/// oracle-side truth is in .scratch/469-truth.md (rewritten row).
#[test]
fn qualname_rewrite_pending_470() {
    common::interpreter_gate();
    let src = r#"
class RW:
    __slots__ = ("z",)
RW.__qualname__ = "REWRITTEN"
try:
    RW().z
except AttributeError as e:
    print("rewritten", str(e))
print("slot read:", RW.__qualname__)
"#;
    let (ap_out, ap_err, ap_rc) = common::run_aprun_eval(src);
    assert_eq!(ap_rc, 0, "qual-rewrite pin must exit 0: {ap_err:?}");
    // OUR CURRENT (pre-#470) answer: the message keeps the minted chain
    // (bare name at module level) and the __qualname__ READ still answers
    // the TypeRef slot (the class-dict write is shadowed — the stickiness
    // seam #470 owns). Update BOTH lines when #470 lands: the CPython
    // truth is "rewritten 'REWRITTEN' object has no attribute 'z'" +
    // "slot read: REWRITTEN" (oracle row in .scratch/469-truth.md).
    assert_eq!(
        String::from_utf8_lossy(&ap_out),
        "rewritten 'RW' object has no attribute 'z'\nslot read: RW\n",
        "qualname-rewrite pin changed (did #470 land? update this row and the issue comment)"
    );
}

#[test]
fn qualname_generic_miss_stays_bare() {
    common::interpreter_gate();
    check(
        "qual-bare-split",
        r#"
def mk2():
    class G:
        def m(self): pass
    return G
G = mk2()
try:
    G().attr
except AttributeError as e:
    print("generic-miss", str(e))
try:
    G.attr
except AttributeError as e:
    print("cls-miss", str(e))
try:
    setattr(G(), "nope", 1)
except AttributeError as e:
    print("no-dict?", str(e))
class ND:
    __slots__ = ()
nd = ND()
try:
    nd.new_attr = 1
except AttributeError as e:
    print("nodict-msg", str(e), repr(e.name), e.obj is nd)
"#,
    );
}

#[test]
fn qualname_class_and_function_surfaces() {
    common::interpreter_gate();
    check(
        "qual-mint",
        r#"
class Outer:
    class Inner: pass
    def meth(self): pass
def i():
    class P:
        def m(self): pass
    return P
print("nested qual:", Outer.Inner.__qualname__, "meth:", Outer.meth.__qualname__)
P = i()
print("fn-local class qual:", P.__qualname__, "method qual:", P.m.__qualname__)
def j():
    def k(): pass
    return k
print("fn qual:", j().__qualname__)
print("name unchanged:", P.__name__)
import collections
NT = collections.namedtuple("NT", "a")
print("nt qual:", NT.__qualname__)
"#,
    );
}
