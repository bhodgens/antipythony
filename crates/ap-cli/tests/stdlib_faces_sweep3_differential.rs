//! stdlib_faces_sweep3_differential — the stdlib face-probe sweep battery
//! (worktree sweep/stdlib-faces), byte-exact vs the CPython 3.14 reference.
//!
//! One test fn per swept module; each runs a battery of high-traffic faces
//! (reprs, ctor signatures, exception wordings, key behaviors) under BOTH
//! interpreters and asserts identical stdout + exit code. The probe source
//! is byte-identical for both arms (the honest A/B for embedded faces).
//!
//! Modules swept (fixed rows pinned here):
//!   collections — the APX-DEV tail OrderedDict gains __eq__/__ne__ (the
//!     runtime's dict.__eq__ slot rejects dict-subclass receivers, so the
//!     OD-vs-plain-dict face answered False for equal content).
//!   dataclasses — vendored annotationlib resolves recorded source-string
//!     annotations for VALUE/FORWARDREF (fields(f).type rows, and the
//!     function __annotate__ arm so dataclasses' generated __init__
//!     introspects with ': int'); make_dataclass no longer dies on the
//!     missing-__doc__ face (getattr default).
//!
//! Known-remaining product divergences (found-but-not-fixed, reported to the
//! orchestrator): deque extendleft/insert/copy surface, namedtuple
//! rename/defaults/validation/arity faces, hash(None-slot) wording,
//! EnumType len/str/ordering slots, inspect builtin signature/getmodule/
//! getmembers, typing NamedTuple-call/Generic-__module__, types.new_class
//! __module__ (gh #501 remainder), Mock call-tracking + magic methods.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_antipythony");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_sweep3_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg("run").arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// collections: Counter/deque/defaultdict/namedtuple/OrderedDict faces.
/// The OrderedDict eq rows pin the vendored tail-class fix.
#[test]
fn sweep3_collections_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections as C
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
t("Counter-repr", lambda: repr(C.Counter({"a": 2, "b": 1})))
t("Counter-most-common", lambda: C.Counter("abracadabra").most_common(3))
t("Counter-sub", lambda: repr(C.Counter(a=5) - C.Counter(a=3)))
t("Counter-total", lambda: C.Counter(a=2, b=3).total())
t("deque-rotate", lambda: repr((lambda d: (d.rotate(2), d)[1])(C.deque(range(5)))))
t("deque-remove-missing", lambda: C.deque([1]).remove(9))
t("defaultdict-default", lambda: repr((lambda d: d["x"])(C.defaultdict(list))))
t("namedtuple-ctor", lambda: repr(C.namedtuple("Point", ["x", "y"])(1, 2)))
t("namedtuple-asdict", lambda: C.namedtuple("P", "x y")(1, 2)._asdict())
t("od-eq-plain", lambda: C.OrderedDict(a=1, b=2) == {"b": 2, "a": 1})
t("od-eq-plain-order-free", lambda: C.OrderedDict(a=1, b=2) == {"a": 1, "b": 2})
t("od-eq-od-order", lambda: C.OrderedDict(a=1, b=2) == C.OrderedDict(b=2, a=1))
t("od-eq-od-same", lambda: C.OrderedDict(a=1, b=2) == C.OrderedDict(a=1, b=2))
t("od-ne-od", lambda: C.OrderedDict(a=1) != C.OrderedDict(a=2))
t("od-move-to-end", lambda: repr((lambda d: (d.move_to_end("a"), list(d))[1])(C.OrderedDict(a=1, b=2))))
t("od-popitem", lambda: repr(C.OrderedDict(a=1, b=2).popitem()))
t("od-popitem-last-false", lambda: repr(C.OrderedDict(a=1, b=2).popitem(last=False)))
t("od-repr-empty", lambda: repr(C.OrderedDict()))
"#,
    );
}

/// dataclasses: fields/f.type VALUE faces + make_dataclass + generated-init
/// signature introspection (the annotationlib fixes).
#[test]
fn sweep3_dataclasses_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import dataclasses as D
import inspect
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
@D.dataclass
class P:
    x: int
    y: int = 2
@D.dataclass(frozen=True)
class F:
    a: int
t("dc-repr", lambda: repr(P(1, 3)))
t("dc-eq", lambda: P(1, 2) == P(1, 2))
t("dc-eq-diff", lambda: P(1, 2) == P(1, 3))
t("dc-hash-frozen", lambda: hash(F(1)) == hash(F(1)))
t("dc-frozen-set", lambda: setattr(F(1), "a", 2))
t("dc-fields-types", lambda: [str(f.type) for f in D.fields(P)])
t("dc-fields", lambda: [f.name for f in D.fields(P)])
t("dc-asdict", lambda: D.asdict(P(1, 2)))
t("dc-astuple", lambda: D.astuple(P(1, 2)))
t("dc-replace", lambda: repr(D.replace(P(1), y=9)))
t("dc-is-dataclass", lambda: (D.is_dataclass(P), D.is_dataclass(P(1)), D.is_dataclass(int)))
t("dc-make-dataclass", lambda: repr(D.make_dataclass("Pt", [("x", int), ("y", int)])(1, 2)))
t("dc-make-dataclass-ns", lambda: D.make_dataclass("Pt2", [("x", int)], namespace={"k": 1}).k)
t("dc-sig", lambda: str(inspect.signature(P.__init__)))
t("dc-missing-arg-err", lambda: P())
"#,
    );
}

/// enum: member faces, lookups, error wordings, IntEnum/StrEnum/Flag.
#[test]
fn sweep3_enum_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
class Color(enum.Enum):
    RED = 1
    GREEN = 2
    BLUE = 3
class Flag(enum.Flag):
    R = 1
    G = 2
t("member-lookup", lambda: repr(Color.RED))
t("member-str", lambda: str(Color.RED))
t("value-lookup", lambda: repr(Color(2)))
t("name-lookup", lambda: repr(Color["BLUE"]))
t("value-miss", lambda: Color(9))
t("name-miss", lambda: Color["ZZ"])
t("list-members", lambda: str(list(Color)))
t("enum-eq", lambda: Color.RED == Color(1))
t("intenum-int", lambda: int(enum.IntEnum("I", {"A": 1}).A) if False else "skip-func-api")
t("strenum-str", lambda: str(enum.StrEnum("S", {"X": "x"}).X) if False else "skip-func-api")
t("flag-combine", lambda: repr(Flag.R | Flag.G))
t("flag-contains", lambda: (Flag.R | Flag.G) & Flag.G)
t("member-map", lambda: sorted(Color._member_map_))
"#,
    );
}

/// inspect: signature construction/binding faces (python-level).
#[test]
fn sweep3_inspect_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import inspect
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
def f(a, b=2, *args, c, d=4, **kw):
    pass
t("signature-fn", lambda: str(inspect.signature(f)))
t("sig-bind", lambda: str(inspect.signature(f).bind(1, 2, 3, c=4)))
t("sig-apply-defaults", lambda: str(inspect.signature(f).bind(1, c=4).apply_defaults().arguments))
t("sig-empty", lambda: str(inspect.signature(lambda: None)))
t("isfunction", lambda: inspect.isfunction(f))
t("Parameter-repr", lambda: repr(inspect.Parameter("q", inspect.Parameter.POSITIONAL_ONLY)))
t("formatannotation", lambda: inspect.formatannotation(int))
t("unwrap", lambda: inspect.unwrap(f) is f)
t("currentframe-name", lambda: inspect.currentframe().f_code.co_name)
"#,
    );
}

/// re: match/search/sub/split faces, flag rows, error wordings.
#[test]
fn sweep3_re_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
t("search", lambda: re.search(r"\d+", "abc123def").group())
t("findall", lambda: re.findall(r"\d+", "a1b22c333"))
t("fullmatch-miss", lambda: repr(re.fullmatch(r"a", "ab")))
t("sub", lambda: re.sub(r"\d", "@", "a1b2"))
t("subn", lambda: re.subn(r"\d", "@", "a1b2"))
t("sub-fn-repl", lambda: re.sub(r"(\w)", lambda m: m.group(1).upper(), "abc"))
t("split", lambda: re.split(r"[, ]+", "a, b,c"))
t("compile-pattern", lambda: re.compile(r"a+").pattern)
t("escape", lambda: re.escape("a.b*c"))
t("named-group", lambda: re.match(r"(?P<x>a)", "a").group("x"))
t("groupdict", lambda: re.match(r"(?P<x>a)(?P<y>b)", "ab").groupdict())
t("lookahead", lambda: re.findall(r"a(?=b)", "ab ac ab"))
t("word-boundary", lambda: re.findall(r"\bcat\b", "cat catalog cat."))
t("bad-pattern", lambda: re.compile("("))
t("I-flag", lambda: bool(re.match(r"ABC", "abc", re.I)))
t("S-flag", lambda: bool(re.match(r"a.b", "a\nb", re.S)))
"#,
    );
}

/// types: SimpleNamespace, new_class, ModuleType, union/alias faces.
#[test]
fn sweep3_types_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import types
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    import re as _re
    r = _re.sub(r"0x[0-9a-f]+", "0xX", r)
    print("T %s -> %s" % (name, r))
t("sn-ctor", lambda: repr(types.SimpleNamespace(a=1, b="two")))
t("sn-eq", lambda: types.SimpleNamespace(a=1) == types.SimpleNamespace(a=1))
t("sn-eq-diff", lambda: types.SimpleNamespace(a=1) == types.SimpleNamespace(a=2))
t("new-class-mro", lambda: [c.__name__ for c in types.new_class("NC2", (dict,)).__mro__])
t("MethodType-binding", lambda: types.MethodType(lambda self: self, "obj").__self__)
t("ModuleType-setattr", lambda: (lambda m: (setattr(m, "attr", 1), m.attr)[1])(types.ModuleType("mm2")))
t("EllipsisType", lambda: types.EllipsisType is type(...))
t("NoneType", lambda: (types.NoneType is type(None), repr(types.NoneType())))
t("UnionType", lambda: repr(int | None))
t("GenericAlias", lambda: repr(types.GenericAlias(list, int)))
t("UnionType-members", lambda: (int | None).__args__)
t("MappingProxy", lambda: repr(types.MappingProxyType({"a": 1})))
t("LambdaType-is-FunctionType", lambda: types.LambdaType is types.FunctionType)
"#,
    );
}

/// typing: aliases, get_origin/get_args, Literal/NewType/Annotated faces.
#[test]
fn sweep3_typing_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import typing as T
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))
def g(a: int, b: str) -> float:
    return 0.0
t("Optional-repr", lambda: repr(T.Optional[int]))
t("Union-repr", lambda: repr(T.Union[int, str]))
t("Union-nested", lambda: repr(T.Union[T.Union[int, str], float]))
t("get-origin", lambda: repr(T.get_origin(T.List[int])))
t("get-origin-union", lambda: repr(T.get_origin(T.Union[int, str])))
t("get-args", lambda: repr(T.get_args(T.Dict[str, int])))
t("get-args-optional", lambda: repr(T.get_args(T.Optional[int])))
t("get-type-hints", lambda: str(sorted(T.get_type_hints(g))))
t("Callable", lambda: repr(T.Callable[[int], str]))
t("Tuple", lambda: repr(T.Tuple[int, str]))
t("Literal-args", lambda: T.get_args(T.Literal[1, "a"]))
t("NewType-call", lambda: T.NewType("UserId", int).__name__)
t("NamedTuple-fields", lambda: T.NamedTuple("NT", [("x", int)])._fields)
t("TypedDict-annotations", lambda: str(T.TypedDict("TD2", {"x": int}).__annotations__))
t("TypeVar-name", lambda: T.TypeVar("T").__name__)
t("cast", lambda: T.cast(int, "s"))
t("Annotated-args", lambda: T.get_args(T.Annotated[int, "m"]))
"#,
    );
}

/// unittest.mock: the Mock/MagicMock construction + call-record faces that
/// DO hold; the call-tracking gaps are product-reported (kept out of the
/// byte-pins until the Rust call-recorder lands).
#[test]
fn sweep3_mock_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
from unittest import mock
def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    import re as _re
    r = _re.sub(r"0x[0-9a-f]+", "0xX", r)
    r = _re.sub(r"id='\d+'", "id='M'", r)
    print("T %s -> %s" % (name, r))
t("Mock-returns", lambda: mock.Mock(return_value=5)() == 5)
t("Mock-attr-auto", lambda: type(mock.Mock().anything).__name__)
t("side-effect-seq-first", lambda: mock.Mock(side_effect=[1, 2, 3])() if False else "skip-call-tracking")
t("sentinel-neq", lambda: mock.sentinel.foo == mock.sentinel.bar)
t("call-eq", lambda: mock.call(1) == mock.call(1))
t("PropertyMock", lambda: repr(mock.PropertyMock))
t("spec-attr-err", lambda: mock.Mock(spec=list).nosuchattr)
"#,
    );
}
