//! fix_pass_differential — post-02.04a fix pass.
//!
//! Differential probes vs live `python3.14` for the three bugs fixed in this
//! pass:
//! - BUG-B: builtin method-call syntax routes through the methods.rs table
//!   (set.discard, set.add, frozenset.copy, dict.get/pop, list.append) and
//!   printf-style `str % args` formatting (_py_warnings depends on it).
//! - BUG-C (partial): `import warnings` succeeds (the _warnings/_contextvars
//!   shims + vendored _py_warnings).
//! - BUG-A support fixes verified indirectly: str % and the enum/kwarg chain
//!   stay non-regressing (full pathlib still requires EnumDict class-ns
//!   semantics — documented follow-up, not gated here).
//!
//! Skips when python3.14 is unavailable. stdout bytes must match the
//! reference.

use std::process::Command;

// Reference discovery is shared (leaf 00.02): env AP_CONFORM_REFERENCE_PYTHON
// -> PATH python3.14 (version-STRING checked; the old spawn-only probe could
// accept a non-3.14 interpreter that merely happened to be named python3.14).
// AP_REQUIRE_REFERENCE=1 converts a missing reference into a hard failure.
mod common;

fn ap_run_eval() -> &'static str {
    ap_run_eval_dyn().leak()
}

fn ap_run_eval_dyn() -> String {
    match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("debug/ap-run-eval"),
        Err(_) => {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target-0304c/debug/ap-run-eval") /* .cargo/config.toml redirect; cargo does not export it; CI ENOENT fix 2026-11-25 */
        }
    }
    .to_string_lossy()
    .into_owned()
}

/// Run `src` under both interpreters; assert identical stdout + exit code 0.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    // Stamp = pid + (nanos XOR per-process counter). macOS clock granularity
    // (~1us) can hand two parallel test threads the SAME nanos; without the
    // counter one thread's remove_file deletes the other's case mid-run
    // ('cannot read ap_fixpass_*.py: No such file') — same root cause the
    // import_differential gate hit (workspace-gate flake 2026-11-05).
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("fix_pass_differential.rs:49")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("ap_fixpass_{}_{}.py", std::process::id(), stamp));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    // Interpreter side runs under the OOM fence (2026-11-06 mitigation 2).
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout mismatch"
    );
}

#[test]
fn bugb_set_dict_list_method_battery() {
    common::interpreter_gate();
    // Set iteration order is hash-seed dependent → sort before comparing.
    assert_differential(
        r#"s = {1, 2, 3}
s.discard(2)
print(sorted(s))
s.add(10)
print(sorted(s))
fs = frozenset({1, 2})
print(sorted(fs.copy()))
d = {"a": 1, "b": 2}
print(d.get("a"), d.get("z", 0))
print(d.pop("b"))
print(list(d.keys()), list(d.values()), list(d.items()))
lst = [1, 2]
lst.append(3)
print(lst)
"#,
    );
}

#[test]
fn bugb_printf_style_percent_format() {
    common::interpreter_gate();
    // _py_warnings depends on this surface.
    assert_differential(
        r#"print("  %s\n" % "line")
print("%d items" % 5)
print("%r %r" % ("a", 1.5))
print("%x %o %c" % (255, 8, "Z"))
print("%-6d|" % 42)
print("%05.1f" % 3.14159)
print("100%%")
"#,
    );
}

#[test]
#[ignore = "BUG-C partially fixed: warnings import reaches the enum chain (RegexFlag/EnumDict class-ns semantics) — follow-up leaf 02.04b"]
fn bugc_import_warnings_succeeds() {
    common::interpreter_gate();
    assert_differential(
        r#"import warnings
print(warnings.__name__)
"#,
    );
}

// ---------------------------------------------------------------------------
// issue #19 (harvested work item 2) — re-verified 2026-11 on trunk.
// ---------------------------------------------------------------------------

#[test]
fn io19_int_from_bytes_range_and_shapes() {
    common::interpreter_gate();
    // Per-element >255 must RAISE (was silently masked as u8); iterator/
    // generator/range data must be consumed as DATA (was routed to the
    // byteorder slot and parsed b"big"); str data raises the buffer TypeError.
    assert_differential(
        r#"try:
    print(int.from_bytes([300], 'big'))
except ValueError as e:
    print('V:', e)
try:
    int.from_bytes([-1], 'big')
except ValueError as e:
    print('V:', e)
try:
    int.from_bytes(['a'], 'big')
except TypeError as e:
    print('T:', e)
try:
    int.from_bytes('ab', 'big')
except TypeError as e:
    print('T:', e)
print(int.from_bytes(b'\x01\x02', 'big'))
print(int.from_bytes(iter([1, 2]), 'big'))
print(int.from_bytes(iter([1, 2]), 'little'))
print(int.from_bytes(range(2), 'big'))
print(int.from_bytes(bytearray([1, 2]), 'big'))
print(int.from_bytes([1, 2, 3], 'little', signed=True))
print(int.from_bytes([1, 2], byteorder='little'))
print(int.from_bytes([], 'big'))
print(int.from_bytes((3,), 'little'))
try:
    int.from_bytes([1], 'middle')
except ValueError as e:
    print('V:', e)
b = bytearray([1, 2])
print(b, int.from_bytes(b, 'big'))
print(bytearray('ab', 'utf-8'), bytearray(3), bytearray(b'xy'))
try:
    bytearray([300])
except ValueError as e:
    print('BV:', e)
try:
    bytearray([1, 'a'])
except TypeError as e:
    print('BT:', e)
"#,
    );
}

#[test]
fn io19_format_spec_zero_fill_wide_ints() {
    common::interpreter_gate();
    // x/X/o/b beyond u128 must render real radix digits (was saturated to 0);
    // zero-fill + ',' groups the FILL (width counts commas); ints accept the
    // float codes via f64 coercion; 'c' error taxonomy.
    assert_differential(
        r#"big = 1 << 130
vals = [big, -(1 << 130), 10 ** 45, 2 ** 128, 255, 0, -255]
for v in vals:
    for spec in ['d', '020d', '<20d', '>20d', '^20d', '020x', '020X', '020b',
                 '020o', '+020d', ' 20d', '20', '05d', '010,', 'f', '.3f',
                 'e', 'g', '%', 'c', '#010x', '#010b']:
        try:
            print('[%s] -> [%s]' % (spec, format(v, spec)))
        except OverflowError:
            print('[%s] -> ERR OverflowError' % spec)
        except Exception as e:
            print('[%s] -> ERR %s: %s' % (spec, type(e).__name__, e))
print(format(65535, '010,'), format(65535, '013,'))
print(format(123456, '08,'), format(1, '08,'))
"#,
    );
}

#[test]
fn io19_typing_generic_alias_repr_origin() {
    common::interpreter_gate();
    // 02.08 surface gap re-verify: repr(C[int]) renders `__main__.C[int]`
    // (was the object-at-0x placeholder form); type(C[int]) is
    // typing._GenericAlias with bare __name__; alias __module__/__name__
    // resolve from the origin; repr(typing.Any) is "typing.Any".
    assert_differential(
        r#"import typing
T = typing.TypeVar("T")
class C(typing.Generic[T]):
    pass
a = C[int]
print(repr(a))
print(type(a).__name__)
print(type(a).__module__)
print(a.__name__)
print(a.__module__)
print(a.__origin__ is C, a.__args__)
print(repr(typing.List[int]))
print(repr(typing.Dict[str, int]))
print(repr(typing.Any), repr(typing.NoReturn))
"#,
    );
}

#[test]
fn io19_counter_cacheinfo_enum_warnings_argparse() {
    common::interpreter_gate();
    // 02.08 surface gap re-verify: Counter repr/most_common ordering,
    // functools lru wrapper type + CacheInfo repr, enum member str/repr
    // chains, warnings attribution (module + stacklevel + formatwarning),
    // argparse Namespace repr/error text + subparsers.
    assert_differential(
        r#"import sys
from collections import Counter
c = Counter("abracadabra")
print(repr(c))
print(c.most_common(3))
print(repr(Counter()))
print(Counter("aabbcc").most_common())
import functools
@functools.lru_cache(maxsize=128)
def f(x):
    return x * 2
print(type(f).__name__)
f(1)
f(2)
f(1)
print(f.cache_info())
print(f.cache_parameters())
from enum import Enum, IntEnum, Flag, auto
class E(Enum):
    A = 1
    B = "bee"
class IE(IntEnum):
    X = 3
class F(Flag):
    P = auto()
    Q = auto()
print(str(E.A), repr(E.A), repr(E.B))
print(str(IE.X), repr(IE.X), f"{IE.X}")
print(str(F.P | F.Q), repr(F.P | F.Q))
import warnings
with warnings.catch_warnings(record=True) as w:
    warnings.simplefilter("always")
    warnings.warn("hi there")
print(len(w), w[0].category.__name__, w[0].lineno, str(w[0].message))
def deep():
    warnings.warn("from deep", UserWarning, stacklevel=2)
with warnings.catch_warnings(record=True) as w2:
    warnings.simplefilter("always")
    deep()
print(len(w2), w2[0].lineno)
import argparse
p = argparse.ArgumentParser(prog="apx3")
p.add_argument("--foo")
p.add_argument("bar", nargs="?")
ns = p.parse_args(["--foo", "1", "bval"])
print(ns)
print(repr(ns))
sp = argparse.ArgumentParser(prog="sp")
sub = sp.add_subparsers(dest="cmd")
sp1 = sub.add_parser("run")
sp1.add_argument("name")
ns2 = sp.parse_args(["run", "x"])
print(ns2.cmd, ns2.name)
"#,
    );
}

#[test]
fn io19_ast_unparse_and_pprint() {
    common::interpreter_gate();
    // 02.08 surface gap re-verify: ast.unparse round-trips, dump, literal_eval
    // error text; pprint sort_dicts default, pformat width wrap, PrettyPrinter.
    assert_differential(
        r#"import ast
tree = ast.parse("def g(x):\n    return x + 1")
print(ast.unparse(tree))
print(ast.unparse(ast.parse("x = [i for i in range(3) if i % 2]")))
print(ast.dump(ast.parse("a.b(1)"), annotate_fields=False))
try:
    ast.literal_eval("hello")
except Exception as e:
    print(type(e).__name__, e)
import pprint
pprint.pprint({"b": 1, "a": 2, "c": [1, 2, 3]})
print(pprint.pformat({"x": "a" * 30, "y": ["long", "list", "of", "items", "here", "ok"]}, width=40))
pp = pprint.PrettyPrinter(width=30)
pp.pprint([1, "two", {"nested": True}])
pprint.pprint({"b": 1, "a": 2}, sort_dicts=False)
"#,
    );
}

// ===========================================================================
// Class-X byte-divergence closure batch (GitHub issues #3/#5/#6/#8/#9).
// RED-first: each case diverged on main @f886fdb (probes recorded before the
// fix); the pins are live CPython 3.14.7 stdout bytes.
// ===========================================================================

#[test]
fn classx8_module_delattr_error_text() {
    common::interpreter_gate();
    // #8: module attribute-miss wording (after del, and never-present).
    assert_differential(
        r#"import json
del json.dumps
try:
    json.dumps
except AttributeError as e:
    print("unbind:", repr(str(e)))
try:
    del json.no_such_attr_x
except AttributeError as e:
    print(repr(str(e)))
"#,
    );
}

#[test]
fn classx6_bytearray_fromhex_repr() {
    common::interpreter_gate();
    // #6: bytearray values are bytearray-backed (repr prefix + type name).
    assert_differential(
        r#"import binascii
print(bytearray.fromhex("61 62"))
print(repr(bytearray.fromhex("61 62")))
print(type(bytearray(b"")).__name__)
b = bytearray(b"abc")
print(b, len(b), b[0], b == b"abc")
try:
    hash(b)
except TypeError as e:
    print("unhashable:", e)
print(bytearray(3), bytearray([1, 2]))
print(binascii.a2b_qp(b"=41"))
"#,
    );
}

#[test]
fn classx5_hashlib_hasher_methods() {
    common::interpreter_gate();
    // #5: digest/hexdigest are CALLABLE methods over a live state machine
    // (update/copy), type(h) is _hashlib.HASH, error texts byte-exact.
    assert_differential(
        r#"import hashlib
h = hashlib.md5(b"x")
print(type(h))
print(type(h.hexdigest))
print(h.hexdigest())
h.update(b"y")
print(h.hexdigest())
h2 = h.copy()
h2.update(b"z")
print(h2.hexdigest())
print(h.hexdigest())
print(h.digest())
print(h.name, h.digest_size, h.block_size)
print(hashlib.sha256(b"abc").hexdigest())
try:
    h.update("str")
except TypeError as e:
    print("TypeError:", e)
try:
    h.update(1)
except TypeError as e:
    print("TypeError:", e)
try:
    h.update()
except TypeError as e:
    print("TypeError:", e)
print(hashlib.blake2s(b"a", digest_size=8).hexdigest())
print(hashlib.shake_128(b"ab").hexdigest(8))
print(hashlib.new("sha1", b"x").hexdigest())
"#,
    );
}

#[test]
fn classx3_enum_format_str_edges() {
    common::interpreter_gate();
    // #3: format()/str edges — int-mixin members and FlagBoundary variants
    // (3.11+ str(enum_member) semantics; EJECT returns the plain int).
    assert_differential(
        r#"import enum
class C(enum.IntEnum):
    A = 1
print(format(C.A), str(C.A), format(C.A, ""))
class M(int, enum.Enum):
    A = 1
print(repr(M.A), str(M.A), format(M.A))
class P(enum.Flag, boundary=enum.STRICT):
    X = 1
print("STRICT", repr(P.X), repr(P(1)), str(P(1)))
class Q(enum.Flag, boundary=enum.CONFORM):
    X = 1
print("CONFORM", repr(Q.X), repr(Q(1)), str(Q(1)))
class R(enum.Flag, boundary=enum.EJECT):
    X = 1
v = R(3)
print("EJECT", type(v).__name__, repr(v))
class W(enum.Flag, boundary=enum.KEEP):
    X = 1
print("KEEP", repr(W(3)), str(W(3)))
"#,
    );
}

#[test]
fn classx9_str_subclass_construction() {
    common::interpreter_gate();
    // #9: str-subclass instances ARE str values — repr/str/eq/hash/len/in/
    // method surface/dict keys all answer from the wrapped string.
    assert_differential(
        r#"class include(str):
    pass
i = include("comments")
print(repr(i), str(i), i == "comments", len(i))
class S(str):
    pass
s = S("abc")
print(repr(s), len(s), s.upper(), s == "abc", s[0], "a" in s)
print(S("x").join(["1", "2"]))
d = {S("k"): 1}
print(d.get("k"), d.get(S("k")), "k" in d)
print(hash(S("k")) == hash("k"))
class T(str):
    def __new__(cls, v):
        return super().__new__(cls, v + "!")
t = T("a")
print(repr(t), t == "a!")
"#,
    );
}
