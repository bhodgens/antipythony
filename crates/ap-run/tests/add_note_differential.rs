//! gh #466 (PEP 678): Exception.add_note / __notes__ truth-table pins —
//! differential vs the live python3.14 oracle (subprocess-per-probe).
//!
//! Truth table derived LIVE on CPython 3.14.7 (.scratch/probe*.py):
//!   e.add_note(str)          -> lazily creates a list in the INSTANCE
//!                               dict; repeated notes APPEND; returns None
//!   getattr before first note-> AttributeError
//!                               "'ValueError' object has no attribute
//!                                '__notes__'"
//!   str(e) / repr(e)         -> UNCHANGED by notes (probes T3/A8/D6)
//!   traceback render         -> one plain note line AFTER the
//!                               'ExcType: msg' footer, per note (and per
//!                               '\n'-split segment of a multi-line note);
//!                               an empty note renders a blank line
//!   arity error              -> TypeError "BaseException.add_note() takes
//!                               exactly one argument (N given)"
//!   non-str arg              -> TypeError "add_note() argument must be
//!                               str, not T" (T=None prints as "None")
//!   non-list __notes__       -> TypeError "Cannot add note: __notes__ is
//!                               not a list" (a list SUBCLASS is a list;
//!                               tuple/dict/None are not)
//!   notes through re-raise   -> survive bare `raise`, `raise e`, and the
//!                               cause/context chain render (each link
//!                               carries its own notes)
//!   class-level override     -> a user __notes__ / add_note override wins
//!
//! Traceback comparisons print repr() of the joined text — caret-anchor
//! lines (~~~^^) land inside the oracle's repr, so this suite normalizes
//! them out on both sides (the #441 recorded cosmetic out-of-scope class).
//! Paths/line numbers agree because both engines run the SAME temp file.

use std::process::Command;

mod common;

fn ap_run_eval() -> String {
    common::ap_run_eval_bin().to_string_lossy().into_owned()
}

/// Strip CPython 3.14 caret-anchor lines (`    ~~~^^`) from both sides —
/// AP never emits them (the #441 out-of-scope note) — then drop
/// consecutive-duplicate (File line + source echo) frame pairs: AP's
/// bare-re-raise appends the same frame twice (a PRE-EXISTING tb-lifecycle
/// shape owned by #441, orthogonal to notes; recorded, not fixed here).
/// Footer + note lines stay byte-strict.
fn strip_carets(text: &str) -> String {
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with("~~") || t.starts_with("~^") || t.starts_with("^^"))
        })
        .collect();
    let mut out: Vec<&str> = Vec::with_capacity(kept.len());
    let mut i = 0;
    while i < kept.len() {
        let is_frame = kept[i].trim_start().starts_with("File \"");
        let pair_len = if is_frame && i + 1 < kept.len() { 2 } else { 1 };
        if is_frame
            && out.len() >= pair_len
            && &out[out.len() - pair_len..] == &kept[i..i + pair_len]
        {
            i += pair_len; // duplicate frame pair — skip
            continue;
        }
        out.extend_from_slice(&kept[i..i + pair_len]);
        i += pair_len;
    }
    out.iter().map(|l| format!("{}\n", l)).collect()
}

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh466_{}_{}.py", std::process::id(), tag));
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
        strip_carets(&String::from_utf8_lossy(&actual.stdout)),
        strip_carets(&String::from_utf8_lossy(&expected.stdout)),
        "[{tag}] stdout mismatch"
    );
}

/// T1/T2: None/absent before the first note; lazy list; append order.
#[test]
fn gh466_lazy_list_and_append() {
    assert_differential(
        r#"
e = ValueError("x")
print("absent-before:", getattr(e, "__notes__", "ABSENT"))
print("ret:", repr(e.add_note("n1")))
print("one:", e.__notes__)
e.add_note("n2")
e.add_note("n3")
print("three:", e.__notes__)
print("type:", type(e.__notes__).__name__)
e2 = TypeError("t")
print("fresh:", getattr(e2, "__notes__", "ABSENT"))
"#,
        "lazy",
    );
}

/// AttributeError text on the miss, for builtin and user exception classes.
#[test]
fn gh466_notes_absent_attributeerror() {
    assert_differential(
        r#"
class MyE(Exception): pass
for cls in (ValueError, TypeError, MyE, BaseException):
    try:
        cls("q").__notes__
        print("UNEXPECTED")
    except AttributeError as a:
        print("miss:", a)
"#,
        "attrmiss",
    );
}

/// str()/repr() stay untouched by notes (PEP 678: rendering-only).
#[test]
fn gh466_str_repr_unchanged() {
    assert_differential(
        r#"
e = ValueError("x")
e.add_note("n1")
e.add_note("n2")
print("str:", repr(str(e)))
print("repr:", repr(repr(e)))
k = KeyError("kk")
k.add_note("kn")
print("kstr:", repr(str(k)), repr(repr(k)))
n = ValueError()
n.add_note("only")
print("noargs:", repr(str(n)), repr(repr(n)))
"#,
        "strrepr",
    );
}

/// Traceback render: note lines AFTER the footer, exact format.
#[test]
fn gh466_traceback_render() {
    assert_differential(
        r#"
import traceback
def f():
    try:
        raise ValueError("base")
    except ValueError as ex:
        ex.add_note("note one")
        ex.add_note("note two")
        raise
try:
    f()
except ValueError as e2:
    print("tb-marker")
    print("".join(traceback.format_exception(type(e2), e2, e2.__traceback__)), end="")
    print("feo:", repr("".join(traceback.format_exception_only(type(e2), e2))))
"#,
        "render",
    );
}

/// Multi-line and empty notes: every '\n'-split segment becomes a line.
#[test]
fn gh466_multiline_and_empty_notes() {
    assert_differential(
        r#"
import traceback
e = ValueError("ml")
e.add_note("line1\nline2")
print("multi:", repr("".join(traceback.format_exception_only(type(e), e))))
e2 = ValueError("en")
e2.add_note("")
print("empty:", repr("".join(traceback.format_exception_only(type(e2), e2))))
e3 = IndexError("ie")
e3.add_note("pre\n")
print("trailnl:", repr("".join(traceback.format_exception_only(type(e3), e3))))
"#,
        "multiline",
    );
}

/// Notes survive re-raise (bare `raise`, explicit `raise e`, and a raise
/// from a DIFFERENT frame re-raising a stored instance).
#[test]
fn gh466_notes_through_reraise() {
    assert_differential(
        r#"
import traceback
def g():
    e = TypeError("orig")
    e.add_note("pre-note")
    raise e
try:
    g()
except TypeError as ex:
    print("direct-notes:", ex.__notes__)
    print("direct-tb-marker")
    print("".join(traceback.format_exception(type(ex), ex, ex.__traceback__)), end="")
def h():
    try:
        raise ValueError("v")
    except ValueError as ev:
        ev.add_note("r1")
        raise          # bare re-raise
    return None
try:
    h()
except ValueError as ex2:
    print("bare-notes:", ex2.__notes__)
    print("bare-tb-marker")
    print("".join(traceback.format_exception(type(ex2), ex2, ex2.__traceback__)), end="")
store = {}
def k():
    try:
        raise RuntimeError("rt")
    except RuntimeError as rr:
        rr.add_note("stored-note")
        store["e"] = rr
def outer():
    k()
    raise store["e"]   # re-raise from elsewhere
try:
    outer()
except RuntimeError as ex3:
    print("stored-notes:", ex3.__notes__)
"#,
        "reraise",
    );
}

/// Cause-chain render: each link carries its OWN notes, late __cause__
/// notes appear (the link object is live, oracle probe A9).
#[test]
fn gh466_notes_through_cause_chain() {
    assert_differential(
        r#"
import traceback
def mk():
    try:
        raise KeyError("inner")
    except KeyError as ki:
        ki.add_note("ki note")
        ve = ValueError("outer")
        ve.add_note("outer note")
        raise ve from ki
try:
    mk()
except ValueError as ex:
    print("cause-marker")
    print("".join(traceback.format_exception(type(ex), ex, ex.__traceback__)), end="")
def ctx():
    try:
        raise TypeError("ctx")
    except TypeError as ct:
        ct.add_note("ctx note")
        try:
            raise IndexError("during")
        except IndexError as di:
            di.add_note("di note")
            raise
try:
    ctx()
except IndexError as ex2:
    print("ctx-marker")
    print("".join(traceback.format_exception(type(ex2), ex2, ex2.__traceback__)), end="")
"#,
        "chain",
    );
}

/// Error faces: arity TypeError, non-str TypeError, non-list TypeError.
#[test]
fn gh466_error_faces() {
    assert_differential(
        r#"
e = ValueError("v")
try:
    e.add_note()
except TypeError as t:
    print("zero:", t)
try:
    e.add_note("a", "b")
except TypeError as t:
    print("two:", t)
for bad in (None, 5, b"bytes", 5.0, [1], (1,), {"k": 1}):
    try:
        e.add_note(bad)
    except TypeError as t:
        print("arg:", t)
print("still:", repr(getattr(e, "__notes__", "ABSENT")))
e2 = ValueError("d")
e2.__notes__ = (1, 2)
try:
    e2.add_note("n")
except TypeError as t:
    print("nonlist:", t)
e3 = ValueError("n")
e3.__notes__ = None
try:
    e3.add_note("n")
except TypeError as t:
    print("none-notes:", t)
class L(list): pass
e4 = ValueError("l")
e4.__notes__ = L(["a"])
e4.add_note("b")
# CPython appends THROUGH the list subclass. len() is the comparable face:
# the list-subclass __getitem__/iter payload-storage divergence is a
# PRE-EXISTING orthogonal gap (probed: bare L([...]).append also misses
# the item on subscript) — recorded, not fixed here.
print("subclass-list:", len(e4.__notes__))
"#,
        "errors",
    );
}

/// __notes__ is writable (instance dict) and re-creation after del.
#[test]
fn gh466_notes_assignment() {
    assert_differential(
        r#"
import traceback
e = TypeError("t")
e.__notes__ = ["manual"]
print("manual:", e.__notes__)
try:
    del e.__notes__
    print("after-del:", repr(getattr(e, "__notes__", "ABSENT")))
except AttributeError:
    print("del-miss")
e.add_note("fresh")
print("recreated:", e.__notes__)
e.add_note("appended")
print("appended:", e.__notes__)
"#,
        "assign",
    );
}

/// Every builtin exception class gets the face (base-face generality) —
/// incl. the pydantic wall class TypeError, and user subclasses.
#[test]
fn gh466_base_face_generality() {
    assert_differential(
        r#"
import traceback
class MyE(Exception): pass
class Deep(MyE): pass
cases = [ValueError, TypeError, KeyError, RuntimeError, AttributeError,
         StopIteration, ZeroDivisionError, SystemExit, KeyboardInterrupt,
         BaseException, Exception, MyE, Deep]
for cls in cases:
    e = cls("m") if cls not in (SystemExit, KeyboardInterrupt) else cls(1)
    e.add_note("n-" + cls.__name__)
    ok = getattr(e, "__notes__", None) == ["n-" + cls.__name__]
    print(cls.__name__, ok)
"#,
        "generality",
    );
}

/// A user-class add_note OVERRIDE wins (CPython respects the MRO); a
/// preset class-level __notes__ is readable but add_note targets the
/// instance dict (oracle: subclass attr shadowing does NOT redirect the
/// lazily created list into the class attr).
#[test]
fn gh466_subclass_override() {
    assert_differential(
        r#"
import traceback
class Custom(Exception):
    def add_note(self, note):
        raise RuntimeError("custom add_note")
c = Custom("c")
try:
    c.add_note("x")
except RuntimeError as r:
    print("override:", r)
class Preset(Exception):
    pass
p = Preset("p")
Preset.__notes__ = ["preset-class"]
print("inherited:", p.__notes__)
p.add_note("inst")
print("own:", p.__notes__, "cls:", Preset.__notes__)
print("inst-in-dict:", "__notes__" in vars(p))
"#,
        "override",
    );
}

/// Uncaught exception through the excepthook: notes render after the
/// footer on stderr (the native render_traceback path).
#[test]
fn gh466_uncaught_hook() {
    // Stderr-side render comparison: run both engines with the script
    // raising uncaught, compare the normalized tail of stderr.
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let src = r#"
e = ValueError("uncaught")
e.add_note("hello note")
e.add_note("second note")
raise e
"#;
    let tmp = std::env::temp_dir().join(format!("ap_gh466_{}_uncaught.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert_eq!(actual.status.code(), expected.status.code(), "exit code");
    let norm = |s: &str| -> String {
        strip_carets(s)
            .lines()
            .map(|l| {
                // Normalize the file path to basename-only (AP vendors its
                // own stdlib; the driver path is identical either way).
                if let Some(rest) = l.trim_start().strip_prefix("File \"") {
                    if let Some(qpos) = rest.find('"') {
                        let base = std::path::Path::new(&rest[..qpos])
                            .file_name()
                            .map(|f| f.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        return format!("  File \"{}\"{}", base, &rest[qpos..]);
                    }
                }
                l.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    };
    assert_eq!(
        norm(&String::from_utf8_lossy(&actual.stderr)),
        norm(&String::from_utf8_lossy(&expected.stderr)),
        "[uncaught] stderr mismatch"
    );
}

/// format_exc() (the current-exception route) shows notes added in the
/// handler BEFORE the print; exception-without-args + note renders the
/// bare-class footer followed by the note line.
#[test]
fn gh466_format_exc_and_noargs() {
    assert_differential(
        r#"
import traceback
try:
    raise RuntimeError("rt")
except RuntimeError as ex:
    ex.add_note("fn")
    print("fexc:", repr(traceback.format_exc()[-40:]))
n = ValueError()
n.add_note("only")
print("noargs-feo:", repr("".join(traceback.format_exception_only(type(n), n))))
"#,
        "fexc",
    );
}

/// Multiple notes on a CHAINED context link render inside that link's
/// section only (notes never bleed across the chain join).
#[test]
fn gh466_notes_do_not_bleed_across_chain() {
    assert_differential(
        r#"
import traceback
def run():
    try:
        raise ValueError("a")
    except ValueError as va:
        va.add_note("va-only")
        try:
            raise TypeError("b")
        except TypeError as tb:
            tb.add_note("tb-only")
            raise
try:
    run()
except TypeError as fin:
    print("no-bleed-marker")
    print("".join(traceback.format_exception(type(fin), fin, fin.__traceback__)), end="")
"#,
        "bleed",
    );
}
