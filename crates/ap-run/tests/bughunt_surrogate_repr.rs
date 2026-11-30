//! bughunt_surrogate_repr — B2/F1 lone-surrogate byte-carrier pins.
//!
//! Design: `.hermes/audits/2026-11-29-surrogate-repr-design.md` §4.4.
//! Leaf A pinned 5, 6, 7, 13, 14, 15, 16, 18, 19 (+ a non-surrogate
//! byte-identity batch); leaf B adds 1, 2, 3, 4, 8, 9, 10, 11, 12, 17 and
//! the f-string / iteration / str-method consumers routed in step 11.
//!
//! A lone surrogate (U+D800..U+DFFF) is not a Unicode scalar value, so it
//! can never live in a Rust `str`; the runtime carries it as WTF-8 bytes in
//! `PyString::StrRepr::Wtf8`.
//!
//! Differential probes vs live `python3.14` (reference resolved by
//! tests/common: env AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14; skips
//! locally when absent, hard-fails under AP_REQUIRE_REFERENCE=1).
//! Both interpreters run the SAME source; stdout bytes + exit code must match.

mod common;

fn ap_run_eval() -> &'static str {
    ap_run_eval_dyn().leak()
}

fn ap_run_eval_dyn() -> String {
    match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("debug/ap-run-probe"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-0304c/debug/ap-run-probe"),
    }
    .to_string_lossy()
    .into_owned()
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
        "ap_surrogate_repr_{}_{}.py",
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

/// Pin 5: `'\ud800'.encode('utf-8','surrogatepass')` -> b'\xed\xa0\x80'.
/// RED pre-fix: `encode_bytes` took a `&str`, so the surrogate had to be a
/// `str` (UB / debug-build abort).
#[test]
fn pin5_encode_utf8_surrogatepass() {
    common::interpreter_gate();
    check(
        "pin5-utf8-surrogatepass",
        r#"
s = '\ud800'
print(s.encode('utf-8', 'surrogatepass'))
print('a\ud800b'.encode('utf-8', 'surrogatepass'))
try:
    s.encode('utf-8')
    print("NO-RAISE")
except UnicodeEncodeError as e:
    print("UnicodeEncodeError", e)
"#,
    );
}

/// Pin 6: `b'\xed\xa0\x80'.decode('utf-8','surrogatepass')` -> '\ud800'.
#[test]
fn pin6_decode_utf8_surrogatepass() {
    common::interpreter_gate();
    check(
        "pin6-decode-surrogatepass",
        r#"
x = b'\xed\xa0\x80'.decode('utf-8', 'surrogatepass')
print(repr(x), len(x), ord(x))
y = b'a\xed\xa0\x80b'.decode('utf-8', 'surrogatepass')
print(repr(y), len(y))
"#,
    );
}

/// Pin 7: `b'\xed\xa0\x80'.decode('utf-8','surrogateescape')` ->
/// one U+DCxx per BYTE.
#[test]
fn pin7_decode_utf8_surrogateescape() {
    common::interpreter_gate();
    check(
        "pin7-decode-surrogateescape",
        r#"
x = b'\xed\xa0\x80'.decode('utf-8', 'surrogateescape')
print(repr(x), len(x))
print(b'\xff'.decode('utf-8', 'surrogateescape') == '\udcff')
"#,
    );
}

/// Pin 13: `len(rf"\ud800")` is 6 (raw string keeps the 6 literal chars).
#[test]
fn pin13_raw_string_length() {
    common::interpreter_gate();
    check(
        "pin13-raw-len",
        r#"
print(len(rf"\ud800"), len(r"\ud800"))
print(repr(rf"\ud800"[:2]))
"#,
    );
}

/// Pin 14: len/ord/chr on lone surrogates.
#[test]
fn pin14_len_ord_chr() {
    common::interpreter_gate();
    check(
        "pin14-len-ord-chr",
        r#"
s = '\ud800'
print(len(s), ord(s), repr(chr(0xd800)), len('a\ud800b'))
print(repr(chr(0xdc00)), ord(chr(0xdc00)))
try:
    chr(0x110000)
except ValueError as e:
    print("ValueError", e)
"#,
    );
}

/// Pin 15: repr/ascii escape the surrogate as \udXXX.
#[test]
fn pin15_repr_ascii() {
    common::interpreter_gate();
    check(
        "pin15-repr-ascii",
        r#"
s = '\ud800'
print(repr(s))
print(ascii(s))
print(repr('a\ud800b'))
print(repr(['\ud800']))
"#,
    );
}

/// Pin 16: code-point ordering, hash equality, dict-key lookup.
#[test]
fn pin16_sort_hash_dict() {
    common::interpreter_gate();
    check(
        "pin16-sort-hash-dict",
        r#"
xs = ['\ud800', 'a', '\U0001f600']
print(repr(sorted(xs)))
print(repr(sorted(xs, reverse=True)))
d = {'\ud800': 1, 'a': 2}
print(d['\ud800'], len(d))
print(hash('\ud800') == hash(chr(0xd800)))
print('\ud800' in d, 'b' in d)
"#,
    );
}

/// Pin 18: utf-16/utf-32 `surrogatepass` encode + decode byte-exactness.
#[test]
fn pin18_utf16_utf32_surrogatepass() {
    common::interpreter_gate();
    check(
        "pin18-utf16-utf32",
        r#"
s = '\ud800'
print(s.encode('utf-16', 'surrogatepass'))
print(s.encode('utf-32', 'surrogatepass'))
print(b'\xff\xfe\x00\xd8'.decode('utf-16', 'surrogatepass') == s)
print(b'\xff\xfe\x00\x00\x00\xd8\x00\x00'.decode('utf-32', 'surrogatepass') == s)
try:
    s.encode('utf-16')
except UnicodeEncodeError as e:
    print("UnicodeEncodeError", e)
"#,
    );
}

/// Pin 19: a `"\ud800"` literal inside a hot function materializes with
/// len 1 instead of parking `SystemError: non-UTF8 string constant`
/// (ap-codegen-native `runtime.rs` pre-fix behaviour).
#[test]
fn pin19_literal_in_hot_function() {
    common::interpreter_gate();
    check(
        "pin19-hot-literal",
        r#"
def hot(n):
    t = 0
    for _ in range(n):
        x = "\ud800"
        t += len(x)
    return t
print(hot(500))
print(len("\ud800"), repr("\ud800"))
print(len("a\ud800" "b"))
"#,
    );
}

/// Non-surrogate byte-identity: ordinary strings must be untouched by the
/// byte-carrier migration (same bytes, same hash paths, same repr).
///
/// `ascii()` is asserted for BMP text only: `builtin_ascii` emits a UTF-16
/// surrogate pair (`\ud83d\ude00`) where CPython emits `\U0001f600` for
/// astral characters — a PRE-EXISTING divergence unrelated to B2/F1
/// (builtins.rs `builtin_ascii`, untouched by this leaf).
#[test]
fn nonsurrogate_text_unchanged() {
    common::interpreter_gate();
    check(
        "nonsurrogate-identity",
        r#"
for s in ['', 'abc', 'cafe\u0301', '\u00e9', '\u20ac', 'a\tb\nc', "it's", 'say "hi"']:
    print(len(s), repr(s), ascii(s), s.encode('utf-8'))
print(len('\U0001f600'), repr('\U0001f600'), '\U0001f600'.encode('utf-8'))
print(repr(sorted(['b', '\u00e9', 'a', '\U0001f600'])))
print(hash('') == hash(''), {'k': 1}['k'])
"#,
    );
}

// ---------------------------------------------------------------------------
// Leaf B (design step 11): json / format / print / str-method consumers
// ---------------------------------------------------------------------------

/// Pins 1, 2, 3, 4: json.dumps escapes lone surrogates (ensure_ascii on),
/// emits the raw payload (off), keeps dict keys and sort_keys code-point
/// ordered, and json.loads round-trips the surrogate.
#[test]
fn pin1_4_json_surrogates() {
    common::interpreter_gate();
    check(
        "pin1-4-json",
        r#"
import json
print(repr(json.dumps('\ud800')))
print(repr(json.dumps('a\ud800b')))
print(repr(json.dumps('\ud800\udfff')))
print(repr(json.dumps('\U0001f600')))
print(repr(json.dumps('\ud800', ensure_ascii=False)))
print(len(json.dumps('\ud800', ensure_ascii=False)))
print(repr(json.loads('"\\ud800"')), len(json.loads('"\\ud800"')))
print(json.loads(json.dumps('\ud800')) == '\ud800')
print(repr(json.loads('"\\ud83d\\ude00"')), len(json.loads('"\\ud83d\\ude00"')))
print(repr(json.dumps({'\ud800': 1})))
print(repr(json.dumps({'b': 1, '\ud800': 2}, sort_keys=True)))
print(repr(json.dumps({'\ud800': 1}, ensure_ascii=False)))
print(repr(json.dumps({'k': '\ud800'}, indent=2)))
"#,
    );
}

/// Pin 8: `'\udcff'.encode('utf-8','surrogateescape')` -> b'\xff' (the
/// handler rescues only U+DC80..U+DCFF; anything else still raises).
#[test]
fn pin8_encode_surrogateescape() {
    common::interpreter_gate();
    check(
        "pin8-encode-surrogateescape",
        r#"
print(repr('\udcff'.encode('utf-8', 'surrogateescape')))
print(repr('a\udc80b'.encode('utf-8', 'surrogateescape')))
try:
    '\ud800'.encode('utf-8', 'surrogateescape')
except UnicodeEncodeError as e:
    print("E:", e)
"#,
    );
}

/// Pins 9, 10: the strict utf-8 / ascii arms raise CPython's exact
/// UnicodeEncodeError (single + run positions, ordinal-not-in-range).
#[test]
fn pin9_10_encode_strict_errors() {
    common::interpreter_gate();
    check(
        "pin9-10-encode-strict",
        r#"
for codec in ['utf-8', 'ascii', 'latin-1']:
    try:
        '\ud800'.encode(codec)
    except UnicodeEncodeError as e:
        print("E:", e, e.start, e.end)
try:
    'a\ud800\ud801b'.encode('utf-8')
except UnicodeEncodeError as e:
    print("E:", e, e.start, e.end)
print(repr('\ud800'.encode('utf-8', 'surrogatepass')))
print(repr('\ud800'.encode('unicode_escape')))
print(repr('a\ud800b'.encode('unicode_escape')))
"#,
    );
}

/// Pin 11: a surrogate FILL in a format spec pads by CODE POINT.
#[test]
fn pin11_format_surrogate_fill() {
    common::interpreter_gate();
    check(
        "pin11-format-fill",
        r#"
v = format(5, '\ud800>5')
print(repr(v), len(v))
print(repr(format('\ud800', '>3')), len(format('\ud800', '>3')))
print(repr(format('ab', '\ud800>4')))
print(repr(format('\ud800', '^5')))
print(repr(format('\ud800', '<4')))
print(repr(format(1234, '\ud800^8')))
print(repr('{:\ud800>5}'.format(5)))
print(repr('{}\ud800'.format(1)))
print(repr(f"{5:\ud800>5}"), len(f"{5:\ud800>5}"))
print(repr(f"\ud800"), len(f"\ud800"))
print(repr(f"a\ud800b"))
"#,
    );
}

/// Pin 12: `print` of a surrogate-bearing str raises CPython's exact
/// UnicodeEncodeError at the console boundary — after the pieces already
/// written — instead of emitting raw WTF-8 bytes. Fenced subprocess, so it
/// also pins the uncaught rc.
#[test]
fn pin12_print_unicode_encode_error() {
    common::interpreter_gate();
    check(
        "pin12-print",
        r#"
print('start')
try:
    print('\ud800')
except UnicodeEncodeError as e:
    print('E:', e, e.start, e.end)
try:
    print('ok', '\ud800')
except UnicodeEncodeError as e:
    print('E:', e, e.start, e.end)
try:
    print('ab', '\ud800\ud801cd')
except UnicodeEncodeError as e:
    print('E:', e, e.start, e.end)
v = format(5, '\ud800>5')
try:
    print(v)
except UnicodeEncodeError as e:
    print('E:', e, e.start, e.end)
"#,
    );
    // Uncaught: rc 1 and the partial stdout bytes.
    check(
        "pin12-print-uncaught",
        r#"
print('before')
print('\ud800')
"#,
    );
}

/// Pin 17: subscript / slice by CODE POINT over a surrogate string.
#[test]
fn pin17_subscript_slice() {
    common::interpreter_gate();
    check(
        "pin17-subscript-slice",
        r#"
s = 'ab\ud800cd'
print(repr(s[2]), repr(s[2:4]), repr(s[-3]))
print(repr(s[::-1]), len(s[::-1]))
print(repr(s[:2]), repr(s[3:]), repr(s[::2]))
print(repr(s[-1]), repr(s[1:-1]))
print('a\ud800b'.index('\ud800'), 'a\ud800b'.find('\ud800'))
print('a\ud800b\ud800c'.count('\ud800'))
print('a\ud800b'.rfind('\ud800'), 'x'.find('\ud800'))
"#,
    );
}

/// Step 11 consumers that are not a numbered pin but are reachable from the
/// same corpus shapes: iteration, comprehension, join, sorting a surrogate
/// string.
///
/// (Issue #48 closed the one shape this note used to disclaim: a str-SUBCLASS
/// instance whose parked `__ap_str__` payload is a lone surrogate now renders
/// the PAYLOAD for `str()`/`repr()`/`print()`/f-string/format/`%s`/`+` — see
/// `i48_str_subclass_payload`.)
#[test]
fn step11_iteration_and_str_methods() {
    common::interpreter_gate();
    check(
        "step11-iteration",
        r#"
print([repr(c) for c in 'a\ud800b'])
print([ord(c) for c in 'a\ud800b'])
print(list('x\ud800'))
print(len([c for c in '\ud800']))
print([repr(c) for c in sorted('\ud800a')])
print(repr(''.join(reversed('a\ud800b'))))
print(repr('-'.join(['a', '\ud800', 'b'])))
print(repr('\ud800'.join(['x', 'y'])))
xs = list('a\ud800')
xs.extend('\ud800')
print(len(xs), repr(xs[2]))
"#,
    );
}

// ---------------------------------------------------------------------------
// Issue #48 (B2/F1 follow-up): the seven remaining consumer families.
//
// Each pin is a differential stdout+rc comparison (see `check`). RED evidence
// was taken on the pre-change build of the same base commit: every shape below
// either panicked at `PyString::as_str()` (rc 134) or diverged; GREEN after
// routing the consumer to code-point/WTF-8 handling.
// ---------------------------------------------------------------------------

/// Issue #48 family 1 — `%`-formatting. `percent_format` was `String`-based
/// (`crates/ap-obj/src/str_repr.rs`), so ANY `%s`/`%r`/`%c` over a
/// surrogate-carrying argument (or a surrogate in the format string) panicked.
/// Width and precision must count CODE POINTS (a lone surrogate is one).
/// RED: `'%s' % '\ud800'` -> panic at value.rs as_str (rc 134).
#[test]
fn i48_pct_formatting() {
    common::interpreter_gate();
    check(
        "i48-pct",
        r#"
s = '\ud800'
a = 'a\ud800b'
print(repr('%s' % s), len('%s' % s))
print(repr('%r' % s))
print(repr('[%5s]' % s), repr('[%-5s]' % s))
print(repr('[%.2s]' % a), repr('[%.1s]' % a), repr('[%6.2s]' % a))
print(repr('[%8r]' % s))
print(repr('%c' % 0xd800), repr('%c' % s))
print(repr('%s-%r-%s' % (a, s, 'x')))
print(repr('%(k)s' % {'k': s}))
print(repr('[%*s]' % (5, s)))
print(repr('%s' % '\U0001f600'), len('%s' % '\U0001f600'))
print(repr('%s\ud800' % 'x'))
"#,
    );
}

/// Issue #48 family 2 — `io.StringIO`. The buffer is WTF-8 now: writing a lone
/// surrogate is legal in memory, `getvalue()`/`read()` return it unchanged and
/// `write()` returns the CODE POINT count (CPython: 1, not 3 bytes).
/// RED: `StringIO().write('\ud800')` -> panic; `getvalue()` -> U+FFFD.
#[test]
fn i48_stringio() {
    common::interpreter_gate();
    check(
        "i48-stringio",
        r#"
import io
s = '\ud800'
a = 'a' + s + 'b'
f = io.StringIO()
print(f.write(s), f.getvalue() == s, len(f.getvalue()))
g = io.StringIO()
print(g.write(a), repr(g.getvalue()), len(g.getvalue()))
print(repr(io.StringIO(a).getvalue()))
h = io.StringIO()
print('x' + s, file=h)
print(repr(h.getvalue()))
k = io.StringIO()
print(s, file=k, end='')
print(repr(k.getvalue()))
w = io.StringIO()
w.writelines(['a', s])
print(repr(w.getvalue()))
r = io.StringIO('x' + s)
print(repr(r.read()), repr(r.read()))
"#,
    );
}

/// Issue #48 family 3 — generic `str_arg` coercion at the native-module
/// boundary. CPython's rule: pure-string path ops keep the surrogate
/// (`os.path.join`, `split`, `basename`, `normpath`, `abspath`), the
/// existence probes answer False, and a value that crosses to the OS is a
/// `UnicodeEncodeError` at its CODE POINT position.
/// RED: every shape panicked (`as_str`) or silently listed the cwd.
#[test]
fn i48_str_coercion_paths() {
    common::interpreter_gate();
    check(
        "i48-str-coercion",
        r#"
import os
s = '\ud800'
a = 'a' + s + 'b'
print(repr(os.path.join('a' + s, 'b')))
print(repr(os.path.join(s)))
print(repr(os.path.basename('a' + s + '/b')))
print(repr(os.path.split('a' + s + '/b')))
print(repr(os.path.splitext(a + '.py')))
print(repr(os.path.normpath(s)), repr(os.path.isabs(s)))
print(repr(os.path.normcase(a)), repr(os.path.abspath(s)).endswith(s))
print(os.path.exists(s), os.path.isdir(s), os.path.isfile(s), os.path.islink(s))
for fn, path in (('stat', s), ('access', s), ('getenv', s), ('listdir', s),
                 ('mkdir', s), ('remove', s), ('fsencode', s)):
    try:
        getattr(os, fn)(path, 0) if fn in ('access', 'mkdir') else getattr(os, fn)(path)
    except UnicodeEncodeError as e:
        print(fn, e.encoding, e.start, e.end, e.reason, str(e))
try:
    open(s)
except UnicodeEncodeError as e:
    print(str(e))
try:
    open('/tmp/' + s)
except UnicodeEncodeError as e:
    print(str(e))
try:
    open('\x00')
except ValueError as e:
    print('nul', str(e))
"#,
    );
}

/// Issue #48 family 4 — `json.loads` of a Python str that ALREADY carries a
/// lone surrogate (the scanner kept `doc: &str`). It must parse; string
/// payloads keep the WTF-8 form, and error positions are CODE POINT indices.
/// RED: panic at the doc slice in parse_number / line_col.
#[test]
fn i48_json_loads_surrogate_doc() {
    common::interpreter_gate();
    check(
        "i48-json-loads",
        r#"
import json
s = '\ud800'
a = 'a' + s + 'b'
print(repr(json.loads('"' + a + '"')))
print(repr(json.loads('{"k": "' + a + '"}')['k']))
print(repr(json.loads('["' + s + '", 12]')))
print(json.loads(json.dumps(s)) == s)
print(repr(json.loads('"a\ud800b"')))
try:
    json.loads('"' + s + '" x')
except json.JSONDecodeError as e:
    print(e.msg, e.pos, e.lineno, e.colno, str(e))
"#,
    );
}

/// Issue #48 family 5 — `unicodedata`. A lone surrogate is `Cs` and survives
/// every normalization form unchanged (it has no decomposition and blocks
/// composition); a multi-code-point argument is the documented TypeError.
/// RED: `normalize`/`category` panicked at `as_str`.
#[test]
fn i48_unicodedata() {
    common::interpreter_gate();
    check(
        "i48-unicodedata",
        r#"
import unicodedata as u
s = '\ud800'
a = 'a' + s + 'b'
for form in ('NFC', 'NFD', 'NFKC', 'NFKD'):
    print(form, repr(u.normalize(form, s)), repr(u.normalize(form, a)))
print(repr(u.normalize('NFC', 'e\u0301' + s + 'e\u0301')))
print(repr(u.normalize('NFD', 'e\u0301' + s)))
print(u.category(s), u.category('a'), u.category('\udfff'))
for bad in ('', 'ab'):
    try:
        u.category(bad)
    except TypeError as e:
        print(str(e))
"#,
    );
}

/// Issue #48 family 6 — a str-SUBCLASS whose `__ap_str__` payload carries a
/// lone surrogate: `str()`/`repr()`/`print()`/`len()`/f-string/format/`%s`/
/// `+`/`==` all answer from the payload (CPython: the instance IS that str).
/// RED: the `String`-returning helpers returned None, so these fell back to
/// the default `<T object at 0x...>` form.
#[test]
fn i48_str_subclass_payload() {
    common::interpreter_gate();
    check(
        "i48-str-subclass",
        r#"
import io
s = '\ud800'
a = 'a' + s + 'b'

class T(str):
    def __new__(cls, v):
        return super().__new__(cls, v)

t = T(a)
print(repr(str(t)), repr(repr(t)), len(t))
buf = io.StringIO()
print(t, file=buf)
print(repr(buf.getvalue()))
print(repr(f"{t}"), repr(f"{t!r}"), repr(f"{t:>3}"))
print(repr("{}".format(t)), repr(format(t)))
print(repr('%s' % t), repr('%r' % t))
print(t == a, a == t, t + '!', '!' + t)
print(repr(t.upper()))
"#,
    );
}

/// Issue #48 behaviour diffs: `str.format_map` was MISSING (AttributeError ->
/// rc 1 where CPython exits 0), and `'\ud800'.encode('utf-7')` raised where
/// CPython emits the RFC 2152 UTF-16 form b'+2AA-'.
#[test]
fn i48_format_map_and_utf7() {
    common::interpreter_gate();
    check(
        "i48-format-map-utf7",
        r#"
print(repr('{a}-{b}'.format_map({'a': 1, 'b': 'x'})))
print(repr('{a}'.format_map({'a': '\ud800'})))
try:
    '{missing}'.format_map({})
except KeyError as e:
    print('KeyError', str(e))
print('\ud800'.encode('utf-7'))
print('a\ud800b'.encode('utf-7'))
print('\u20ac'.encode('utf-7'), 'x\u20acy'.encode('utf-7'))
print('\U0001f600'.encode('utf-7'))
print(repr('\ud800'.encode('utf-7').decode('utf-7')))
"#,
    );
}

/// Issue #59: the sre engine now walks `u32` code points, so a lone
/// surrogate in the SUBJECT matches like CPython. RED pre-fix: the entry
/// points raised NotImplementedError ("the sre engine does not support a
/// lone surrogate ... yet").
#[test]
fn i59_sre_surrogate_subject() {
    common::interpreter_gate();
    check(
        "i59-sre-subject",
        r#"
import re
s = 'a\ud800b'
m = re.search('b', s)
print(m.span(), repr(m.group(0)))
print([repr(x) for x in re.findall('.', s)])
print([repr(x) for x in re.split('b', s)])
print(repr(re.sub('b', 'X', s)))
print(repr(re.sub('(.)', r'<\1>', s)))
print(repr(s[m.start():m.end()]))
/// Issue #60 item 1: UnicodeEncodeError/UnicodeDecodeError carry CPython's
/// five constructor fields — `args` IS (encoding, object, start, end,
/// reason) and `.object` is the REAL offending value (the old runtime
/// re-parsed the message text and could only report b''). Covers the three
/// probe shapes (print boundary, str.encode, decode) plus the run cases,
/// utf-16/32, and the filesystem boundary that MUST keep refusing.
#[test]
fn i60_unicode_error_args_shape() {
    common::interpreter_gate();
    check(
        "i60-unicode-error-args",
        r#"
import os

def show(tag, fn):
    try:
        fn()
    except UnicodeError as e:
        print(tag, type(e).__name__)
        print('  args:', repr(e.args))
        print('  fields:', repr(e.encoding), repr(e.object), e.start, e.end, repr(e.reason))
        print('  str:', str(e))
        print('  repr:', repr(e))

def p():
    print('\ud800', flush=True)

show('print-lone', p)
show('encode-ascii', lambda: '\u00e9'.encode('ascii'))
show('decode-utf8', lambda: b'\xff'.decode('utf-8'))
show('encode-pair', lambda: '\ud83d\ude00'.encode('utf-8'))
show('encode-astral-ascii', lambda: '\U0001f600'.encode('ascii'))
show('encode-run-ascii', lambda: 'a\u00e9\u00ea'.encode('ascii'))
show('encode-latin1', lambda: '\u0100'.encode('latin-1'))
show('encode-utf16', lambda: '\ud800x'.encode('utf-16-le'))
show('decode-utf16-trunc', lambda: b'\x00'.decode('utf-16-le'))
show('fs-stat', lambda: os.stat('/tmp/' + '\ud800'))
try:
    bytes('\u00e9', 'ascii')
except UnicodeEncodeError as e:
    print('bytes-ascii:', repr(e.args), '|', str(e))
"#,
    );
}

/// Issue #59: a lone surrogate in the PATTERN (literal, bracket class,
/// surrogate-only class range) compiles and matches like CPython.
#[test]
fn i59_sre_surrogate_pattern() {
    common::interpreter_gate();
    check(
        "i59-sre-pattern",
        r#"
import re
print([repr(x) for x in re.findall('[\ud800]', 'a\ud800b')])
p = re.compile('\ud800')
print(repr(p), repr(p.pattern))
print(repr(p.search('a\ud800b')))
print(repr(re.match('\ud800', '\ud800')))
print([repr(x) for x in re.findall('[\ud800-\udfff]', 'a\ud800\udc00z')])
print(repr(re.sub('[\ud800]', '-', 'a\ud800b')))
print(repr(re.compile('\ud800').findall('x\ud800y\ud800')))
print(repr(re.search('\ud800', 'a\ud800b').span()))
/// Issue #60 item 2: ascii() escapes astral code points as \UXXXXXXXX (not a
/// UTF-16 surrogate pair). Boundary + neighbouring escape cases: U+FFFF,
/// U+10000, a combining mark, quotes, backslash, and lone surrogates (a
/// repr carrying WTF-8 must escape, never panic).
#[test]
fn i60_ascii_astral_escape() {
    common::interpreter_gate();
    check(
        "i60-ascii-astral",
        r#"
cases = ['\U0001f600', '\uffff', '\U00010000', 'e\u0301', '"', "'", '\\',
         '\u00e9', '\x80', '\x00', '\t\n', '\ud800', 'ab\U0001f600cd']
for c in cases:
    print(ascii(c))
print(ascii(['\U0001f600', '\ud800']))
print(ascii({'\ud800': 1}))
print(ascii('\ud83d\ude00'))
"#,
    );
}

/// Issue #59: a capture group around a surrogate — .group(1), .span(1),
/// split's group field, findall's group projection and a \1 template.
#[test]
fn i59_sre_capture_group_around_surrogate() {
    common::interpreter_gate();
    check(
        "i59-sre-capture",
        r#"
import re
s = 'a\ud800b'
m = re.search('(.\ud800)b', s)
print(m.span(1), repr(m.group(1)), repr(m.group(0)))
m2 = re.match(r'(a*\ud800)', 'a\ud800')
print(repr(m2.group(1)), m2.span(1))
print([repr(x) for x in re.split('(\ud800)', s)])
print([repr(x) for x in re.findall('(.)', s)])
print(repr(re.sub('(\ud800)', r'[\1]', s)))
print(repr(m.groups()))
"#,
    );
}

/// Issue #59 control row: the same five shapes over ORDINARY text must be
/// byte-identical to the pre-conversion engine (nothing changed for
/// surrogate-free subjects/patterns).
#[test]
fn i59_sre_nonsurrogate_control() {
    common::interpreter_gate();
    check(
        "i59-sre-control",
        r#"
import re
t = 'abc def'
print(re.search('b', t).span(), repr(re.search('b', t).group(0)))
print(re.findall('.', t))
print(re.split(' ', t))
print(repr(re.sub('b', 'X', t)))
print(re.findall('(.)', t))
print(repr(re.sub('(.)', r'<\1>', t)))
print(re.findall('[abc]', t))
print(repr(re.compile('[abc]').pattern))
/// Issue #60 item 3: pure-text consumers (textwrap.*, time.strftime) take a
/// lone surrogate as TEXT — no filesystem-encoding refusal. The fs boundary
/// itself keeps raising (pinned in the item-1 probe via os.stat).
#[test]
fn i60_text_consumers_accept_surrogates() {
    common::interpreter_gate();
    check(
        "i60-text-consumers",
        r#"
import textwrap, time

t = '\ud800abc def'
print(repr(textwrap.fill(t, width=10)))
print(repr(textwrap.wrap(t, width=10)))
print(repr(textwrap.shorten('\ud800abc def ghi', width=12)))
print(repr(textwrap.indent('a\ud800\nb', '  ')))
print(repr(textwrap.dedent('  a\ud800\n  b')))
print(repr(textwrap.TextWrapper(width=8).wrap(t)))
print(repr(time.strftime('\ud800%Y-%m', (2024, 1, 2, 0, 0, 0, 1, 2, 0))))
print(repr(textwrap.fill('plain ascii text', width=8)))
"#,
    );
}
