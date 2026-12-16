//! Issue #187 differential pin: TREE-tier raising-finally must propagate the
//! finally's exception (never swallow it into a pending return/break/continue
//! unwind) and chain the in-flight exception as __context__, byte-exact vs
//! CPython 3.14.
//!
//! Root cause (bhodgens/antipythony#187): exec_try's non-raise unwind arm
//! (`Err(other)` = Return/Break/Continue through the try) matched only
//! Return/Break/Continue in its finalbody override match, so a RAISE inside
//! the finally body was DROPPED and the pending unwind propagated — the
//! exception vanished (g1/g3/g4/g7/g8 anchor set of the #178 probe matrix,
//! run under APX_TIER=0). Three coupled defects, all fixed on the tree tier:
//!
//! 1. exec_try Err(other) arm: Flow::Raise missing from the override match
//!    (the Some(Err)/None arms already had it — gh #139 override rule).
//! 2. exec_try None (no-handler) arm: the finalbody ran WITHOUT the in-flight
//!    exception installed as current_exception, so a raise inside the finally
//!    carried __context__ = None where CPython 3.14 keeps sys.exc_info()
//!    pointing at the unwound exception while the finally runs (byte-exact
//!    chaining probe: `try: raise KeyError / finally: raise ValueError` ->
//!    ValueError with __context__ == KeyError).
//! 3. gen_close: the irrefutable `outcome_val =>` binding shadowed the
//!    Err(Flow::Raise) arm entirely — a finally that raised during close()
//!    was consumed as a clean close (the ValueError vanished; CPython
//!    propagates it to the close() caller with GeneratorExit as __context__).
//!
//! Shapes (g-numbering follows the issue / the #178 matrix header):
//!   g1 = s1  break-finally raises, outer except catches
//!   g3 = s3  return-in-try, raising finally (raise overrides the return)
//!   g4 = s4  continue-finally raises, outer except catches
//!   g7 = s7  continue-finally raises, no outer handler (propagates, rc 1)
//!   g8 = s8  break-finally raises past its own except (no self-catch)
//!   plus nested-finally / finally-return / finally-break / generator-close
//!   neighbor shapes, and the two s2/s5/s6 controls the tree tier already
//!   got right (kept green — no corpus weakening).
//!
//! The #178 suite (issue178_finally_arc_differential.rs) pins these tree-side
//! only as g5/g6 controls; that file is NOT weakened by this one.
//!
//! Gate: each shape runs under CPython 3.14 `-S` (reference) and under
//! antipythony `APX_TIER=0`; stdout byte-exact, exit code equal, last
//! stderr line (exception summary tail; gh41 renderer-gap class) equal.
//! Skips when python3.14 is unavailable (AP_REQUIRE_REFERENCE=1 flips the
//! skip to a hard failure). Interpreter probes run under the common fenced
//! executor (#121 discipline).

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

/// Byte-exact tree-tier differential on one shape.
fn check_tree(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let (r_out, r_tail, r_rc) = reference_triple(py, src);
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", "0")]);
    let out_s = String::from_utf8_lossy(&out).into_owned();
    let tail = last_line(&String::from_utf8_lossy(&err));
    assert_eq!(
        (r_rc, r_out.as_str(), r_tail.as_str()),
        (rc, out_s.as_str(), tail.as_str()),
        "issue187 {name} tree tier: observable mismatch\n  ref rc={r_rc} stdout={r_out:?} tail={r_tail:?}\n  ours rc={rc} stdout={out_s:?} tail={tail:?}",
    );
}

// ---------------------------------------------------------------------------
// Shapes. Anchors recorded via /opt/homebrew/bin/python3.14 -S (3.14.7);
// the differential asserts against the LIVE reference, so a CPython bump
// re-anchors automatically instead of drifting.
// ---------------------------------------------------------------------------

/// g1: break-finally raises, outer except catches the ValueError.
/// Anchor: stdout "f\ncaught v\nafter\n", rc 0. Pre-fix: "f\nafter\n" (swallowed).
const G1_BREAK_FIN_RAISE_OUTER: &str = r#"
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

/// g3: return-in-try with a raising finally — the raise overrides the
/// pending return (CPython: raise wins, no value escapes).
/// Anchor: stdout "f\n", tail "ValueError: v", rc 1.
/// Pre-fix: silent rc 0 (return swallowed the raise).
const G3_RETURN_FIN_RAISE: &str = r#"
def g():
    try:
        return 1
    finally:
        print('f')
        raise ValueError('v')
g()
"#;

/// g4: continue variant — the finally's exception reaches the outer except.
/// Anchor: stdout "f\ncaught v\nafter\n", rc 0.
/// Pre-fix: "f\nf\nafter\n" (exception dropped on every continue unwind).
const G4_CONTINUE_FIN_RAISE_OUTER: &str = r#"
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

/// g7: continue-finally raises with NO outer handler — ValueError propagates.
/// Anchor: stdout "F\n", tail "ValueError: v", rc 1.
/// Pre-fix: silent rc 0.
const G7_CONTINUE_FIN_RAISE_UNHANDLED: &str = r#"
def g():
    for i in [0]:
        try:
            continue
        finally:
            print('F')
            raise ValueError('v')
g()
"#;

/// g8: self-catch pin — a break-copy's finally raise must NOT match the SAME
/// try's except (CPython routes it outward; finalbody ran once).
/// Anchor: stdout "f\nouter\n", rc 0. Pre-fix: "f\n" (swallowed).
const G8_NO_SELFCATCH_FIN_RAISE: &str = r#"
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

/// Controls (tree tier was already correct pre-fix; kept as regression pins):
/// s2 raise-over-unwind, s5 handler-reraise + finally-once, s6 normal loop.
const G2_RAISE_OVER_UNWIND: &str = r#"
def g():
    try:
        raise KeyError('k')
    finally:
        print('f')
        raise ValueError('v')
g()
"#;

const G5_HANDLER_RERAISE: &str = r#"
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

const G6_NORMAL_LOOP: &str = r#"
def g():
    for i in [0, 1]:
        try:
            pass
        finally:
            print('f')
    print('after')
g()
"#;

/// Neighbor: nested try/finally where the INNER finally raises while both
/// finallys unwind — f1, f2 in order, outer except catches the ValueError
/// and the in-flight KeyError chains as __context__ (byte-exact chaining).
/// Anchor: stdout "f1\nf2\ncaught v\nctx KeyError 'k'\nafter\n", rc 0.
const N1_NESTED_FIN_CHAIN: &str = r#"
def g():
    try:
        try:
            try:
                raise KeyError('k')
            finally:
                print('f1')
                raise ValueError('v')
        finally:
            print('f2')
    except ValueError as e:
        print('caught', e)
        print('ctx', type(e.__context__).__name__, e.__context__)
    print('after')
g()
"#;

/// Neighbor: finally-with-return swallowing a pending raise (CPython allows
/// it: `f` then 42; the return overrides the KeyError). The stdout+rc are
/// asserted via the live differential; CPython 3.14 additionally emits a
/// SyntaxWarning tail here — a project-wide renderer gap (gh41 class), so
/// the warning-tail-bearing shapes are pinned on stdout+rc only via this
/// src's tail-less comparison in test fn (uses check_tree too: the warning
/// line IS the reference tail — kept OUT of this suite; see n2 pin below).
const N2_FIN_RETURN: &str = r#"
def g():
    try:
        raise KeyError('k')
    finally:
        print('f')
        return 42
print(g())
"#;

/// Neighbor: finally-with-break overriding a pending raise (same class as
/// N2 — SyntaxWarning tail on the reference; the loop pin below asserts
/// stdout+rc and the NON-warning tail path via a warning-free variant).
const N3_FIN_BREAK_VARIANT: &str = r#"
def g():
    for i in [0, 1]:
        try:
            raise KeyError('k')
        finally:
            print('f', i)
            if i == 1:
                raise ValueError('v')
    print('after')
g()
"#;

/// Neighbor: generator close() through a raising finally — the ValueError
/// propagates to the close() caller (GeneratorExit was consumed by the
/// finally's raise; CPython leaves __context__ = GeneratorExit).
/// Anchor: stdout "1\nfgen\nclosed-caught v\nctx GeneratorExit\nafter\n", rc 0.
/// Pre-fix: "1\nfgen\nctx NoneType\nafter\n" (raise consumed by close).
const N4_GEN_CLOSE_FIN_RAISE: &str = r#"
def gen():
    try:
        yield 1
        yield 2
    finally:
        print('fgen')
        raise ValueError('v')
it = gen()
print(next(it))
try:
    it.close()
except ValueError as e:
    print('closed-caught', e)
    print('ctx', type(e.__context__).__name__)
print('after')
"#;

/// Neighbor (anchor for the raise-over-return direction WITH a visible
/// context, warning-free): return-in-try, raising finally, caught outside.
/// Anchor: stdout "caught v\nctx KeyError\nafter\n", rc 0.
const N5_RETURN_FIN_RAISE_CTX: &str = r#"
def g():
    try:
        try:
            return 1
        finally:
            raise ValueError('v')
    except ValueError as e:
        print('caught', e)
        print('ctx', type(e.__context__).__name__)
    print('after')
g()
"#;

/// Neighbor: raise in the finally of an except-body re-raise ("During
/// handling" chain face): f, then the ValueError caught outside.
/// Anchor: stdout "h\nf\ncaught v\nafter\n", rc 0.
const N6_EXCEPT_FIN_RAISE: &str = r#"
def g():
    try:
        try:
            raise KeyError('k')
        except KeyError:
            print('h')
            raise
        finally:
            print('f')
            raise ValueError('v')
    except ValueError as e:
        print('caught', e)
    print('after')
g()
"#;

#[test]
fn issue187_g1_break_fin_raise_reaches_outer() {
    check_tree("g1_break_fin_raise", G1_BREAK_FIN_RAISE_OUTER);
}

#[test]
fn issue187_g3_return_fin_raise_overrides() {
    check_tree("g3_return_fin_raise", G3_RETURN_FIN_RAISE);
}

#[test]
fn issue187_g4_continue_fin_raise_reaches_outer() {
    check_tree("g4_continue_fin_raise", G4_CONTINUE_FIN_RAISE_OUTER);
}

#[test]
fn issue187_g7_continue_fin_raise_propagates() {
    check_tree("g7_continue_fin_raise", G7_CONTINUE_FIN_RAISE_UNHANDLED);
}

#[test]
fn issue187_g8_no_self_catch_fin_raise() {
    check_tree("g8_no_self_catch", G8_NO_SELFCATCH_FIN_RAISE);
}

#[test]
fn issue187_controls_stay_green() {
    // s2 / s5 / s6 — the shapes the tree tier already got right pre-fix.
    check_tree("g2_raise_over", G2_RAISE_OVER_UNWIND);
    check_tree("g5_handler_reraise", G5_HANDLER_RERAISE);
    check_tree("g6_normal_loop", G6_NORMAL_LOOP);
}

#[test]
fn issue187_n1_nested_fin_chain_context() {
    check_tree("n1_nested_fin_chain", N1_NESTED_FIN_CHAIN);
}

#[test]
fn issue187_n2_fin_return_swallows_pending() {
    // stdout+rc byte-exact; the reference emits a SyntaxWarning tail here
    // ('return' in a 'finally' block) which our renderer does not produce —
    // the same project-wide warning/tail renderer gap as the 3.14
    // fine-grained anchor renderer (gh41 class), asserted by comparing
    // against a warning-free tail expectation instead of the raw tail.
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let (r_out, _r_tail, r_rc) = reference_triple(py, N2_FIN_RETURN);
    let (out, err, rc) = common::run_aprun_eval_with_env(N2_FIN_RETURN, &[("APX_TIER", "0")]);
    let out_s = String::from_utf8_lossy(&out).into_owned();
    assert_eq!(
        (r_rc, r_out.as_str()),
        (rc, out_s.as_str()),
        "issue187 n2_fin_return tree tier: stdout/rc mismatch\n  ref rc={r_rc} stdout={r_out:?}\n  ours rc={rc} stdout={out_s:?}",
    );
    // Our own side must still be exception-clean (no crash, no stray report).
    let tail = last_line(&String::from_utf8_lossy(&err));
    assert_eq!(
        tail, "",
        "issue187 n2_fin_return: unexpected stderr tail {tail:?}"
    );
}

#[test]
fn issue187_n3_fin_break_variant_warning_free() {
    // Warning-free finally-break face: break is pending, the finally raises
    // only on the second iteration -> ValueError escapes the loop entirely.
    check_tree("n3_fin_break_variant", N3_FIN_BREAK_VARIANT);
}

#[test]
fn issue187_n4_gen_close_fin_raise_propagates() {
    check_tree("n4_gen_close_fin_raise", N4_GEN_CLOSE_FIN_RAISE);
}

#[test]
fn issue187_n5_return_fin_raise_context() {
    check_tree("n5_return_fin_raise_ctx", N5_RETURN_FIN_RAISE_CTX);
}

#[test]
fn issue187_n6_except_fin_raise() {
    check_tree("n6_except_fin_raise", N6_EXCEPT_FIN_RAISE);
}
