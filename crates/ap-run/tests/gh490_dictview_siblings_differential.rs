//! gh #490 — the #481 dict-view set-op arms covered dict_keys only. This
//! suite pins the dict_items/dict_values siblings byte-exact vs the live
//! CPython 3.14 oracle (t6 matrix from the sl-audit report).
//!
//! Semantics (3.14 live-probed, .scratch/ob/p490m.py):
//!   * dict_keys (KeysView) and dict_items (ItemsView) are FULLY set-like:
//!     & | - ^ dispatch elementwise across set/frozenset/dict/list/str and
//!     other views; each side contributes its own element kind (keys,
//!     (k,v) tuples, dict KEYS); the result is always a plain set.
//!   * dict_values (ValuesView) is NOT set-like — every op against a
//!     non-view partner raises TypeError naming the REAL view kind; it
//!     rides passively in keys/items-op-values rows through the set-like
//!     side.
//!   * non-iterable partners raise "'int' object is not iterable" inside
//!     the dunder's set() conversion (never the operand-type message).
//!
//! FIX SHAPE: crates/ap-run/src/interp.rs `dict_view_setop` — the whole
//! matrix resolves in ONE place ahead of the legacy arms and the builtin
//! dunder fallback (the fallback names the Opaque receiver 'object').

use std::process::Command;

mod common;

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh490_{}_{}.py", std::process::id(), tag));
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

const HELPERS: &str = r#"
def sr(v):
    if isinstance(v, (set, frozenset)):
        return '{' + ', '.join(sorted(repr(x) for x in v)) + '}'
    return repr(v)
def t(label, fn):
    try:
        print(label, '->', sr(fn()))
    except Exception as ex:
        print(label, '-> ' + type(ex).__name__ + ': ' + str(ex))
d1 = {'a': 1, 'b': 2}
d2 = {'b': 3, 'c': 4}
s = {1, 2, 5}
fs = frozenset({2, 5})
"#;

#[test]
fn gh490_items_view_set_ops() {
    assert_differential(
        &(HELPERS.to_string()
            + r#"
t('set and items', lambda: s & d1.items())
t('items and set', lambda: d1.items() & s)
t('items and items2', lambda: d1.items() & d2.items())
t('set or items', lambda: s | d1.items())
t('items or set', lambda: d1.items() | s)
t('items or items2', lambda: d1.items() | d2.items())
t('dict or items', lambda: d2 | d1.items())
t('items or dict', lambda: d1.items() | d2)
t('set sub items', lambda: s - d1.items())
t('items sub set', lambda: d1.items() - s)
t('items sub items2', lambda: d1.items() - d2.items())
t('items xor items2', lambda: d1.items() ^ d2.items())
t('fset and items', lambda: fs & d1.items())
t('items and fset', lambda: d1.items() & fs)
"#),
        "items_setops",
    );
}

#[test]
fn gh490_values_view_is_not_setlike() {
    assert_differential(
        &(HELPERS.to_string()
            + r#"
t('set and values', lambda: s & d1.values())
t('values and set', lambda: d1.values() & s)
t('values and fset', lambda: d1.values() & fs)
t('set or values', lambda: s | d1.values())
t('values or set', lambda: d1.values() | s)
t('values or dict', lambda: d1.values() | d2)
t('dict or values', lambda: d2 | d1.values())
t('values sub set', lambda: d1.values() - s)
t('set sub values', lambda: s - d1.values())
t('values and values2', lambda: d1.values() & d2.values())
t('values or values2', lambda: d1.values() | d2.values())
t('values xor values2', lambda: d1.values() ^ d2.values())
t('values or keys', lambda: d1.values() | d2.keys())
t('keys and values', lambda: d1.keys() & d1.values())
t('items or values', lambda: d1.items() | d2.values())
"#),
        "values_not_setlike",
    );
}

#[test]
fn gh490_keys_sibling_rows() {
    assert_differential(
        &(HELPERS.to_string()
            + r#"
t('keys xor keys2', lambda: d1.keys() ^ d2.keys())
t('set xor keys', lambda: s ^ d1.keys())
t('keys xor set', lambda: d1.keys() ^ s)
t('keys or list', lambda: d1.keys() | [1, 2])
t('list or keys', lambda: [1, 2] | d1.keys())
t('keys and list', lambda: d1.keys() & [1, 2])
t('keys sub list', lambda: d1.keys() - [1, 2])
t('keys xor items2', lambda: d1.keys() ^ d2.items())
t('keys or values', lambda: d1.keys() | d2.values())
t('keys xor int', lambda: d1.keys() ^ 7)
t('keys or int', lambda: d1.keys() | 7)
"#),
        "keys_siblings",
    );
}

#[test]
fn gh490_live_view_back_pointer() {
    // The matrix reads the LIVE <dict> back-pointer (L05 posture): a key
    // added after the view was minted shows up in every op result.
    assert_differential(
        &(HELPERS.to_string()
            + r#"
v = d1.items()
d1['z'] = 99
t('live items or set', lambda: v | s)
k = d1.keys()
del d1['a']
t('live keys sub set', lambda: k - s)
"#),
        "live_backpointer",
    );
}
