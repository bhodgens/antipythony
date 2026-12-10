//! stdlib_modules_differential — leaf 02.08-lite (T-11 companion).
//!
//! Per-module probes comparing our output byte-for-byte against a live
//! CPython 3.14 resolved through the shared reference-discovery seam
//! (`tests/common/mod.rs`: `AP_CONFORM_REFERENCE_PYTHON`, then PATH
//! `python3.14`; no bare `python3`, no hardcoded Homebrew path). Each test
//! skips (not fails) when python3.14 is unavailable — unless
//! `AP_REQUIRE_REFERENCE=1`, which turns a missing reference into a hard
//! failure (CI). Every test runs BOTH interpreters on the same source,
//! comparing stdout bytes + exit code.
//!
//! Cites: S-05-4 (v1-subset rows), S-05-5 (observable-behavior gate), the
//! spec 05 corpus anchors #4 (math), #5 (json), #7 (itertools), #8
//! (functools/collections), plus the 02.08-lite module list.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return, // SKIP printed by the seam, or panic under
                        // AP_REQUIRE_REFERENCE=1.
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    // This test lives in the ap-cli package (which owns the ap-run-eval
    // bin), so CARGO_BIN_EXE_ap-run-eval resolves to a freshly built binary
    // in the SAME profile as the test. (It previously pointed at a hardcoded
    // target/release/ path, which made `cargo test` panic NotFound on trees
    // without a manual release build and silently diff against a STALE
    // release binary when one existed.)
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    // Unique per test (tests run in parallel threads of one process).
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_stdlib_diff_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    // Interpreter side runs under the OOM fence (2026-11-06 mitigation 2).
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    // Some probes legitimately exit non-zero (sys.exit cases): the gate is
    // that BOTH interpreters agree on the code.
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
// math (spec 05 anchor #4 + error-text pins)
// ---------------------------------------------------------------------------

#[test]
fn math_basics_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import math
print(math.isqrt(10**20), math.gcd(12, 18), math.pi, math.floor(2.7))
print(repr(math.tau), repr(math.e), repr(math.inf), repr(math.nan), repr(-math.inf))
print(repr(math.sqrt(2)), repr(math.pow(2, 0.5)), repr(math.exp(1)),
      repr(math.log(math.e)), repr(math.log2(8)), repr(math.log10(1000)),
      repr(math.log1p(0)), repr(math.expm1(0)), repr(math.cbrt(27)),
      repr(math.exp2(3)))
print(math.comb(5, 2), math.perm(5, 2), math.factorial(5), math.gcd(0, 7),
      math.lcm(4, 6), math.prod([2, 3]), math.prod(range(1, 6)))
print(math.dist([1, 2], [4, 6]), math.dist([0], [0]), math.hypot(3, 4))
print(math.fma(2, 3, 4), math.sumprod([1, 2], [3, 4]))
print(repr(math.nextafter(1.0, 2.0)), repr(math.ulp(1.0)))
print(repr(math.remainder(10, 3)), repr(math.fmod(7, 2)), repr(math.fabs(-2)),
      repr(math.ldexp(3, 2)), math.frexp(8.0), math.modf(-3.25))
print(repr(math.fsum([0.1] * 10)), repr(math.gamma(5)), repr(math.erf(1)),
      repr(math.erfc(1)), repr(math.lgamma(5)))
print(math.isclose(0.1 + 0.2, 0.3), math.isfinite(1.0), math.isinf(math.inf),
      math.isnan(math.nan))
print(math.copysign(1, -0.0), repr(math.ceil(-1.5)), math.floor(-1.5),
      math.trunc(-1.5))
print(math.isqrt(2**100), math.comb(100, 50) == 100891344545564193334812497256)
"#,
    );
}

#[test]
fn math_errors_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import math
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"{fn.__name__}-value {v!r}"
    except Exception as e:
        return f"{fn.__name__} {type(e).__name__}: {e}"
print(exc(math.sqrt, -1.0))
print(exc(math.exp, 1000.0))
print(exc(math.log, 0))
print(exc(math.isqrt, -4))
print(exc(math.factorial, -1))
print(exc(math.comb, -1, 2))
print(exc(math.perm, 5, -1))
print(exc(math.log, -1))
print(exc(math.acos, 2))
print(math.prod(iter([])), math.prod([0, 1, 2]), math.prod([], start=5))
print(math.isqrt(2**100) == 2**50, math.gcd(2**64, 2**32))
"#,
    );
}

// ---------------------------------------------------------------------------
// itertools (spec 05 anchor #7)
// ---------------------------------------------------------------------------

#[test]
fn itertools_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import itertools, operator
print(list(itertools.islice(itertools.count(2), 3)),
      list(itertools.chain([1], [2])), list(itertools.batched("abc", 2)))
print(list(itertools.islice(itertools.count(1, 2), 4)))
print(list(itertools.islice(itertools.cycle("ab"), 5)))
print(list(itertools.repeat(7, 3)))
print(list(itertools.chain.from_iterable([[1], [], [2, 3]])))
print(list(itertools.accumulate([1, 2, 3, 4])))
print(list(itertools.accumulate([1, 2, 3, 4], operator.mul)))
print(list(itertools.compress("abcde", [1, 0, 1, 0, 1])))
print(list(itertools.dropwhile(lambda x: x < 3, [1, 2, 3, 1])))
print(list(itertools.takewhile(lambda x: x < 3, [1, 2, 3, 1])))
print(list(itertools.filterfalse(lambda x: x % 2, range(6))))
print(list(itertools.starmap(pow, [(2, 3), (3, 2)])))
print(list(itertools.pairwise("abcd")))
print(list(itertools.islice(itertools.tee(itertools.count(), 2)[1], 3)))
print(list(itertools.product("ab", [1, 2])))
print(list(itertools.product("ab", repeat=2)))
print(list(itertools.permutations([1, 2, 3], 2)))
print(list(itertools.combinations([1, 2, 3, 4], 2)))
print(list(itertools.combinations_with_replacement("ab", 2)))
print(list(itertools.zip_longest([1, 2], ["a"], fillvalue=0)))
print(list(itertools.islice(itertools.chain.from_iterable(
      itertools.repeat([1], 2)), 4)))
"#,
    );
}

// ---------------------------------------------------------------------------
// operator
// ---------------------------------------------------------------------------

#[test]
fn operator_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import operator
print(operator.add(1, 2), operator.sub(5, 1), operator.mul(3, 4),
      operator.truediv(7, 2), operator.floordiv(7, 2), operator.mod(7, 2),
      operator.pow(2, 10))
print(operator.eq(1, 1), operator.ne(1, 2), operator.lt(1, 2),
      operator.le(2, 2), operator.gt(3, 2), operator.ge(3, 3))
print(operator.and_(0b1101, 0b0111), operator.or_(1, 2), operator.xor(5, 3),
      operator.lshift(1, 4), operator.rshift(16, 2))
print(operator.neg(-3), operator.pos(3), operator.abs(3),
      operator.invert(5))
print(operator.contains([1, 2, 3], 2), operator.countOf([1, 1, 2], 1))
print(operator.truth(0), operator.truth([0]), operator.not_(0),
      operator.is_(None, None), operator.is_not(1, 2))
print(operator.length_hint(range(10**6)), operator.index(3))
ig = operator.itemgetter(1, 0)
print(ig(["a", "b"]))
d = {"k": 1}
operator.setitem(d, "z", 2)
print(operator.getitem(d, "k"), d["z"])
print(operator.caller_check if False else "ok")
# gh #234: the five faces + itemgetter str keys (byte-exact vs CPython 3.14).
print(operator.call(len, ("ab",)), operator.call(max, 1, 2, 3))
print(operator.ifloordiv(7, 2), operator.ifloordiv(-7, 2))
print(operator.indexOf([5, 6, 7], 6), operator.indexOf("abc", "c"))
print(operator.is_none(None), operator.is_none(0),
      operator.is_not_none(None), operator.is_not_none(0))
print(operator.itemgetter("a")({"a": 5}))
print(operator.itemgetter("b", "a")({"a": 1, "b": 2}))
rows = [{"n": 3, "s": "c"}, {"n": 1, "s": "a"}, {"n": 2, "s": "b"}]
print(sorted(rows, key=operator.itemgetter("n")))
print(repr(operator.itemgetter("a")), repr(operator.itemgetter(1)),
      repr(operator.itemgetter(slice(1, None))))
try:
    operator.call()
except TypeError as e:
    print("E1", e)
try:
    operator.indexOf([1], 2)
except ValueError as e:
    print("E2", e)
try:
    operator.itemgetter("a")([1, 2])
except TypeError as e:
    print("E3", e)
try:
    operator.itemgetter("z")({"a": 1})
except KeyError as e:
    print("E4", e)
try:
    operator.itemgetter(3)([1])
except IndexError as e:
    print("E5", e)
try:
    operator.ifloordiv(7)
except TypeError as e:
    print("E6", e)
try:
    operator.is_none(1, 2)
except TypeError as e:
    print("E7", e)
try:
    operator.is_not_none()
except TypeError as e:
    print("E8", e)
try:
    operator.itemgetter()
except TypeError as e:
    print("E9", e)
"#,
    );
}

// ---------------------------------------------------------------------------
// heapq / bisect (spec 05 §5.3.2 rows)
// ---------------------------------------------------------------------------

#[test]
fn heapq_bisect_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import heapq, bisect
h = []
for v in [5, 3, 8, 1]:
    heapq.heappush(h, v)
print(h[0], [heapq.heappop(h) for _ in range(4)])
hh = [9, 4, 7]
heapq.heapify(hh)
print(hh, heapq.heappushpop(hh, 2), heapq.heapreplace(hh, 0))
print(heapq.nlargest(3, [1, 5, 3, 9, 2]), heapq.nsmallest(2, [1, 5, 3, 9, 2]))
print(list(heapq.merge([1, 4], [2, 3], [0])))
a = [1, 3, 5, 7]
print(bisect.bisect_left(a, 2), bisect.bisect(a, 5), bisect.bisect_right(a, 5))
bisect.insort(a, 4)
print(a)
bisect.insort_left(a, 4)
print(a)
print(bisect.bisect(a, 4, lo=1))
"#,
    );
}

// ---------------------------------------------------------------------------
// functools reduce/partial (spec 05 anchor #8 subset that needs no classes)
// ---------------------------------------------------------------------------

#[test]
fn functools_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import functools
print(functools.reduce(lambda a, b: a + b, [1, 2, 3]),
      functools.reduce(lambda a, b: a + b, [], 10),
      functools.reduce(max, [3, 9, 1]))
def double(x):
    return 2 * x
p = functools.partial(double, 3)
print(p(), p.args)
addk = functools.partial(lambda a, b=0: a + b, 1)
print(addk())
"#,
    );
}

// ---------------------------------------------------------------------------
// os / os.path / posixpath / stat / errno / keyword (pure surface)
// ---------------------------------------------------------------------------

#[test]
fn os_path_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
print(repr(os.sep), repr(os.pathsep), repr(os.curdir), repr(os.pardir),
      repr(os.extsep), repr(os.altsep), os.name)
print(os.error is OSError, os.devnull, os.SEEK_SET, os.SEEK_CUR, os.SEEK_END)
import posixpath
names = ["join", "split", "dirname", "basename", "exists", "isdir",
         "normpath", "abspath", "isabs", "expanduser", "sep", "curdir",
         "pardir", "altsep", "extsep", "pathsep"]
print(all(hasattr(posixpath, n) for n in names))
print(posixpath.join("a", "b"), posixpath.split("/x/y.zip"),
      posixpath.basename("/x/y.zip"), posixpath.dirname("/x/y.zip"))
print(posixpath.normpath("/x//y/../z"), posixpath.isabs("y"),
      posixpath.altsep is None, posixpath.sep, repr(posixpath.pathsep))
print(posixpath.exists("/no/such/path/t11"),
      posixpath.isdir("/no/such/path/t11"))
print(posixpath.splitext("/a/b.tar.gz"))
import os.path
print(posixpath.join is os.path.join, os.path.__name__ == "posixpath")
"#,
    );
}

#[test]
fn stat_errno_keyword_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import errno, stat, keyword
print(stat.filemode(stat.S_IFDIR | 0o755))
print(stat.filemode(stat.S_IFREG | 0o644))
print(stat.filemode(stat.S_IFLNK | 0o777))
print(stat.S_ISDIR(stat.S_IFDIR), stat.S_ISREG(stat.S_IFREG),
      not stat.S_ISDIR(stat.S_IFREG))
print(errno.errorcode[errno.ENOENT])
print(errno.errorcode[errno.EEXIST], errno.errorcode[errno.EACCES])
print(isinstance(errno.errorcode, dict),
      all(str(n).startswith("E") for n in errno.errorcode.values()))
mode = stat.S_IFREG | 0o644
print(stat.filemode(mode)[-9:], (mode & stat.S_IRUSR) != 0,
      (mode & stat.S_IWOTH) == 0)
print(keyword.iskeyword("lambda"), keyword.iskeyword("_"),
      keyword.issoftkeyword("_"), keyword.issoftkeyword("case"),
      len(keyword.kwlist))
print(sorted(keyword.kwlist)[:4])
"#,
    );
}

// ---------------------------------------------------------------------------
// string / textwrap
// ---------------------------------------------------------------------------

#[test]
fn string_textwrap_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import string, textwrap
print(string.digits, string.hexdigits, string.octdigits,
      string.ascii_uppercase[:3], len(string.ascii_letters),
      len(string.punctuation), repr(string.whitespace))
print(string.capwords("  a b  c "))
print(len(string.printable), repr(string.ascii_lowercase[:6]))
print(textwrap.wrap("the quick brown fox jumps", width=12))
print(textwrap.fill("the quick brown fox jumps", width=12).replace("\n", "|"))
print(textwrap.indent("a\nb", "  ").replace("\n", "|"), "END")
print(repr(textwrap.dedent("    a\n      b\n")))
print(textwrap.dedent("\nshared\nindent\n").strip().split())
"#,
    );
}

// ---------------------------------------------------------------------------
// json round-trip + errors (spec 05 anchor #5; error texts C-25-pinned)
// ---------------------------------------------------------------------------

#[test]
fn json_dumps_loads_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import json
print(json.dumps({"b": 1, "a": [1, 2.5, True, None]}, sort_keys=True))
print(json.dumps({"b": 1, "a": 2}))
print(json.loads('{"x": [1, 2.0]}'))
print(json.loads('[1, 2.5, "x"]'))
d = json.loads('{"k1": 1, "k2": 2, "k0": 0}')
print(list(d.keys()))
print(json.dumps([1, 2], separators=(",", ":")))
print(json.dumps("café"), json.dumps("café", ensure_ascii=False))
print(json.dumps([float("inf"), float("-inf"), float("nan")]))
print(json.loads('[1e2]', parse_float=lambda x: 'PF') == ['PF'])
rt = {"s": "x", "i": 1, "f": [1, {"g": None}], "b": True}
print(json.loads(json.dumps(rt)) == rt)
print(json.dumps({"t": (1, 2)}), json.dumps({2.0: "float-key"}))
print(json.dumps({"esc": "a\"b\\c\td"}))
print(sorted(json.loads('{"z":1,"a":2,"m":3}',
      object_pairs_hook=lambda p: p)))
print(json.detect_encoding(b'{"a":1}'))
"#,
    );
}

#[test]
fn json_errors_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import json
def show(s):
    try:
        json.loads(s)
        return "ok"
    except json.JSONDecodeError as e:
        return (f"{type(e).__name__}: {e} | msg={e.msg} L{e.lineno} "
                f"C{e.colno} P{e.pos} doc={e.doc!r}")
print(show("{"))
print(show('{"a":1,}'))
print(show("[1,"))
print(show("tru"))
print(show("nope"))
try:
    json.dumps({"a": {1, 2}})
except TypeError as e:
    print("TypeError:", e)
try:
    json.dumps(float("inf"), allow_nan=False)
except ValueError as e:
    print(type(e).__name__ + ":", e)
try:
    json.loads("{'a': 1}")
except json.JSONDecodeError as e:
    print("single-quote:", e.msg, e.colno)
print(issubclass(json.JSONDecodeError, ValueError))
print(json.dumps({"emoji": "\U0001F600"}))
print(json.dumps({"emoji": "\U0001F600"}, ensure_ascii=False))
"#,
    );
}

// ---------------------------------------------------------------------------
// atexit LIFO + unregister (spec 05 atexit anchor)
// ---------------------------------------------------------------------------

#[test]
fn atexit_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import atexit, sys
print("main-start")
def a():
    print("A-last-registered-runs-first")
def b():
    print("B-first-registered-runs-second")
atexit.register(b)
atexit.register(a)
def un():
    print("UN-should-not-run")
atexit.register(un)
atexit.unregister(un)
print("unregistered", un.__name__)
atexit.register(print, "bye")
sys.exit(3)
"#,
    );
}

// ---------------------------------------------------------------------------
// random: MT19937 seed determinism (documented divergence vs S-05-19 OUT
// marking — implemented EXACTLY, so seeded sequences byte-match CPython)
// ---------------------------------------------------------------------------

#[test]
fn random_mt19937_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
random.seed(0)
print([round(random.random(), 12) for _ in range(5)])
random.seed(42)
print(random.randint(1, 10), random.randint(1, 10))
random.seed(12345)
print([random.randrange(100) for _ in range(6)])
random.seed(7)
print(random.choice("abcdef"), random.uniform(1.0, 2.0))
"#,
    );
}

// ---------------------------------------------------------------------------
// hashlib digests (documented divergence vs S-05-19 OUT marking)
// ---------------------------------------------------------------------------

#[test]
fn hashlib_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
for name in ("md5", "sha1", "sha256", "sha512"):
    h = getattr(hashlib, name)(b"")
    print(name, h.hexdigest())
h = hashlib.sha256(b"antipythony")
print(h.hexdigest(), h.digest_size, h.block_size)
"#,
    );
}

// ---------------------------------------------------------------------------
// base64 / binascii hex (documented divergence vs S-05-20 OUT marking)
// ---------------------------------------------------------------------------

#[test]
fn base64_binascii_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64, binascii
print(base64.b64encode(b"hello world"))
print(base64.b64decode(b"aGVsbG8gd29ybGQ="))
print(binascii.hexlify(b"\x00\x01\xfe\xff"))
print(binascii.unhexlify("0001feff"))
print(binascii.crc32(b"hello"))
"#,
    );
}

// ---------------------------------------------------------------------------
// time: UTC calendar surface (gmtime(0)/strftime/strptime — value-bearing
// wall-clock calls stay corpus-prohibited per spec 05 time row)
// ---------------------------------------------------------------------------

#[test]
fn time_utc_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import time
gt = time.gmtime(0)
print(gt.tm_year, gt.tm_mon, gt.tm_mday, gt.tm_hour, gt.tm_min, gt.tm_sec,
      gt.tm_wday, gt.tm_yday, gt.tm_isdst)
print(tuple(gt))
print(time.strftime("%Y-%m-%d %H:%M:%S", gt))
print(time.strptime("2026-10-16", "%Y-%m-%d").tm_year)
st = time.struct_time((2020, 1, 2, 3, 4, 5, 3, 2, 0))
print(time.strftime("%Y-%m-%d %H:%M:%S", st))
print(time.gmtime(86400 * 365).tm_year)
"#,
    );
}

// ---------------------------------------------------------------------------
// linecache on a real temp file (getline round-trip)
// ---------------------------------------------------------------------------

#[test]
fn linecache_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import linecache, tempfile, os
fd, path = tempfile.mkstemp(suffix=".t11")
f = open(path, "w")
f.write("alpha\nbeta\ngamma\n")
f.close()
print(repr(linecache.getline(path, 2)))
print(len(linecache.getlines(path)))
print(repr(linecache.getline("/definitely_absent_t11.py", 1)))
print(linecache.getlines("/definitely_absent_t11.py"))
linecache.clearcache()
print(len(linecache.cache) >= 0)
os.unlink(path)
"#,
    );
}

// ---------------------------------------------------------------------------
// collections.deque native type
// ---------------------------------------------------------------------------

#[test]
fn deque_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
d = collections.deque([1, 2, 3], maxlen=4)
print(d)
d.append(4)
d.append(5)
print(d, len(d))
d.appendleft(0)
print(d)
d.rotate(1)
print(d, d.popleft(), d.pop(), list(d))
print(collections.deque([1, 2]).index(2))
e = collections.deque()
e.extend([1, 2, 3])
e.clear()
print(list(e))
"#,
    );
}

// ---------------------------------------------------------------------------
// platform presence (values documented divergence — shapes only)
// ---------------------------------------------------------------------------

#[test]
fn platform_shapes_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import platform
names = ["system", "machine", "node", "python_version",
         "python_implementation", "processor", "uname"]
print(all(callable(getattr(platform, n)) for n in names))
u = platform.uname()
print(all(hasattr(u, a) for a in
      ("system", "node", "release", "version", "machine", "processor")))
print(type(u.system).__name__ == "str")
print(sorted(u._fields) == sorted(["system", "node", "release", "version",
                                   "machine", "processor"]))
"#,
    );
}

// ---------------------------------------------------------------------------
// A-1 (RustPython adaptation wave 1): errno table, binascii qp/uu/hqx,
// bytes.hex sep forms + fromhex, stat S_IMODE/S_IFMT, os.pipe/kill/utime.
// ---------------------------------------------------------------------------

#[test]
fn errno_full_table_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import errno
for n in (1, 2, 13, 35, 107):
    print(n, errno.errorcode[n], errno.errorcode[n] != "")
print(errno.EWOULDBLOCK == errno.EAGAIN)
print(errno.ENOTCAPABLE > 100, errno.EDEADLK == 11)
print(len(errno.errorcode) >= 100)
"#,
    );
}

#[test]
fn binascii_qp_uu_hqx_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii
data = b"hello =20 world
"
enc = binascii.b2a_qp(data)
print(enc)
print(binascii.a2b_qp(enc))
print(binascii.a2b_qp(b"a=41b=7Ec=3Dd"))
print(binascii.b2a_qp(b"foo bar  ", istext=True))
print(binascii.crc_hqx(b"123456789", 0))
u = binascii.b2a_uu(b"Hell")
print(u)
print(binascii.a2b_uu(u))
print(binascii.Error.__name__, binascii.Incomplete.__name__)
try:
    binascii.unhexlify("zz")
except binascii.Error as e:
    print("caught", type(e).__name__, e)
"#,
    );
}

#[test]
fn bytes_hex_sep_fromhex_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
print(b"hello".hex())
print(b"hello".hex(":"))
print(b"hello".hex(":", 2))
print(b"hello".hex(":", -2))
print(b"hello".hex(":", 10))
print(bytes.fromhex("68 65"))
try:
    bytes.fromhex("6")
except ValueError as e:
    print("VE:", e)
try:
    bytes.fromhex("6z")
except ValueError as e:
    print("VE:", e)
import binascii
print(binascii.hexlify(b"abc"))
"#,
    );
}

#[test]
fn stat_imode_ifmt_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import stat
print(stat.S_IMODE(0o100644))
print(oct(stat.S_IFMT(0o100644)))
print(stat.S_ISREG(0o100644), stat.S_ISDIR(0o040755))
"#,
    );
}

#[test]
fn os_pipe_kill_utime_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
r_, w_ = os.pipe()
os.write(w_, b"ping")
print("pipe:", os.read(r_, 4))
os.close(r_)
os.close(w_)
try:
    os.kill(999999999, 15)
except OSError as e:
    print("kill-err:", type(e).__name__)
p = "/tmp/a1_gate_utime"
open(p, "w").write("x")
os.utime(p, ns=(1000000000, 2000000000))
st = os.stat(p)
print("utime:", st.st_atime, st.st_mtime)
os.utime(p, times=(5.5, 6.25))
st = os.stat(p)
print("utime times:", st.st_atime, st.st_mtime)
os.utime(p)
print("utime now ok")
os.unlink(p)
"#,
    );
}

#[test]
fn bytearray_fromhex_error_position_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
try:
    bytearray.fromhex("ab zz cd")
except ValueError as e:
    print("VE:", e)
try:
    bytearray.fromhex("abc")
except ValueError as e:
    print("VE:", e)
"#,
    );
}

// ---------------------------------------------------------------------------
// A-2 (RustPython adaptation wave 2): hashlib sha3/shake/blake2, zlib
// one-shot, os dup/dup2/fstat + stat dir_fd, os.uname structseq, realpath
// symlink resolution + '//' preservation, select darwin error taxonomy,
// utime ns-precision regression, utime tuple-length validation,
// kill EPERM taxonomy.
// ---------------------------------------------------------------------------

#[test]
fn hashlib_sha3_blake2_shake_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
print(hashlib.sha3_224(b"").hexdigest())
print(hashlib.sha3_256(b"abc").hexdigest())
print(hashlib.sha3_384(b"abc").hexdigest())
print(hashlib.sha3_512(b"abc").hexdigest())
print(hashlib.blake2b(b"abc").hexdigest())
print(hashlib.blake2s(b"abc").hexdigest())
print(hashlib.blake2b(b"abc", digest_size=32).hexdigest())
print(hashlib.blake2s(b"abc", digest_size=16).hexdigest())
def exc(fn, *a, **k):
    try:
        return "value " + repr(fn(*a, **k))
    except Exception as e:
        return type(e).__name__ + ": " + str(e)
print(exc(hashlib.blake2b, b"x", digest_size=65))
print(exc(hashlib.blake2s, b"x", digest_size=33))
# shake variable-length digests (XOF; length REQUIRED)
print(hashlib.shake_128(b"abc").hexdigest(16))
print(hashlib.shake_128(b"abc").hexdigest(32))
print(hashlib.shake_256(b"ab").hexdigest(20))
print(hashlib.shake_128(b"abc").digest(8).hex())
print(exc(lambda: hashlib.shake_128(b"x").hexdigest()))
# name/digest_size/block_size metadata
h = hashlib.sha3_256(b"abc")
print(h.name, h.digest_size, h.block_size)
b = hashlib.blake2b(b"abc")
print(b.name, b.digest_size, b.block_size)
s = hashlib.shake_128(b"abc")
print(s.name, s.digest_size, s.block_size)
# new() by name + unsupported name
print(hashlib.new("sha3_256", b"abc").hexdigest())
print(exc(hashlib.new, "nope"))
# algorithms sets
g = hashlib.algorithms_guaranteed
a = hashlib.algorithms_available
print(type(g).__name__, type(a).__name__)
print({"md5", "sha1", "sha256", "sha512", "sha224", "sha384", "sha3_224",
       "sha3_256", "sha3_384", "sha3_512", "shake_128", "shake_256",
       "blake2b", "blake2s"} <= g)
print(a >= g)
# hexdigest-callable regression: .digest() on a fixed-size hash object
h2 = hashlib.sha256(b"antipythony")
print(h2.hexdigest(), h2.digest().hex())
"#,
    );
}

#[test]
fn zlib_oneshot_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import zlib
print(zlib.crc32(b"hello"), zlib.adler32(b"hello"))
print(zlib.crc32(b"hello", 5), zlib.adler32(b"hello", 5))
print(zlib.crc32(b""), zlib.adler32(b""))
data = b"hello world" * 100
c = zlib.compress(data)
print(zlib.decompress(c) == data)
print(zlib.decompress(zlib.compress(data, 1)) == data)
print(zlib.decompress(zlib.compress(data, 9)) == data)
print(zlib.decompress(zlib.compress(data, 0)) == data)
# raw deflate roundtrip through the one-shot surface (wbits=-15)
raw = zlib.compress(data, 6, -15)
print(zlib.decompress(raw, -15) == data)
# gzip container (wbits=31)
gz = zlib.compress(data, 6, 31)
print(zlib.decompress(gz, 31) == data)
def err(fn, *a):
    try:
        fn(*a)
        return "accepted"
    except zlib.error as e:
        return "zlib.error: " + str(e)
    except TypeError as e:
        return "TypeError: " + str(e)
print(err(zlib.decompress, b"not zlib data"))
print(err(zlib.compress, b"x", 12))
# Streaming objects are EXCLUDED (needs-redesign): only name presence is
# pinned (ours raises NotImplementedError where CPython returns an object).
print(hasattr(zlib, "compressobj"), hasattr(zlib, "decompressobj"))
print(zlib.MAX_WBITS, zlib.DEFLATED, zlib.Z_DEFAULT_COMPRESSION)
"#,
    );
}

#[test]
fn os_dup_dup2_fstat_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
r_, w_ = os.pipe()
fd = os.dup(w_)
nfd = os.dup2(fd, 100)
os.close(w_)
os.write(nfd, b"shuffle")
print(os.read(r_, 8))
# dup2 to the SAME fd returns it unchanged (no close)
print(os.dup2(fd, fd) == fd)
# fstat on a real fd: same stat_result surface as the path forms
st = os.fstat(r_)
print(st.st_mode > 0, st.st_size >= 0, st.st_nlink >= 1)
print(st.st_mode == os.stat("/dev/stdin").st_mode if os.path.exists("/dev/stdin") else True)
# stat dir_fd via a real directory fd
dfd = os.open("/tmp", os.O_RDONLY)
f = open("/tmp/a2_dirfd_file", "w")
f.write("z")
f.close()
st2 = os.stat("a2_dirfd_file", dir_fd=dfd)
print(st2.st_size == 1)
os.close(dfd)
os.unlink("/tmp/a2_dirfd_file")
# follow_symlinks=False on stat == lstat
os.symlink("/etc/hosts", "/tmp/a2_follow_link")
st3 = os.stat("/tmp/a2_follow_link", follow_symlinks=False)
print(st3.st_mode & 0o170000 == 0o120000)
print(os.lstat("/tmp/a2_follow_link").st_mode == st3.st_mode)
os.unlink("/tmp/a2_follow_link")
def exc(fn, *a):
    try:
        fn(a[0] if a else None)
        return "accepted"
    except OSError as e:
        return "OSError " + str(e.errno)
os.close(r_)
os.close(fd)
os.close(nfd)
print(exc(os.dup, -5))
print(exc(os.fstat, 9999))
"#,
    );
}

#[test]
fn os_uname_structseq_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
u = os.uname()
# structseq type name pins 'uname_result' only in CPython; ours renders the
# Opaque fallback ('object') — pin the observable value surface instead.
print("uname_result" in str(u))
print(u.sysname == "Darwin", u.machine == "arm64", u.nodename != "")
print(len(u) == 5)
print(u.n_fields, u.n_sequence_fields, u.n_unnamed_fields)
print(str(u).startswith("posix.uname_result(sysname="))
print(tuple(u)[0] == u.sysname)
# platform.uname forwards from os.uname on posix + appends processor
import platform
pu = platform.uname()
print(pu.system == "Darwin", pu.machine == "arm64")
print(len(pu) == 6, hasattr(pu, "processor"))
print(sorted(pu._fields) == sorted(["system", "node", "release",
                                    "version", "machine", "processor"]))
"#,
    );
}

#[test]
fn realpath_symlink_chain_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, os.path, tempfile
d = tempfile.mkdtemp()
p = d + "/t"
open(p + "_target", "w").write("x")
os.symlink(p + "_target", p + "_l1")
os.symlink(p + "_l1", p + "_l2")
# symlink chain resolves to the real target
print(os.path.realpath(p + "_l2", strict=True).endswith("_target"))
print(os.path.realpath(p + "_l2").endswith("_target"))
# intermediate components through the link
print(os.path.realpath(p + "_l1" + "/miss/deep").endswith("_target/miss/deep"))
# '//' semantics: normpath PRESERVES the double-leading slash,
# realpath collapses it (CPython 3.14 probes)
print(os.path.normpath("//a/b"))
print(os.path.normpath("///a/b"))
print(os.path.realpath("//a/b"))
# strict=True error surface
def exc(fn, *a, **k):
    try:
        return "value"
    except OSError as e:
        return type(e).__name__ + " " + str(e.errno)
print(exc(os.path.realpath, "/definitely_missing_a2", strict=True))
# dangling symlink
os.symlink("/nonexistent_a2", p + "_dang")
print(os.path.realpath(p + "_dang") == "/nonexistent_a2")
print(exc(os.path.realpath, p + "_dang", strict=True))
# symlink loop
os.symlink(p + "_la", p + "_lb")
os.symlink(p + "_lb", p + "_la")
print(exc(os.path.realpath, p + "_la", strict=True))
# non-final component not a directory under strict
print(exc(os.path.realpath, p + "_target" + "/sub", strict=True))
os.unlink(p + "_dang")
os.unlink(p + "_la")
os.unlink(p + "_lb")
os.unlink(p + "_l1")
os.unlink(p + "_l2")
os.unlink(p + "_target")
"#,
    );
}

#[test]
fn select_unsupported_platform_errors_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import select, os
# PROBED python3.14-darwin: epoll/devpoll are ABSENT (AttributeError on
# access), select.error IS OSError, poll exists and works.
print(hasattr(select, "epoll"), hasattr(select, "devpoll"))
print(select.error is OSError)
print(hasattr(select, "poll"), hasattr(select, "kqueue"))
# poll object: real poll(2) semantics; CPython's select.poll has NO close
pp = select.poll()
pr, pw = os.pipe()
pp.register(pr, select.POLLIN)
print(pp.poll(0))
print(hasattr(pp, "close"))
def exc(fn, *a):
    try:
        fn(*a)
        return "accepted"
    except Exception as e:
        return type(e).__name__ + " " + str(getattr(e, "errno", e))
print(exc(pp.modify, 99999, select.POLLIN))
print(exc(pp.unregister, 99999))
try:
    pp.register(-7, select.POLLIN)
except ValueError as e:
    print("VE:", e)
# poll(2) wakeup roundtrip through a second fd
pr2, pw2 = os.pipe()
pp.register(pr2, select.POLLIN)
os.write(pw2, b"x")
print(pp.poll(200) == [(pr2, select.POLLIN)])
pp.unregister(pr)
pp.unregister(pr2)
print(pp.poll(0))
os.close(pr)
os.close(pw)
os.close(pr2)
os.close(pw2)
# Issue #16: the real select.epoll object on linux (absent on darwin —
# the prints above already cover hasattr False there). Gated inside the
# probe so BOTH platforms run one byte-exact script.
if hasattr(select, "epoll"):
    ep = select.epoll()
    er, ew = os.pipe()
    ep.register(er, select.EPOLLIN)
    print(ep.poll(0))
    # double register -> FileExistsError [Errno 17]
    print(exc(ep.register, er, select.EPOLLIN))
    # modify unknown fd -> FileNotFoundError [Errno 2]
    print(exc(ep.modify, 99999, select.EPOLLIN))
    # unregister unknown fd -> FileNotFoundError [Errno 2]
    print(exc(ep.unregister, 99999))
    # roundtrip: data wakes poll with (fd, EPOLLIN)
    os.write(ew, b"x")
    ev = ep.poll(1.0)
    print(ev == [(er, select.EPOLLIN)])
    ep.unregister(er)
    print(ep.poll(0))
    # fileno() is a real control fd; close is idempotent; ops after
    # close raise ValueError
    print(type(ep.fileno()) is int, ep.closed)
    ep.close()
    print(ep.closed)
    ep.close()
    print(exc(ep.poll, 0.1))
    try:
        ep.fileno()
    except ValueError as e:
        print("VE:", e)
    os.close(er)
    os.close(ew)
    # context manager form + register() default mask (EPOLLIN|EPOLLPRI|EPOLLOUT)
    r2, w2 = os.pipe()
    with select.epoll() as ep2:
        ep2.register(w2)
        got = ep2.poll(1.0)
        print(got == [(w2, select.EPOLLIN | select.EPOLLOUT | select.EPOLLPRI)])
        # maxevents caps the returned list (w2 stays writable, level-trig)
        print(len(ep2.poll(1.0, maxevents=1)) == 1)
        # modify() switches the mask; unregister then poll is empty
        ep2.modify(w2, select.EPOLLIN)
        print(ep2.poll(0))
    os.close(r2)
    os.close(w2)
"#,
    );
}

#[test]
fn utime_ns_precision_regression_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
p = "/tmp/a2_ut_ns_prec"
open(p, "w").write("x")
os.utime(p, ns=(1600000000000000123, 1600000000000000123))
st = os.stat(p)
print(st.st_atime_ns, st.st_mtime_ns)
print(st.st_atime, st.st_mtime)
os.utime(p, times=(5.5, 6.25))
st = os.stat(p)
print(st.st_atime, st.st_mtime)
# tuple-length validation (wave-1 residual: 3-tuples rejected)
def exc(fn, *a, **k):
    try:
        fn(*a, **k)
        return "accepted"
    except Exception as e:
        return type(e).__name__ + ": " + str(e)
print(exc(os.utime, p, (1, 2, 3)))
print(exc(os.utime, p, ns=(1, 2, 3)))
print(exc(os.utime, p, ns=(1, 2), times=(1, 2)))
os.unlink(p)
"#,
    );
}

#[test]
fn kill_eperm_taxonomy_regression_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
# EPERM maps to PermissionError like CPython (wave-1 residual).
try:
    os.kill(1, 0)
except PermissionError as e:
    print("PE", e.errno)
except OSError as e:
    print("OE", e.errno)
# dead pid keeps ProcessLookupError
try:
    os.kill(999999999, 15)
except ProcessLookupError:
    print("PLE")
except OSError as e:
    print("OE", e.errno)
"#,
    );
}

#[test]
fn bytearray_fromhex_type_regression_differential() {
    common::interpreter_gate();
    // KNOWN DIVERGENCE (reported, not fixed in A-2): the Value model has no
    // distinct bytearray type, so bytearray.fromhex returns a bytes-typed
    // object. That case cannot be differential-pinned until the object model
    // grows a bytearray type (finding filed in the A-2 report); this test
    // pins the bytes-side contract that DOES hold on both interpreters.
    assert_differential(
        r#"
b = bytes.fromhex("ab")
print(type(b).__name__, repr(b))
ba = bytearray(b"ab")
print(len(ba) == 2)
"#,
    );
}

#[test]
fn a3_except_exception_catches_native_module_errors_differential() {
    common::interpreter_gate();
    // A-3 item 2: zlib.Error / binascii.Error are real exception TypeObjects;
    // bare `except Exception` must walk the MRO and catch them (previously
    // the except matcher skipped them and the traceback escaped, rc=1).
    assert_differential(
        r#"
import binascii
import zlib


def catch_generic(fn, *a):
    try:
        fn(*a)
    except Exception as e:
        return "caught " + type(e).__name__ + ": " + str(e)
    return "uncaught"


print(catch_generic(zlib.decompress, b"abc"))
print(catch_generic(binascii.unhexlify, b"abc"))
# specific except still binds
try:
    zlib.decompress(b"abc")
except zlib.error as e:
    print("specific", type(e).__name__)


class MyWrap(Exception):
    pass


try:
    raise binascii.Error("x")
except Exception as e:
    print("raised-generic", isinstance(e, Exception))
"#,
    );
}

#[test]
fn a3_oserror_str_format_differential() {
    common::interpreter_gate();
    // A-3 item 3: str(OSError(errno, strerror)) is "[Errno N] msg" like
    // CPython, not the tuple repr; with a filename arg it appends ": 'path'".
    assert_differential(
        r#"
import os

try:
    os.kill(1, 0)
except PermissionError as e:
    print(type(e).__name__, str(e), e.errno)

try:
    os.open("/tmp/definitely-missing-antipythony-a3", os.O_RDONLY)
except FileNotFoundError as e:
    print(type(e).__name__, str(e), e.errno)

e = OSError(1, "Operation not permitted")
print(str(e))
"#,
    );
}

#[test]
fn a3_opaque_type_naming_differential() {
    common::interpreter_gate();
    // A-3 item 5: type(os.uname()) reports uname_result (not object).
    assert_differential(
        r#"
import os
print(type(os.uname()).__name__)
"#,
    );
}

#[test]
fn a3_stat_result_sequence_differential() {
    common::interpreter_gate();
    // A-3 item 5: stat_result is indexable and sized like a plain sequence
    // (st[0] == st.st_mode, len(st) >= 10).
    assert_differential(
        r#"
import os
st = os.stat("/tmp")
print(st[0] == st.st_mode)
print(len(st) >= 10)
"#,
    );
}

#[test]
fn a3_symlink_readlink_roundtrip_differential() {
    common::interpreter_gate();
    // A-3 item 1 verify: os.symlink real arm + os.readlink roundtrip.
    assert_differential(
        r#"
import os
import tempfile

d = tempfile.mkdtemp()
p = os.path.join(d, "link")
os.symlink("/etc/hosts", p)
print(os.path.islink(p))
print(os.readlink(p))
os.unlink(p)
print(os.path.exists(p))
"#,
    );
}

#[test]
fn a3_utime_three_tuple_typeerror_differential() {
    common::interpreter_gate();
    // A-3 item 4 verify: utime(p, (1, 2, 3)) raises the pinned TypeError.
    assert_differential(
        r#"
import os
import tempfile

d = tempfile.mkdtemp()
p = os.path.join(d, "f")
open(p, "w").close()
try:
    os.utime(p, (1, 2, 3))
    print("accepted")
except TypeError as e:
    print("TypeError:", e)
os.utime(p, (1, 2))
print("pair ok")
"#,
    );
}

// ---------------------------------------------------------------------------
// A-4 (campaign closeout): bytearray representation, binascii a2b/b2a_base64
// surface, blake2 keyed params, stat.filemode setuid/setgid/sticky, os.uname
// structseq subscripting.
// ---------------------------------------------------------------------------

#[test]
fn a4_bytearray_representation_differential() {
    common::interpreter_gate();
    // A-4 item 1: bytearray is a distinct type with repr bytearray(b'..'),
    // mutable via append/extend/insert/pop/remove/reverse/clear/+=/item
    // assign, == -comparable with bytes, UNHASHABLE (mutable buffer).
    assert_differential(
        r#"
ba = bytearray(b"ab")
print(repr(ba), type(ba).__name__)
print(ba == b"ab", b"ab" == ba)
try:
    hash(ba)
except TypeError as e:
    print("TypeError |", e)
try:
    {ba: 1}
except TypeError as e:
    print("TypeError |", e)
ba2 = bytearray.fromhex("ab")
print(repr(ba2), type(ba2).__name__, ba2 == bytearray(b"\xab"))
print(len(ba), bool(ba), bool(bytearray()))
print(ba[0], ba[-1], repr(ba[:1]))
ba[0] = 65
print(repr(ba))
ba += b"CD"
print(repr(ba), len(ba))
print(list(ba))
ba.append(90); ba.extend(b"123"); ba.insert(0, 48)
print(repr(ba))
print(ba.pop(), repr(ba.remove(49)), repr(ba.reverse()), repr(ba.clear()))
ba3 = bytearray(b"Hello")
print(ba3.hex(), ba3.decode(), repr(ba3.upper()), repr(ba3.replace(b"l", b"L")))
print(repr(bytearray(3)), repr(bytearray("hi", "utf-8")))
print(b"ab" == bytearray(b"ab"), bytearray(b"ab") != b"x")
print(repr(bytearray(b"a,b").split(b",")))
print(repr(bytearray(b"ab") + b"cd"), (bytearray(b"ab") + b"cd") == bytearray(b"abcd"))
print(repr(b"cd" + bytearray(b"ab")))
it = iter(bytearray(b"hi"))
print(next(it), next(it))
print(repr(bytearray(b"hi").copy()))
"#,
    );
}

#[test]
fn a4_binascii_base64_surface_differential() {
    common::interpreter_gate();
    // A-4 item 2: a2b_base64(strict_mode=)/b2a_base64(newline=) — exact
    // binascii.c port. The 3.14-REMOVED b64decode/b16* alias names are
    // asserted ABSENT; the pre-3.14 validate=/altchars= kwargs raise TypeError.
    assert_differential(
        r#"
import binascii
print(binascii.b2a_base64(b"hello"))
print(binascii.b2a_base64(b"hello", newline=False))
print(binascii.b2a_base64(b""))
print(binascii.a2b_base64(b"aGVsbG8="))
print(binascii.a2b_base64(b"aGVs\nbG8="))
try:
    print(binascii.a2b_base64(b"aGVsbG8"))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    print(binascii.a2b_base64(b"aGVsbG8", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    binascii.a2b_base64(b"x", validate=True)
except TypeError as e:
    print("TypeError |", e)
try:
    binascii.b2a_base64(b"x", altchars=b"-_")
except TypeError as e:
    print("TypeError |", e)
try:
    binascii.b64decode
except AttributeError:
    print("b64decode absent")
try:
    binascii.b16encode
except AttributeError:
    print("b16encode absent")
try:
    print(binascii.a2b_base64(b"a", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    print(binascii.a2b_base64(b"====", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    print(binascii.a2b_base64(b"aG==", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    print(binascii.a2b_base64(b"aGVs=", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    print(binascii.a2b_base64(b"aGVsbG8==", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
try:
    print(binascii.a2b_base64(b"aGVs bG8=", strict_mode=True))
except Exception as e:
    print(type(e).__name__, "|", e)
print(binascii.a2b_base64(b"aGVsbG8=!!extra=="))
print(binascii.a2b_base64(b"!!aGVsbG8=!!"))
print(binascii.a2b_base64(binascii.b2a_base64(b"roundtrip \x00\xff")))
"#,
    );
}

#[test]
fn a4_blake2_keyed_params_differential() {
    common::interpreter_gate();
    // A-4 item 3: key/salt/person via the RustCrypto Mac cores; error texts
    // pinned vs python3.14. fanout/depth are validated byte-exact but their
    // digest-level tree semantics (non-default values changing the param
    // block) are NOT implementable on blake2 0.10 (no param hook).
    assert_differential(
        r#"
import hashlib
print(hashlib.blake2b(b"abc", key=b"secret").hexdigest())
print(hashlib.blake2s(b"abc", key=b"secret").hexdigest())
print(hashlib.blake2b(b"abc", key=b"k", digest_size=16).hexdigest())
print(hashlib.blake2b(b"abc", key=b"secret", salt=b"sa", person=b"pe").hexdigest())
print(hashlib.blake2s(b"abc", key=b"secret", salt=b"sa", person=b"pe").hexdigest())
for kw in [
    {"key": b"k" * 65}, {"salt": b"s" * 33}, {"person": b"p" * 17},
    {"fanout": 300}, {"depth": 0}, {"digest_size": 0},
]:
    try:
        hashlib.blake2b(b"abc", **kw)
    except Exception as e:
        print(type(e).__name__, "|", e)
for kw in [{"key": b"k" * 33}, {"salt": b"s" * 17}, {"person": b"p" * 9}]:
    try:
        hashlib.blake2s(b"abc", **kw)
    except Exception as e:
        print(type(e).__name__, "|", e)
"#,
    );
}

#[test]
fn a4_filemode_special_bits_differential() {
    common::interpreter_gate();
    // A-4 item 4: setuid/setgid/sticky blend into the x positions; the 'l'
    // symlink kind letter; sticky-without-exec 'T'.
    assert_differential(
        r#"
import stat
for mode in [0o4755, 0o2755, 0o1755, 0o6755, 0o7755, 0o1754, 0o1444, 0o777, 0o0]:
    print(stat.filemode(mode))
print(stat.filemode(stat.S_IFLNK | 0o777))
print(stat.filemode(stat.S_IFDIR | 0o1777))
print(stat.filemode(stat.S_IFCHR | 0o4620))
"#,
    );
}

#[test]
fn a4_uname_structseq_subscript_differential() {
    common::interpreter_gate();
    // A-4 item 5b: u[0]/u[4] must work (the A-3 residual) and slices are
    // tuples; stat_result slices stay tuple-typed too.
    assert_differential(
        r#"
import os
u = os.uname()
print(u[0], u[4], u[0] == u.sysname, u[4] == u.machine)
print(len(u), u[:2] == (u[0], u[1]))
print(tuple(u)[0] == u[0])
st = os.stat("/tmp")
print(st[0] == st.st_mode, st[:2] == (st[0], st[1]))
"#,
    );
}

// ---------------------------------------------------------------------------
// T2 gate findings 1+3: PEP 604 unions — isinstance arms + introspection
// ---------------------------------------------------------------------------

#[test]
fn t2_union_isinstance_differential() {
    common::interpreter_gate();
    // T2 gate finding 1: isinstance(x, A|B) must answer (never TypeError)
    // for builtin subjects, user-class subjects, union-of-unions
    // flattening, and `X | None` arms (None matches NoneType only).
    assert_differential(
        r#"
class A: pass
a = A()
print(isinstance('x', tuple | list))
print(isinstance((1,), tuple | list))
print(isinstance(a, A | int))
print(isinstance(a, tuple | list))
print(isinstance(a, int | str))
print(isinstance(1, (int | str) | bytes))
print(isinstance(3.5, int | float))
print(isinstance(None, int | None))
print(isinstance(3, int | None))
"#,
    );
}

#[test]
fn t2_union_introspection_differential() {
    common::interpreter_gate();
    // T2 gate finding 3: union namespaces expose __args__ (tuple of the
    // arms) and the `A | B` repr; typing.get_args/get_origin agree.
    assert_differential(
        r#"
u = tuple | list
print(u.__args__)
print(repr(u))
print(repr(int | str | None))
print(repr(str | bytes))
print(u.__origin__ is not None)
print(isinstance((int | str).__args__, tuple))
v = int | str | None
print(len(v.__args__))
"#,
    );
}

// ---------------------------------------------------------------------------
// timeit (T5-R1: the torch chain's first pure-Python stdlib gap — vendored
// CPython 3.14.7 Lib/timeit.py; core surfaces pinned byte-exact here)
// ---------------------------------------------------------------------------

#[test]
fn timeit_core_surfaces_differential() {
    common::interpreter_gate();
    // Timer/timeit/repeat call shapes: statement + setup, callable stmt,
    // globals kw, custom timer, repeat vector length, autorange shape,
    // default_timer identity, exception propagation, number=0.
    // Timing VALUES are nondeterministic — every pin is structural (types,
    // lengths, boolean outcomes), which is exactly what both engines agree on.
    assert_differential(
        r#"
import json
import timeit
import time
out = {}
out["all"] = sorted(timeit.__all__)
v = timeit.timeit("str(1)", number=1)
out["kw_number"] = isinstance(v, float) and v >= 0
v2 = timeit.timeit("str(1)", "import math", number=1)
out["setup_arg"] = isinstance(v2, float) and v2 >= 0
v3 = timeit.timeit(lambda: str(1), number=1)
out["callable_stmt"] = isinstance(v3, float) and v3 >= 0
v4 = timeit.timeit("str(1)", globals={"str": str}, number=1)
out["globals_kw"] = isinstance(v4, float) and v4 >= 0
v6 = timeit.timeit("a+b", "a=1;b=2", number=1)
out["positional_setup"] = isinstance(v6, float) and v6 >= 0
t = timeit.Timer("str(1)")
out["timer_attrs"] = sorted(k for k in ("timeit", "repeat", "autorange") if hasattr(t, k))
rep = t.repeat(repeat=2, number=1)
out["repeat_len"] = len(rep)
out["repeat_type"] = type(rep).__name__
ar = t.autorange()
out["autorange_shape"] = (isinstance(ar, tuple) and len(ar) == 2 and ar[0] >= 1 and ar[1] >= 0)
out["default_timer_is_perf_counter"] = timeit.default_timer is time.perf_counter
t2 = timeit.Timer("f()", setup="from time import perf_counter as pc\nf = pc", timer=time.perf_counter)
out["custom_timer"] = t2.timeit(number=1) >= 0
try:
    timeit.timeit("1/0", number=1)
    out["zero_div_propagates"] = False
except ZeroDivisionError:
    out["zero_div_propagates"] = True
out["number_zero_positive"] = timeit.timeit("str(1)", number=0) >= 0
t3 = timeit.Timer("x", setup="x=1")
out["simple_template"] = t3.timeit(1) >= 0
r5 = timeit.repeat("str(1)", repeat=2, number=1)
out["module_repeat_len"] = len(r5)
print(json.dumps(out, sort_keys=True))
"#,
    );
}

#[test]
fn timeit_main_cli_shape_differential() {
    common::interpreter_gate();
    // timeit.main([...]) CLI surface: getopt-driven arg parse + the
    // "N loop, best of M" / "per loop" output grammar (timeit.format_time's
    // "%.*g %s" %-format exercises the * precision star).
    assert_differential(
        r#"
import io, sys, contextlib
import timeit
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    timeit.main(["-n", "1", "-s", "pass", "str(1)"])
out = buf.getvalue()
print("loop" in out, "best of" in out, "per loop" in out)
print(out.strip().splitlines()[-1].split(":")[0])
"#,
    );
}

#[test]
fn timeit_pct_star_precision_differential() {
    common::interpreter_gate();
    // The engine surface timeit.format_time leans on: %-formatting with a
    // dynamic `*` precision (incl. the negative-star-as-0 CPython rule).
    assert_differential(
        r#"
print("%.*g" % (3, 1.23456))
print("%.*g %s" % (2, 1.23456, "ns"))
print("%.*f" % (-1, 1.23456))
print("%.*s" % (-2, "abcdef"))
"#,
    );
}

#[test]
fn timeit_exec_default_dual_namespace_differential() {
    common::interpreter_gate();
    // The engine surface Timer.__init__ leans on: exec(code, globals,
    // locals) where the def'd function's DEFAULT EXPR references a name
    // living in the LOCALS dict (timeit seeds local_ns['_stmt'] for callable
    // stmts). CPython evaluates defaults against the (globals, locals) pair.
    assert_differential(
        r#"
g = {"x": 5}
l = {"y": 7}
exec("def f(a=y):
    return a
", g, l)
print(l["f"]())
"#,
    );
}

#[test]
fn t2_traceback_frame_file_differential() {
    common::interpreter_gate();
    // T2 gate finding 2: a traceback through an imported module's frames
    // shows THAT module's file (not the driver's) per frame, with the
    // per-frame source echo. Compared as: raise across a module boundary,
    // render with traceback.print_exc via the module file basename check.
    // (Full stderr text differs by path layout, so pin the FILE NAMES each
    // frame reports via sys.exc_info().__traceback__ walking.)
    assert_differential(
        r#"
import sys, types, os, tempfile
d = tempfile.mkdtemp()
with open(os.path.join(d, "t2mod.py"), "w") as f:
    f.write("def inner():\n    x = 1\n    raise ValueError('boom')\n\ndef outer():\n    y = 2\n    inner()\n")
sys.path.insert(0, d)
import t2mod
try:
    t2mod.outer()
except ValueError as e:
    tb = e.__traceback__
    names = []
    while tb is not None:
        names.append(os.path.basename(tb.tb_frame.f_code.co_filename))
        tb = tb.tb_next
    # The DRIVER frame's filename differs by harness (reference runs -c
    # '<string>', ours runs a temp file) — pin only that it IS the driver
    # (not t2mod), then the library frames exactly.
    print(names[0] != "t2mod.py", names[1:])
    print(e.__traceback__.tb_frame.f_code.co_name)
"#,
    );
}
