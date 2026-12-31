//! gh #662/#668 lane pins (STDLEAF-JSON-STR).
//!
//! Three fix bands, each pinned byte-exact against CPython 3.14:
//!
//! 1. re.RegexFlag IntFlag semantics — the native re face's flag constants
//!    are Opaque markers carrying `<int_value>` (gh #671). `|`/`&`/`^`
//!    compose them (vendored `_pydecimal` does `re.VERBOSE|re.DOTALL` at
//!    import time), the composite repr lists members in definition order
//!    with an anonymous hex tail, the short aliases (re.I/re.S/...) share
//!    the long-name marker, and the vendored `re._constants` SRE_FLAG_*
//!    rows resolve (the dotted walk needs the native parent's __path__).
//! 2. `super().__new__(cls, value)` on an int-derived class reaches the
//!    int-payload allocation (`__int__new__` marker) instead of falling
//!    through to object.__new__ and dropping the payload.
//! 3. str.isdigit/isdecimal non-ASCII Nd (already green on this base —
//!    re-pinned so the faces can't regress silently).

mod common;

fn ours(src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    common::run_aprun_eval(src)
}

fn assert_differential(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let path = std::env::temp_dir().join(format!(
        "gh662_{}_{}.py",
        std::process::id(),
        name.replace(['-', '.'], "_")
    ));
    std::fs::write(&path, src).expect("write probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let expected = common::fenced_output(&mut cmd);
    let (out, err, rc) = ours(src);
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        expected.status.code().unwrap_or(-1),
        rc,
        "{name}: exit mismatch; impl stderr: {}",
        String::from_utf8_lossy(&err)
    );
    assert_eq!(
        String::from_utf8_lossy(&expected.stdout).as_ref(),
        String::from_utf8_lossy(&out).as_ref(),
        "{name}: stdout mismatch; impl stderr: {}",
        String::from_utf8_lossy(&err)
    );
}

/// re flag compose + repr faces (the _pydecimal import chain blocker).
#[test]
fn gh662_re_flag_compose_repr() {
    common::interpreter_gate();
    assert_differential(
        "re-flag-compose",
        r#"
import re
print(re.VERBOSE | re.DOTALL)
print(int(re.I | re.S))
print(re.compile('a', re.I | re.S).pattern)
print(re.VERBOSE | 5)
print(re.NOFLAG)
print(re.I | re.I)
print(re.VERBOSE | re.ASCII)
print(re.DEBUG | 1)
print(re.DOTALL & re.VERBOSE)
print((re.IGNORECASE | re.MULTILINE) & re.IGNORECASE)
print((re.DOTALL | re.VERBOSE) ^ re.VERBOSE)
"#,
    );
}

/// The vendored re._constants dotted face: the native re parent carries the
/// vendored package __path__, so re._constants execs the real module body
/// (SRE_FLAG_* rows, PatternError, OPCODES...) — the _pydecimal VERBOSE-flags
/// dependency.
#[test]
fn gh662_re_constants_surface() {
    common::interpreter_gate();
    assert_differential(
        "re-constants-surface",
        r#"
import re._constants as c
print(c.SRE_FLAG_VERBOSE, c.SRE_FLAG_ASCII, c.SRE_FLAG_DEBUG)
print(len([n for n in dir(c) if n.startswith('SRE_FLAG')]))
print(hasattr(c, 'OPCODES'), hasattr(c, 'PatternError'))
print(c.MAGIC)
from decimal import Decimal
print(Decimal('1.5'))
"#,
    );
}

/// int-derived super().__new__(cls, value) payload allocation.
#[test]
fn gh662_int_super_new_payload() {
    common::interpreter_gate();
    assert_differential(
        "int-super-new",
        r#"
class A(int):
    def __new__(cls, value):
        return super().__new__(cls, value)

a = A(5)
print(a, int(a))
print(type(a).__name__, isinstance(a, A))

class Z(int):
    def __new__(cls):
        return super().__new__(cls)

z = Z()
print(z, int(z))

import enum
def mk():
    @enum.global_enum
    @enum._simple_enum(enum.IntFlag, boundary=enum.KEEP)
    class F:
        NOFLAG = 0
        A = 2
        B = 16
    return F
F = mk()
print(F.A | F.B, int(F.A | F.B), F.A | 64)
"#,
    );
}

/// str.isdigit/isdecimal non-ASCII Nd faces (gh #668) — already green on the
/// base; re-pinned so the ASCII-only regression can't land silently.
#[test]
fn gh668_str_isdigit_isdecimal_nd() {
    common::interpreter_gate();
    assert_differential(
        "str-isdigit-nd",
        r#"
print('²'.isdigit())
print('٣'.isdigit())
print('٣'.isdecimal())
print('²'.isnumeric())
print('1'.isdigit(), '1'.isdecimal())
print('³¹²'.isdigit())
print('²'.isdecimal())
print('١٢٣'.isdigit(), '١٢٣'.isdecimal())
print('一'.isdigit())
print('①'.isdigit(), '①'.isnumeric())
print('𝟝'.isdigit())
print('𝟝'.isdecimal())
"#,
    );
}
