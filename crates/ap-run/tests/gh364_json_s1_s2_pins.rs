//! gh #364 W9: json.loads S1/S2 classification pins.
//!
//! S1 fuses an ASCII proof into the string stop-scan and skips the
//! is_ascii + from_utf8 re-walks ONLY when the SWAR high-bit pass proves
//! every span byte < 0x80. The proof must NEVER mis-accept: invalid UTF-8
//! (lone continuation bytes, truncated sequences) and valid non-ASCII
//! (latin1-range UTF-8, CJK, emoji) keep the pre-W9 classification exactly —
//! repr, len, round-trips, and error classes (JSONDecodeError offsets, the
//! bytes-input UnicodeDecodeError arm) all byte-match CPython 3.14.
//!
//! S2 rewrote precount's scalar walk as memchr-jump + SWAR comma runs.
//! Hints are capacity-only (parsing structure is hint-independent), so the
//! behavioral pin here is the same differential: reprs byte-exact for
//! array/object shapes whose hints changed (nested arrays, string bodies
//! containing commas/brackets/quotes/escapes, key-heavy objects).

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
        "gh364_s1_{}_{}.py",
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

/// Escape-free ASCII values (the S1 fast lane) + non-ASCII + mixed docs:
/// reprs and len/round-trips byte-exact.
#[test]
fn gh364_s1_ascii_escape_heavy_docs() {
    common::interpreter_gate();
    assert_differential(
        "ascii-escapes",
        r#"
import json
docs = [
    '{"a": "plain ascii value", "b": ["x", "y", "z"]}',
    '{"esc\u0041": "tab\there\\nnew\\\\slash\\/solid"}',
    '{"u": "café naïve 你好 😀 ü", "mix": "okéy"}',
    '["éèê", "á", 😀, "𐀀lone"]',
    '{"k1": "", "k2": " ", "k3": "  spaced  "}',
    '["' + ','.join('"s%d"' % i for i in range(500)) + '"]',
    '[' + ','.join('{"kk%d": %d}' % (i % 12, i) for i in range(400)) + ']',
]
for i, d in enumerate(docs):
    obj = json.loads(d)
    print(i, repr(obj))
    s = json.dumps(obj)
    print(i, repr(json.loads(s)) == repr(obj))
# escape-produced values ride the Owned (decoder) lane — proof is false
# there; classification stays the old checked path:
print(repr(json.loads('"caf\\u00e9"')))
print(repr(json.loads('"\\ud83d\\ude00"')))
print(repr(json.loads('"\\ud800lone"')))
"#,
    );
}

/// Invalid UTF-8 through the BYTES input arm (whole-doc validation,
/// untouched by S1) and non-ASCII str payloads (from_wtf8 lane): the skip
/// must NEVER mis-accept invalid UTF-8 — error class/text pinned vs cp.
#[test]
fn gh364_s1_invalid_utf8_pins() {
    common::interpreter_gate();
    assert_differential(
        "invalid-utf8",
        r#"
import json
for raw in (b'{"a": "\x80"}', b'{"a": "\xc3"}', b'{"a": "\xff"}',
            b'"\xc2"', b'{"\xc3\x28": 1}', b'[\xe2\x82', b'{"k": "v\xc0\xa0"}'):
    try:
        obj = json.loads(raw)
        print("parsed", repr(obj))
    except UnicodeDecodeError as e:
        print("UDE", type(e).__name__)
    except json.JSONDecodeError as e:
        print("JDE", e.msg, e.pos)
# str input with real non-ASCII: valid UTF-8 high bytes must go through
# from_wtf8 (S1's high-bit probe refuses the skip):
obj = json.loads('{"café": "naïve 你好"}')
print(repr(obj), list(obj)[0], len(list(obj.values())[0]))
print(len("café"), len("naïve 你好"))
"#,
    );
}

/// S2: hint-shape docs — nested arrays/objects, commas & brackets inside
/// string bodies, escaped quotes — parse byte-identically (hints may only
/// affect capacity, never structure or errors).
#[test]
fn gh364_s2_precount_hint_shapes() {
    common::interpreter_gate();
    assert_differential(
        "precount-shapes",
        r#"
import json
docs = [
    '[[1,2,3],[4,5,6],[],[7]]',
    '{"a": [1, 2, [3, 4, {"deep": [5,6,7]}]], "b": [[[]]]}',
    '["a,b", "c]d", "e}f", "g\\"h", "i\\\\j", "[not,structural"]',
    '{' + ','.join('"k%d": [%d,"x,y"]' % (i, i) for i in range(600)) + '}',
    '["' + '\\\\n'.join(['escape%d' % i for i in range(300)]) + '"]',
    '  [ 1 , 2 , { "k" : [ ] } ]  ',
]
for i, d in enumerate(docs):
    print(i, repr(json.loads(d)))
# malformed docs must still raise the same JSONDecodeError (hints never
# feed error paths):
for bad in ['[1,2,', '{"a" 1}', '[|]', '[1,,2]']:
    try:
        json.loads(bad)
        print("parsed", bad)
    except json.JSONDecodeError as e:
        print("JDE", repr(bad), e.msg, e.pos)
"#,
    );
}
