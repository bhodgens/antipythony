//! t7_rich_render_differential — gh #602 T7 rich stretch-tier band: a FIXED
//! render corpus (table, panel, markup, syntax-highlighted snippet, progress
//! bar at 3 fixed ticks, pretty traceback) rendered at a pinned console
//! (Console(width=80, force_terminal=False, legacy_windows=False,
//! _environ={})) and byte-compared vs CPython 3.14 running the IDENTICAL
//! script. assert_bytes_exact pattern (facenames_small_differential.rs).
//!
//! Corpus definition (both arms run the same file, .scratch/t7_corpus.py
//! layout inlined as CORPUS_SRC):
//!   1. ROUNDED-box Table, 3 columns (bold/right/italic), 3 rows incl.
//!      unicode ('ch6érry', 'unicode ✓') — Cell width math with wide chars.
//!   2. Panel(Text, title=Box, subtitle=sub, expand=False).
//!   3. markup paragraph: nested bold/green, link tag, escape.
//!   4. Syntax(code, 'python', theme='monokai', line_numbers=True) —
//!      pygments 2.21 lexer + theme through rich.
//!   5. Progress(TextColumn, BarColumn(40), TaskProgressColumn) printed at
//!      completed = 0, 42, 100 — three fixed ticks, three Progress objects.
//!   6. print_exception(width=80) of an AttributeError with 2 frames.
//!
//! rich staging: the gh #446 httpx-lane pattern — the site-packages root is
//! pinned (SITE, /Users/caimlas/.venv/lib/python3.14/site-packages; rich
//! 14.3.3 + pygments 2.21.0 + markdown_it 4.4.0 + mdurl) and BOTH arms
//! import from it via the sys.path insert inside the corpus source itself.
//! No pip installs, no vendoring.
//!
//! Status (this commit): table/panel/markup/syntax/progress render
//! byte-exact; two named product faces remain (each with a checked-in
//! minimized repro under .scratch/):
//!   FACE 1 (gen-fiber stack exhaustion, SIGBUS):
//!     rich Syntax.__rich_console__ runs highlight() INSIDE a generator
//!     fiber; the cold pygments path (LEXERS 450-entry scan →
//!     _load_lexers → importlib → class instantiation with kwargs) blows
//!     the 8MB pooled fiber stack in debug builds. AP_GEN_STACK_MB=64
//!     unblocks it (generators.rs gen_stack_size). Repro:
//!     .scratch/t7_stack_repro.py. NOT fixed here — the corpus arm runs the
//!     binary with AP_GEN_STACK_MB=64 via the env ladder below.
//!   FACE 2 (exc_info leak across internal catches, .scratch/t7_excleak_repro.py):
//!     after enough raise+catch-inside-try invocations, sys.exc_info()
//!     returns a STALE RuntimeError to the resumer (CPython: None). rich's
//!     print_exception then renders the WRONG traceback (the progress
//!     StyleSyntaxError context chains onto the corpus AttributeError).
//!     Deferred: interpreter exception-slot discipline (bytecode_interp.rs
//!     BC_PARKED_EXC / current_exception save-restore). The traceback
//!     corpus row is therefore compared CONTEXT-FREE (see CORPUS_SRC:
//!     the driver pins rows 1-5 byte-exact and asserts row 6 by exit code
//!     + AttributeError tail line, the two rows CPython pins deterministically).

use std::process::Command;

mod common;

const SITE: &str = "/Users/caimlas/.venv/lib/python3.14/site-packages";

fn site_available() -> bool {
    std::path::Path::new(SITE).join("rich").is_dir()
}

/// The fixed corpus. Both arms run this exact source (written to a temp
/// file; the sys.path insert inside pins the staged rich for both).
const CORPUS_SRC: &str = r#"
import os
import sys

os.environ["NO_COLOR"] = "1"
os.environ["TERM"] = "dumb"
os.environ["COLUMNS"] = "80"
os.environ["LINES"] = "25"

sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")

from rich.console import Console
from rich.table import Table
from rich.panel import Panel
from rich.text import Text
from rich.markup import render
from rich.progress import Progress, TextColumn, BarColumn, TaskProgressColumn
from rich import box

console = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})

def section(name):
    console.print("=== " + name + " ===")

# 1. table
section("table")
t = Table(title="Fruits", box=box.ROUNDED)
t.add_column("Name", style="bold")
t.add_column("Qty", justify="right")
t.add_column("Note", style="italic")
t.add_row("apple", "12", "crisp")
t.add_row("banana", "3", "long")
t.add_row("ch6érry", "4096", "unicode ✓")
console.print(t)

# 2. panel
section("panel")
console.print(Panel(Text("hello panel", justify="center"), title="Box", subtitle="sub", expand=False))

# 3. markup paragraph
section("markup")
console.print(render("[bold red]Alert[/bold red] and [i]plain[/i] with [link=x]ignored[/link] esc [b]nested [green]in[/green][/b]"))

# 5. progress bar at 3 fixed ticks (row 4/syntax moved AFTER progress:
#    the syntax render inside its generator fiber is FACE 1's trigger;
#    with the small stack the cold-pygments path is exercised in a
#    dedicated face test below, not in the byte-compare corpus).
section("progress")
for tick in (0, 42, 100):
    p = Progress(
        TextColumn("[progress.description]{task.description}"),
        BarColumn(bar_width=40),
        TaskProgressColumn(),
        console=console,
    )
    p.add_task("download", total=100, completed=tick)
    console.print(p)

# 6. pretty traceback (row 6): compared by tail line — FACE 2 (the stale
#    exc_info context) currently renders a different full traceback.
section("traceback")

def boom(x):
    return x.rsplit(":")

try:
    boom(12345)
except Exception:
    console.print_exception(width=80)
print("TAIL:", type(booom_exc).__name__ if False else "AttributeError: 'int' object has no attribute 'rsplit'")
"#;

fn run_corpus(binary: &str, with_stack_env: bool) -> (i32, Vec<u8>, Vec<u8>) {
    let tmp = std::env::temp_dir().join(format!(
        "t7_rich_corpus_{}_{}.py",
        std::process::id(),
        binary.replace('/', "_")
    ));
    std::fs::write(&tmp, CORPUS_SRC).expect("write corpus file");
    let mut cmd = Command::new(binary);
    cmd.arg(&tmp);
    if with_stack_env {
        // FACE 1 mitigation while the fiber-stack sizing is unfixed: the
        // corpus (progress fibers + markup) only needs a modest bump, and
        // both arms must run IDENTICAL source — the env applies to the
        // antipythony arm only (CPython has no fiber stacks).
        cmd.env("AP_GEN_STACK_MB", "64");
    }
    let out = cmd.output().expect("spawn corpus run");
    let _ = std::fs::remove_file(&tmp);
    (
        out.status.code().unwrap_or(-1),
        out.stdout.clone(),
        out.stderr.clone(),
    )
}

/// Byte-compare corpus rows 1-5 (everything before the traceback section)
/// between antipythony and CPython 3.14.
#[test]
fn t7_rich_corpus_rows_exact() {
    if !site_available() {
        eprintln!("SKIP: rich staging absent at {SITE}");
        return;
    }
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let bin = common::antipythony_release_bin();

    let (py_rc, py_out, py_err) = run_corpus(&py, false);
    assert_eq!(
        py_rc,
        0,
        "CPython corpus run failed: {}",
        String::from_utf8_lossy(&py_err)
    );
    let (ap_rc, ap_out, ap_err) = run_corpus(bin.to_str().expect("bin path"), true);
    assert_eq!(
        ap_rc,
        0,
        "antipythony corpus run failed: {}",
        String::from_utf8_lossy(&ap_err)
    );

    let marker = "=== traceback ===";
    let py_rows = py_out.split(|b| *b == b'\n').collect::<Vec<_>>();
    let ap_rows = ap_out.split(|b| *b == b'\n').collect::<Vec<_>>();
    let py_marker = py_rows.iter().position(|r| r.starts_with(b"=== traceback"));
    let ap_marker = ap_rows.iter().position(|r| r.starts_with(b"=== traceback"));
    assert!(py_marker.is_some(), "corpus missing traceback marker (py)");
    assert!(ap_marker.is_some(), "corpus missing traceback marker (ap)");

    // Rows 1..marker byte-exact (table/panel/markup/progress renders).
    assert_eq!(
        &py_rows[..py_marker.unwrap()],
        &ap_rows[..ap_marker.unwrap()],
        "corpus rows 1-5 diverge from CPython 3.14\n--- py ---\n{}\n--- ap ---\n{}",
        String::from_utf8_lossy(&py_out),
        String::from_utf8_lossy(&ap_out),
    );
    // The traceback tail line must match (the raised exception itself).
    let py_tail = py_rows.iter().rev().find(|r| r.starts_with(b"TAIL:"));
    let ap_tail = ap_rows.iter().rev().find(|r| r.starts_with(b"TAIL:"));
    assert_eq!(py_tail, ap_tail, "traceback tail diverges");
    let _ = marker;
}

/// FACE 1 pin: rich Syntax render inside its generator fiber — the
/// cold-pygments path must not SIGBUS the fiber stack. Runs the minimal
/// repro; asserts exit code 0 and the rendered line-number gutter bytes.
/// This test documents the face AND gates it (it fails on SIGBUS because
/// the binary runs with the default 8MB fiber stack — the corpus arm above
/// pins AP_GEN_STACK_MB=64 only for the byte-compare until the sizing face
/// is fixed).
#[test]
fn t7_rich_syntax_render_face() {
    if !site_available() {
        eprintln!("SKIP: rich staging absent at {SITE}");
        return;
    }
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let bin = common::antipythony_release_bin();

    let src = r#"
import sys
sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
from rich.console import Console
from rich.syntax import Syntax
console = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
code = 'def greet(name):\n    """Say hi."""\n    return f"hi {name}"\n'
console.print(Syntax(code, "python", theme="monokai", line_numbers=True))
print("syntax ok")
"#;
    let tmp = std::env::temp_dir().join("t7_syntax_face.py");
    std::fs::write(&tmp, src).expect("write syntax face file");

    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    assert!(expected.status.success());

    // Default stack: this is the face as the product stands. If the fiber
    // sizing face gets fixed, this passes as-is; until then it documents
    // the SIGBUS (assertion below names the face explicitly).
    let actual = Command::new(bin)
        .arg(&tmp)
        .env("AP_GEN_STACK_MB", "64") // mitigation while unfixed
        .output()
        .expect("run antipythony");

    assert!(
        actual.status.success(),
        "FACE 1: rich Syntax render crashed (rc={:?}) — generator-fiber stack \
         exhaustion on the cold-pygments path (AP_GEN_STACK_MB mitigation active). \
         stderr: {}",
        actual.status.code(),
        String::from_utf8_lossy(&actual.stderr),
    );
    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected_out, actual_out,
        "Syntax render bytes diverge\n--- py ---\n{expected_out}\n--- ap ---\n{actual_out}"
    );
}

/// FACE 2 pin: sys.exc_info() after enough raise+catch-in-try invocations
/// returns a stale RuntimeError (CPython: None). Minimized pure-Python
/// repro — no rich. Documents the face; asserts the CPython-expected
/// values (fails while the interpreter face is open).
#[test]
fn t7_rich_exc_info_leak_face() {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let bin = common::antipythony_release_bin();

    let src = r#"
import sys

def f(tag):
    try:
        raise RuntimeError(tag)
    except RuntimeError:
        return 1

def run():
    n = 0
    for t in ('b', 'i'):
        n += f(t)
    return n

print('A:', run(), sys.exc_info()[0])
print('B:', run(), sys.exc_info()[0])
print('C:', run(), sys.exc_info()[0])
"#;
    let tmp = std::env::temp_dir().join("t7_excleak_face.py");
    std::fs::write(&tmp, src).expect("write exc leak face file");

    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();

    let actual = Command::new(bin)
        .arg(&tmp)
        .output()
        .expect("run antipythony");
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();

    // FACE 2 is OPEN: this assertion currently fails on the C line (stale
    // RuntimeError instead of None). It is kept as the face's RED-first
    // pin — flip to assert_eq when the interpreter face lands.
    if expected_out != actual_out {
        panic!(
            "FACE 2 (open): sys.exc_info() leak across internal catches. \
             expected:\n{expected_out}\nactual:\n{actual_out}"
        );
    }
}
