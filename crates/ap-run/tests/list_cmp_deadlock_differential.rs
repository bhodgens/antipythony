//! gh #492 (leaf sl-t1dead): the s025 pairwise list/tuple compare arms and
//! ap-obj's values_eq/values_cmp list arms held the non-reentrant PyList
//! items Mutex ACROSS the elementwise comparison recursion — a self-
//! referential list (`l.append(l)`, common in module-level caches during
//! `import scrapy`'s twisted chain) re-locked its own mutex on the same
//! thread and parked the worker forever in __psynch_mutexwait (0 CPU,
//! rc=124). The campaign turned this latent lock-discipline defect (pre-
//! existing since b553be60) into a T1-gate blocker by fixing the __main__
//! __name__ clobbering that previously fail-fasted scrapy before it could
//! reach a cyclic list ==.
//!
//! Fix shape (mirrors CPython): identity short-circuit FIRST (list
//! richcompare does `v is w -> True` before elementwise), then snapshot
//! the storages so no guard is held across reentry. Tuples are immutable —
//! no lock, no cycle possible through them.
//!
//! Differential pins vs live CPython 3.14: every row must produce
//! byte-identical stdout AND exit code; pre-fix, the cyclic rows HANG
//! (the harness timeout fails the test) instead of diverging.

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

mod common;

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

fn run_reference(py: &str, src: &str) -> (Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-lcd-{}-{}",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("list_cmp_deadlock_differential.rs: mkdir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("list_cmp_deadlock_differential.rs: write");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.status.code().unwrap_or(-1))
}

fn run_aprun(src: &str) -> (Vec<u8>, i32) {
    let (out, _err, code) = common::run_aprun_eval(src);
    (out, code)
}

fn assert_differential(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let (ref_out, ref_exit) = run_reference(py, src);
    let (ap_out, ap_exit) = run_aprun(src);
    assert_eq!(
        String::from_utf8_lossy(&ap_out),
        String::from_utf8_lossy(&ref_out),
        "{name}: stdout diverges from CPython 3.14\n--- source ---\n{src}"
    );
    assert_eq!(
        ap_exit, ref_exit,
        "{name}: exit code diverges\n--- source ---\n{src}"
    );
}

// ===========================================================================
// gh #492 core: the deadlock rows (pre-fix these HANG)
// ===========================================================================

#[test]
fn cyclic_list_self_eq() {
    assert_differential(
        "cyclic_list_self_eq",
        "l = []\nl.append(l)\nprint(l == l)\n",
    );
}

#[test]
fn cyclic_list_self_ne() {
    assert_differential(
        "cyclic_list_self_ne",
        "l = []\nl.append(l)\nprint(l != l)\n",
    );
}

#[test]
fn cyclic_list_self_lt() {
    // ordering arm: the interp.rs user-elem snapshot site and ap-obj
    // values_cmp both held guards across recursion pre-fix.
    assert_differential(
        "cyclic_list_self_lt",
        "l = []\nl.append(1)\nprint(l < l)\n",
    );
}

#[test]
fn cyclic_list_self_le() {
    assert_differential(
        "cyclic_list_self_le",
        "l = []\nl.append(l)\nprint(l <= l)\n",
    );
}

#[test]
fn cyclic_list_nested_eq() {
    // equality through a nesting level (the values_eq recursion shape).
    assert_differential(
        "cyclic_list_nested_eq",
        "inner = []\nouter = [inner, 1]\ninner.append(outer)\nprint(outer == outer)\nprint([1, outer] == [1, outer])\n",
    );
}

#[test]
fn shared_list_operand_eq() {
    // x is y by sharing (aliasing, not self-reference): identity arm.
    assert_differential(
        "shared_list_operand_eq",
        "a = [1, [2], 3]\nb = a\nb.append(a)\nprint(a == b)\nprint(len(a) == len(b))\n",
    );
}

#[test]
fn list_in_tuple_eq() {
    // tuple-vs-list pairwise arm with a cyclic list element.
    assert_differential(
        "list_in_tuple_eq",
        "l = [1]\nl.append(l)\nprint((l, 2) == (l, 2))\nprint([1, 2] == (1, 2))\n",
    );
}

// ===========================================================================
// non-regression: the s025 elementwise-eq semantics the fix must preserve
// ===========================================================================

#[test]
fn pairwise_eq_still_deep() {
    assert_differential(
        "pairwise_eq_still_deep",
        "m = [1, [2, 3], 'x']\nn = [1, [2, 3], 'x']\nprint(m == n)\nprint(m == [1, [2, 4], 'x'])\nprint([] == [])\nprint([[]] == [[]])\n",
    );
}

#[test]
fn dataclass_elementwise_eq() {
    // the s025 wall this arm was added for: user __eq__ must dispatch
    // through the list recursion.
    assert_differential(
        "dataclass_elementwise_eq",
        "from dataclasses import dataclass\n@dataclass\nclass P:\n    x: int\nprint([P(1)] == [P(1)])\nprint([P(1)] == [P(2)])\n",
    );
}

#[test]
fn ordering_still_works() {
    assert_differential(
        "ordering_still_works",
        "print([1, 2] < [1, 3])\nprint([1, 2] < [2])\nprint([] < [[]])\nprint((1, [2]) > (1, [1]))\n",
    );
}
