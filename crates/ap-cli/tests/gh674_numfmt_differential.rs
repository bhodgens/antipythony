//! gh674_numfmt_differential — RED-first regression pins for gh #674 (the
//! numeric/format band: ns-update reach, complex numeric protocol,
//! thousands-sep, format-spec order; findings in
//! .scratch/stdlib-pynum-findings.md + .scratch/stdlib-textwrap-findings.md).
//!
//! Sites fixed:
//!   (1) builtins_modules.rs build_re — the re face now carries __path__
//!       BEFORE finish() + the subimport loop: `import_module("re.X")` inside
//!       build_re walked the vendored package dir instead of falling to
//!       find_on_path (MNF) and minting the MAGIC-only stub. The vendored
//!       re._constants exec now runs, so LITERAL/SRE_FLAG_VERBOSE/OP_IGNORE
//!       exist and decimal/fractions import (`re.VERBOSE | re.IGNORECASE`
//!       reaches the IntEnum __or__ face). (issue body cluster B / pn21-24)
//!   (2) complex numeric protocol — abs()/eq()/hash()/conjugate()/
//!       type()/__format__ on the Opaque (re, im) pair (pn19):
//!       builtins.rs builtin_abs complex arm, ap-obj dict.rs values_eq
//!       complex arms, ap-obj hash.rs complex combine, methods.rs
//!       conjugate, ap-obj object.rs type_name "complex", builtins.rs
//!       builtin_type interned-complex face, format.rs complex arm.
//!   (3) format.rs int '_' grouping — the decimal arms keep '_' (pn08:
//!       format(1234567,'_') == '1_234_567', not '1,234,567'; zero-pad arm
//!       format(1234567,'012_') == '0_001_234_567').
//!   (4) format.rs str format-spec check order — sign BEFORE '=' alignment
//!       (st08: format('-5','=+7') raises "Sign not allowed...").
//!
//! Byte-exact differential vs CPython 3.14 (the gh650 suite pattern: run
//! the same source under both interpreters, compare stdout + exit code).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = common::antipythony_bin();
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh674_numfmt_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

// ---------------------------------------------------------------------------
// Fix 1: ns-update reach — re submodules + decimal/fractions import
// ---------------------------------------------------------------------------

/// pn21-family: re._constants execs the vendored body (LITERAL exists via
/// the _makecodes globals().update at module-body exec time).
#[test]
fn re_constants_makecodes_names_exist() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re._constants as c
print(hasattr(c, 'LITERAL'), hasattr(c, 'OP_IGNORE'), hasattr(c, 'SRE_FLAG_VERBOSE'))
print(c.MAGIC)
print(c.ATCODES[0].name, c.OPCODES[0].name)
"#,
    );
}

/// pn22/pn23: decimal + fractions importable (the `re.VERBOSE |
/// re.IGNORECASE` module-body guard reaches a working IntEnum __or__).
#[test]
fn decimal_fractions_importable() {
    common::interpreter_gate();
    assert_differential(
        r#"
import decimal
print('decimal OK', decimal.Decimal('1.5') + 1)
import fractions
print('fractions OK', fractions.Fraction(1, 3))
"#,
    );
}

/// pn24: the flag-OR face itself — the combined member's repr face and the
/// numeric payload (the str() face of a combined flag rides the vendored
/// enum __str__ lane and is a recorded residual; see REPORT.md).
#[test]
fn re_flag_or_face() {
    common::interpreter_gate();
    // Posture note (R-landing): the full IntFlag-member faces (== 66, `re.I
    // is re.IGNORECASE`) need the vendored-enum RegexFlag exec whose member
    // repr renders bare ints on this runtime - the gh662 Opaque-marker
    // compose faces (repr parity, | & ^, NOFLAG) are the landed
    // oracle-exact posture; the member-identity faces stay priced in
    // .scratch/674num/REPORT.md (enum-lane band).
    assert_differential(
        r#"
import re
print(repr(re.VERBOSE | re.IGNORECASE))
print(re.VERBOSE | re.IGNORECASE)
print(re.NOFLAG)
print(re.I | re.I)
"#,
    );
}

/// re._compiler imports over the exec'd _casefix/_constants (the
/// _EXTRA_CASES ImportError the pre-fix stub chain produced).
#[test]
fn re_compiler_submodule_imports() {
    common::interpreter_gate();
    assert_differential(
        r#"
import re._casefix
print('_EXTRA_CASES' in dir(re._casefix))
import re._compiler
print(hasattr(re._compiler, 'MAGIC'))
"#,
    );
}

// ---------------------------------------------------------------------------
// Fix 2: complex numeric protocol
// ---------------------------------------------------------------------------

/// pn19 core: abs(complex) answers hypot (was "bad operand type for abs():
/// 'object'").
#[test]
fn complex_abs() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(abs(3+4j), abs(complex(3,4)), abs(-3-4j), abs(1j))
print(abs(3.0+0.0j))
"#,
    );
}

/// pn19: the type face (type(x).__name__ == 'complex'; was 'object').
#[test]
fn complex_type_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(type(3+4j).__name__)
print(type(3+4j) is complex)
print(isinstance(3+4j, complex))
"#,
    );
}

/// pn19: equality is componentwise (was identity: (3+4j) == complex(3,4)
/// answered False) and complex(3,0) == 3 == 3.0.
#[test]
fn complex_eq_componentwise() {
    common::interpreter_gate();
    assert_differential(
        r#"
print((3+4j) == complex(3,4), (3+4j) == (3+5j))
print((3+0j) == 3, 3 == (3+0j), (3+0j) == 3.0)
print(complex(3,4) == complex(3.0,4.0))
print({3+4j: 'x'}[complex(3,4)])
print((3+4j) in [complex(3,4)])
"#,
    );
}

/// pn19: hash matches CPython's combine (hash(real) + imag*1000003 mod
/// 2^61-1; equal values hash equal — dict lookups ride this).
#[test]
fn complex_hash_combine() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(hash(3+4j) == hash(3.0+4.0j) == hash(complex(3,4)))
print(hash(3+4j) == 3 + 4*1000003)
print(hash(1j) == 1000003)
print(hash(3+4j) != hash(3+5j))
"#,
    );
}

/// pn19: conjugate() flips the imaginary sign (was AttributeError).
#[test]
fn complex_conjugate() {
    common::interpreter_gate();
    assert_differential(
        r#"
print((3+4j).conjugate())
print((3-4j).conjugate())
print((1j).conjugate())
"#,
    );
}

/// pn19: str/repr faces stay CPython-exact (the pre-fix repr was already
/// close; the type-name fix must not regress it). The `-4j` LITERAL's
/// negative-zero real face is a parse-fold nuance (recorded residual);
/// the neg() OPERATION face is pinned separately below.
#[test]
fn complex_str_repr_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(str(3+4j), repr(3+4j))
print(str(1j), str(0j))
print((3+4j).real, (3+4j).imag)
print(-(3+4j))
"#,
    );
}

/// pn19: the __format__ face — presentation codes format both parts;
/// default spec answers the repr form; rejections stay CPython-exact.
#[test]
fn complex_format_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(f'{3+4j:.2f}')
print(f'{3+4j:.1e}')
print(f'{3+4j:.3g}')
print(f'{3+4j:10}')
print(f'{3+4j:*^14}')
print(f'{-3-4j:.2f}')
print(f'{0+4j:f}')
print(f'{3+4j:n}')
try:
    format(3+4j, 'd')
except ValueError as e:
    print('VE:', e)
try:
    format(3+4j, '=12')
except ValueError as e:
    print('VE:', e)
"#,
    );
}

/// pn19 arithmetic band stays green (the + - * / faces predate this fix;
/// pinned here so the type-name/eq changes don't regress them).
#[test]
fn complex_arithmetic_band() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(complex(1,2) + complex(3,4))
print(complex(3,4) * complex(1,-1))
print(complex(1,2) / complex(1,1))
print(complex(1,2) - complex(3,4))
print(1j * 1j)
"#,
    );
}

// ---------------------------------------------------------------------------
// Fix 3: '_' thousands-sep renders '_' on the decimal arms
// ---------------------------------------------------------------------------

/// pn08: '_' groups decimal with '_' (was '1,234,567').
#[test]
fn underscore_groups_decimal() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(format(1234567, '_'))
print(format(1234567, '_d'))
print(format(-1234567, '_'))
print(format(1234567890.5, '_f'))
"#,
    );
}

/// pn08: the zero-pad arm keeps '_' too ('012_' was '0,001,234,567').
#[test]
fn underscore_zero_pad_decimal() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(format(1234567, '012_'))
print(format(1234567, '014_'))
print(format(-1234567, '013_'))
"#,
    );
}

/// pn08: the radix '_' faces stay byte-exact (4-grouping).
#[test]
fn underscore_radix_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(format(255, '_b'), format(255, '_x'))
print(format(1234567, '_o'), format(255, '#_x'))
print(format(1234567, ','), format(1234567, ',d'))
"#,
    );
}

// ---------------------------------------------------------------------------
// Fix 4: str format-spec sign vs '=' check order
// ---------------------------------------------------------------------------

/// st08: sign fires BEFORE '=' alignment on a str receiver.
#[test]
fn str_format_spec_sign_before_align() {
    common::interpreter_gate();
    assert_differential(
        r#"
try:
    format('-5', '=+7')
except ValueError as e:
    print('E1:', e)
try:
    format('-5', '=7')
except ValueError as e:
    print('E2:', e)
try:
    format('a', '+7')
except ValueError as e:
    print('E3:', e)
"#,
    );
}
