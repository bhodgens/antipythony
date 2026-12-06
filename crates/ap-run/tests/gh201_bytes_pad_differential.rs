//! gh201_bytes_pad_differential — bytes.ljust/rjust/center fill-arg surface.
//!
//! gh #201: `b'ab'.ljust(5, b'0')` raised
//! `AttributeError: 'bytes' object has no attribute 'ljust'` on the fix-189
//! tip binary (the pad names were table-missing for the bytes surface), and
//! hmac.py:142/270 (`key.ljust(blocksize, b'\0')`) died with it. An older
//! pre-prof-wave binary INFINITE-LOOPED on the same probe: the legacy pad
//! path cast a negative width straight into `repeat(fill).take(usize)` —
//! that shape is dead on this tree (every pad count goes through
//! `pad_capacity`, bounded at 1<<30, MemoryError instead of a spin), and
//! this suite pins the MemoryError + negative-width shapes so the loop
//! cannot come back.
//!
//! Differential probes vs live `python3.14` (resolved by tests/common).
//! Both interpreters run the SAME source; stdout bytes + exit code must
//! match byte-exactly. Cases include the CPython-exact error taxonomy
//! (probed 2026-12-06 vs 3.14.7):
//!   fill bytes len != 1 -> "{fname}(): argument 2 must be a byte string of
//!                            length 1, not a bytes object of length N"
//!   fill non-byteslike  -> "{fname}() argument 2 must be a byte string of
//!                            length 1, not {type}"
//!   str fill len != 1   -> "The fill character must be exactly one
//!                            character long"
//!   str fill non-str    -> "The fill character must be a unicode character,
//!                            not {type}" (NoneType spelled out)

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
        "ap_gh201_pad_{}_{}.py",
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

/// Case 1: the gh #201 headline — fill-arg ljust/rjust/center basics, the
/// odd-count center rule (extra char LEFT when total and width are both
/// odd), empty receiver, and zero/negative widths.
#[test]
fn case01_pad_basics_fill_arg() {
    common::interpreter_gate();
    check(
        "case01-pad-basics",
        r#"
b = b'ab'
print(repr(b.ljust(5, b'0')))
print(repr(b.rjust(5, b'0')))
print(repr(b.center(5, b'0')))
print(repr(b''.center(4, b'0')))
print(repr(b''.center(3, b'0')))
print(repr(b''.ljust(3, b'0')), repr(b''.rjust(3, b'0')))
print(repr(b'a'.center(4, b'0')), repr(b'a'.center(5, b'0')))
print(repr(b'abc'.center(6, b'0')), repr(b'abc'.center(7, b'0')))
print(repr(b'ab'.center(5)), repr(b'ab'.ljust(5)))
print(repr(b'ab'.ljust(0, b'0')), repr(b'ab'.ljust(-3, b'0')))
print(repr(b'ab'.rjust(-5, b'0')), repr(b'ab'.center(-1, b'0')))
print(repr(b'ab'.ljust(2, b'0')), repr(b'ab'.center(2, b'0')))
print(repr(b'ab'.ljust(5, b'\x00')))
print(repr(b'ab'.rjust(5, b'\x80')))
# str variants for the same shape
print(repr('ab'.ljust(5, '0')), repr('ab'.rjust(5, '0')), repr('ab'.center(5, '0')))
print(repr('a'.center(4, '0')), repr('abc'.center(6, '0')))
# bytearray receiver (pad returns bytearray-typed)
ba = bytearray(b'ab')
print(repr(ba.ljust(5, b'0')), repr(ba.rjust(5, b'0')), repr(ba.center(5, b'0')))
# fill as bytearray (length-1 accepted)
print(repr(b'ab'.ljust(5, bytearray(b'0'))))
"#,
    );
}

/// Case 2: fill length != 1 -> the COLON-form TypeError (bytes + bytearray
/// fill, len 0/2/3), including the width<=len early-return ordering (the
/// fill is validated even when no padding would happen).
#[test]
fn case02_fill_length_errors() {
    common::interpreter_gate();
    check(
        "case02-fill-length-errors",
        r#"
for fill in (b'', b'00', b'000', bytearray(b'00')):
    for m in ('ljust', 'rjust', 'center'):
        try:
            getattr(b'ab', m)(5, fill)
            print("NO-RAISE", m)
        except TypeError as e:
            print(m, e)
# width <= len still validates the fill
try:
    b'ab'.ljust(1, b'00')
    print("NO-RAISE smallwidth")
except TypeError as e:
    print("smallwidth", e)
try:
    b'ab'.center(1, b'')
    print("NO-RAISE smallwidth-empty")
except TypeError as e:
    print("smallwidth-empty", e)
"#,
    );
}

/// Case 3: non-byteslike fill -> the NO-colon TypeError with the exact type
/// name (str / int / None / float). CPython names None "None" on the bytes
/// pad (unlike the str-side NoneType). NOTE: memoryview is intentionally NOT
/// probed — the engine aliases memoryview to bytes at the shim layer (a
/// pre-existing identity gap outside gh #201's surface scope), so the fill
/// is silently accepted there; the pad arm itself would raise.
#[test]
fn case03_fill_type_errors() {
    common::interpreter_gate();
    check(
        "case03-fill-type-errors",
        r#"
for fill in ('x', 1, None, 1.5):
    for m in ('ljust', 'rjust', 'center'):
        try:
            getattr(b'ab', m)(5, fill)
            print("NO-RAISE", m)
        except TypeError as e:
            print(m, e)
"#,
    );
}

/// Case 4: str-side fill validation — length != 1 and non-str fills raise
/// the CPython unicode_pad messages.
#[test]
fn case04_str_fill_validation() {
    common::interpreter_gate();
    check(
        "case04-str-fill-validation",
        r#"
for fill in ('xy', '', 1, b'x', None):
    for m in ('ljust', 'rjust', 'center'):
        try:
            getattr('ab', m)(5, fill)
            print("NO-RAISE", m)
        except TypeError as e:
            print(m, e)
# one-codepoint fills still work (astral + surrogate via escape)
print(repr('ab'.ljust(5, '\U0001F600')))
# width-type errors keep their shape
try:
    b'ab'.ljust('5')
except TypeError as e:
    print("width-str", e)
try:
    'ab'.ljust('5')
except TypeError as e:
    print("str-width-str", e)
# kwargs are refused (METH_FASTCALL, no kwlist) on BOTH surfaces
try:
    b'ab'.ljust(width=5, fillchar=b'0')
except TypeError as e:
    print("bytes-kwargs", e)
try:
    'ab'.ljust(width=5, fillchar='0')
except TypeError as e:
    print("str-kwargs", e)
try:
    b'ab'.center(width=4)
except TypeError as e:
    print("bytes-center-kwargs", e)
"#,
    );
}

/// Case 5: the infinite-loop killers — negative width never pads (the
/// legacy usize-cast loop shape), huge width raises MemoryError with the
/// CPython-empty message (bounded pad_capacity), and 2**63 overflows to
/// the CPython OverflowError.
#[test]
fn case05_no_loop_huge_width() {
    common::interpreter_gate();
    check(
        "case05-no-loop-huge-width",
        r#"
print(repr(b'ab'.ljust(-5, b'0')), repr(b'ab'.center(-3, b'0')), repr(b'ab'.rjust(-2**62)))
print(repr('ab'.ljust(-2**62, '0')))
try:
    b'ab'.center(2**62)
    print("NO-RAISE huge")
except MemoryError as e:
    print("MemoryError", repr(str(e)))
try:
    b'ab'.ljust(2**62, b'0')
    print("NO-RAISE huge-fill")
except MemoryError as e:
    print("MemoryError-fill", repr(str(e)))
try:
    'ab'.center(2**62)
    print("NO-RAISE huge-str")
except MemoryError as e:
    print("MemoryError-str", repr(str(e)))
try:
    b'ab'.ljust(2**63, b'0')
    print("NO-RAISE 2^63")
except OverflowError as e:
    print("OverflowError", e)
try:
    b'ab'.center(2**63)
    print("NO-RAISE 2^63-center")
except OverflowError as e:
    print("OverflowError-center", e)
"#,
    );
}

/// Case 6: missing-arg and width-type-error arity shapes.
#[test]
fn case06_arity_and_width_type() {
    common::interpreter_gate();
    check(
        "case06-arity-width-type",
        r#"
try:
    b'ab'.ljust()
except TypeError as e:
    print("ljust()", e)
try:
    b'ab'.center(b'0')
except TypeError as e:
    print("center(bytes-width)", e)
try:
    b'ab'.ljust(b'5', b'0')
except TypeError as e:
    print("width-bytes", e)
print(repr(b'ab'.ljust(True, b'0')))
"#,
    );
}

/// Case 7: the hmac shape — the exact call the vendored hmac.py makes
/// (key.ljust(blocksize, b'\0')), which is the production trigger for
/// gh #201.
#[test]
fn case07_hmac_shape() {
    common::interpreter_gate();
    check(
        "case07-hmac-shape",
        r#"
key = b'k'
padded = key.ljust(64, b'\0')
print(repr(padded))
print(len(padded), padded.count(0))
print(repr(b''.ljust(64, b'\0')))
print(repr(key.rjust(64, b'\0').count(0)))
"#,
    );
}

/// Case 8: hmac end-to-end — import hmac on the engine, RFC 4231-ish
/// vector vs CPython (byte-exact hexdigest).
#[test]
fn case08_hmac_import_probe() {
    common::interpreter_gate();
    check(
        "case08-hmac-import",
        r#"
import hmac
h = hmac.new(b'k', b'm', 'sha256').hexdigest()
print(h)
print(hmac.new(b'key', b'The quick brown fox jumps over the lazy dog', 'md5').hexdigest())
print(hmac.new(b'k', b'm', 'sha256').digest().hex())
import hashlib
print(hashlib.sha256(b'x').hexdigest()[:16])
"#,
    );
}
