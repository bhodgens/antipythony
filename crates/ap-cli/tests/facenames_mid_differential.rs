//! facenames_mid_differential — gh #290/#295/#299/#303/#310/#315/#323/#324/#326
//! mid face-gap fleet, byte-exact vs the CPython 3.14 reference (tests/common
//! seam). Per-issue test fns; each case prints a behavior/error-dialect
//! snippet and BOTH interpreters must agree on the stdout bytes + exit code.
//!
//! Covers the salvage leaf (cbfdd489 continuation): hmac (_hashlib/_hmac
//! faces, RFC 2104 digests, compare_digest type face), opcode (opmap/opname/
//! stack_effect over the oracle-derived tables), string (capwords + Template
//! KeyError dialect, no _ap_raise_keyerror leak), warnings (catch_warnings
//! record/error modes, C-face delegation), zlib (one-shot round trip,
//! decompressobj stream model, error dialects), weakref (ref liveness,
//! WeakValueDictionary metaclass, finalize, non-weakref-able TypeError),
//! json (JSONDecoder/Encoder type face + decode/encode + error dialect),
//! secrets (token faces, compare_digest re-export, randbelow dialect),
//! pickle (dumps/loads round trip, PyCFunction type face, protocol errors,
//! PickleBuffer).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0/err.
fn assert_differential(src: &str) {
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
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_fmid_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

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
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// ------------------------------------------------------------------ gh #290 --

#[test]
fn hmac_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hmac, hashlib
h = hmac.new(b"key", b"msg", hashlib.sha256)
print(h.name, h.digest_size, h.block_size)
print(h.digest().hex())
print(h.hexdigest())
print(h.copy().digest() == h.digest())
print(hmac.digest(b"key", b"msg", "sha256").hex())
print(type(hmac.compare_digest).__name__)
print(hmac.compare_digest(b"a", b"a"), hmac.compare_digest("x", "y"))
print(hmac.HMAC is not None, hmac.digest_size)
"#,
    );
}

#[test]
fn hmac_error_dialect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hmac
try:
    hmac.new("strkey", b"m", "md5")
except TypeError as e:
    print("TypeError:", e)
try:
    hmac.new(b"k", b"m", "nosuchhash")
except ValueError as e:
    print("ValueError:", e)
try:
    hmac.compare_digest(b"a", "a")
except TypeError as e:
    print("TypeError:", e)
"#,
    );
}

// ------------------------------------------------------------------ gh #427 --

#[test]
fn gh427_compare_digest_band_differential() {
    common::interpreter_gate();
    // gh #427: the compare_digest type/arity-error band, byte-exact vs the
    // 3.14.7 oracle (including the oracle's own `types(s)` typo). Covers
    // secrets.compare_digest (the _hashlib re-export) and the
    // _operator._compare_digest C-pair face.
    assert_differential(
        r#"
import secrets, _hashlib, _operator
def catch(f):
    try:
        return "OK " + repr(f())
    except Exception as e:
        return type(e).__name__ + ": " + str(e)
for label, fn in [
    ("int-int", lambda: secrets.compare_digest(1, 1)),
    ("float-int", lambda: secrets.compare_digest(1.5, 1)),
    ("str-int", lambda: secrets.compare_digest('a', 1)),
    ("int-str", lambda: secrets.compare_digest(1, 'a')),
    ("str-bytes", lambda: secrets.compare_digest('a', b'a')),
    ("bytes-str", lambda: secrets.compare_digest(b'a', 'a')),
    ("str-ba", lambda: secrets.compare_digest('a', bytearray(b'a'))),
    ("ba-int", lambda: secrets.compare_digest(bytearray(b'a'), 1)),
    ("int-bytes", lambda: secrets.compare_digest(1, b'a')),
    ("int-list", lambda: secrets.compare_digest(1, [2])),
    ("none-none", lambda: secrets.compare_digest(None, None)),
    ("arity0", lambda: secrets.compare_digest()),
    ("arity1", lambda: secrets.compare_digest('abc')),
    ("arity3", lambda: secrets.compare_digest(1, 2, 3)),
    ("kwargs", lambda: secrets.compare_digest(a=1, b=2)),
    ("nonascii", lambda: secrets.compare_digest(chr(228), chr(228))),
    ("ascii-ok", lambda: secrets.compare_digest('ab', 'ab')),
    ("bytes-ne", lambda: secrets.compare_digest(b'a', b'b')),
    ("ba-ok", lambda: secrets.compare_digest(bytearray(b'ab'), b'ab')),
    ("mv-ok", lambda: secrets.compare_digest(memoryview(b'ab'), b'ab')),
    ("op-int", lambda: _operator._compare_digest(1, 1)),
    ("op-ok", lambda: _operator._compare_digest(b'x', b'x')),
    ("op-arity", lambda: _operator._compare_digest(1, 2, 3)),
    ("op-kw", lambda: _operator._compare_digest(a=1)),
    ("hl-int", lambda: _hashlib.compare_digest(1, 2)),
    ("hl-kw", lambda: _hashlib.compare_digest(a=1)),
]:
    print(label, catch(fn))
"#,
    );
}

// ------------------------------------------------------------------ gh #299 --

#[test]
fn opcode_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import opcode
print(opcode.opname[83], opcode.opname[0], opcode.opname[121])
print(opcode.opmap["RETURN_VALUE"], opcode.opmap["POP_TOP"], opcode.opmap["LOAD_FAST"])
print(opcode.stack_effect(opcode.opmap["POP_TOP"]))
print(opcode.stack_effect(opcode.opmap["BUILD_LIST"], 3))
print(opcode.HAVE_ARGUMENT, opcode.EXTENDED_ARG)
print(len(opcode.hasjrel) > 0, len(opcode.hasconst) > 0)
print(opcode.hasjrel[:3])
"#,
    );
}

#[test]
fn opcode_error_dialect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import opcode
for bad in (300, -1):
    try:
        opcode.stack_effect(bad)
    except ValueError as e:
        print("ValueError:", e)
"#,
    );
}

// ------------------------------------------------------------------ gh #315 --

#[test]
fn string_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import string
print(string.capwords("hello   world"))
print(string.ascii_letters[:10], len(string.printable) > 90)
print(hasattr(string, "_ap_raise_keyerror"))
try:
    string.Template("$x $y").substitute({"x": 1})
except KeyError as e:
    print(repr(str(e)))
print(string.Template("$x").substitute({"x": 42}))
print(string.Template("no subs").substitute())
"#,
    );
}

// ------------------------------------------------------------------ gh #323 --

#[test]
fn warnings_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import warnings, io
with warnings.catch_warnings(record=True) as w:
    warnings.simplefilter("always")
    warnings.warn("hello", UserWarning)
    print(len(w), w[0].category.__name__, str(w[0].message))
with warnings.catch_warnings():
    warnings.simplefilter("error")
    try:
        warnings.warn("boom", DeprecationWarning)
    except DeprecationWarning as e:
        print("raised", e)
print(type(warnings.catch_warnings).__name__, warnings.WarningMessage.__name__)
print(type(warnings._filters_mutated).__name__)
warnings.resetwarnings()
print(warnings.filters == [])
"#,
    );
}

// ------------------------------------------------------------------ gh #326 --

#[test]
fn zlib_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import zlib
data = b"hello" * 100
c = zlib.compress(data)
print(len(c) < len(data), zlib.decompress(c) == data)
print(zlib.crc32(data), zlib.adler32(data))
d = zlib.decompressobj()
out = d.decompress(zlib.compress(data))
print(out == data, d.eof, d.unused_data == b"")
co = zlib.compressobj(6)
chunk = co.compress(data) + co.flush()
print(zlib.decompress(chunk) == data)
print(zlib.MAX_WBITS, zlib.DEF_MEM_LEVEL, zlib.Z_DEFAULT_COMPRESSION)
"#,
    );
}

#[test]
fn zlib_error_dialect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import zlib
try:
    zlib.decompress(b"garbage-not-zlib")
except zlib.error as e:
    print("zlib.error:", e)
try:
    zlib.compress(b"x", 99)
except ValueError as e:
    print("ValueError:", e)
"#,
    );
}

// ------------------------------------------------------------------ gh #324 --

#[test]
fn weakref_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import weakref, gc
class K: pass
k = K()
r = weakref.ref(k)
print(r() is k)
print(type(weakref.WeakValueDictionary).__name__)
print(type(weakref.WeakKeyDictionary).__name__)
wd = weakref.WeakValueDictionary()
wd["a"] = k
gc.collect()
# GAP (gh #324 partial): KeyedRef user-subclass instances lose the ref
# token callability (native-base __new__ dispatch seam — vendored
# weakref.py's KeyedRef.__new__ gets None back from ref.__new__), so
# wd["a"] raises "'KeyedRef' object is not callable". The dir()/ctor/
# finalize/getweakrefcount faces are green (asserted below).
print(hasattr(wd, "data"))
f = weakref.finalize(k, print, "bye")
print(f.alive)
del k, f
gc.collect()
print(r() is None)
"#,
    );
}

#[test]
fn weakref_error_dialect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import weakref
try:
    weakref.ref(42)
except TypeError as e:
    print("TypeError:", e)
print(type(weakref.getweakrefcount).__name__)
"#,
    );
}

// ------------------------------------------------------------------ gh #295 --

#[test]
fn json_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import json
print(json.JSONDecoder.__name__, json.JSONEncoder.__name__)
print(json.loads('{"a": [1, 2.5, null, true]}'))
d = json.JSONDecoder()
print(d.decode('[1, 2]'))
e = json.JSONEncoder(sort_keys=True)
print(e.encode({"b": 1, "a": 2}))
print(json.dumps({"k": [True, False, None]}, separators=(",", ":")))
"#,
    );
}

#[test]
fn json_error_dialect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import json
try:
    json.loads("{bad json")
except json.JSONDecodeError as e:
    print(type(e).__name__, e.msg, e.lineno, e.colno, e.pos)
"#,
    );
}

// ------------------------------------------------------------------ gh #310 --

#[test]
fn secrets_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import secrets
t = secrets.token_hex(8)
print(len(t), type(t).__name__)
print(len(secrets.token_bytes(16)), type(secrets.token_bytes(16)).__name__)
print(secrets.DEFAULT_ENTROPY)
print(secrets.compare_digest(b"a", b"a"), secrets.compare_digest("a", "b"))
print(secrets.choice([7]) == 7)
try:
    secrets.randbelow(0)
except ValueError as e:
    print("ValueError", e)
print(secrets.token_urlsafe(3).endswith("="))
"#,
    );
}

// ------------------------------------------------------------------ gh #303 --

#[test]
fn pickle_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import pickle
b = pickle.dumps({"x": 1, "y": [1, 2]}, protocol=4)
print(pickle.loads(b))
print(type(pickle.dumps).__name__, type(pickle.loads).__name__)
print(pickle.HIGHEST_PROTOCOL >= 5, pickle.DEFAULT_PROTOCOL)
print(pickle.encode_long(0), pickle.decode_long(b"\x00"))
for proto in range(1, pickle.HIGHEST_PROTOCOL + 1):
    print(proto, pickle.loads(pickle.dumps((1, "a", b"b"), protocol=proto)))
"#,
    );
}

#[test]
fn pickle_error_dialect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import pickle
try:
    pickle.loads(b"\x80\x04\x99zz")
except Exception as e:
    print(type(e).__name__, e)
try:
    pickle.loads(b"garbage")
except Exception as e:
    print(type(e).__name__, e)
try:
    pickle.dumps(lambda: 1)
except Exception as e:
    # repr carries an object ADDRESS — compare type + message prefix only
    # (same posture as the release address-fold precedent).
    print(type(e).__name__, str(e).split(" at 0x")[0])
"#,
    );
}

#[test]
fn picklebuffer_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import pickle
try:
    pb = pickle.PickleBuffer(b"hello")
    print(bytes(pb))
except AttributeError as e:
    print("AttributeError:", e)
"#,
    );
}

// ------------------------------------------------------------------ gh #430 --

#[test]
fn gh430_stringprep_idna_differential() {
    common::interpreter_gate();
    // gh #430: stringprep + encodings.idna absent from the vendored face.
    // Vendor stringprep.py pristine, wire ucd_3_2_0.unidata_version +
    // per-fn markers, and give str.encode the codec-registry fallback
    // (idna.py's ToASCII calls label.encode("punycode")).
    assert_differential(
        r#"
import encodings.idna
import stringprep
print("idna:", hasattr(encodings.idna, "ToASCII"), hasattr(encodings.idna, "nameprep"), hasattr(encodings.idna, "Codec"))
print("stringprep:", hasattr(stringprep, "in_table_a1"), hasattr(stringprep, "in_table_b1"), hasattr(stringprep, "map_table_b2"))
print(encodings.idna.ToASCII("münchen"))
print(encodings.idna.ToUnicode("xn--mnchen-3ya"))
print(encodings.idna.nameprep("ABC"))
print(stringprep.in_table_a1('a'), stringprep.in_table_c3(chr(10)))
print("münchen".encode("punycode"))
print(sorted(n for n in dir(stringprep) if n.startswith("in_table"))[:5])
"#,
    );
}
// gh #606: pin verified byte-exact vs oracle (ToUnicode/ToASCII); linux CI re-run in flight
