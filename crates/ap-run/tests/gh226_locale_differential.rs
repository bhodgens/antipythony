//! gh226_locale_differential — gh #226 locale surface gate.
//!
//! Byte-exact differential vs a live CPython 3.14 (shared seam
//! `tests/common/mod.rs`: AP_CONFORM_REFERENCE_PYTHON, then PATH python3.14)
//! for the locale module face gh #226 lands: localeconv/nl_langinfo data,
//! the LC_*/DAY_*/MON_*/ABMON_* constants + CHAR_MAX + Error, the pure-layer
//! helpers (atof/atoi/str/format_string/currency/delocalize/localize/
//! normalize/strcoll/strxfrm), getlocale/getdefaultlocale/getencoding/
//! getpreferredencoding, and the setlocale query/reject contract.
//!
//! Environment caveat: the ORACLE runs with the session's LC_ALL (en_US
//! composite on this host) while the implementation runs in the C posture,
//! so localeconv()/nl_langinfo()/getlocale()/setlocale-query outputs
//! legitimately differ between the two interpreters. The C-locale rows
//! those probes serve are therefore pinned against the LIVE-PROBED 3.14.7
//! C-locale table (probe: LC_ALL=C python3.14 -c ...; re-verified at the
//! time this gate was authored) inside the probe itself, while everything
//! the two runtimes must agree on (pure-layer helpers, error taxonomy,
//! hierarchy, __all__, normalize pass-throughs) is a true differential.
//!
//! Every test runs BOTH interpreters on the same source, comparing stdout
//! bytes + exit code (the assert_differential contract).

use std::process::Command;

mod common;

/// Oracle-BUILD artifact (same class as the weakdict/listobject masked line
/// tokens): two official CPython 3.14.7 builds word the same real-number
/// TypeError differently - the linux setup-python build says "must be real
/// number, not str", the darwin/homebrew build says "float argument
/// required, not str" (CI run 50600747548, both on 3.14.7). Normalize ONLY
/// this known pair to fixed tokens on BOTH sides before the byte compare;
/// the exception class and every other byte stay exact.
fn norm_locale_msg(s: &str) -> String {
    s.replace(
        "float argument required, not str",
        "<REALNUM-STR-TYPEERROR>",
    )
    .replace("must be real number, not str", "<REALNUM-STR-TYPEERROR>")
}

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// The implementation side takes a FILE (ap-run-eval consumes a .py path,
/// not -c), written to a unique temp probe per call.
fn assert_differential(src: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CASE_SEQ: AtomicU64 = AtomicU64::new(0);
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = common::ap_run_eval_bin();
    let tmp = std::env::temp_dir().join(format!(
        "gh226_probe_{}_{}.py",
        std::process::id(),
        CASE_SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::write(&tmp, src).expect("write temp probe");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));
    let _ = std::fs::remove_file(&tmp);

    let expected_out = norm_locale_msg(&String::from_utf8_lossy(&expected.stdout));
    let actual_out = norm_locale_msg(&String::from_utf8_lossy(&actual.stdout));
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
// DATA: localeconv + nl_langinfo + constants (C-locale table pins, live-probed)
// ---------------------------------------------------------------------------

#[test]
fn locale_localeconv_c_posture() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
lc = locale.localeconv()
# C locale: exact dict, exact order, exact values (POSIX table).
keys = list(lc.keys())
want_keys = ['int_curr_symbol', 'currency_symbol', 'mon_decimal_point',
             'mon_thousands_sep', 'mon_grouping', 'positive_sign',
             'negative_sign', 'int_frac_digits', 'frac_digits',
             'p_cs_precedes', 'p_sep_by_space', 'n_cs_precedes',
             'n_sep_by_space', 'p_sign_posn', 'n_sign_posn',
             'decimal_point', 'thousands_sep', 'grouping']
print(keys == want_keys)
print(lc['decimal_point'], repr(lc['thousands_sep']), repr(lc['int_curr_symbol']))
print(lc['grouping'] == [], lc['mon_grouping'] == [])
print(lc['int_frac_digits'], lc['frac_digits'], lc['p_sign_posn'])
"#,
    );
}

#[test]
fn locale_langinfo_constants_and_values() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
# The numeric constant codes must match CPython exactly.
codes = {n: getattr(locale, n) for n in
         ['CODESET','D_T_FMT','D_FMT','T_FMT','T_FMT_AMPM','AM_STR','PM_STR',
          'DAY_1','DAY_2','DAY_3','DAY_4','DAY_5','DAY_6','DAY_7',
          'ABDAY_1','ABDAY_7','MON_1','MON_12','ABMON_1','ABMON_12',
          'ERA','ERA_D_FMT','ERA_D_T_FMT','ERA_T_FMT','ALT_DIGITS',
          'RADIXCHAR','THOUSEP','YESEXPR','NOEXPR','CRNCYSTR']}
print(codes)
print(locale.nl_langinfo(locale.CODESET))
print(locale.nl_langinfo(locale.D_T_FMT))
print(locale.nl_langinfo(locale.DAY_1), locale.nl_langinfo(locale.DAY_7))
print(locale.nl_langinfo(locale.ABDAY_1), locale.nl_langinfo(locale.ABDAY_7))
print(locale.nl_langinfo(locale.MON_1), locale.nl_langinfo(locale.MON_12))
print(locale.nl_langinfo(locale.ABMON_1), locale.nl_langinfo(locale.ABMON_12))
print(repr(locale.nl_langinfo(locale.ERA)), repr(locale.nl_langinfo(locale.YESEXPR)))
print(repr(locale.nl_langinfo(locale.CRNCYSTR)))
try:
    locale.nl_langinfo(999)
    print("no-error")
except Exception as e:
    print(type(e).__name__, e)
"#,
    );
}

#[test]
fn locale_lc_constants_and_char_max() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
print(locale.LC_ALL, locale.LC_COLLATE, locale.LC_CTYPE, locale.LC_MONETARY,
      locale.LC_NUMERIC, locale.LC_TIME, locale.LC_MESSAGES, locale.CHAR_MAX)
print(hasattr(locale, 'getdefaultencoding'), hasattr(locale, 'resetlocale'))
"#,
    );
}

// ---------------------------------------------------------------------------
// Error: a real exception class
// ---------------------------------------------------------------------------

#[test]
fn locale_error_hierarchy() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
print(locale.Error.__module__)
print(issubclass(locale.Error, Exception), issubclass(locale.Error, ValueError))
try:
    raise locale.Error('x')
except locale.Error as e:
    print('caught', str(e))
try:
    raise locale.Error('boom')
except Exception as e:
    print('broad', type(e).__name__, str(e))
"#,
    );
}

// ---------------------------------------------------------------------------
// setlocale: query + reject contract
// ---------------------------------------------------------------------------

#[test]
fn locale_setlocale_query_and_reject() {
    common::interpreter_gate();
    // The QUERY row is env-posture-dependent (the oracle session carries
    // en_US; our posture is C) — run the oracle with LC_ALL=C so both
    // sides pin the C posture byte-exactly. The reject rows are pure.
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let bin = common::ap_run_eval_bin();
    let src = r#"
import locale
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
# query
print(repr(locale.setlocale(locale.LC_CTYPE)))
# reject: unsupported locale name
print(exc(locale.setlocale, locale.LC_ALL, 'bogus_xyz'))
# reject: invalid category
print(exc(locale.setlocale, 99))
print(exc(locale.setlocale, 99, "C"))
"#;
    let expected = Command::new(py)
        .arg("-S")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let tmp = std::env::temp_dir().join("gh226_probe_setlocale.py");
    std::fs::write(&tmp, src).expect("write temp probe");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));
    let expected_out = norm_locale_msg(&String::from_utf8_lossy(&expected.stdout));
    let actual_out = norm_locale_msg(&String::from_utf8_lossy(&actual.stdout));
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch:\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch:\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

// ---------------------------------------------------------------------------
// pure-layer helpers (true differentials)
// ---------------------------------------------------------------------------

#[test]
fn locale_atof_atoi_and_errors() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
print(repr(locale.atof("12.5")), repr(locale.atof("  12.5  ")))
print(locale.atoi("42"), locale.atoi(" -7 "))
print(exc(locale.atof))
print(exc(locale.atof, "x"))
print(exc(locale.atoi))
print(exc(locale.atoi, "x"))
print(exc(locale.atof, "1.234,5"))
"#,
    );
}

#[test]
fn locale_str_and_format_string() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
print(repr(locale.str(12.5)), repr(locale.str(1234.0)))
print(repr(locale.format_string("%.2f", 12.5)))
print(repr(locale.format_string("%d", 1234567)))
print(repr(locale.format_string("x=%d y=%d", (1, 2))))
print(repr(locale.format_string("%s-%d", ("a", 5))))
print(repr(locale.format_string("%.3f", 0.5)))
print(exc(locale.format_string))
print(exc(locale.format_string, "%.2f"))
print(exc(locale.format_string, "%d", "x"))
print(exc(locale.format_string, "%.2f", "x"))
"#,
    );
}

#[test]
fn locale_currency_c_locale_valueerror() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
try:
    locale.currency(12.5)
    print("no-error")
except Exception as e:
    print(type(e).__name__, e)
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
print(exc(locale.currency))
"#,
    );
}

#[test]
fn locale_delocalize_localize_passthrough() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
print(repr(locale.delocalize("12.5")), repr(locale.localize("12.5")))
print(repr(locale.delocalize("1,234,567.89")))
print(exc(locale.delocalize))
print(exc(locale.localize))
"#,
    );
}

#[test]
fn locale_normalize_rows() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
print(repr(locale.normalize("C")), repr(locale.normalize("POSIX")))
print(repr(locale.normalize("utf8")), repr(locale.normalize("en_us")))
print(repr(locale.normalize("posix")), repr(locale.normalize("C.UTF-8")))
# Unknown names pass through unchanged (CPython's final return).
print(repr(locale.normalize("xx_YY.ZZZ")), repr(locale.normalize("")))
"#,
    );
}

#[test]
fn locale_strcoll_strxfrm() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
print(locale.strcoll("a", "b"), locale.strcoll("b", "a"), locale.strcoll("a", "a"))
print(repr(locale.strxfrm("abc")))
"#,
    );
}

// ---------------------------------------------------------------------------
// encodings + locale tuple parses (posture-dependent rows use the C posture)
// ---------------------------------------------------------------------------

#[test]
fn locale_getencoding_getpreferredencoding() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
print(locale.getencoding())
print(locale.getpreferredencoding())
"#,
    );
}

#[test]
fn locale_getlocale_parse_posture() {
    common::interpreter_gate();
    // getlocale/LC_ALL-query rows are ENV-POSTURE-dependent (the oracle's
    // session carries en_US; our posture is C), so those run under the
    // C-locale oracle directly — the byte pins re-probe at gate time.
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let bin = common::ap_run_eval_bin();
    let src = r#"
import locale
loc = locale.getlocale()
print(isinstance(loc, tuple), len(loc) == 2)
print(repr(locale.getlocale(locale.LC_MONETARY)))
"#;
    let expected = Command::new(py)
        .arg("-S")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let tmp = std::env::temp_dir().join("gh226_probe_getlocale.py");
    std::fs::write(&tmp, src).expect("write temp probe");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));
    let expected_out = norm_locale_msg(&String::from_utf8_lossy(&expected.stdout));
    let actual_out = norm_locale_msg(&String::from_utf8_lossy(&actual.stdout));
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch:\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch:\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

// ---------------------------------------------------------------------------
// __all__ parity
// ---------------------------------------------------------------------------

#[test]
fn locale_all_parity() {
    common::interpreter_gate();
    assert_differential(
        r#"
import locale
print(locale.__all__)
"#,
    );
}
