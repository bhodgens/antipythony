//! gh #457 — `tuple(dict_view)` / `tuple(deque)` and the Opaque type-name
//! face, byte-exact differential vs the live CPython 3.14 oracle.
//!
//! The wall (T4 leading, leaf-05 gate): `builtin_tuple`'s Opaque arm drained
//! only `<values>`/`<payload>` snapshot attrs, so LIVE dict views (parking
//! ONLY the `<dict>` back-pointer since L05 memperf) and `deque` (parking
//! `<items>`) raised `TypeError: 'object' object is not iterable` — while
//! list()/iter()/len()/for all worked. Fix shape per the verdict: the arm
//! now FALLS THROUGH to the central `iterable_of` (whose Opaque route drives
//! `native_iter`'s dict-view/deque arms), so tuple/sum/unpack/`*`-args
//! inherit view iteration in ONE place; and the Opaque `type_name()` reports
//! the real names (dict_keys/dict_values/dict_items/deque) so both the
//! error text and `type(x).__name__` match CPython.
//!
//! GATE: >=8 differential cases, stdout byte-exact vs the oracle.

use std::process::Command;

mod common;

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh457_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

#[test]
fn gh457_tuple_live_dict_views() {
    assert_differential(
        r"
d = {'a': 1, 'b': 2, 'c': 3}
print(tuple(d.keys()))
print(tuple(d.values()))
print(tuple(d.items()))
print(list(d.keys()), list(d.values()), list(d.items()))
print(len(d.keys()), len(d.values()), len(d.items()))
print(bool(d.keys()), bool({}.keys()))
",
        "tuple_views",
    );
}

#[test]
fn gh457_dict_view_type_names_and_reprs() {
    assert_differential(
        r"
d = {'x': 1, 'y': 2}
for v in (d.keys(), d.values(), d.items()):
    print(type(v).__name__, repr(v), type(v))
",
        "view_names",
    );
}

#[test]
fn gh457_iter_unpack_inheritance() {
    // iter()/unpack/`*`-args all inherit the central native_iter route.
    assert_differential(
        r"
d = {'a': 1, 'b': 2}
kv = d.keys()
print(tuple(iter(kv)))
print(*kv)
print([*kv])
iv = d.items()
a, b = iv
print(a, b)
print(sorted(d.keys(), reverse=True))
print(set(d.keys()) == set(d))
",
        "inherit",
    );
}

#[test]
fn gh457_sum_and_consumers() {
    assert_differential(
        r"
d = {1: 10, 2: 20, 3: 30}
print(sum(d.values()))
print(sum(d.keys()))
import functools
print(functools.reduce(lambda x, y: x * y, d.keys()))
print([k for k in d.keys()])
print(frozenset(d.keys()), len(frozenset(d.items())))
",
        "sum",
    );
}

#[test]
fn gh457_deque_tuple_and_names() {
    assert_differential(
        r"
import collections
dq = collections.deque([1, 2, 3])
print(tuple(dq), list(dq), len(dq))
print(type(dq).__name__, repr(dq))
dq2 = collections.deque(maxlen=2)
print(tuple(dq2), repr(dq2), type(dq2).__name__)
print(tuple(collections.deque({'a': 1, 'b': 2}.values())))
print(collections.deque(tuple(collections.deque([4, 5]))))
",
        "deque",
    );
}

#[test]
fn gh457_dynamic_live_view() {
    // Live views track dict mutations through the cursor route (tuple()
    // drains the SAME iterator list() does).
    assert_differential(
        r"
d = {'a': 1}
kv = d.keys()
d['b'] = 2
print(tuple(kv))
print(list(kv) == tuple(kv))
",
        "dynamic",
    );
}

#[test]
fn gh457_error_text_real_type_names() {
    // Non-iterable Opaques keep CPython's TypeError shape with the REAL
    // name (pre-fix every Opaque flattened to 'object').
    assert_differential(
        r"
class Foo: pass
try:
    tuple(Foo())
except TypeError as e:
    print(e)
try:
    iter(Foo())
except TypeError as e:
    print(e)
import collections
od = collections.OrderedDict
try:
    tuple(object.__new__(type('T', (), {})))
except TypeError as e:
    print(e)
",
        "errtext",
    );
}

#[test]
fn gh457_isinstance_views_unchanged() {
    // The type-name shift must not break the s016 ABC views hooks.
    assert_differential(
        r"
import collections.abc as abc
d = {'a': 1}
print(isinstance(d.keys(), abc.KeysView), isinstance(d.values(), abc.ValuesView))
print(isinstance(d.items(), abc.ItemsView), isinstance(d.keys(), abc.Set))
print(isinstance(d.keys(), abc.Collection))
",
        "abc",
    );
}
