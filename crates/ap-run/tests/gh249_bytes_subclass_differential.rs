//! gh249_bytes_subclass_differential — bytes-subclass construction +
//! memoryview de-aliasing (gh #249).
//!
//! Two pre-existing gaps documented by the gh #201 bytes-pad leaf:
//!
//! 1. BYTES SUBCLASS: `class B(bytes): pass; B(b'ab')` raised
//!    `TypeError: B() takes no arguments` — the classes.rs builtin-ctor
//!    fallback had no "bytes" arm. CPython: B(b'ab') constructs a
//!    bytes-backed instance; isinstance(B(b'ab'), bytes) is True; repr is
//!    the bytes payload (b'ab'); bytes(b) == b'ab' round-trips.
//!
//! 2. MEMORYVIEW ALIAS: the parked-WIP commits (755863d0 + the 74ad3955
//!    conflict resolution) silently reverted the Plan 10 S2 real memoryview
//!    surface to the 02.04a inert bytes-copy stub, re-aliasing memoryview
//!    to bytes. Faces that regressed and are pinned here:
//!      - type(mv).__name__ == "memoryview" (was "object")
//!      - the full attr/method surface (tobytes/release/cast/shape/...)
//!      - released-view ValueError semantics
//!      - bytes pad fill-arg validation names the real type:
//!        `ljust() argument 2 must be a byte string of length 1, not
//!        memoryview` (the stub silently accepted any bytes-viewable).
//!
//! Differential probes vs live CPython 3.14 (resolved by tests/common).
//! Both interpreters run the SAME source; stdout bytes + exit code must
//! match byte-exactly.

mod common;

fn ap_run_eval() -> std::path::PathBuf {
    common::probe_bin_path()
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh249_bsub_{}_{}.py",
        std::process::id(),
        stamp
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual =
        common::fenced_output(common::diagnostic_env::clean_command(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "probe {name}: exit code mismatch\n-- ref stdout --\n{expected_out}\n-- our stdout --\n{actual_out}\n-- our stderr --\n{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(expected_out, actual_out, "probe {name}: stdout mismatch");
}

/// Case 1: the gh #249 headline — bytes-subclass construction.
#[test]
fn case01_bytes_subclass_ctor() {
    common::interpreter_gate();
    check(
        "case01-bytes-subclass-ctor",
        r#"
class B(bytes): pass
b = B(b'ab')
print(repr(b))
print(isinstance(b, bytes))
print(type(b).__name__)
print(bytes(b) == b'ab')
print(len(b))
print(b[0])
"#,
    );
}

/// Case 2: bytes-subclass ctor error taxonomy + empty/no-arg shapes.
#[test]
fn case02_bytes_subclass_ctor_errors() {
    common::interpreter_gate();
    check(
        "case02-bytes-subclass-ctor-errors",
        r#"
class B(bytes): pass
print(repr(B()))
print(repr(B(3)))
print(repr(B([104, 105])))
try:
    B('abc')
except TypeError as e:
    print('TE', 'string' in str(e) or 'encoding' in str(e))
try:
    B(-1)
except ValueError as e:
    print('VE', e)
class B2(bytes):
    def __new__(cls, v):
        return super().__new__(cls, v.upper())
print(repr(B2(b'ab')))
"#,
    );
}

/// Case 3: memoryview de-alias — type naming (the stub reported "object").
#[test]
fn case03_memoryview_type_face() {
    common::interpreter_gate();
    check(
        "case03-memoryview-type-face",
        r#"
mv = memoryview(b'ab')
print(type(mv).__name__)
print(isinstance(mv, memoryview))
print(len(mv), mv[0], mv[1])
print(mv.nbytes, mv.itemsize, mv.ndim, mv.format, mv.readonly)
print(mv.shape, mv.strides)
print(repr(mv.tobytes()))
print(mv.tolist())
"#,
    );
}

/// Case 4: the gh #249 headline-2 — memoryview as a bytes-pad FILL arg is
/// a TypeError naming the real type (the alias silently accepted it).
#[test]
fn case04_pad_fill_memoryview_typeerror() {
    common::interpreter_gate();
    check(
        "case04-pad-fill-memoryview-typeerror",
        r#"
try:
    b'ab'.ljust(5, memoryview(b'0'))
    print("NO-RAISE")
except TypeError as e:
    print('ljust', e)
try:
    b'ab'.rjust(5, memoryview(b'0'))
    print("NO-RAISE")
except TypeError as e:
    print('rjust', e)
try:
    b'ab'.center(5, memoryview(b'0'))
    print("NO-RAISE")
except TypeError as e:
    print('center', e)
"#,
    );
}

/// Case 5: memoryview ctor error taxonomy (str/int reject, CPython text).
#[test]
fn case05_memoryview_ctor_errors() {
    common::interpreter_gate();
    check(
        "case05-memoryview-ctor-errors",
        r#"
try:
    memoryview('abc')
except TypeError as e:
    print('str', e)
try:
    memoryview(7)
except TypeError as e:
    print('int', e)
try:
    memoryview()
except TypeError as e:
    print('none', e)
mv = memoryview(bytearray(b'xy'))
print(mv.readonly, repr(mv.tobytes()))
"#,
    );
}

/// Case 6: release semantics — released views raise the CPython ValueError
/// on every operation; release() itself is idempotent.
#[test]
fn case06_memoryview_release_semantics() {
    common::interpreter_gate();
    check(
        "case06-memoryview-release-semantics",
        r#"
mv = memoryview(bytearray(b'xy'))
mv.release()
print(mv.release())
try:
    len(mv)
except ValueError as e:
    print('len', e)
try:
    mv[0]
except ValueError as e:
    print('idx', e)
try:
    mv.tobytes()
except ValueError as e:
    print('tb', e)
try:
    mv.format
except ValueError as e:
    print('fmt', e)
"#,
    );
}

/// Case 7: cast surface (de-alias prerequisite: the stub had no cast at all).
#[test]
fn case07_memoryview_cast() {
    common::interpreter_gate();
    check(
        "case07-memoryview-cast",
        r#"
mv = memoryview(b'ab')
c = mv.cast('B')
print(c[0], c[1], len(c))
try:
    memoryview(b'abc').cast('I')
    print("NO-RAISE")
except TypeError as e:
    print('cast', e)
"#,
    );
}

/// Case 8: bytes(B-instance) conversion + equality faces.
#[test]
fn case08_bytes_of_subclass() {
    common::interpreter_gate();
    check(
        "case08-bytes-of-subclass",
        r#"
class B(bytes): pass
b = B(b'ab')
print(repr(bytes(b)))
print(b == b'ab', b'ab' == b)
print(b + b'cd' == b'abcd' if isinstance(b + b'cd', bytes) else 'n/a')
print(hash(b) == hash(b'ab'))
print(b'ab' in b)
"#,
    );
}

/// Case 9: memoryview slice windows + iteration (ints).
#[test]
fn case09_memoryview_slice_iter() {
    common::interpreter_gate();
    check(
        "case09-memoryview-slice-iter",
        r#"
mv = memoryview(b'abcdef')
s = mv[1:4]
print(type(s).__name__, len(s), repr(s.tobytes()))
print(list(mv))
print(mv[-1], mv[-2])
"#,
    );
}

/// Case 10: str-subclass control (the str sibling ctor face already worked —
/// pin it so the bytes-arm addition didn't disturb it) + a bytes subclass
/// used as a dict key (hash face).
#[test]
fn case10_sibling_faces() {
    common::interpreter_gate();
    check(
        "case10-sibling-faces",
        r#"
class S(str): pass
print(repr(S('xy')), isinstance(S('xy'), str))
class B(bytes): pass
d = {B(b'k'): 1}
print(d[b'k'])
try:
    hash(memoryview(b'ab'))
    print("HASH-OK")
except (ValueError, TypeError) as e:
    print('hash-err', type(e).__name__)
"#,
    );
}

/// Case 11: toreadonly + writable-view truthiness + obj back-pointer.
#[test]
fn case11_memoryview_readonly_and_obj() {
    common::interpreter_gate();
    check(
        "case11-memoryview-readonly-and-obj",
        r#"
ba = bytearray(b'ab')
mv = memoryview(ba)
print(mv.readonly, mv.obj is ba)
ro = mv.toreadonly()
print(ro.readonly, repr(ro.tobytes()))
print(bool(memoryview(b'')), bool(memoryview(b'x')))
"#,
    );
}

/// Case 12: with-block (context-manager) release face.
#[test]
fn case12_memoryview_with_block() {
    common::interpreter_gate();
    check(
        "case12-memoryview-with-block",
        r#"
mv = memoryview(b'ab')
with mv as m:
    print(repr(m.tobytes()))
try:
    mv[0]
except ValueError as e:
    print('released', e)
"#,
    );
}
