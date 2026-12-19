//! gh #441 (leaf sl-tb) — traceback FRAME-LIFECYCLE differential pins vs the
//! live CPython 3.14 oracle (subprocess-per-probe, tests/README platform
//! rule; basename-tuple frame comparison — AP vendors its own stdlib so only
//! the frame FILE BASENAME is comparable, never the absolute path).
//!
//! Four landed fixes, one assertion family each:
//!  (1) chained-render source: the "During handling" / "direct cause"
//!      sections render from each LINK's own `exc.tb`, not the global
//!      tb_frames deque (probes d/h: trunk showed the NEW exception's
//!      frames in the context section).
//!  (2) catch-push dedupe: `tb_frames.push_front` in the catch arm moved
//!      inside the `!already` guard (probe_b/i: repeated catches doubled
//!      the catching frame — the ×N Console.size blocks).
//!  (3) split_off direction: the deque is push_FRONT; the handled-path
//!      truncation now drops the FRONT entries the try pushed and keeps
//!      the older OUTER tail (probe_j: trunk kept the CAUGHT frames and
//!      lost b()/d(); oracle shows the exact inverse).
//!  (4) module-frame hook: imported module bodies (importer run_loaded)
//!      prepend their `<module>` frame on an import-time raise (probe_a:
//!      oracle 4 frames, trunk 1).
//!
//! Out of scope (recorded, NOT pinned): CPython 3.14 caret anchors
//! (`~~~^^`) — never emitted by AP, cosmetic divergence.

mod common;

use std::path::Path;

/// One parsed traceback frame: (file basename, line, qualname).
type Frame = (String, usize, String);

fn parse_frames(stderr: &str) -> Vec<Frame> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        // `  File "path", line N, in qualname`
        let t = line.trim_start();
        if !t.starts_with("File \"") {
            continue;
        }
        let rest = &t[6..];
        let qpos = match rest.find('"') {
            Some(p) => p,
            None => continue,
        };
        let path = &rest[..qpos];
        let tail = rest[qpos + 1..].trim_start().strip_prefix(", line");
        let tail = match tail {
            Some(t) => t.trim(),
            None => continue,
        };
        let comma = match tail.find(',') {
            Some(p) => p,
            None => continue,
        };
        let line_no: usize = match tail[..comma].trim().parse() {
            Ok(n) => n,
            Err(_) => continue,
        };
        let qual = match tail[comma + 1..].trim().strip_prefix("in ") {
            Some(q) => q.trim().to_string(),
            None => continue,
        };
        let base = Path::new(path)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        out.push((base, line_no, qual));
    }
    out
}

/// Split a report on the chain banners into per-exception frame sections.
fn sections(stderr: &str) -> Vec<Vec<Frame>> {
    const B1: &str = "During handling of the above exception, another exception occurred:";
    const B2: &str = "The above exception was the direct cause of the following exception:";
    let mut chunks = vec![stderr.to_string()];
    for banner in [B1, B2] {
        let mut next = Vec::new();
        for c in chunks.drain(..) {
            for piece in c.split(banner) {
                next.push(piece.to_string());
            }
        }
        chunks = next;
    }
    chunks.iter().map(|c| parse_frames(c)).collect()
}

fn run_oracle(py: &str, path: &Path) -> String {
    let out = common::diagnostic_env::clean_command(py)
        .arg(path)
        .output()
        .expect("spawn python3.14 oracle");
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn run_ap(path: &Path, env: &[(&str, &str)]) -> String {
    let bin = common::probe_bin_path();
    let actual = common::fenced_output(
        common::diagnostic_env::clean_command(&bin)
            .arg(path)
            .envs(env.iter().copied()),
    );
    String::from_utf8_lossy(&actual.stderr).to_string()
}

fn stage(name: &str, body: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("gh441_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("stage dir");
    let path = dir.join(format!("{name}.py"));
    std::fs::write(&path, body).expect("stage probe");
    path
}

// ------------------------------------------------------- (1) chained render

const PROBE_D: &str = r#"
def top():
    d()

def d():
    try:
        risky()
    except ValueError:
        raise RuntimeError("rethrown uncaught")

def risky():
    raise ValueError("v")

top()
"#;

#[test]
fn context_section_renders_context_frames() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let path = stage("d", PROBE_D);
    let oracle = run_oracle(py, &path);
    let ours = run_ap(&path, &[]);
    let o_secs = sections(&oracle);
    let a_secs = sections(&ours);
    assert_eq!(
        o_secs.len(),
        2,
        "oracle probe_d must be a 2-section chained report:\n{oracle}"
    );
    assert_eq!(a_secs.len(), 2, "ours must render the chain:\n{ours}");
    // pin (gh #441 fix 1): the FIRST (context) section lists the CONTEXT
    // exception's frames — risky()'s raise among them, NOT the final
    // RuntimeError's rethrow-only section. Trunk rendered the global deque
    // for both links, so section[0] carried the rethrow frames.
    assert_eq!(
        o_secs[0], a_secs[0],
        "context section frames differ (gh #441 fix 1)\noracle: {o_secs:?}\nours:   {a_secs:?}"
    );
    assert_eq!(
        o_secs[1], a_secs[1],
        "final section frames differ\noracle: {o_secs:?}\nours:   {a_secs:?}"
    );
}

const PROBE_H: &str = r#"
def outer():
    return inner()

def inner():
    try:
        return risky()
    except ValueError:
        raise RuntimeError("rethrown")

def risky():
    raise ValueError("original")

outer()
"#;

#[test]
fn rethrow_chain_context_frames() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let path = stage("h", PROBE_H);
    let o_secs = sections(&run_oracle(py, &path));
    let ours = run_ap(&path, &[]);
    let a_secs = sections(&ours);
    assert_eq!(a_secs.len(), 2, "ours must chain:\n{ours}");
    // context section must contain risky()'s ValueError raise frame
    let risky_in_ctx = a_secs[0]
        .iter()
        .any(|(_, _, q)| q == "risky" || q == "inner");
    assert!(
        risky_in_ctx,
        "context section lost the ValueError frames (gh #441 fix 1): {:?}",
        a_secs[0]
    );
    assert_eq!(
        o_secs[0], a_secs[0],
        "context (ValueError) section diverged\noracle: {o_secs:?}\nours:   {a_secs:?}"
    );
}

// ------------------------------------------------ silence: context is None

#[test]
fn no_context_section_when_unchained() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    // probe_g/g2 family: a plain uncaught raise with NO in-flight
    // exception stays a single section (no 'During handling' text).
    const SRC: &str = r#"
def a():
    raise ValueError("solo")

a()
"#;
    let path = stage("g", SRC);
    let oracle = run_oracle(py, &path);
    let ours = run_ap(&path, &[]);
    assert!(
        !oracle.contains("During handling"),
        "fixture sanity: oracle silent"
    );
    assert!(
        !ours.contains("During handling"),
        "gh #441 fix 1 guard: None-context must render silent\n{ours}"
    );
    assert_eq!(parse_frames(&oracle), parse_frames(&ours));
}

// -------------------------------------------------- (2) no duplicate frames

#[test]
fn no_consecutive_duplicate_triples() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    // probe_i shape: repeated caught exceptions THEN an uncaught raise —
    // trunk's unconditional catch-arm push doubled the catching frame ×3
    // in the final traceback.
    const SRC: &str = r#"
def top():
    for i in range(3):
        try:
            size()
        except KeyError:
            pass
    final()

def size():
    d = {}
    return d["LINES"]

def final():
    raise AttributeError("no attr")

top()
"#;
    let path = stage("i", SRC);
    let oracle = run_oracle(py, &path);
    let ours = run_ap(&path, &[]);
    let a_frames = parse_frames(&ours);
    for w in a_frames.windows(2) {
        assert!(
            w[0] != w[1],
            "consecutive duplicate traceback frame (gh #441 fix 2): {w:?}\nstderr:\n{ours}"
        );
    }
    assert_eq!(
        parse_frames(&oracle),
        a_frames,
        "frame sequence diverged from the oracle"
    );
}

// ------------------------------------------ (3) outer frames after a catch

const PROBE_J: &str = r#"
def a():
    try:
        b()
    finally:
        try:
            c()
        except KeyError:
            pass

def b():
    d()

def d():
    raise RuntimeError("E1")

def c():
    raise KeyError("k")

a()
"#;

#[test]
fn outer_frames_retained_after_catch() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let path = stage("j", PROBE_J);
    let oracle = run_oracle(py, &path);
    let ours = run_ap(&path, &[]);
    let o = parse_frames(&oracle);
    let a = parse_frames(&ours);
    // The uncaught RuntimeError traceback must carry the OUTER frames
    // a()->b()->d() and NONE of the caught KeyError frames (the `pass`
    // line / c() never appear). Trunk's inverted split_off kept exactly
    // the caught frames and dropped b()/d().
    assert!(
        !a.iter().any(|(_, _, q)| q == "c"),
        "caught-KeyError frame leaked into the uncaught traceback (gh #441 fix 3):\n{ours}"
    );
    let quals: Vec<&str> = a.iter().map(|(_, _, q)| q.as_str()).collect();
    assert_eq!(
        o.iter().map(|t| t.2.clone()).collect::<Vec<_>>(),
        quals,
        "qualname sequence diverged\noracle frames: {o:?}\nours frames:   {a:?}"
    );
    assert_eq!(
        o, a,
        "full frame tuples diverged (basename, line, qualname)"
    );
}

// ------------------------------------------- (4) import-chain module frames

#[test]
fn module_frame_present_for_import_chain() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let root = std::env::temp_dir().join(format!(
        "gh441_a_{}_{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().subsec_nanos()
    ));
    let pk = root.join("deeppkg");
    std::fs::create_dir_all(&pk).expect("stage pkg");
    std::fs::write(
        pk.join("__init__.py"),
        "from .level1 import thing  # noqa: F401\n",
    )
    .unwrap();
    std::fs::write(
        pk.join("level1.py"),
        "from .level2 import helper  # noqa: F401\n\ndef thing():\n    return helper()\n",
    )
    .unwrap();
    std::fs::write(
        pk.join("level2.py"),
        "def helper():\n    return 1\n\nraise RuntimeError(\"boom at import time in level2\")\n",
    )
    .unwrap();
    let body = format!(
        "import sys\nsys.path.insert(0, {:?})\nimport deeppkg  # noqa: F401\nprint(\"unreachable\")\n",
        pk.parent().unwrap().to_string_lossy()
    );
    let path = root.join("driver.py");
    std::fs::write(&path, body).expect("write driver");
    let oracle = run_oracle(py, &path);
    let ours = run_ap(&path, &[]);
    let o = parse_frames(&oracle);
    let a = parse_frames(&ours);
    // oracle depth: driver <module> + __init__ + level1 + level2 = 4
    assert_eq!(
        o.len(),
        4,
        "fixture sanity — oracle 4-frame chain:\n{oracle}"
    );
    assert!(
        a.len() >= o.len(),
        "AP dropped import-chain module frames (gh #441 fix 4): ours {a:?} vs oracle {o:?}\n{ours}"
    );
    assert_eq!(
        o, a,
        "import-chain frames diverged\noracle: {o:?}\nours:   {a:?}"
    );
    std::fs::remove_dir_all(&root).ok();
}

// --------------------------------------- tier parity: tree AND bytecode

#[test]
fn bytecode_tier_outer_frames_match_tree() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let path = stage("tier", PROBE_J);
    let oracle = parse_frames(&run_oracle(py, &path));
    // tree tier: full byte-shape parity
    let tree = parse_frames(&run_ap(&path, &[("APX_TIER", "tree")]));
    assert_eq!(oracle, tree, "tier tree: frame tuples diverged");
    // bytecode tier: fix-3 mirror property on the FIRST section. The bc
    // tier has PRE-EXISTING chained-report divergence (old trunk rendered
    // two truncated copies of the caught frames — sections[0] carried
    // only <module>+the `pass` frame, no b/d at all); its first section
    // now carries the outer unwind frames. Full bc chain-shape parity is
    // a separate pre-existing defect, recorded as a finding (not pin it
    // equal-or-better than trunk, not oracle-equal).
    let bc_secs = sections(&run_ap(&path, &[("APX_TIER", "bytecode")]));
    let s0 = bc_secs.first().map(|v| v.as_slice()).unwrap_or(&[]);
    assert!(
        s0.iter().any(|(_, l, q)| q == "d" && *l == 15)
            && s0.iter().any(|(_, l, q)| q == "b" && *l == 12),
        "tier bytecode: outer b/d frames lost from the first section (gh #441 fix 3 mirror): {s0:?}"
    );
    assert!(
        !s0.iter().any(|(_, l, q)| q == "a" && *l == 9) && !s0.iter().any(|(_, _, q)| q == "c"),
        "tier bytecode: caught except-body frames dominate the first section (gh #441 fix 2/3 mirror): {s0:?}"
    );
}
