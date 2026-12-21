//! gh537_subclass_ctor_differential — bytes/bytearray SUBCLASS constructors
//! reject initial content (gh #537).
//!
//! Pre-fix: `class BA(bytearray): pass; BA(b'abc')` answered
//! `TypeError: BA() takes no arguments` — the classes.rs builtin-ctor
//! fallback had no bytes-FAMILY face (bytes had one; bytearray was missing
//! from both the `__ap_builtin_base__` stratum and the ctor arms), and the
//! multi-arg shapes (BA('abc', 'utf-8'), I('ff', 16)) had no base-ctor
//! fallthrough at all.
//!
//! Fixed faces pinned here (differential vs live CPython 3.14, stdout +
//! exit code byte-exact):
//!   - bytearray/bytes/int/str subclass ctors accept the base __new__
//!     initializers: bytes-like, int zero-fill, iterable-of-ints, the
//!     str/encoding decode form, the int(str, base) form
//!   - a subclass WITH a user __init__ override still constructs with
//!     content (and with __new__ override via super().__new__)
//!   - subclass ctor error wording is the BASE ctor's (CPython names the
//!     builtins type in subclass ctor errors: BA(5, 6) -> "bytearray()
//!     argument 'encoding' must be str, not int")
//!   - the constructed instance carries the payload faces: repr/len/eq/
//!     iter/subscript/append/extend/__setitem__, isinstance, hash
//!     (bytes-derived hashable, bytearray-derived unhashable)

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
        "ap_gh537_subctor_{}_{}.py",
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

/// Case 1: the gh #537 headline — bytearray subclass ctor accepts the base
/// initializers (bytes-like, int zero-fill, iterable, decode form) and the
/// no-arg shapes across the bytes-family stratum.
#[test]
fn case01_bytearray_subclass_ctor() {
    common::interpreter_gate();
    check(
        "case01-bytearray-subclass-ctor",
        r#"
class BA(bytearray): pass
class B(bytes): pass
class I(int): pass
class S(str): pass
print(BA(b'abc'))
print(B(b'abc'))
print(I(5))
print(S('xyz'))
print(BA(3))
print(B(1))
print(BA([1, 2]))
print(B([104, 105]))
print(BA())
print(B())
print(I())
print(S())
print(I('12'))
print(BA(BA(b'xy')))
print(BA(B(b'zw')))
"#,
    );
}

/// Case 2: 2-arg initializers ride the BASE ctor (decode form, int base
/// form) — oracle-exact accepted arity.
#[test]
fn case02_subclass_two_arg_ctors() {
    common::interpreter_gate();
    check(
        "case02-subclass-two-arg-ctors",
        r#"
class BA(bytearray): pass
class B(bytes): pass
class I(int): pass
print(BA('abc', 'utf-8'))
print(B('abc', 'utf-8'))
print(I('ff', 16))
print(I('ff', base=16))
"#,
    );
}

/// Case 3: subclass ctor ERROR wording is the BASE ctor's (the subclass
/// name never appears).
#[test]
fn case03_subclass_ctor_error_wording() {
    common::interpreter_gate();
    check(
        "case03-subclass-ctor-error-wording",
        r#"
class BA(bytearray): pass
class B(bytes): pass
class I(int): pass
class S(str): pass
for expr in ["BA(5, 6)", "BA('abc', 3)", "BA(None)", "B(None)",
             "B('abc', 3)", "I(3, 4, 5)", "S('a', 'b')"]:
    try:
        eval(expr)
        print(expr, '=> no error')
    except TypeError as e:
        print(expr, '!! TypeError', e)
    except ValueError as e:
        print(expr, '!! ValueError', e)
"#,
    );
}

/// Case 4: a subclass WITH a user __init__ override still constructs with
/// content; a __new__ override via super().__new__ parks the buffer.
#[test]
fn case04_subclass_with_init_override() {
    common::interpreter_gate();
    check(
        "case04-subclass-with-init-override",
        r#"
class BAI(bytearray):
    def __init__(self, v):
        super().__init__(v)
        self.tag = 'init-ran'
b = BAI(b'zz')
print(repr(b), b.tag)
class BAN(bytearray):
    def __new__(cls, v):
        return super().__new__(cls, v)
print(repr(BAN(b'qq')))
class B2(bytes):
    def __init__(self, v):
        pass
print(repr(B2(b'w')))
"#,
    );
}

/// Case 5: payload protocol faces on the constructed subclass instance —
/// isinstance, len/iter/subscript/bytes, eq, append/extend/__setitem__
/// mutation, hash (bytes-derived hashable; bytearray-derived unhashable).
#[test]
fn case05_subclass_payload_faces() {
    common::interpreter_gate();
    check(
        "case05-subclass-payload-faces",
        r#"
class BA(bytearray): pass
class B(bytes): pass
ba = BA(b'abc')
b = B(b'abc')
print(isinstance(ba, bytearray), isinstance(b, bytes))
print(list(ba), len(ba), ba[0], bytes(ba))
print(ba == b'abc', b == b'abc')
try:
    hash(ba)
    print('hashable')
except TypeError as e:
    print('unhashable:', e)
print(hash(b) == hash(b'abc'))
ba.append(100)
print(ba)
ba.extend(b'ef')
print(ba)
ba[0] = 65
print(ba)
"#,
    );
}
