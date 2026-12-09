//! gh #266 — the FUSED `d.get` unhashable-key TypeError divergence.
//!
//! The fused dispatch arms (tree-tier issue-#39 arm in interp.rs, the
//! bytecode LoadAttrCall fast arm, the tier-1 jit_hook seam) ran the raw
//! `PyDict::get(&k).unwrap_or(dv)` terminal. `Dict::get` SILENTLY swallows
//! an unhashable key (`hash_of` Err -> None -> default), while CPython
//! raises from `dict.get` via `PyObject_Hash` with the dict-key phrasing:
//!
//!   TypeError: cannot use 'list' as a dict key (unhashable type: 'list')
//!
//! The generic composed route (attr mint -> call_method's (Dict, "get")
//! arm) rides the same `Dict::get` and had the same disease; the fix is
//! at the shared terminal (`dict_get_terminal`) so all four routes agree.
//! The tree subscript/contains raise shape (`interp.rs` contains arm,
//! V043) is the byte-exact reference for outer/inner type naming.
//!
//! Differential vs live CPython 3.14 (`/opt/homebrew/bin/python3.14`,
//! absolute path per repo policy). >= 6 cases: list/dict/set keys,
//! fused + composed routes, tree tier + bytecode tier, 1-arg and
//! default-arg shapes.

mod common;

fn run_reference(py: &str, src: &str) -> Vec<u8> {
    std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python")
        .stdout
}

fn run_aprun(src: &str) -> Vec<u8> {
    let (out, _err, _code) = common::run_aprun_eval(src);
    out
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let reference = run_reference(py, src);
    let ours = run_aprun(src);
    assert_eq!(
        reference,
        ours,
        "gh266 {name}: stdout mismatch\n-- expected --\n{}-- actual --\n{}",
        String::from_utf8_lossy(&reference),
        String::from_utf8_lossy(&ours),
    );
}

/// One loop variable per probe: the tree fused arm re-evaluates the
/// receiver Name per call, so a fresh case function per tier keeps the
/// gate honest (and the fixture hoists keep each case small).
const HARNESS: &str = r#"
def probe(d, k):
    try:
        d.get(k)
    except TypeError as e:
        return str(e)
    return None

def probe_default(d, k, dv):
    try:
        d.get(k, dv)
    except TypeError as e:
        return str(e)
    return None

def probe_composed(d, k):
    # first-class bound method: the COMPOSED route (attr mint + call),
    # the route the fused arm shadows — must raise the same text.
    g = d.get
    try:
        g(k)
    except TypeError as e:
        return str(e)
    return None
"#;

#[test]
fn gh266_fused_tree_tier_unhashable_keys() {
    check(
        "fused_tree_list",
        &format!(
            "{HARNESS}\nd = {{'a': 1}}\nprint(probe(d, []))\nprint(probe_default(d, [], 'x'))"
        ),
    );
    check(
        "fused_tree_dict",
        &format!("{HARNESS}\nd = {{'a': 1}}\nprint(probe(d, {{}}))"),
    );
    check(
        "fused_tree_set",
        &format!("{HARNESS}\nd = {{'a': 1}}\nprint(probe(d, set()))"),
    );
    check(
        "fused_tree_tuple_with_list",
        &format!(
            "{HARNESS}\nd = {{'a': 1}}\nprint(probe(d, (1, [2])))\nprint(probe_default(d, (1, [2]), None))"
        ),
    );
}

#[test]
fn gh266_composed_route_unhashable_keys() {
    check(
        "composed_list",
        &format!("{HARNESS}\nd = {{'a': 1}}\nprint(probe_composed(d, []))"),
    );
    check(
        "composed_set",
        &format!("{HARNESS}\nd = {{'a': 1}}\nprint(probe_composed(d, set()))"),
    );
}

#[test]
fn gh266_tree_tier_no_regression_hashable() {
    check(
        "tree_hashable",
        &format!(
            "{HARNESS}\nd = {{'a': 1, (): 2}}\nprint(probe(d, 'a'), probe(d, 'zz'), probe(d, ()), probe_default(d, 'nope', 7), probe_composed(d, 'a'))"
        ),
    );
}
