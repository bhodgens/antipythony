//! gh #245 — dir() fidelity on builtin types and instances (differential
//! vs live CPython 3.14). dir(builtin_type) under-reported (dir(str) listed
//! 0 methods while "abc".upper() worked); dir(builtin_instance) returned []
//! entirely. Both now route through per-type FULL surfaces captured from
//! /opt/homebrew/bin/python3.14 and must be byte-exact INCLUDING dunders and
//! sorted order. Dup: gh #246 (closed against the perf/faces-batch tip,
//! whose public-only tables this commit supersedes with oracle-exact ones).
//!
//! Every probe runs the same snippet through the reference interpreter and
//! the tier-0 executor and requires byte-exact stdout.
//!
//! GATE companions: values corpus 53/53 (probes/values_corpus_gate.py),
//! method_surface_differential 42/42.

mod common;

fn run_reference(py: &str, src: &str) -> Vec<u8> {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python");
    out.stdout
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
        "probe {name}: stdout mismatch\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference),
        String::from_utf8_lossy(&ours)
    );
}

// ------------------------------------------------ dir(builtin_type), full --

#[test]
fn dir_type_str_bytes_dict() {
    common::interpreter_gate();
    check(
        "dir-type-str",
        r#"
print(len(dir(str)), sorted(dir(str)))
print(len(dir(bytes)), sorted(dir(bytes)))
print(len(dir(dict)), sorted(dir(dict)))
"#,
    );
}

#[test]
fn dir_type_int_bool_float() {
    common::interpreter_gate();
    check(
        "dir-type-int-float",
        r#"
print(len(dir(int)), sorted(dir(int)))
print(len(dir(bool)), sorted(dir(bool)))
print(len(dir(float)), sorted(dir(float)))
"#,
    );
}

#[test]
fn dir_type_range_tuple_list() {
    common::interpreter_gate();
    check(
        "dir-type-range",
        r#"
print(len(dir(range)), sorted(dir(range)))
print(len(dir(tuple)), sorted(dir(tuple)))
print(len(dir(list)), sorted(dir(list)))
"#,
    );
}

#[test]
fn dir_type_set_frozenset_bytearray() {
    common::interpreter_gate();
    check(
        "dir-type-sets",
        r#"
print(len(dir(set)), sorted(dir(set)))
print(len(dir(frozenset)), sorted(dir(frozenset)))
print(len(dir(bytearray)), sorted(dir(bytearray)))
"#,
    );
}

// --------------------------------------------- dir(builtin_instance), full --

#[test]
fn dir_inst_str_bytes_bytearray() {
    common::interpreter_gate();
    check(
        "dir-inst-str",
        r#"
print(len(dir("abc")), sorted(dir("abc")))
print(len(dir(b"ab")), sorted(dir(b"ab")))
print(len(dir(bytearray(b"x"))), sorted(dir(bytearray(b"x"))))
"#,
    );
}

#[test]
fn dir_inst_numeric() {
    common::interpreter_gate();
    check(
        "dir-inst-numeric",
        r#"
print(len(dir(1)), sorted(dir(1)))
print(len(dir(True)), sorted(dir(True)))
print(len(dir(1.5)), sorted(dir(1.5)))
"#,
    );
}

#[test]
fn dir_inst_containers() {
    common::interpreter_gate();
    check(
        "dir-inst-containers",
        r#"
print(len(dir([1])), sorted(dir([1])))
print(len(dir({"a": 1})), sorted(dir({"a": 1})))
print(len(dir({1})), sorted(dir({1})))
print(len(dir(frozenset((1,)))), sorted(dir(frozenset((1,)))))
print(len(dir((1, 2))), sorted(dir((1, 2))))
"#,
    );
}

#[test]
fn dir_inst_range_and_empties() {
    common::interpreter_gate();
    check(
        "dir-inst-range-empties",
        r#"
print(len(dir(range(3))), sorted(dir(range(3))))
print(len(dir("")), sorted(dir("")))
print(len(dir(0)), sorted(dir(0)))
print(len(dir(())), sorted(dir(())))
print(len(dir({})), sorted(dir({})))
print(len(dir([])), sorted(dir([])))
"#,
    );
}

// ---------------------------------------------- membership / spec targets --

#[test]
fn dir_membership_lands_the_issue_examples() {
    common::interpreter_gate();
    check(
        "dir-membership",
        r#"
print("upper" in dir(str), "upper" in dir(""))
print("append" in dir(list), "append" in dir([]))
print("count" in dir(range), "index" in dir(range))
print("start" in dir(range), "stop" in dir(range), "step" in dir(range))
print("hex" in dir(float), "fromhex" in dir(float), "as_integer_ratio" in dir(float))
print("bit_length" in dir(int), "from_bytes" in dir(int), "to_bytes" in dir(int))
print("add" in dir(set), "fromkeys" in dir(dict), "decode" in dir(bytes))
"#,
    );
}

#[test]
fn dir_instance_equals_type_surface() {
    common::interpreter_gate();
    // CPython: dir(instance) == dir(type) for builtins (modulo instance
    // attrs, which native instances don't carry).
    check(
        "dir-inst-eq-type",
        r#"
for v, t in (("abc", str), (b"", bytes), ([], list), ({}, dict), (set(), set),
             (frozenset(), frozenset), ((), tuple), (range(3), range),
             (1, int), (True, bool), (1.5, float), (bytearray(), bytearray)):
    print(dir(v) == dir(t), len(dir(v)))
"#,
    );
}
