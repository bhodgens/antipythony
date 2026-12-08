//! gh #214: unicodedata full public face — differential vs CPython 3.14
//! (byte-exact stdout + exit code) through the shared reference seam
//! (tests/common/mod.rs).
//!
//! Covers the 13 formerly-missing names: name/lookup/bidirectional/combining/
//! decimal/digit/numeric/decomposition/east_asian_width/mirrored/
//! is_normalized/ucd_3_2_0/UCD — values, error taxonomy, algorithmic name
//! ranges (Hangul syllables, CJK ideographs), and lookup round-trips.

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return, // SKIP printed by the seam, or panic under
                        // AP_REQUIRE_REFERENCE=1.
    };
    let expected = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh214_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn gh214_name_faces_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import unicodedata as u
def p(x):
    print(repr(x))
def tryve(fn, *a):
    try:
        p(fn(*a))
    except ValueError as e:
        p("VE:" + str(e))
    except KeyError as e:
        p("KE:" + str(e))
    except TypeError as e:
        p("TE:" + str(e))
# real names across planes
for cp in [0x41, 0x61, 0x30, 0xAD, 0xE9, 0x1F600, 0x1100, 0x1B170, 0x2126]:
    tryve(u.name, chr(cp))
# algorithmic ranges
for cp in [0xAC00, 0xD7A3, 0xAE4C, 0xC545, 0xB7F8, 0x3400, 0x4E00, 0x9FFF,
           0x20000, 0x2A6DF, 0x2A700, 0x2CEB0, 0x30000]:
    tryve(u.name, chr(cp))
# unnamed
for cp in [0x00, 0x0A, 0x80, 0x9F, 0x378, 0xE000, 0xF8FF, 0x10FFFE]:
    tryve(u.name, chr(cp))
# default arg
print(u.name(chr(0x378), "<default>"))
print(u.name("A", "<default>"))
# arity/type errors
tryve(u.name, 5)
tryve(u.name, "AB")
tryve(u.name)
"#,
    );
}

#[test]
fn gh214_lookup_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import unicodedata as u
def p(x):
    print(repr(x))
def trylk(nm):
    try:
        p(repr(u.lookup(nm)))
    except KeyError as e:
        p("KE:" + str(e))
    except ValueError as e:
        p("VE:" + str(e))
for nm in ["LATIN CAPITAL LETTER A", "DIGIT ZERO", "GRINNING FACE",
           "SOFT HYPHEN", "HANGUL SYLLABLE GA", "HANGUL SYLLABLE GGAGS",
           "HANGUL SYLLABLE AG", "HANGUL SYLLABLE REOLS", "HANGUL SYLLABLE HIH",
           "CJK UNIFIED IDEOGRAPH-4E00", "CJK UNIFIED IDEOGRAPH-2A6DF",
           "CJK UNIFIED IDEOGRAPH-3400", "NUSHU CHARACTER-1B170",
           "HANGUL CHOSEONG KIYEOK", "HANGUL JUNGSEONG A", "HANGUL JONGSEONG KIYEOK"]:
    trylk(nm)
# misses (exact KeyError texts)
for nm in ["NO SUCH NAME", "circle letter a", "DIGIT FIVE", "<control>000A",
           "FUFUU", "<reserved>0378", "CJK UNIFIED IDEOGRAPH-E000",
           "HANGUL SYLLABLE XYZ", ""]:
    trylk(nm)
# round-trips over a spread of code points
for cp in [0x41, 0xE9, 0x1F600, 0xAC00, 0x4E00, 0x20000, 0x1100, 0x1B170,
           0xAD, 0x2126, 0x300, 0xBD]:
    n = u.name(chr(cp))
    assert u.lookup(n) == chr(cp), (cp, n)
    p(cp)
# type error
try:
    u.lookup(5)
except TypeError as e:
    p("TE:" + str(e))
"#,
    );
}

#[test]
fn gh214_property_faces_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import unicodedata as u
def p(x):
    print(repr(x))
def t(fn, *a):
    try:
        p(fn(*a))
    except Exception as e:
        p(type(e).__name__ + ":" + str(e))
cps = [0x41, 0x5D0, 0x627, 0x30, 0x28, 0x202E, 0x0A, 0x300, 0x316, 0x345,
       0x359, 0x30F, 0x4E00, 0xFF21, 0x1100, 0x3000, 0x378, 0xAC00, 0x1F600]
for cp in cps:
    c = chr(cp)
    t(u.bidirectional, c)
    t(u.combining, c)
    t(u.east_asian_width, c)
    t(u.mirrored, c)
    t(u.decomposition, c)
    t(u.decimal, c)
    t(u.digit, c)
    t(u.numeric, c)
# defaults
t(u.decimal, "A", None)
t(u.digit, chr(0xB2))
t(u.numeric, "A", None)
t(u.numeric, chr(0xBD))
t(u.decimal, chr(0x660))
# arity/type errors
t(u.bidirectional, 5)
t(u.combining, "AB")
t(u.decimal)
t(u.numeric)
# decomposition shapes
for cp in [0xC0, 0x1E9B, 0x2126, 0xFB01, 0xA0, 0x33A0, 0x41]:
    p(u.decomposition(chr(cp)))
"#,
    );
}

#[test]
fn gh214_is_normalized_and_module_surface() {
    common::interpreter_gate();
    assert_differential(
        r#"
import unicodedata as u
def p(x):
    print(repr(x))
def t(fn, *a):
    try:
        p(fn(*a))
    except Exception as e:
        p(type(e).__name__ + ":" + str(e))
for s in ["caf\u00e9", "cafe\u0301", "ABC", "\ud55c\uad6d", "\uFB01",
          "\u2460", "", " \t\n", "\u0301A"]:
    for form in ["NFC", "NFD", "NFKC", "NFKD"]:
        t(u.is_normalized, form, s)
        t(u.normalize, form, s)
# invalid forms
t(u.is_normalized, "XX", "a")
t(u.normalize, "XX", "a")
# module surface: the full 15-name public face
names = sorted(n for n in dir(u) if not n.startswith("_"))
p(names)
p(u.unidata_version)
# ucd_3_2_0 singleton: the 3.2 accessors exist
u32 = u.ucd_3_2_0
for meth in ["name", "lookup", "category", "bidirectional", "combining",
             "mirrored", "east_asian_width", "decomposition", "digit",
             "decimal", "numeric"]:
    p(hasattr(u32, meth))
# UCD class object exists
p(hasattr(u, "UCD"))
"#,
    );
}
