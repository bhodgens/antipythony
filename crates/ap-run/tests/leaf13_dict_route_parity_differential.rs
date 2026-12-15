//! fused-loop leaf 13 differential (plans/fused-loop/CAMPAIGN.md):
//! bytecode-route dict/get op parity — tier-up must never change
//! observable behavior mid-loop.
//!
//! The tier-route leaf's R3 parity arm landed for getitem (methods::
//! subscript_get's i64-band arm riding APX_DICT_BC_I64 — the same
//! terminal the bytecode A1 arm calls). This suite pins the parity for
//! the REMAINING routes by running one probe battery under every tier
//! and kill-switch config, byte-comparing against live CPython 3.14:
//!   - get      `d.get(k[, dv])`: bytecode LoadAttrCall arm and the tree
//!              call_method/fused arms all call methods::dict_get_terminal
//!              (B1 i64 arm inside, shared knob) — one terminal, both tiers.
//!   - getitem  `d[k]`: bytecode smi arm (get_hashed, identity hash,
//!              -1 -> -2) + A1 i64 arm (get_i64_raw_arm); tree R3 arm —
//!              same terminals, same KeyError payload.
//!   - contains `k in d`: bytecode Compare-In and tree both route through
//!              interp::contains's Dict arm (hash once + contains_hashed,
//!              dict-key TypeError phrasing) — one function.
//!   - store    `d[k] = v`: bytecode StoreSubscript and tree Assign both
//!              call methods::subscript_set — one function.
//!   - delitem  `del d[k]`: the bytecode lowerer refuses Stmt::Del
//!              (lower.rs "del statement"), so the loop shape only exists
//!              on the tree route; when a del-bearing fn is in a promoted
//!              module it stays tree-dispatched — subscript_del both ways.
//!              Pinned here by the error-path battery on every tier.
//!   - error paths: KeyError payload (the key object), the dict-key
//!     TypeError phrasing through get/contains/store, del-miss KeyError.
//!
//! Configs: tier0(tree), bytecode, adaptive (tier-up + typed OSR
//! mid-loop), adaptive+APX_OSR_TYPED=0 (boxed OSR), adaptive+
//! APX_DICT_BC_I64=0, adaptive+APX_DICT_SMI_TERMINAL=0,
//! adaptive+APX_DICT_ROUTE_BULKBUILD=0, adaptive+APX_NO_FUSED_FORLOOP=1.
//! Every config must be byte-identical to the CPython reference
//! (stdout + stderr + rc).

mod common;

use std::process::Command;

const PARITY_PROBE: &str = r#"def build(n):
    d = {}
    for k in range(n):
        d[k] = k * 2
    return d

def op_get(d, n):
    t = 0
    for k in range(n):
        t += d.get(k, -1)
    return t

def op_getitem(d, n):
    t = 0
    for k in range(n):
        t += d[k]
    return t

def op_contains(d, n):
    t = 0
    for k in range(n):
        if k in d:
            t += 1
    return t

def op_store(d, n):
    for k in range(n):
        d[k + 10] = k
    return len(d)

def op_delitem(d, n):
    for k in range(n):
        del d[k]
    return len(d)

D = build(2000)
for _ in range(3):
    op_get(D, 200)
    op_getitem(D, 200)
    op_contains(D, 200)
    op_store(build(50), 50)
print(op_get(D, 2000))
print(op_getitem(D, 2000))
print(op_contains(D, 2000))
D2 = build(500)
print(op_store(D2, 500))
D3 = build(500)
print(op_delitem(D3, 500))
print("miss", op_get(D, 5))
"#;

/// Error-path battery: KeyError payloads and the dict-key TypeError
/// phrasing through every op route (get/contains/store/del), on BOTH a
/// plain loop shape and after warm loops (tier-up already fired).
const ERR_PROBE: &str = r#"d = {1: "a", "k": "b"}
try:
    d[999]
except KeyError as e:
    print("KE", repr(e.args))
try:
    d.get([1, 2])
except TypeError as e:
    print("TG", str(e))
try:
    [1, 2] in d
except TypeError as e:
    print("TC", str(e))
try:
    d[[1]]
except TypeError as e:
    print("TS", str(e))
try:
    del d[999]
except KeyError as e:
    print("TD", repr(e.args))
print(d.get(1, "D"), d.get("nope"), d.get("k"))
print(1 in d, "zz" in d)
"#;

fn probe_file(tag: &str, src: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "leaf13_parity_{}_{}_{}.py",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst),
        tag
    ));
    std::fs::write(&path, src).expect("write leaf13 probe");
    path
}

/// One differential row: run `src` under CPython and under EVERY config,
/// byte-compare (rc, stdout, stderr).
fn assert_all_configs(tag: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    common::interpreter_gate();

    let path = probe_file(tag, src);
    let expected = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn python3.14");
    let ref_block = (
        expected.status.code(),
        expected.stdout.clone(),
        expected.stderr.clone(),
    );

    let bin = common::antipythony_bin();
    let configs: &[(&str, &[(&str, &str)])] = &[
        ("tree", &[("APX_TIER", "0")]),
        ("bytecode", &[("APX_TIER", "bytecode")]),
        ("adaptive", &[("APX_TIER", "adaptive")]),
        (
            "adaptive+boxed-osr",
            &[("APX_TIER", "adaptive"), ("APX_OSR_TYPED", "0")],
        ),
        (
            "adaptive+bc-i64-off",
            &[("APX_TIER", "adaptive"), ("APX_DICT_BC_I64", "0")],
        ),
        (
            "adaptive+smi-terminal-off",
            &[("APX_TIER", "adaptive"), ("APX_DICT_SMI_TERMINAL", "0")],
        ),
        (
            "adaptive+bulkbuild-off",
            &[("APX_TIER", "adaptive"), ("APX_DICT_ROUTE_BULKBUILD", "0")],
        ),
        (
            "adaptive+no-fused-forloop",
            &[("APX_TIER", "adaptive"), ("APX_NO_FUSED_FORLOOP", "1")],
        ),
    ];
    let mut failures = Vec::new();
    for (label, env) in configs {
        let mut cmd = Command::new(&bin);
        cmd.arg("run").arg(&path);
        for (k, v) in *env {
            cmd.env(k, v);
        }
        let mut cmd2 = cmd;
        let out = common::fenced_output(&mut cmd2);
        let got = (out.status.code(), out.stdout.clone(), out.stderr.clone());
        if got != ref_block {
            failures.push(format!(
                "-- {label} rc {:?} stdout --\n{}-- {label} stderr --\n{}",
                got.0,
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&got.2),
            ));
        }
    }
    let _ = std::fs::remove_file(&path);
    assert!(
        failures.is_empty(),
        "leaf13 dict-route parity ({tag}) not byte-exact vs CPython:\n\
         -- ref rc {:?} stdout --\n{}-- ref stderr --\n{}\n{}",
        ref_block.0,
        String::from_utf8_lossy(&ref_block.1),
        String::from_utf8_lossy(&ref_block.2),
        failures.join("\n"),
    );
}

#[test]
fn leaf13_dict_route_parity_all_tiers_and_kill_switches() {
    assert_all_configs("parity", PARITY_PROBE);
}

#[test]
fn leaf13_dict_error_path_parity_all_tiers() {
    assert_all_configs("errpaths", ERR_PROBE);
}
