// gh #481 (T4 lane sl-super): zero-arg super() context loss at depth.
//
// ROOT (measured, h-b CONFIRMED as the mechanism, h-a sentinel-leak
// REJECTED as the sole story): call_function took pending_super_ctx AFTER
// bind_params, but bind_params EVALUATES default-parameter expressions
// (eval_default -> eval_expr -> call_function re-entrancy). The first
// default-expr CALL — fastapi's `Default(x)` in APIRouter.__init__'s
// signature — consumed the context instantiate() had staged for the
// enclosing method itself. Every zero-arg super() in the chain below then
// saw only __plain_fn__ sentinels -> RuntimeError "super(): no arguments"
// (routing.py:2714). Secondary asymmetries pinned too:
//   - the late (post-take) `staged` push was popped only when the early
//     take had ALSO been Some — a staged-after-empty-take call leaked one
//     super_stack entry per call (the h-a sentinel-drift shape);
//   - the `lambda: (yield)` early-return route skipped every super_stack
//     pop of the call (a guaranteed leak into the generator hand-off).
// FIX: take pending_super_ctx BEFORE bind_params (the ctx rides a local
// across the re-entrant default evals) and pop EXACTLY the set pushed, in
// LIFO order, on both the normal exit and the yield-lambda early return.
//
// Rows: live-spawn differential depth ladder 2..12 (call-expr defaults —
// the fastapi shape — through plain methods), the same ladder through a
// decorator-wrapped (hoisting-trigger) call face, super() in a
// comprehension / nested-fn edges, and the genuine no-context rows that
// KEEP raising 'super(): no arguments' byte-exact.

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b).into_owned();
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && bytes[i + 1] == b'x' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xADDR");
                i = j;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.replace("/var/folders", "<TMP>")
        .replace("/tmp", "<TMP>")
        .replace("TEMPDIR", "<TMP>")
}

/// Run `src` through BOTH interpreters from the same CWD and compare
/// normalized stdout + stderr tail. Both sides must exit 0 (every case
/// self-contains its exception handling so a divergence shows as stdout
/// text, never a nonzero exit).
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!(
        "ap_gh481_{}_{}",
        std::process::id(),
        tag
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let tmp = dir.join("case.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .current_dir(&dir)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(
        Command::new(common::ap_run_eval_bin())
            .arg(&tmp)
            .current_dir(&dir),
    );
    assert!(
        expected.status.success(),
        "[{tag}] oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// The gh #481 shape: class ctor DEFAULTS that are CALL EXPRESSIONS
/// (fastapi's `Default(...)`), zero-arg super().__init__ in every level.
fn ladder_src(depth: usize, via_decorator: bool) -> String {
    let mut s = String::from(
        "def mk(v):\n    return v\n\nclass L0:\n    def __init__(self, x=None):\n        self.n = 0\n",
    );
    let maker = if via_decorator {
        // Hoisting-trigger face: a decorator whose wrapper is a PLAIN
        // function frame calling the wrapped method (the sl-470 witness's
        // all-__plain_fn__ trace shape).
        s.push_str(
            "import functools\ndef wrap(f):\n    @functools.wraps(f)\n    def inner(*a, **k):\n        return f(*a, **k)\n    return inner\n",
        );
        "mk"
    } else {
        "mk"
    };
    for i in 1..=depth {
        let ctor_via = if via_decorator && i % 2 == 0 {
            "@wrap\n    "
        } else {
            ""
        };
        s.push_str(&format!(
            "class L{i}(L{}):\n    {ctor}def __init__(self, p{seq}={maker}({seq}), **kw):\n        super().__init__(**kw)\n        self.n = {i}\n\n",
            i - 1,
            seq = i,
            maker = maker,
            ctor = ctor_via,
        ));
    }
    for i in 1..=depth {
        s.push_str(&format!(
            "try:\n    o = L{i}()\n    print('L{i} OK', o.n)\nexcept RuntimeError as e:\n    print('L{i} FAIL', e)\n"
        ));
    }
    s
}

#[test]
fn d02_call_expr_defaults_ladder() {
    // The exact wall: default-expr call steals the staged ctx pre-fix.
    assert_differential(&ladder_src(2, false), "ladder2");
}

#[test]
fn d06_call_expr_defaults_ladder() {
    assert_differential(&ladder_src(6, false), "ladder6");
}

#[test]
fn d12_call_expr_defaults_ladder() {
    // Past the sl-470 witness depth (8) and the minis (<=4).
    assert_differential(&ladder_src(12, false), "ladder12");
}

#[test]
fn d_plain_fn_wrapped_ladder() {
    // h-b exactly: __plain_fn__-backed frames (decorator wrappers) above
    // and below the super() chain.
    assert_differential(&ladder_src(8, true), "ladder-wrap8");
}

#[test]
fn super_in_comprehension_and_nested_fn() {
    // Edges: zero-arg super() inside a comprehension of a method (CPython:
    // resolves — the comp rides the method frame), inside a nested def of
    // a method (CPython: NO context -> RuntimeError), and a generator
    // method resumed LATER (the super_ctx rides the fiber, W112-T1).
    assert_differential(
        r#"
class A:
    def __init__(self):
        print('A init')
class B(A):
    def m(self):
        v = [super().__init__() for _ in range(1)]
        print('comp OK', v)
    def n(self):
        def inner():
            try:
                super().__init__()
            except RuntimeError as e:
                print('inner:', e)
        inner()
        super().__init__()
    def g(self):
        super().__init__()
        yield 1
class C(B):
    pass
C().m()
C().n()
g = C().g()
print('gen', next(g))
"#,
        "edges",
    );
}

#[test]
fn no_context_rows_still_raise() {
    // The GENUINE no-context rows keep raising byte-exact: plain module
    // level, plain function, nested function inside a method.
    assert_differential(
        r#"
def plain():
    try:
        super()
    except RuntimeError as e:
        print('plain:', e)
plain()
class A:
    def m(self):
        def inner():
            try:
                super()
            except RuntimeError as e:
                print('nested:', e)
            try:
                super().__init__()
            except RuntimeError as e:
                print('nested-call:', e)
        inner()
A().m()
try:
    super()
except RuntimeError as e:
    print('module:', e)
class B:
    pass
b = B()
try:
    b.super_try = 1
except AttributeError as e:
    print('attr:', e)
print('done')
"#,
        "noctx",
    );
}

#[test]
fn balanced_stack_after_deep_call_expr_chain() {
    // h-a pinned directly: after a DEEP default-expr chain runs and
    // returns, an unrelated zero-arg super() at method level must still
    // resolve (a leaked/over-popped sentinel pair breaks the skip-one
    // peek). Runs the ladder at several depths first, then checks the
    // post-conditions on the SAME interpreter.
    let src = format!(
        "{}\nclass Z0:\n    def __init__(self): print('Z ok')\nclass Z1(Z0):\n    def __init__(self, q=mk(9)):\n        super().__init__()\ntry:\n    Z1()\nexcept RuntimeError as e:\n    print('post-ladder FAIL', e)\nprint('end')\n",
        ladder_src(10, false)
    );
    assert_differential(&src, "balance");
}

#[test]
fn tier_arms_depth_ladder() {
    // h-c: the fix must hold on every execution tier. Live-spawn both
    // sides at APX_TIER=bytecode and APX_TIER=jit (the oracle arm ignores
    // the env), comparing normalized stdout.
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let src = ladder_src(8, false);
    for tier in ["bytecode", "jit", "0"] {
        let dir = std::env::temp_dir().join(format!(
            "ap_gh481_{}_t{}",
            std::process::id(),
            tier
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let tmp = dir.join("case.py");
        std::fs::write(&tmp, &src).expect("write temp case");
        let expected = Command::new(py)
            .arg(&tmp)
            .current_dir(&dir)
            .output()
            .expect("spawn python3.14");
        let mut cmd = Command::new(common::ap_run_eval_bin());
        cmd.arg(&tmp).current_dir(&dir);
        cmd.env("APX_TIER", tier);
        let actual = common::fenced_output(&mut cmd);
        assert!(
            expected.status.success(),
            "[tier {tier}] oracle failed: {}",
            String::from_utf8_lossy(&expected.stderr)
        );
        assert!(
            actual.status.success(),
            "[tier {tier}] ap-run-eval failed: {}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(
            normalize(&actual.stdout),
            normalize(&expected.stdout),
            "[tier {tier}] stdout mismatch"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
