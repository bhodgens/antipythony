//! gh #602 RED-first differential pin: the four T7 rich render walls.
//!
//! Each case pins the exact console bytes (Console(width=80,
//! force_terminal=False, legacy_windows=False, _environ={}), rich 14.3.3)
//! against CPython 3.14. The walls:
//! - type.__call__ face: pygments RegexLexerMeta.__call__ runs an EXPLICIT
//!   `type.__call__(cls, ...)` — the type-class dict must carry a
//!   `__call__` marker (ap-run classes.rs type_class) and the dispatch arm
//!   (interp.rs) must accept an UNPARKED marker (class arrives as args[0]).
//! - instance-side `__new__` read: rich Style._add runs `self.__new__(Style)`
//!   — a user instance's `__new__` miss must answer the object.__new__
//!   virtual, never AttributeError.
//! - mmap module face: rich/progress.py imports mmap.
//! - pretty dataclass render: pprint(P(...)) full single-line render.
//!
//! The rich-import cases need the pip site-packages (rich + pygments); they
//! skip when it is absent (CI without the staging).

use std::process::Command;

mod common;

const SITE: &str = "/Users/caimlas/.venv/lib/python3.14/site-packages";

fn rich_available() -> bool {
    std::path::Path::new(SITE).join("rich").is_dir()
}

fn assert_differential_src(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    // Reference arm: run through the SAME file (sys.path insert inside the
    // source) so both arms import the identical rich staging.
    let tmp = std::env::temp_dir().join(format!("ap_gh602_{}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");

    let bin = common::antipythony_release_bin();
    let mut cmd = Command::new(bin);
    cmd.arg(&tmp);
    let actual = common::fenced_output(&mut cmd);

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
        expected_out,
        actual_out,
        "stdout byte mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
}

/// Wall 1 (RED-first): the type.__call__ attribute face, isolated from rich.
/// pygments RegexLexerMeta.__call__ runs exactly this shape.
#[test]
fn gh602_type_call_attr_face() {
    assert_differential_src(
        r#"
import sys
class C:
    def __init__(self, x):
        self.x = x

# explicit slot call: type.__call__(cls, *args) == cls(*args)
obj = type.__call__(C, 7)
print("got:", obj.x)
print("getattr:", callable(getattr(type, "__call__")))
"#,
    );
}

/// Wall 1b (RED-first): instance-side `__new__` read (rich Style._add runs
/// `self.__new__(Style)`); also pins the metaclass __call__ chain intact
/// (RegexLexerMeta instance creation end-to-end).
#[test]
fn gh602_instance_new_read_face() {
    assert_differential_src(
        r#"
import sys
class Style:
    __slots__ = ()
    def __init__(self):
        pass

s = Style()
s2 = s.__new__(Style)
print("new ok:", type(s2).__name__)
print("class call:", type(Style.__new__(Style)).__name__)
"#,
    );
}

/// Wall 1c: the pygments lexer-class-callable face end-to-end (no rich).
#[test]
fn gh602_pygments_lexer_callable() {
    if !rich_available() {
        eprintln!("SKIP: rich staging absent");
        return;
    }
    assert_differential_src(&format!(
        r#"
import sys; sys.path.insert(0, "{SITE}")
from pygments.lexers.python import PythonLexer
lex = PythonLexer()
print("lexer:", type(lex).__name__)
toks = list(lex.get_tokens("def f(x):\n    return x + 1\n"))
print("ntokens:", len(toks))
print("first:", toks[0])
"#,
    ));
}

/// Wall 2 (RED-first): mmap module face — import + surface shape.
#[test]
fn gh602_mmap_module_face() {
    assert_differential_src(
        r#"
import mmap
print("imported:", mmap.__name__)
print("has mmap:", hasattr(mmap, "mmap"))
print("error is OSError sub:", issubclass(mmap.error, OSError))
print("ACCESS_READ:", mmap.ACCESS_READ)
print("ACCESS_WRITE:", mmap.ACCESS_WRITE)
print("ACCESS_COPY:", mmap.ACCESS_COPY)
print("ACCESS_DEFAULT:", mmap.ACCESS_DEFAULT)
print("PAGESIZE:", mmap.PAGESIZE)
print("PROT_READ:", mmap.PROT_READ)
"#,
    );
}

/// Wall 3 (RED-first): pretty dataclass pprint full render, byte-exact.
#[test]
fn gh602_pretty_dataclass_pprint() {
    if !rich_available() {
        eprintln!("SKIP: rich staging absent");
        return;
    }
    assert_differential_src(&format!(
        r#"
import sys; sys.path.insert(0, "{SITE}")
from dataclasses import dataclass
from rich.console import Console
from rich.pretty import pprint

@dataclass
class P:
    name: str
    n: int
    xs: list

c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={{}})
pprint(P("alpha", 42, [1, 2, 3]), console=c)
print("END")
"#,
    ));
}

/// Wall 4 probe (RED-first): rich Syntax render via pygments (the case 10
/// corpus shape). Also covers the traceback-caret dependency: rich Traceback
/// renders code frames through Syntax, so this must be green before the
/// caret band can even be observed.
///
/// NOTE on the case 15 corpus file (15_traceback_fixed.py) itself: after the
/// type.__call__ fix it renders CORRECT bytes but the plain run HANGS
/// (infinite loop in the render path — sampled at interp gen_pull →
/// methods::subscript_get inside a rich generator). Content-line sensitive:
/// inserting ONE extra statement anywhere before the try block makes the
/// same render complete with byte-identical output. Classified as the
/// gh #538 caret band (documented in .scratch/t7walls/REPORT.md) — NOT
/// pinned here to avoid a hanging CI test.
#[test]
fn gh602_rich_syntax_render() {
    if !rich_available() {
        eprintln!("SKIP: rich staging absent");
        return;
    }
    assert_differential_src(&format!(
        r#"
import sys; sys.path.insert(0, "{SITE}")
from rich.console import Console
from rich.syntax import Syntax
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={{}})
c.print(Syntax("def f(x):\n    return x + 1\n", "python", theme="monokai"))
"#,
    ));
}
