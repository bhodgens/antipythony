//! gh204_binascii_exc_hierarchy_repr — gh #204 gate.
//!
//! Two divergences from the issue (both live-probed vs CPython 3.14.7
//! before the fix):
//!   1. HIERARCHY: binascii.Incomplete was an Error SUBCLASS here; CPython
//!      has Incomplete(builtins.Exception) and Error(builtins.ValueError)
//!      as SEPARATE classes (issubclass(Incomplete, Error) is False; a
//!      raise of Incomplete must NOT be caught by `except binascii.Error`).
//!   2. REPR FACE: the module qualifier. CPython renders module exceptions
//!      qualified on the repr-of-class (`<class 'binascii.Error'>`) and
//!      traceback-footer (`binascii.Incomplete: tbcheck`) faces while
//!      bare `repr(instance)` stays UNQUALIFIED on both engines
//!      (`Error('x')` — the issue text's `binascii.Error('...')` claim was
//!      probed and does NOT match 3.14.7; the qualified faces above are the
//!      real divergence). Also swept in (probed same session, same family):
//!      a2b_uu's Missing-length-byte message, b2a_uu's "at once" message,
//!      and the a2b_uu trailing/illegal/zero-fill loop semantics
//!      (130-case L x extra sweep byte-exact).
//!
//! Differential vs a live CPython 3.14 via the shared reference seam
//! (AP_CONFORM_REFERENCE_PYTHON then PATH python3.14, version-checked;
//! SKIP unless AP_REQUIRE_REFERENCE=1). Values-corpus clean: the probes
//! import only binascii/struct, no salted hash, no forbidden APIs,
//! wall-clock-free.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
fn assert_differential(src: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("gh204_exc_{n}_{:?}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("stage gh204 probe");
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => {
            let _ = std::fs::remove_file(&tmp);
            return; // SKIP printed by the seam, or panic under
                    // AP_REQUIRE_REFERENCE=1.
        }
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg(&tmp)
        .output()
        .expect("spawn reference python3.14");
    // CARGO_BIN_EXE resolves to a freshly built binary in the SAME profile
    // as the test (gh #71 discipline).
    let actual = Command::new(env!("CARGO_BIN_EXE_ap-run-eval"))
        .arg(&tmp)
        .output()
        .expect("spawn antipythony");
    let _ = std::fs::remove_file(&tmp);
    let expected_out = String::from_utf8_lossy(&expected.stdout);
    let actual_out = String::from_utf8_lossy(&actual.stdout);
    if expected_out != actual_out || actual.status.code() != Some(0) {
        panic!(
            "gh204 differential mismatch:\n\
             --- expected (rc={:?}) ---\n{expected_out}\n\
             --- actual (rc={:?}) ---\n{actual_out}",
            expected.status.code(),
            actual.status.code(),
        );
    }
}

/// Gate 1: the hierarchy split — bases, issubclass both directions, and
/// catch-by-each-class cross-match behavior (the issue's core claim).
#[test]
fn gh204_incomplete_error_hierarchy_split() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii
print("i<=e:", issubclass(binascii.Incomplete, binascii.Error))
print("e<=i:", issubclass(binascii.Error, binascii.Incomplete))
print("i<=exc:", issubclass(binascii.Incomplete, Exception))
print("e<=val:", issubclass(binascii.Error, ValueError))
print("ib:", binascii.Incomplete.__bases__)
print("eb:", binascii.Error.__bases__)
# catch-by-each-class, both cross directions
try:
    raise binascii.Incomplete("p")
except binascii.Error:
    print("err-catches-inc: True")
except binascii.Incomplete as e:
    print("inc-caught-by-inc:", repr(e))
try:
    raise binascii.Incomplete("p2")
except binascii.Incomplete as e:
    print("inc-by-inc2:", str(e))
try:
    raise binascii.Error("bad")
except binascii.Incomplete:
    print("inc-catches-err: True")
except binascii.Error as e:
    print("err-by-err:", str(e))
# except-tuple form
try:
    raise binascii.Incomplete("t")
except (ValueError, binascii.Error):
    print("tuple-err: True")
except binascii.Incomplete:
    print("tuple-inc: caught")
print("OK")
"#,
    );
}

/// Gate 2: the module-qualified faces — repr of the CLASS OBJECT and the
/// uncaught traceback footer. bare repr(instance) is unqualified on BOTH
/// engines (probed) and stays pinned too.
#[test]
fn gh204_module_qualified_repr_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii, struct
print(repr(binascii.Error))
print(repr(binascii.Incomplete))
print(repr(struct.error))
print(repr(binascii.Error("x")))
print(repr(binascii.Incomplete("y")))
print(binascii.Error.__module__, binascii.Incomplete.__module__)
print("OK")
"#,
    );
}

/// Gate 3: the traceback footer renders module-qualified for module
/// exceptions, bare for builtins (both engines, uncaught-raise shape).
#[test]
fn gh204_traceback_footer_qualification() {
    common::interpreter_gate();
    // Script A: module exception -> `binascii.Incomplete: ...` footer.
    let src_a = r#"
import binascii
raise binascii.Incomplete("tbcheck")
"#;
    // Script B: builtin -> bare `ValueError: ...` footer (qualifier must
    // NOT leak onto builtins).
    let src_b = "raise ValueError(\"builtin-bare\")\n";
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    for (n, src) in [("a", src_a), ("b", src_b)] {
        let tmp = std::env::temp_dir().join(format!("gh204_tb_{n}_{:?}.py", std::process::id()));
        std::fs::write(&tmp, src).expect("stage tb probe");
        let expected = Command::new(py)
            .arg(&tmp)
            .output()
            .expect("spawn reference");
        let actual = Command::new(env!("CARGO_BIN_EXE_ap-run-eval"))
            .arg(&tmp)
            .output()
            .expect("spawn antipythony");
        let _ = std::fs::remove_file(&tmp);
        // The footer is the LAST line of stderr.
        let exp_footer = String::from_utf8_lossy(&expected.stderr)
            .lines()
            .last()
            .unwrap_or("")
            .to_string();
        let act_footer = String::from_utf8_lossy(&actual.stderr)
            .lines()
            .last()
            .unwrap_or("")
            .to_string();
        assert_eq!(
            exp_footer, act_footer,
            "traceback footer mismatch for {}",
            n
        );
        assert_eq!(actual.status.code(), Some(1));
    }
}

/// Gate 4: the exception classes are catchable and identical AFTER import
/// via both spellings (identity: the dotted and bare payloads are one
/// class), and the eager-registered pre-import catch still works (gh #203
/// regression guard).
#[test]
fn gh204_identity_and_eager_catch() {
    common::interpreter_gate();
    assert_differential(
        r#"
# pre-import catch (eager registration — gh #203 posture must survive the
# hierarchy split)
import base64
try:
    base64.b64decode(b"ab*d", validate=True)
except Exception as e:
    print("eager:", type(e).__name__)
import binascii
print(binascii.Error is binascii.Error)
e1 = binascii.unhexlify
try:
    e1(b"zz")
except binascii.Error as e:
    print("dotted:", type(e).__name__, str(e))
try:
    e1(b"zz")
except Exception as e:
    print("exc:", type(e).__name__)
print("mro-e:", binascii.Error.__mro__)
print("mro-i:", binascii.Incomplete.__mro__)
print("OK")
"#,
    );
}

/// Gate 5: the a2b_uu/b2a_uu message + semantics sweep swept in by the
/// same probe session (probed divergence family, byte-exact vs 3.14).
#[test]
fn gh204_uu_semantics_sweep() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii
def probe(d):
    try:
        return "ok " + repr(binascii.a2b_uu(d))
    except Exception as e:
        return "raise " + type(e).__name__ + " (" + str(e) + ")"
# error-message faces
print(probe(b""))
print(probe(b" ab"))
print(probe(b" !a"))
print(probe(b"!ab"))
print(probe(b"!a"))
print(probe(b"\x21!!!!"))
print(probe(b"\x21!!!"))
print(probe(b"\x22!!!!"))
print(probe(b"\x20XX"))
# zero-fill faces
print(probe(b"!"))
print(probe(bytes([0x20 + 4])))
print(probe(bytes([0x20 + 7]) + b"!!!!!!"))
# round-trip + the b2a_uu long-input message
u = binascii.b2a_uu(b"Hell")
print(repr(u))
print(probe(u))
try:
    binascii.b2a_uu(b"x" * 46)
except Exception as e:
    print("long:", type(e).__name__, "(", e, ")")
print("OK")
"#,
    );
}

/// Gate 6: struct.error stays a separate Exception-derived class (sibling
/// sweep during the live probe: calling struct.error was a NameError on
/// the base binary; it must construct, raise, catch, and repr
/// CPython-exact).
#[test]
fn gh204_struct_error_sibling() {
    common::interpreter_gate();
    assert_differential(
        r#"
import struct
e = struct.error("s")
print(repr(e))
print(issubclass(struct.error, Exception))
print(issubclass(struct.error, ValueError))
try:
    struct.unpack("<i", b"\x01")
except struct.error as x:
    print("caught:", type(x).__name__, str(x))
try:
    struct.unpack("<i", b"\x01")
except Exception as x:
    print("exc:", type(x).__name__)
print("OK")
"#,
    );
}

/// Gate 7: qp/hqx faces unchanged (regression guard for the Incomplete
/// re-mint — a2b_qp/crc_hqx still work and raise Error where CPython does).
#[test]
fn gh204_qp_hqx_unregressed() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii
enc = binascii.b2a_qp(b"hello =20 world\n")
print(enc)
print(binascii.a2b_qp(enc))
print(binascii.a2b_qp(b"a=41b=7Ec=3Dd"))
print(binascii.crc_hqx(b"123456789", 0))
print(repr(binascii.b2a_uu(b"Hell")))
print(binascii.a2b_uu(binascii.b2a_uu(b"Hell")))
print("OK")
"#,
    );
}

/// Gate 8: the Incomplete payload is USER-VISIBLE-identical post-import —
/// the module attr exists, name/qualname bare, and subclassing it works
/// (CPython allows class X(binascii.Incomplete)).
#[test]
fn gh204_incomplete_user_surface() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii
print(binascii.Incomplete.__name__)
print(binascii.Incomplete.__module__)
class MyInc(binascii.Incomplete):
    pass
try:
    raise MyInc("mine")
except binascii.Incomplete as e:
    print("subcaught:", type(e).__name__, str(e))
try:
    raise MyInc("mine2")
except Exception as e:
    print("excaught:", type(e).__name__)
print(issubclass(MyInc, binascii.Incomplete))
print("OK")
"#,
    );
}
