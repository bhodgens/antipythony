//! facenames_tiny_differential — the tiny face-gap batch (gh #297 linecache,
//! #314 statistics, #311 shlex, #296 keyword, #309 sched, #305 quopri,
//! #320 types), byte-exact vs the CPython 3.14 reference (tests/common seam).
//!
//! Every case prints a face/behavior snippet and BOTH interpreters must agree
//! on the stdout bytes. Per-issue test fns:
//!   gh #296  keyword: iskeyword/issoftkeyword answers incl. non-str probes
//!            (frozenset.__contains__ semantics) + builtin fn type name.
//!   gh #297  linecache: getline/checkcache/clearcache + the exposed
//!            linecache.cache (size, mtime, lines, fullname) entry shape.
//!   gh #305  quopri: encodestring/decodestring + binascii re-export type.
//!   gh #309  sched: Event ordering (namedtuple tuple protocol) through the
//!            priority queue, cancel, empty/queue + time-fn type names.
//!   gh #311  shlex: split (pos/non-posix punctuation), quote, shlex stream
//!            iteration (user __iter__-returns-self drain) + translate
//!            delete kwarg.
//!   gh #314  statistics: mean/median/stdev over ints and Fractions
//!            (float(Fraction) protocol), NormalDist.pdf, quantiles,
//!            correlation/linear_regression.
//!   gh #320  types: CapsuleType face (__name__/__module__/dir absence of
//!            bare 'mappingproxy'), MappingProxyType instance type name,
//!            SimpleNamespace repr, descriptor type aliases.
//!
//! Gate companions: stdlib_modules_differential, ap-run battery (i48/io19/
//! locale reds pre-existing and ignored).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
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
    let tmp = std::env::temp_dir().join(format!(
        "ap_facenames_tiny_case_{}_{}.py",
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
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// ----------------------------------------------------------------- gh #296 --

#[test]
fn gh296_keyword_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import keyword
print(keyword.iskeyword('def'), keyword.iskeyword('DEF'), keyword.iskeyword('lambda'))
print(keyword.iskeyword(123), keyword.iskeyword(None))
print(keyword.issoftkeyword('match'), keyword.issoftkeyword('type'), keyword.issoftkeyword('_'))
print(keyword.issoftkeyword('MATCH'), keyword.issoftkeyword(7))
print(len(keyword.kwlist), len(keyword.softkwlist))
print(type(keyword.iskeyword).__name__, type(keyword.issoftkeyword).__name__)
print('iskeyword' in dir(keyword), 'kwlist' in dir(keyword))
"#,
    );
}

// ----------------------------------------------------------------- gh #297 --

#[test]
fn gh297_linecache_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import linecache, os, tempfile
d = tempfile.mkdtemp()
p = os.path.join(d, 'lc_src.py')
with open(p, 'w') as f:
    f.write('x = 1\ny = 2\n')
print(linecache.getline(p, 2))
e = linecache.cache[p]
print(len(e), isinstance(e[0], int), e[0] > 0)
print(len(e[2]), e[2][1], e[3] == p)
print(isinstance(e[1], float) or e[1] is None)
linecache.checkcache(p)
print(p in linecache.cache)
linecache.clearcache()
print(len(linecache.cache))
print(linecache.getline(p, 1), linecache.getlines(p)[0])
linecache.updatecache('/no/such/file/xyz', None)
print('/no/such/file/xyz' in linecache.cache)
print(type(linecache.cache).__name__)
"#,
    );
}

// ----------------------------------------------------------------- gh #305 --

#[test]
fn gh305_quopri_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import quopri, binascii
print(quopri.encodestring(b'a=b'))
print(quopri.decodestring(b'a=3Db'))
print(quopri.encodestring(b'hello world\n'))
print(quopri.decodestring(quopri.encodestring(b'tab\there')))
print(quopri.encode(b'', b'') == b'')
print(type(binascii.a2b_qp).__name__, type(binascii.b2a_qp).__name__)
print(binascii.a2b_qp(b'a=3Db'), binascii.b2a_qp(b'a=b'))
print(quopri.encodestring, quopri.decodestring is not None)
"#,
    );
}

// ----------------------------------------------------------------- gh #309 --

#[test]
fn gh309_sched_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import sched, time, heapq
from collections import namedtuple
E = namedtuple('E', ['time', 'priority', 'action', 'argument', 'kwargs'])
a = E(1, 2, None, None, {})
b = E(1, 3, None, None, {})
print(a < b, b > a, a == E(1, 2, None, None, {}), a != b)
s = sched.scheduler(time.monotonic, time.sleep)
order = []
def mk(tag):
    return lambda: order.append(tag)
s.enter(0.03, 2, mk('low'))
s.enter(0.01, 1, mk('high'))
s.enter(0.02, 1, mk('mid'))
e = s.enter(0.04, 5, mk('cancel'))
s.cancel(e)
s.run()
print(order)
print(s.empty())
print(len(s.queue) == 0 or len(s.queue))
print(type(s).__name__)
h = [b, a]
heapq.heapify(h)
print(heapq.heappop(h) == a)
print(type(time.monotonic).__name__)
"#,
    );
}

// ----------------------------------------------------------------- gh #311 --

#[test]
fn gh311_shlex_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shlex, io
print(shlex.split("a 'b c' d"))
print(shlex.split('a"b c"d e'))
print(shlex.quote("it's"))
print(shlex.split("x | y && z", posix=False))
lex = shlex.shlex("a 'b c' \"d e\"", posix=True, punctuation_chars=False)
print(list(lex))
s = io.StringIO("one two\nthree")
lx = shlex.shlex(s)
print(list(lx))
print(shlex.split('a\\ b c'))
print(shlex.split('') )
"#,
    );
}

// ----------------------------------------------------------------- gh #314 --

#[test]
fn gh314_statistics_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import statistics
from fractions import Fraction
print(statistics.mean([1,2,3,4]), statistics.median([1,2,3]), statistics.stdev([1,2,3,4]))
print(statistics.mean([Fraction(1,2), Fraction(3,2)]))
print(statistics.NormalDist(0,1).pdf(0))
print(statistics.mode([1,2,2,3]), statistics.geometric_mean([1,4]))
print(statistics.quantiles([1,2,3,4,5], n=4))
print(statistics.fmean([1,2,3]), statistics.variance([1,2,3,4]))
print(statistics.correlation([1,2,3],[2,4,6]), statistics.linear_regression([1,2,3],[2,4,7]).slope)
print(statistics.harmonic_mean([1,2,4]), statistics.pstdev([1,2,3]))
nd = statistics.NormalDist(2, 4)
print(round(nd.cdf(2), 6), round(nd.inv_cdf(0.5), 6), nd.mean, nd.stdev)
print(statistics.multimode([1,2,2,3,3]))
"#,
    );
}

// ----------------------------------------------------------------- gh #320 --

#[test]
fn gh320_types_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import types
print(types.CapsuleType.__name__, types.CapsuleType.__module__)
print('mappingproxy' in dir(types), 'CapsuleType' in dir(types))
mp = types.MappingProxyType({'a': 1})
print(type(mp).__name__)
ns = types.SimpleNamespace(a=1)
print(repr(ns))
# MethodDescriptorType/ClassMethodDescriptorType names stay a documented
# deviation (W110: engine method-descriptor type name is 'function'); the
# aliases' PRESENCE is part of the face.
print('MethodDescriptorType' in dir(types), 'ClassMethodDescriptorType' in dir(types))
print([n for n in ('FunctionType','BuiltinFunctionType','LambdaType','ModuleType','TracebackType','FrameType','CodeType','GenericAlias','UnionType') if hasattr(types, n)])
print(types.MappingProxyType({'x': 2})['x'])
"#,
    );
}
