//! Issue #178 differential pin: bytecode-tier finally inline copies must
//! not double-run their finalbody or self-catch the exception their own
//! finally raised.
//!
//! Root cause (see GitHub issue bhodgens/antipythony#178): lower.rs emits
//! FINALLY-PENDING inline copies at break/continue/return SITES, and those
//! copies sit INSIDE the enclosing try's exception-table arc (the
//! zero-cost-range design). When a copy raised, bytecode_interp's
//! find_handler(pc) re-dispatched into the SAME try:
//! - try/finally       -> the unwinding epilogue copy ran AGAIN (duplicate
//!                        stdout: 'f' twice instead of once).
//! - try/except/finally -> the fresh exception self-matched the try's own
//!                        except handler (CPython never guards a finally
//!                        with its own except).
//! Fix: the wasm #72 entered-flag ported to the bytecode tables — each
//! inline copy sets a hidden per-try slot before its body; the unwind-
//! epilogue head and the except-matcher heads are guarded on that flag
//! (set -> skip the finalbody, resume the unwind). Plus the outer
//! try/except/finally arc now ends at the normal epilogue head so a raise
//! from the normal completion path is no longer guarded by its own try.
//!
//! Gate: each shape runs under CPython 3.14 `-S` (reference) and under
//! antipythony `APX_TIER=bytecode`; stdout must be byte-exact, the exit
//! code equal, and the last stderr line (the exception summary — the full
//! traceback BODY differs project-wide by the 3.14 fine-grained `~~~^^^`
//! anchor renderer gap, gh41-style tail comparison) equal.
//!
//! Tree-tier scope note: the tree-walker has its own pre-existing bug
//! class on raising-finally (it swallows or misroutes the finally's
//! exception — shapes g1/g2/g3/g4/g7/g8 diverge there independently of
//! this fix; that is NOT #178's tier and is tracked separately). Only the
//! two shapes the tree tier already gets right (g5, g6) are pinned under
//! APX_TIER=0, as regression controls.
//!
//! Skips when python3.14 is unavailable (AP_REQUIRE_REFERENCE=1 flips the
//! skip to a hard failure). Interpreter probes run under the common
//! fenced executor (RSS/deadline fence, #121 discipline).

mod common;

/// Run `src` under the reference with `-S -c`; (stdout, last-stderr-line, rc).
fn reference_triple(py: &str, src: &str) -> (String, String, i32) {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python3.14");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        last_line(&String::from_utf8_lossy(&out.stderr)),
        out.status.code().unwrap_or(-1),
    )
}

/// Last non-blank line of a string (empty when none).
fn last_line(s: &str) -> String {
    s.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_string()
}

/// Last non-empty stderr line of our run (the exception summary tail).
fn ours_tail(err: &[u8]) -> String {
    last_line(&String::from_utf8_lossy(err))
}

/// Byte-exact bytecode-tier differential on one shape.
fn check_bytecode(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let (r_out, r_tail, r_rc) = reference_triple(py, src);
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", "bytecode")]);
    let out_s = String::from_utf8_lossy(&out).into_owned();
    let tail = ours_tail(&err);
    assert_eq!(
        (r_rc, r_out.as_str(), r_tail.as_str()),
        (rc, out_s.as_str(), tail.as_str()),
        "issue178 {name} bytecode tier: observable mismatch\n  ref rc={r_rc} stdout={r_out:?} tail={r_tail:?}\n  ours rc={rc} stdout={out_s:?} tail={tail:?}",
    );
}

/// Byte-exact tree-tier control on one shape (only shapes where the tree
/// tier is already CPython-correct are pinned here — see module docs).
fn check_tree(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let (r_out, r_tail, r_rc) = reference_triple(py, src);
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", "0")]);
    let out_s = String::from_utf8_lossy(&out).into_owned();
    let tail = ours_tail(&err);
    assert_eq!(
        (r_rc, r_out.as_str(), r_tail.as_str()),
        (rc, out_s.as_str(), tail.as_str()),
        "issue178 {name} tree tier control: observable mismatch\n  ref rc={r_rc} stdout={r_out:?} tail={r_tail:?}\n  ours rc={rc} stdout={out_s:?} tail={tail:?}",
    );
}

// ---------------------------------------------------------------------------
// CPython 3.14.7 anchors (recorded via /opt/homebrew/bin/python3.14 -S):
// each shape below lists the EXACT reference stdout / stderr-tail / rc as
// captured for the spec pack. These are the byte-exact contract.
// ---------------------------------------------------------------------------

/// Issue gate shape: outer try/except wrapping `for i in [0]: try: break
/// finally: print('f'); raise ValueError('v')`. CPython: exactly ONE 'f',
/// the ValueError reaches the OUTER except (never self-caught by the
/// inner try — there is no inner except here — and no epilogue re-run),
/// then 'after'. Trunk bytecode printed 'f' TWICE.
/// Anchor: stdout "f\ncaught v\nafter\n", rc 0.
const S1_BREAK_RAISING_FINALLY: &str = r#"
def g():
    try:
        for i in [0]:
            try:
                break
            finally:
                print('f')
                raise ValueError('v')
    except ValueError as e:
        print('caught', e)
    print('after')
g()
"#;

/// Direct raise in the finally body while the try body is unwinding:
/// CPython: 'f' once, ValueError REPLACES the KeyError on the way out.
/// Anchor: stdout "f\n", stderr tail "ValueError: v", rc 1.
const S2_RAISE_OVER_UNWIND: &str = r#"
def g():
    try:
        raise KeyError('k')
    finally:
        print('f')
        raise ValueError('v')
g()
"#;

/// return-in-try with a raising finally: the finally's raise overrides
/// the pending return (CPython 3.14: SyntaxWarning-free at this position,
/// raise wins). Anchor: stdout "f\n", tail "ValueError: v", rc 1.
const S3_RETURN_RAISING_FINALLY: &str = r#"
def g():
    try:
        return 1
    finally:
        print('f')
        raise ValueError('v')
g()
"#;

/// continue variant of the gate shape. Anchor: stdout "f\ncaught v\nafter\n", rc 0.
const S4_CONTINUE_RAISING_FINALLY: &str = r#"
def g():
    try:
        for i in [0, 1]:
            try:
                continue
            finally:
                print('f')
                raise ValueError('v')
    except ValueError as e:
        print('caught', e)
    print('after')
g()
"#;

/// try/except/finally: handler re-raises, own finally runs once, the
/// re-raise propagates OUT of the whole try (not self-caught), outer
/// except catches. Tree tier already correct here — dual pin.
/// Anchor: stdout "h\nf\ncaught v\nafter\n", rc 0.
const S5_EXCEPT_FINALLY_HANDLER_RERAISE: &str = r#"
def g():
    try:
        try:
            raise KeyError('k')
        except KeyError:
            print('h')
            raise ValueError('v')
        finally:
            print('f')
    except ValueError as e:
        print('caught', e)
    print('after')
g()
"#;

/// Normal fallthrough with a loop-reentered finally (baseline shape):
/// finally runs once per iteration + zero double-runs. Tree tier already
/// correct — dual pin. Anchor: stdout "f\nf\nafter\n", rc 0.
const S6_NORMAL_LOOP_FINALLY: &str = r#"
def g():
    for i in [0, 1]:
        try:
            pass
        finally:
            print('f')
    print('after')
g()
"#;

/// continue exiting a region with raising finally, no outer handler:
/// 'F' exactly once, ValueError propagates. Anchor: stdout "F\n",
/// tail "ValueError: v", rc 1.
const S7_CONTINUE_UNHANDLED: &str = r#"
def g():
    for i in [0]:
        try:
            continue
        finally:
            print('F')
            raise ValueError('v')
g()
"#;

/// Self-catch anchor: inner try/except/finally where the break-copy's
/// raise would (pre-fix) match the SAME try's except handler (printing
/// 'self'); CPython routes it outward to the outer except ('outer'),
/// finalbody once. Anchor: stdout "f\nouter\n", rc 0.
const S8_SELFCATCH_PIN: &str = r#"
def g():
    try:
        for i in [0]:
            try:
                break
            except ValueError:
                print('self')
            finally:
                print('f')
                raise ValueError('v')
    except ValueError:
        print('outer')
g()
"#;

#[test]
fn issue178_gate_shape_break_copy() {
    check_bytecode("s1_break", S1_BREAK_RAISING_FINALLY);
}

#[test]
fn issue178_raise_over_unwind() {
    check_bytecode("s2_raise_over", S2_RAISE_OVER_UNWIND);
}

#[test]
fn issue178_return_copy_raises() {
    check_bytecode("s3_return", S3_RETURN_RAISING_FINALLY);
}

#[test]
fn issue178_continue_copy_raises() {
    check_bytecode("s4_continue", S4_CONTINUE_RAISING_FINALLY);
}

#[test]
fn issue178_handler_reraise_finally_once() {
    check_bytecode("s5_except_finally", S5_EXCEPT_FINALLY_HANDLER_RERAISE);
    check_tree("s5_except_finally", S5_EXCEPT_FINALLY_HANDLER_RERAISE);
}

#[test]
fn issue178_normal_fallthrough_baseline() {
    check_bytecode("s6_normal", S6_NORMAL_LOOP_FINALLY);
    check_tree("s6_normal", S6_NORMAL_LOOP_FINALLY);
}

#[test]
fn issue178_continue_unhandled_once() {
    check_bytecode("s7_continue_unhandled", S7_CONTINUE_UNHANDLED);
}

#[test]
fn issue178_no_self_catch_of_own_except() {
    check_bytecode("s8_selfcatch", S8_SELFCATCH_PIN);
}
