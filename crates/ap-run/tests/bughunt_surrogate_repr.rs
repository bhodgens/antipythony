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

/// `ap-run-probe`, resolved by the ONE shared helper resolver (gh #71).
///
/// The old per-suite copy joined a RELATIVE `CARGO_TARGET_DIR` against the
/// CHILD's working directory, so this suite reported 24/24 failures in 0.12 s
/// with `spawn fenced cmd: No such file or directory` — a setup break that
/// read as a product regression.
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
# gh #408 follow-up: the OS codec is utf-8/SURROGATEESCAPE — the DC80..DCFF
# band encodes to bytes 0x80..0xFF and back (roundtrip), never '?'-mangled;
# fsdecode of raw band bytes re-mints the escape surrogates.
print(repr(os.fsencode('a\udc80b')))
print(repr(os.fsdecode(b'a\x80b')))
print(repr(os.fsdecode(os.fsencode('a\udc80b'))))
print(repr(os.fsdecode('a\udc80b')))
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

/// Issue #70 (remainder of #60): the native multibyte CJK raise sites must
/// carry the REAL offending input in `.object` — CPython reports the whole
/// bytes object (decode) or str (encode), never `b''`. `.args` is CPython's
/// five-field tuple and `.start`/`.end`/`.reason` must match it, including
/// big5's "incomplete multibyte sequence" for a truncated lead byte (ours
/// used to say "illegal") and gb18030's multi-byte incomplete span.
///
/// The source pins the expected tuples itself, so the literals are asserted
/// (not just diffed against the live reference).
#[test]
fn i70_cjk_codec_error_object_bytes() {
    common::interpreter_gate();
    check(
        "i70-cjk-error-object",
        r#"
def dec(tag, b, codec, want):
    try:
        b.decode(codec)
        print(tag, 'NO-ERROR')
        return
    except UnicodeDecodeError as exc:
        e = exc
    got = (e.encoding, e.object, e.start, e.end, e.reason)
    print(tag, 'args-match' if e.args == got else ('ARGS-DIVERGE', e.args))
    print('  tuple:', ascii(got))
    print('  object:', ascii(e.object))
    print('  str:', ascii(str(e)))
    print('  repr:', ascii(repr(e)))
    print('  cpython-exact:', got == want)


def enc(tag, s, codec, want):
    try:
        s.encode(codec)
        print(tag, 'NO-ERROR')
        return
    except UnicodeEncodeError as exc:
        e = exc
    got = (e.encoding, e.object, e.start, e.end, e.reason)
    print(tag, 'args-match' if e.args == got else ('ARGS-DIVERGE', e.args))
    print('  tuple:', ascii(got))
    print('  object:', ascii(e.object))
    print('  str:', ascii(str(e)))
    print('  cpython-exact:', got == want)


# --- decode: truncated / illegal CJK leads and trails -----------------------
dec('gbk-trunc-lead', b'\x81', 'gbk',
    ('gbk', b'\x81', 0, 1, 'incomplete multibyte sequence'))
dec('gbk-illegal-trail', b'\x81\x20', 'gbk',
    ('gbk', b'\x81\x20', 0, 1, 'illegal multibyte sequence'))
dec('big5-trunc-lead', b'\xff', 'big5',
    ('big5', b'\xff', 0, 1, 'incomplete multibyte sequence'))
dec('big5-illegal-pair', b'\xa4\x20', 'big5',
    ('big5', b'\xa4\x20', 0, 1, 'illegal multibyte sequence'))
dec('sjis-trunc', b'\x81', 'shift_jis',
    ('shift_jis', b'\x81', 0, 1, 'incomplete multibyte sequence'))
dec('eucjp-trunc', b'\xa4', 'euc_jp',
    ('euc_jp', b'\xa4', 0, 1, 'incomplete multibyte sequence'))
dec('euckr-illegal', b'\xa1\x20', 'euc_kr',
    ('euc_kr', b'\xa1\x20', 0, 1, 'illegal multibyte sequence'))
dec('gb18030-trunc4', b'\x81\x30\x81', 'gb18030',
    ('gb18030', b'\x81\x30\x81', 0, 3, 'incomplete multibyte sequence'))
# gb18030 lead + non-digit tail with enough bytes is ILLEGAL at one byte
# (matches the gbk pin above; the pre-fix gb18030 span was over-classified).
dec('gb18030-illegal-trail', b'\x81\x20', 'gb18030',
    ('gb18030', b'\x81\x20', 0, 1, 'illegal multibyte sequence'))
# A byte >= 0x80 followed by a DIGIT commits gb18030 to 4-byte mode BEFORE
# the lead is validated, so the invalid leads 0x80/0xFF report INCOMPLETE
# spanning the input (not illegal at one byte).
dec('gb18030-80-digit-trunc', b'\x80\x30', 'gb18030',
    ('gb18030', b'\x80\x30', 0, 2, 'incomplete multibyte sequence'))
dec('gb18030-ff-digit-trunc', b'\xff\x30', 'gb18030',
    ('gb18030', b'\xff\x30', 0, 2, 'incomplete multibyte sequence'))
dec('gbk-mid-trunc', b'a\x81', 'gbk',
    ('gbk', b'a\x81', 1, 2, 'incomplete multibyte sequence'))
dec('sjis-nonlead', b'\x80', 'shift_jis',
    ('shift_jis', b'\x80', 0, 1, 'illegal multibyte sequence'))
dec('utf8-control', b'abc\xff', 'utf-8',
    ('utf-8', b'abc\xff', 3, 4, 'invalid start byte'))
dec('hz-lone-tilde', b'~', 'hz',
    ('hz', b'~', 0, 1, 'incomplete multibyte sequence'))
dec('hz-high-byte', b'a\x80b', 'hz',
    ('hz', b'a\x80b', 1, 2, 'illegal multibyte sequence'))
dec('iso2022jp-trunc-esc', b'\x1b(', 'iso2022_jp',
    ('iso2022_jp', b'\x1b(', 0, 2, 'incomplete multibyte sequence'))
dec('iso2022jp-bad-esc', b'\x1b(A', 'iso2022_jp',
    ('iso2022_jp', b'\x1b(A', 0, 3, 'illegal multibyte sequence'))

# --- EUC-family incomplete/illegal x errors= matrix (backslashrestore fix) ---
# Pre-fix: backslashreplace fell into DecHandler::Other and RAISED like
# strict on every mbc decode error path; replace/ignore resumed 1 byte into
# incomplete spans instead of CPython's whole-span esize (probed byte-exact
# vs CPython 3.14.7; see mbc.rs dec_apply_handler for the algorithm).
#
# dece() decodes with an explicit errors= and pins the RESULT object (str
# for handler successes, the five-field tuple for strict) — the ascii()
# line is what the live-reference diff byte-compares.
def dece(tag, b, codec, errors, want):
    try:
        got = b.decode(codec, errors)
        mode = 'str'
    except UnicodeDecodeError as e:
        got = (e.encoding, e.object, e.start, e.end, e.reason)
        mode = 'ude'
    except Exception as exc:
        got = str(exc)
        mode = 'exc'
    print(tag, mode, 'cpython-exact:', got == want)
    print('  got:', ascii(got))


# 1. gbk: valid 4-byte prefix + truncated tail at (4,5)
dece('gbk-tail-strict', b'\xd6\xd0\xb9\xfa\xff', 'gbk', 'strict',
     ('gbk', b'\xd6\xd0\xb9\xfa\xff', 4, 5, 'incomplete multibyte sequence'))
dece('gbk-tail-replace', b'\xd6\xd0\xb9\xfa\xff', 'gbk', 'replace',
     '\u4e2d\u56fd\ufffd')
dece('gbk-tail-ignore', b'\xd6\xd0\xb9\xfa\xff', 'gbk', 'ignore',
     '\u4e2d\u56fd')
dece('gbk-tail-bsr', b'\xd6\xd0\xb9\xfa\xff', 'gbk', 'backslashreplace',
     '\u4e2d\u56fd\\xff')
# 2. euc_jp: 0x8F 3-byte lead fails at (0,1) illegal
dece('eucjp-8f-strict', b'\x8f\xa1\x40', 'euc_jp', 'strict',
     ('euc_jp', b'\x8f\xa1\x40', 0, 1, 'illegal multibyte sequence'))
dece('eucjp-8f-replace', b'\x8f\xa1\x40', 'euc_jp', 'replace',
     '\ufffd\ufffd@')
dece('eucjp-8f-ignore', b'\x8f\xa1\x40', 'euc_jp', 'ignore', '@')
dece('eucjp-8f-bsr', b'\x8f\xa1\x40', 'euc_jp', 'backslashreplace',
     '\\x8f\\xa1@')
# 3. euc_kr: pair lead valid, truncated trail at (2,3)
dece('euckr-tail-strict', b'\xa1\xa1\xfe', 'euc_kr', 'strict',
     ('euc_kr', b'\xa1\xa1\xfe', 2, 3, 'incomplete multibyte sequence'))
dece('euckr-tail-replace', b'\xa1\xa1\xfe', 'euc_kr', 'replace',
     '\u3000\ufffd')
dece('euckr-tail-ignore', b'\xa1\xa1\xfe', 'euc_kr', 'ignore', '\u3000')
dece('euckr-tail-bsr', b'\xa1\xa1\xfe', 'euc_kr', 'backslashreplace',
     '\u3000\\xfe')
# 4. euc_jis_2004: pair lead valid, truncated 0x8F tail at (2,3)
dece('euc2004-tail-strict', b'\xa1\xa1\x8f', 'euc_jis_2004', 'strict',
     ('euc_jis_2004', b'\xa1\xa1\x8f', 2, 3, 'incomplete multibyte sequence'))
dece('euc2004-tail-replace', b'\xa1\xa1\x8f', 'euc_jis_2004', 'replace',
     '\u3000\ufffd')
dece('euc2004-tail-ignore', b'\xa1\xa1\x8f', 'euc_jis_2004', 'ignore',
     '\u3000')
dece('euc2004-tail-bsr', b'\xa1\xa1\x8f', 'euc_jis_2004', 'backslashreplace',
     '\u3000\\x8f')
# Mid-stream variants: handlers must RESUME after the bad span.
dece('eucjp-8f-mid-bsr', b'ab\x8f\xa1\x40cd', 'euc_jp', 'backslashreplace',
     'ab\\x8f\\xa1@cd')
dece('eucjp-8f-mid-replace', b'ab\x8f\xa1\x40cd', 'euc_jp', 'replace',
     'ab\ufffd\ufffd@cd')
dece('euckr-tail-mid-bsr', b'\xa1\xa1\xfe\xa1\xa1', 'euc_kr',
     'backslashreplace', '\u3000\\xfe\u3000')
# Incomplete spans consume ALL remaining bytes (esize = rest, not 1):
dece('eucjp-8f-trunc2-strict', b'\x8f@', 'euc_jp', 'strict',
     ('euc_jp', b'\x8f@', 0, 2, 'incomplete multibyte sequence'))
dece('eucjp-8f-trunc2-replace', b'\x8f@', 'euc_jp', 'replace', '\ufffd')
dece('eucjp-8f-trunc2-ignore', b'\x8f@', 'euc_jp', 'ignore', '')
dece('eucjp-8f-trunc2-bsr', b'\x8f@', 'euc_jp', 'backslashreplace',
     '\\x8f\\x40')
dece('euc2004-trunc-span-replace', b'\xa1\xa1\x8f\xa1', 'euc_jis_2004',
     'replace', '\u3000\ufffd')
dece('euc2004-trunc-span-bsr', b'\xa1\xa1\x8f\xa1', 'euc_jis_2004',
     'backslashreplace', '\u3000\\x8f\\xa1')
# gb18030 4-byte-commit incomplete: replace = ONE fffd for the whole span.
dece('gb18030-span-replace', b'\x81\x30\x81', 'gb18030', 'replace', '\ufffd')
dece('gb18030-span-ignore', b'\x81\x30\x81', 'gb18030', 'ignore', '')
dece('gb18030-span-bsr', b'\x81\x30\x81', 'gb18030', 'backslashreplace',
     '\\x81\\x30\\x81')
# iso2022: truncated ESC (0,2) / rejected ESC form (0,3) / ESC-throughout.
dece('iso-jp-trunc-bsr', b'\x1b(', 'iso2022_jp', 'backslashreplace',
     '\\x1b\\x28')
dece('iso-jp-trunc-replace', b'\x1b(', 'iso2022_jp', 'replace', '\ufffd')
dece('iso-jp-bad-bsr', b'\x1b(A', 'iso2022_jp', 'backslashreplace',
     '\\x1b\\x28\\x41')
dece('iso-jp-bad-replace', b'\x1b(A', 'iso2022_jp', 'replace', '\ufffd')
dece('iso-jp-through-strict', b'\x1b@', 'iso2022_jp', 'strict', '\x1b@')
dece('iso-jp-through-2strict', b'\x1b\x1b(B', 'iso2022_jp', 'strict',
     '\x1b\x1b(B')
dece('iso-jp-pair-trunc-bsr', b'\x1b$B!!\x21', 'iso2022_jp',
     'backslashreplace', '\u3000\\x21')
# hz: illegal ~ escape (esize 1), high byte, GB-pairTooFew / bad pair.
dece('hz-tilde-bsr', b'~a', 'hz', 'backslashreplace', '\\x7ea')
dece('hz-high-bsr', b'a\x80b', 'hz', 'backslashreplace', 'a\\x80b')
dece('hz-lone-tilde-bsr', b'~', 'hz', 'backslashreplace', '\\x7e')
dece('hz-gb-badpair-bsr', b'~{\x21\xa1', 'hz', 'backslashreplace',
     '\\x21\\xa1')
dece('hz-gb-badpair-replace', b'~{\x21\xa1', 'hz', 'replace', '\ufffd\ufffd')
dece('hz-gb-trunc-bsr', b'~{\x21', 'hz', 'backslashreplace', '\\x21')
# valid-payload regression guards (the handler rewrite must not eat good bytes)
dece('gbk-ok-bsr', b'\xd6\xd0\xb9\xfa', 'gbk', 'backslashreplace',
     '\u4e2d\u56fd')
dece('hz-ok-bsr', b'~{VP~}', 'hz', 'backslashreplace', '\u4e2d')
dece('iso-ok-bsr', b'\x1b$B$3$s$K$A$O\x1b(Bworld', 'iso2022_jp',
     'backslashreplace', '\u3053\u3093\u306b\u3061\u306fworld')

# --- encode: `.object` is the whole STRING, span is char-indexed ------------
enc('gbk-enc-unmapped', '\u0628', 'gbk',
    ('gbk', '\u0628', 0, 1, 'illegal multibyte sequence'))
enc('gbk-enc-mid', 'a\u0628b', 'gbk',
    ('gbk', 'a\u0628b', 1, 2, 'illegal multibyte sequence'))
enc('gbk-enc-surrogate', '\ud800', 'gbk',
    ('gbk', '\ud800', 0, 1, 'illegal multibyte sequence'))
enc('iso2022jp-enc-unmapped', '\u00e9', 'iso2022_jp',
    ('iso2022_jp', '\u00e9', 0, 1, 'illegal multibyte sequence'))
enc('hz-enc-unmapped', '\u0628', 'hz',
    ('hz', '\u0628', 0, 1, 'illegal multibyte sequence'))
"#,
    );
}

/// gh #86: the three codec residuals the #70 leaf left open, plus the
/// handler/span neighbours they expose.
///
/// Every `want` below is CPython 3.14.7 truth (probed with
/// `/opt/homebrew/bin/python3.14`), and the `check` harness runs this same
/// source under the reference interpreter, so a wrong `want` fails on the
/// reference side too.
#[test]
fn i86_codec_residuals() {
    common::interpreter_gate();
    check(
        "i86-codec-residuals",
        r#"
def dec(tag, b, codec, want):
    try:
        r = b.decode(codec)
        print(tag, 'NO-ERROR', ascii(r))
    except UnicodeDecodeError as e:
        got = (e.encoding, e.object, e.start, e.end, e.reason)
        print(tag, 'exact' if got == want else ('DIVERGE', ascii(got), ascii(want)))
        print('  str', ascii(str(e)))
        print('  args', 'match' if e.args == got else ('ARGS-DIVERGE', ascii(e.args)))

def ok(tag, b, codec, want):
    got = b.decode(codec)
    print(tag, 'text-exact' if got == want else ('TEXT-DIVERGE', ascii(got), ascii(want)))

def rep(tag, b, codec, want):
    got = b.decode(codec, 'replace')
    print(tag, 'text-exact' if got == want else ('TEXT-DIVERGE', ascii(got), ascii(want)))
    print('  cps', [hex(ord(c)) for c in got])

def ign(tag, b, codec, want):
    ok(tag, b, codec, want)

def bsr(tag, b, codec, want):
    got = b.decode(codec, 'backslashreplace')
    print(tag, 'text-exact' if got == want else ('TEXT-DIVERGE', ascii(got), ascii(want)))

# --- (1) utf-7: direct high bytes are 'unexpected special character' --------
dec('u7-direct', b'\x80', 'utf-7',
    ('utf7', b'\x80', 0, 1, 'unexpected special character'))
dec('u7-longer', b'Hello, \x80World', 'utf-7',
    ('utf7', b'Hello, \x80World', 7, 8, 'unexpected special character'))
dec('u7-mid', b'ab\x80cd', 'utf-7',
    ('utf7', b'ab\x80cd', 2, 3, 'unexpected special character'))
# high byte terminating a shift: three distinct CPython reasons
dec('u7-shift-empty', b'+\x80', 'utf-7',
    ('utf7', b'+\x80', 0, 2, 'ill-formed sequence'))
dec('u7-shift-partial', b'+A\x80-', 'utf-7',
    ('utf7', b'+A\x80-', 0, 3, 'partial character in shift sequence'))
dec('u7-shift-clean', b'+AFw\x80', 'utf-7',
    ('utf7', b'+AFw\x80', 4, 5, 'unexpected special character'))
# runs left open at EOF
dec('u7-eof-partial', b'+A', 'utf-7',
    ('utf7', b'+A', 0, 2, 'unterminated shift sequence'))
dec('u7-eof-surrogate', b'+2AA', 'utf-7',
    ('utf7', b'+2AA', 0, 4, 'unterminated shift sequence'))
dec('u7-dash-partial', b'+A-', 'utf-7',
    ('utf7', b'+A-', 0, 3, 'partial character in shift sequence'))
rep('u7-replace-direct', b'a\x80b', 'utf-7', 'a\ufffdb')
rep('u7-replace-shift', b'+AFw\x80', 'utf-7', '\\\ufffd')
ign('u7-ignore-direct', b'a\x80b', 'utf-7', 'ab')

# --- (1b) utf-7 valid shapes must stay green --------------------------------
ok('u7-ascii', b'Hello', 'utf-7', 'Hello')
ok('u7-b64', b'Hi Mom -+Jjo--!', 'utf-7', 'Hi Mom -\u263a-!')
ok('u7-backslash', b'+AFw-', 'utf-7', '\\')
ok('u7-lone-high-surrogate', b'+2AA-', 'utf-7', '\ud800')
ok('u7-lone-low-surrogate', b'+3AA', 'utf-7', '\udc00')
ok('u7-japanese', b'+ZeVnLIqe-', 'utf-7', '\u65e5\u672c\u8a9e')
ok('u7-bare-plus', b'+', 'utf-7', '')
ok('u7-plus-minus', b'+-', 'utf-7', '+')
bsr('u7-bsr-direct', b'a\x80b', 'utf-7', 'a\\x80b')
dec('u7-padding', b'+ABC-', 'utf-7',
    ('utf7', b'+ABC-', 0, 5, 'non-zero padding bits in shift sequence'))

# --- (3) hz: one byte consumed per replacement ------------------------------
dec('hz-unmapped', b'~{"!~}', 'hz',
    ('hz', b'~{"!~}', 2, 3, 'illegal multibyte sequence'))
rep('hz-unmapped-replace', b'~{"!~}', 'hz', '\ufffd\u3013\ufffd')
ign('hz-unmapped-ignore', b'~{"!~}', 'hz', '\u3013')
dec('hz-trunc', b'~{abc', 'hz',
    ('hz', b'~{abc', 4, 5, 'incomplete multibyte sequence'))
rep('hz-trunc-replace', b'~{abc', 'hz', '\u5f95\ufffd')
rep('hz-mixed', b'a~{abc~}d', 'hz', 'a\u5f95\u6cfe\ufffd\ufffd')
# '~' is only special in ASCII mode for ~{ ~~ ~\n, and only ~} in GB mode
dec('hz-gb-tilde-tilde', b'~{~~}', 'hz',
    ('hz', b'~{~~}', 2, 3, 'illegal multibyte sequence'))
rep('hz-gb-tilde-tilde-replace', b'~{~~}', 'hz', '\ufffd\ufffd')
dec('hz-ascii-tilde-x', b'~x', 'hz',
    ('hz', b'~x', 0, 1, 'illegal multibyte sequence'))
rep('hz-ascii-tilde-x-replace', b'~x', 'hz', '\ufffdx')
dec('hz-ascii-tilde-brace', b'~}', 'hz',
    ('hz', b'~}', 0, 1, 'illegal multibyte sequence'))
rep('hz-ascii-tilde-brace-replace', b'~}', 'hz', '\ufffd}')
ok('hz-line-continuation', b'~\n', 'hz', '')
rep('hz-nested', b'~{~{~{ab~}~}', 'hz', '\ufffd\ufffd\ufffd\ufffd\u5f95\ufffd}')
ok('hz-valid', b'~{VP4N~}', 'hz', '\u4e2d\u6587')

# --- (2) iso-2022: payload-error span after a designation -------------------
dec('iso-jp-escI', b'\x1b(I ', 'iso2022_jp',
    ('iso2022_jp', b'\x1b(I ', 0, 3, 'illegal multibyte sequence'))
dec('iso-jp-escI-bang', b'\x1b(I!', 'iso2022_jp',
    ('iso2022_jp', b'\x1b(I!', 0, 3, 'illegal multibyte sequence'))
dec('iso-jp-escB-space', b'\x1b$B ', 'iso2022_jp',
    ('iso2022_jp', b'\x1b$B ', 3, 4, 'incomplete multibyte sequence'))
dec('iso-jp-escB-two-spaces', b'\x1b$B  ', 'iso2022_jp',
    ('iso2022_jp', b'\x1b$B  ', 3, 5, 'illegal multibyte sequence'))
dec('iso-jp-escB-high-lead', b'\x1b$B\xa1', 'iso2022_jp',
    ('iso2022_jp', b'\x1b$B\xa1', 3, 4, 'illegal multibyte sequence'))
dec('iso-jp-escB-high-pair', b'\x1b$B\xa1\xa1', 'iso2022_jp',
    ('iso2022_jp', b'\x1b$B\xa1\xa1', 3, 4, 'illegal multibyte sequence'))
rep('iso-jp-high-pair-replace', b'\x1b$B\xa1\xa1', 'iso2022_jp', '\ufffd\ufffd')
dec('iso-jp-escB-high-trail', b'\x1b$B!\xa1', 'iso2022_jp',
    ('iso2022_jp', b'\x1b$B!\xa1', 3, 5, 'illegal multibyte sequence'))
# malformed escape: the handler consumes the whole reported span
rep('iso-jp-bad-esc-replace', b'\x1b(X', 'iso2022_jp', '\ufffd')
ign('iso-jp-bad-esc-ignore', b'\x1b(X', 'iso2022_jp', '')
ok('iso-jp-double-esc', b'\x1b\x1b', 'iso2022_jp', '\x1b\x1b')
# G1-only designations: rejected by jp, accepted (payload stays G0) by jp_2/kr
dec('iso-jp-g1-ksc', b'\x1b$)C ', 'iso2022_jp',
    ('iso2022_jp', b'\x1b$)C ', 0, 4, 'illegal multibyte sequence'))
ok('iso-jp2-g1-ksc', b'\x1b$)C!!', 'iso2022_jp_2', '!!')
ok('iso-kr-g1-ksc', b'\x1b$)Cab', 'iso2022_kr', 'ab')
ok('iso-jp-valid', b'\x1b$B$3$s$K$A$O\x1b(B', 'iso2022_jp', '\u3053\u3093\u306b\u3061\u306f')
ok('iso-jp2-valid', b'\x1b$B$3$s$K$A$O\x1b(B', 'iso2022_jp_2', '\u3053\u3093\u306b\u3061\u306f')
# JIS X 0212 payloads resolve only through the 0x8F rows: a plain JIS 0208 row
# is unmappable over the full width (CPython jisx0212 decoder), not U+3000.
dec('iso-jp2-x0212-plain-row', b'\x1b$(D!!', 'iso2022_jp_2',
    ('iso2022_jp_2', b'\x1b$(D!!', 4, 6, 'illegal multibyte sequence'))
ok('iso-jp2-x0212-valid', b'\x1b$(D\x2b\x31', 'iso2022_jp_2', '\u00e9')

# --- control: utf-8 must not move ------------------------------------------
dec('utf8-control', b'\x80', 'utf-8',
    ('utf-8', b'\x80', 0, 1, 'invalid start byte'))
dec('utf8-trunc-control', b'\xe2\x82', 'utf-8',
    ('utf-8', b'\xe2\x82', 0, 2, 'unexpected end of data'))
"#,
    );
}

/// gh #86 second half: errors='replace'/'ignore' handler WIDTHS for hz and
/// utf-7 (plus the neighbouring iso2022 / plain_decode replace rows).
/// Ground truth from /opt/homebrew/bin/python3.14 (3.14.7): every reported
/// error span of width W yields W consumed bytes and (replace) exactly ONE
/// U+FFFD per span, per CPython's error-handler call shape.
#[test]
fn i86b_replace_handlers() {
    common::interpreter_gate();
    check(
        "i86b-replace-handlers",
        r#"
# --- hz replace/ignore widths ---
print(ascii(b'a~\xc1\xc1b'.decode('hz', errors='replace')))
print(ascii(b'a~\xc1\xc1b'.decode('hz', errors='ignore')))
print(ascii(b'a~'.decode('hz', errors='replace')), ascii(b'a~'.decode('hz', errors='ignore')))
print(ascii(b'a~ab'.decode('hz', errors='replace')), ascii(b'a~ab'.decode('hz', errors='ignore')))
print(ascii(b'~{"!~}'.decode('hz', errors='replace')), ascii(b'~{"!~}'.decode('hz', errors='ignore')))
print(ascii(b'~{\x80!}'.decode('hz', errors='replace')))
print(ascii(b'a~{abc~}d'.decode('hz', errors='replace')))
# --- utf-7 replace/ignore widths ---
print(ascii(b'\x80'.decode('utf-7', errors='replace')), ascii(b'\x80'.decode('utf-7', errors='ignore')))
print(ascii(b'a\x80b'.decode('utf-7', errors='replace')), ascii(b'a\x80b'.decode('utf-7', errors='ignore')))
print(ascii(b'\x80\x81\xfe'.decode('utf-7', errors='replace')), ascii(b'\x80\x81\xfe'.decode('utf-7', errors='ignore')))
print(ascii(b'+2AA\x80'.decode('utf-7', errors='replace')), ascii(b'+2AA\x80'.decode('utf-7', errors='ignore')))
print(ascii(b'hi+2AB-\x80'.decode('utf-7', errors='ignore')))
print(ascii(b'hi+2A'.decode('utf-7', errors='replace')), ascii(b'hi+2A'.decode('utf-7', errors='ignore')))
print(ascii(b'hi+2A'.decode('utf-7', errors='backslashreplace')))
# --- neighbouring replace rows (verify, do not regress) ---
print(ascii(b'a\x1b$B!\xff'.decode('iso2022_jp', errors='replace')), ascii(b'a\x1b$B!\xff'.decode('iso2022_jp', errors='ignore')))
print(ascii(b'\x1b$B\x21\xff'.decode('iso2022_jp', errors='replace')))
print(ascii(b'a\x8130'.decode('gb18030', errors='replace')), ascii(b'a\x8130'.decode('gb18030', errors='ignore')))
print(ascii(b'a\x81'.decode('gbk', errors='replace')))
print(ascii(b'a\x81!b'.decode('gbk', errors='replace')), ascii(b'a\x81!b'.decode('gbk', errors='ignore')))
print(ascii(b'\x1b(X'.decode('iso2022_jp', errors='replace')), ascii(b'\x1b$B\xa1\xa1'.decode('iso2022_jp', errors='replace')))
# --- gh #86: `errors=` is a KEYWORD on bytes.decode / str.encode. The v0
# BoundMethod dispatch dropped kwargs entirely (the decoder arms above are
# handler-aware, but they never saw a non-strict handler), so every
# errors='replace'/'ignore' call below raised strict at base. ---
print(ascii(b'a~\xc1\xc1b'.decode('hz', errors='replace')))
print(ascii(b'\x80'.decode('utf-7', errors='replace')))
print(ascii(b'\x80'.decode('utf-7', errors='ignore')))
print(ascii(b'a\x80b'.decode('utf-7', errors='replace')))
print(ascii(b'\x80'.decode('utf-8', errors='ignore')))
print(ascii(b'\x80'.decode(errors='replace')))
try:
    b''.decode('utf-8', 'strict', errors='x')
except TypeError as e:
    print('U7-ARITY', e)
try:
    b''.decode('utf-8', encoding='x')
except TypeError as e:
    print('U7-DUPKIND', e)
try:
    b''.decode(foo=1)
except TypeError as e:
    print('U7-BADKW', e)
print(ascii('\u4e2d'.encode('hz', errors='ignore')))
print(ascii('a\u4e2db'.encode('ascii', errors='replace')))
# --- second real divergence: the shared plain_decode engine's Replace arm
# consumed ONE byte while CPython's handler resumes at the reported span END
# (gb18030 reports an INCOMPLETE span over the whole truncated sequence).
print(ascii(b'\x81\x30'.decode('gb18030', 'replace')))
print(ascii(b'\x81\x30\x81'.decode('gb18030', 'replace')))
print(ascii(b'\x81\x30'.decode('gb18030', 'ignore')))
print(ascii(b'a\x8130'.decode('gb18030', 'replace')))
print(ascii(b'a\x8130'.decode('gb18030', 'ignore')))
"#,
    );
}

/// gh #186: the codec error-handler residuals the #86 leaf left open on the
/// routes bind_codec_kwargs does not cover — the raw multibyte codec objects
/// (`_codecs_cn.getcodec(...)` etc, the registry CodecInfo.encode/decode
/// targets), the `_codecs` primitives, and the multibyte incremental /
/// stream wrappers. Every `want` below is CPython 3.14.7 truth
/// (/opt/homebrew/bin/python3.14); `check` runs this same source under the
/// reference interpreter, so a wrong `want` fails on the reference side too.
#[test]
fn i186_codec_error_handler_residuals() {
    common::interpreter_gate();
    check(
        "i186-error-handler-residuals",
        r#"
import codecs, io
import _codecs, _codecs_cn, _codecs_jp, _codecs_kr, _codecs_tw, _codecs_iso2022
res = []
def t(label, f):
    try:
        res.append(f"{label}: {f()!r}")
    except Exception as e:
        res.append(f"{label}: {type(e).__name__}: {e}")

gb = _codecs_cn.getcodec('gb18030')
hz = _codecs_cn.getcodec('hz')
sj = _codecs_jp.getcodec('shift_jis')
kr = _codecs_kr.getcodec('euc_kr')
big = _codecs_tw.getcodec('big5')
iso = _codecs_iso2022.getcodec('iso2022_jp')
# (1) errors= type validation on the raw mbc routes
t('raw gb dec errs=1', lambda: gb.decode(b'\x81\x30', 1))
t('raw gb dec errs=None', lambda: gb.decode(b'\x81\x30', None))
t('raw gb dec ok None', lambda: gb.decode(b'\xa1\xa1', None))
t('raw gb dec kw errs=1', lambda: gb.decode(b'\x81\x30', errors=1))
t('raw gb dec kw ok', lambda: gb.decode(b'\xa1\xa1', errors=None))
t('raw hz dec errs=1', lambda: hz.decode(b'\x81\x30', 1))
t('raw sj dec errs=1', lambda: sj.decode(b'\x81\x30', 1))
t('raw kr dec errs=1', lambda: kr.decode(b'\x81\x30', 1))
t('raw big dec errs=1', lambda: big.decode(b'\x81\x30', 1))
t('raw iso dec errs=1', lambda: iso.decode(b'\x81\x30', 1))
t('raw iso dec None', lambda: iso.decode(b'\x81\x30', None))
t('registry gb dec 1', lambda: codecs.lookup('gb18030').decode(b'\x81\x30', 1))
# (2) encode arity on the raw mbc routes
t('raw gb enc errs=1', lambda: gb.encode('x', 1))
t('raw gb enc arity', lambda: gb.encode('x', 'a', 'b'))
t('raw gb dec arity', lambda: gb.decode(b'ab', 's', 't'))
t('raw gb dec missing', lambda: gb.decode())
t('raw gb dec badkw', lambda: gb.decode(b'ab', foo=1))
t('registry gb enc 1', lambda: codecs.lookup('gb18030').encode('x', 1))
t('registry gb enc arity', lambda: codecs.lookup('gb18030').encode('x','a','b'))
# (2b) the bytes.decode / str.encode surface keeps its own exact texts
t('b.decode gb 1', lambda: b'\x81\x30'.decode('gb18030', errors=1))
t('s.encode arity3', lambda: 'x'.encode('utf-8','a','b'))
t('s.encode errs=1', lambda: '\u4e2d'.encode('gbk', errors=1))
# (1b) the _codecs primitives validate the errors slot as str-or-None
t('utf_7_decode errs=1', lambda: _codecs.utf_7_decode(b'ab', 1))
t('utf_7_decode None', lambda: _codecs.utf_7_decode(b'ab', None))
t('utf_7_encode errs=1', lambda: _codecs.utf_7_encode('ab', 1))
t('utf_8_decode errs=1', lambda: _codecs.utf_8_decode(b'ab', 1))
t('utf_8_encode errs=1', lambda: _codecs.utf_8_encode('ab', 1))
t('utf_16_decode errs=1', lambda: _codecs.utf_16_decode(b'ab', 1))
t('utf_16_le_decode errs=1', lambda: _codecs.utf_16_le_decode(b'ab', 1))
t('utf_16_ex_decode errs=1', lambda: _codecs.utf_16_ex_decode(b'ab', 1))
t('utf_32_decode errs=1', lambda: _codecs.utf_32_decode(b'ab', 1))
t('ascii_decode errs=1', lambda: _codecs.ascii_decode(b'ab', 1))
t('ascii_encode errs=1', lambda: _codecs.ascii_encode('ab', 1))
t('latin_1_decode errs=1', lambda: _codecs.latin_1_decode(b'ab', 1))
# (1c) the multibyte incremental / stream wrappers validate at CONSTRUCTION
t('incr gb ctor 1', lambda: codecs.getincrementaldecoder('gb18030')(errors=1))
t('incr gb ctor ok', lambda: codecs.getincrementaldecoder('gb18030')('strict').decode(b'\xa1\xa1'))
t('incr enc ctor 1', lambda: codecs.getincrementalencoder('gb18030')(errors=1))
t('reader ctor 1', lambda: codecs.getreader('gb18030')(io.BytesIO(b''), errors=1))
t('writer ctor 1', lambda: codecs.getwriter('gb18030')(io.BytesIO(), 1))
# (3) backslashreplace across the plain / iso2022 / hz decoders
for c in ['gb18030','hz','iso2022_jp','iso2022_kr','gbk','shift_jis','euc_jp','big5','cp932','gb2312','johab','cp949','euc_kr','big5hkscs','cp950','iso2022_jp_1','iso2022_jp_2','iso2022_jp_3','iso2022_jp_ext','iso2022_jp_2004','euc_jisx0213','euc_jis_2004','shift_jis_2004','shift_jisx0213','utf-7','utf-8','ascii']:
    t(f'bsr {c}', lambda c=c: b'\x81\x30'.decode(c, errors='backslashreplace'))
t('bsr gbk tail', lambda: b'\xa1\x40\xa1'.decode('gbk', errors='backslashreplace'))
t('bsr gb4', lambda: b'\x81\x30\x81\x30'.decode('gb18030', errors='backslashreplace'))
t('bsr hz tilde', lambda: b'~a'.decode('hz', errors='backslashreplace'))
t('bsr u7 direct', lambda: b'a\x80b'.decode('utf-7', errors='backslashreplace'))
# replace/ignore + arity neighbours must not move
t('repl gb', lambda: b'\x81\x30'.decode('gb18030', 'replace'))
t('ign gb', lambda: b'\x81\x30'.decode('gb18030', 'ignore'))
t('repl hz pair', lambda: b'~{"!~}'.decode('hz', 'replace'))
t('kw repl hz', lambda: b'a~\xc1\xc1b'.decode('hz', errors='replace'))
t('kw repl u7', lambda: b'\x80'.decode('utf-7', errors='replace'))
t('u7 arity t', lambda: b''.decode('utf-8', 'strict', errors='x'))
t('u7 dupkind', lambda: b''.decode('utf-8', encoding='x'))
t('u7 badkw', lambda: b''.decode(foo=1))
t('enc kw ignore hz', lambda: '\u4e2d'.encode('hz', errors='ignore'))
print('\n'.join(res))
"#,
    );
}
