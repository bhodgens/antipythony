//! gh #464: __orig_bases__ truth table (TypedDict / Generic / NamedTuple /
//! alias shapes), differential vs the live python3.14 oracle.
//!
//! Bug (T4 leading wall): pydantic's _decorators.get_bases reads
//! tp.__orig_bases__ on every TypedDict it sees (fastapi
//! openapi/models.py:236 -> _typed_dict_schema). Our class mint dropped
//! the CPython __build_class__ general mechanism: when __mro_entries__
//! substitutes a base (typing's function/alias posture), the RAW
//! statement bases are parked into the class namespace AFTER the body
//! and BEFORE the metaclass call (bltinmodule.c:
//! `if (bases != orig_bases) PyMapping_SetItemString(ns,
//! "__orig_bases__", orig_bases)`). Without it, Generic-alias bases lost
//! __orig_bases__ AND the typing-protocol names leaked the
//! __object_virtual_* marker on None-typed receivers (pydantic scans
//! getattr over MRO entries incl. None placeholders).
//!
//! Truth table derived LIVE on CPython 3.14.7 (.scratch/ob/truth.md):
//!   class D(TypedDict)        -> ob=(TypedDict,)   [the FUNCTION]
//!   class B(Base-TD)          -> ob=(Base,)  own-dict, per mint
//!   class X(TypedDict,Generic[T]) -> ob=(TypedDict, Generic[T]) params=(T,)
//!   class Y(X[int])           -> ob=(X[int],)      params=()
//!   class G(Generic[T])       -> ob=(Generic[T],)  params=(T,)
//!   class GC(G[int])          -> ob=(G[int],)
//!   plain class P             -> MISSING
//!   NamedTuple / functional   -> per oracle
//!   None/alias receivers      -> MISSING (no marker poisoning)
//!
//! Skips when python3.14 is unavailable; stdout must match byte-exactly.

use std::process::Command;

mod common;

fn ap_run_eval() -> String {
    common::ap_run_eval_bin().to_string_lossy().into_owned()
}

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh464_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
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

/// One probe: name-only repr of every __orig_bases__ element, own-dict
/// membership, and __parameters__ — the three faces pydantic/typing read.
fn probe_src(body: &str) -> String {
    format!(
        r#"import typing
from typing import TypedDict, Generic, NamedTuple
T = typing.TypeVar("T")

def face(name, cls):
    try:
        ob = cls.__orig_bases__
    except AttributeError as e:
        print(name, "ob:ABSENT", type(e).__name__); return
    def nm(x):
        t = type(x).__name__
        if t == "_GenericAlias":
            org = getattr(x, "__origin__", None)
            args = getattr(x, "__args__", ())
            on = getattr(org, "__name__", "?")
            an = ",".join(getattr(a, "__name__", "?") for a in args)
            return "alias(" + on + "[" + an + "])"
        if t == "function":
            return "fn:" + getattr(x, "__name__", "?")
        return "cls:" + getattr(x, "__name__", "?")
    print(name, "ob:", type(ob).__name__, "(" + ",".join(nm(e) for e in ob) + ")")
    print(name, "own:", "__orig_bases__" in vars(cls))

{body}
"#
    )
}

/// t1 — the pydantic get_bases shapes: plain / total=False / inheritance.
#[test]
fn t1_typeddict_basic_shapes() {
    assert_differential(
        &probe_src(
            r#"class D(TypedDict):
    a: int
face("D", D)

class Ntt(TypedDict, total=False):
    b: str
face("Ntt", Ntt)

class Base(TypedDict):
    a: int
class Child(Base):
    b: int
face("Child", Child)

class P: pass
face("P", P)
"#,
        ),
        "td-basic",
    );
}

/// t2 — the Generic-intersection shapes (fastapi/pydantic generic TDs).
#[test]
fn t2_typeddict_generic() {
    assert_differential(
        &probe_src(
            r#"class CTyped(TypedDict, Generic[T]):
    x: T
face("CTyped", CTyped)
print("CTyped bases:", " ".join(b.__name__ for b in CTyped.__bases__))

class CChild(CTyped[int]):
    pass
face("CChild", CChild)
print("alias:", "ABSENT" if not hasattr(CTyped[int], "__orig_bases__") else "PRESENT")
"#,
        ),
        "td-generic",
    );
}

/// t3 — non-TypedDict basetuples: Generic[T] alone, alias-subclass,
/// NamedTuple class + functional forms.
#[test]
fn t3_generic_namedtuple() {
    assert_differential(
        &probe_src(
            r#"class G(Generic[T]):
    pass
face("G", G)

class GC(G[int]):
    pass
face("GC", GC)

class NTF(NamedTuple):
    a: int
face("NTF", NTF)

NT3 = NamedTuple("NT3", [("a", int)])
face("NT3", NT3)

F = TypedDict("F", {"a": int})
face("F", F)
"#,
        ),
        "gen-nt",
    );
}

/// t4 — no marker poisoning: None + alias receivers must NOT expose
/// __orig_bases__/__bases__/__parameters__ (NoneType has no typing
/// surface in CPython — the pydantic MRO scan reads these via getattr
/// with defaults).
#[test]
fn t4_none_surface() {
    assert_differential(
        r#"import typing
from typing import Generic, TypedDict
T = typing.TypeVar("T")
print("none ob:", hasattr(None, "__orig_bases__"))
print("none bases:", hasattr(None, "__bases__"))
print("none params:", hasattr(None, "__parameters__"))
class G(Generic[T]): pass
a = G[int]
print("alias ob:", getattr(a, "__orig_bases__", "ABSENT"))
print("alias bases:", getattr(a, "__bases__", "ABSENT"))
print("alias args:", [getattr(x,"__name__",str(x)) for x in a.__args__])
print("alias origin:", a.__origin__.__name__)
class D(TypedDict):
    a: int
print("td dict keys sorted:", sorted(k for k in vars(D) if "orig" in k or "bases" in k))
"#,
        "none-surface",
    );
}

/// t5 — pydantic _decorators.get_bases emulation over the exact crash
/// shape (is_typeddict gate + __orig_bases__ read) + inheritance chain.
#[test]
fn t5_get_bases_scan() {
    assert_differential(
        r#"import typing
from typing import TypedDict

def get_bases(tp):
    if typing.is_typeddict(tp):
        return tp.__orig_bases__
    try:
        return tp.__bases__
    except AttributeError:
        return ()

class BaseModelWithConfig(TypedDict):
    ref: typing.Optional[str]
class MediaType(BaseModelWithConfig):
    schema: typing.Optional[object]
for cls in (BaseModelWithConfig, MediaType):
    bs = get_bases(cls)
    print(cls.__name__, "is_td:", typing.is_typeddict(cls), "gb:", [c.__name__ for c in bs])

class A(TypedDict):
    a: int
class B(A):
    b: int
class Cc(B):
    c: int
for cls in (A, B, Cc):
    print(cls.__name__, "own:", "__orig_bases__" in vars(cls), "ob:", [c.__name__ for c in cls.__orig_bases__])
"#,
        "get-bases",
    );
}
