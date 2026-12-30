//! gh661_collections_differential — RED-first regression pins for gh #661
//! (the 5 verified collections REDs: defaultdict.setdefault __missing__
//! bypass, deque +=, deque d[i]=v, OrderedDict == on dict subclasses,
//! OrderedDict empty-popitem message).
//!
//! Fixes landed in 53ef2b365 (collections co09/co14/co15/co18/co19); this
//! suite pins them against regression. Probe class:
//! .scratch/probe-collections.py (byte-exact stdout+stderr+rc vs CPython
//! 3.14; the probe's co10 row is a repr ADDRESS artifact — oracle itself
//! non-deterministic — so the pin below normalizes hex addresses on BOTH
//! sides, same policy as the gh655 suite's 28th case).
//!
//! Byte-exact differential vs CPython 3.14 (the gh655 suite pattern: run
//! the same source under both interpreters, compare stdout + exit code).

use std::process::Command;

mod common;

/// Normalize object addresses (repr of functions/instances) on both sides.
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && bytes[i + 1] == b'x' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xADDR");
                i = j;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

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
        "ap_gh661_collections_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = normalize(&String::from_utf8_lossy(&expected.stdout));
    let actual_out = normalize(&String::from_utf8_lossy(&actual.stdout));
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

/// co09: defaultdict.setdefault does NOT fire __missing__ (inherits
/// dict.setdefault; the factory answer 0 is the wrong arm).
#[test]
fn defaultdict_setdefault_bypasses_missing() {
    common::interpreter_gate();
    assert_differential(
        r#"
from collections import defaultdict
d = defaultdict(int)
d['a'] = 1
print(d.setdefault('b', 7), d['b'], d.setdefault('a', 9))
print(d.setdefault('c'))
print(d)
"#,
    );
}

/// co14: deque += extends in place and honors maxlen trimming.
#[test]
fn deque_iadd() {
    common::interpreter_gate();
    assert_differential(
        r#"
from collections import deque
d = deque([1])
d += [2, 3]
print(d)
s = deque('ab', maxlen=3)
s += 'cde'
print(s)
e = deque()
e += [9]
print(e, type(d) is deque)
"#,
    );
}

/// co15: deque index assignment writes the live backing (negative wrap;
/// out-of-range raises; iterators observe the write).
#[test]
fn deque_setitem() {
    common::interpreter_gate();
    assert_differential(
        r#"
from collections import deque
d = deque('abc')
d[0] = 'X'
print(d)
d[-1] = 'Z'
print(d)
try:
    d[5] = 'Q'
except IndexError as e:
    print('IndexError:', e)
it = iter(d)
print(next(it))
d[1] = 'M'
print(list(it), d)
"#,
    );
}

/// co18: OrderedDict == compares mapping contents (dict-subclass receivers
/// compare like dicts; order-insensitive like CPython dict.__eq__).
#[test]
fn ordereddict_eq() {
    common::interpreter_gate();
    assert_differential(
        r#"
from collections import OrderedDict
od = OrderedDict([('a', 1), ('b', 2)])
print(od == {'a': 1, 'b': 2}, od == OrderedDict([('b', 2), ('a', 1)]))
print(od == OrderedDict([('a', 1), ('b', 2)]), od != {'a': 1})
print(od == [('a', 1), ('b', 2)], {'a': 1, 'b': 2} == od)
class D(dict):
    pass
print(D(od) == od, od == D([('a', 1), ('b', 2)]))
"#,
    );
}

/// co19: OrderedDict().popitem() raises the UNPREFIXED empty message
/// (plain dict.popitem's 'popitem(): ' prefix is the other dialect).
#[test]
fn ordereddict_popitem_empty_message() {
    common::interpreter_gate();
    assert_differential(
        r#"
from collections import OrderedDict
try:
    OrderedDict().popitem()
except KeyError as e:
    print('KeyError:', e)
try:
    OrderedDict().popitem(last=False)
except KeyError as e:
    print('KeyError:', e)
d = {}
try:
    d.popitem()
except KeyError as e:
    print('KeyError:', e)
"#,
    );
}

/// co10 (artifact row): defaultdict default_factory repr — hex addresses
/// normalized on BOTH sides so the pin is deterministic; the BEHAVIOR
/// (factory consulted on missing key) is asserted exactly.
#[test]
fn defaultdict_factory_repr_addr_normalized() {
    common::interpreter_gate();
    assert_differential(
        r#"
from collections import defaultdict
d = defaultdict(lambda: 'X')
print(list(d.keys()), d.default_factory is not None)
print(d['k'])
try:
    d['missing']
except KeyError as e:
    print('KeyError:', e)
print(d)
"#,
    );
}

/// Adjacent: the collections module surface stays intact (probe co24).
#[test]
fn collections_module_surface() {
    common::interpreter_gate();
    assert_differential(
        r#"
import collections
names = ('Counter', 'defaultdict', 'deque', 'OrderedDict', 'namedtuple', 'ChainMap')
print(all(hasattr(collections, n) for n in names))
from collections import Counter, defaultdict, deque, OrderedDict, namedtuple, ChainMap
print(Counter('aa').most_common(1), ChainMap({'a': 1})['a'])
P = namedtuple('P', 'x y')
print(P(1, 2)._asdict())
"#,
    );
}
