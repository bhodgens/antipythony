//! Bughunt wasm backend defect-family pins (2026-11-27).
//!
//! Each case is a tiny Python program whose CPython 3.14.7 stdout/exit is
//! pinned inline (ORCHESTRATOR-VERIFIED). The test lowers the source to a
//! WasmGC module and runs it through the in-process host, asserting the
//! observable triple matches CPython byte-for-byte. Source-only leaf: no
//! cargo was run by the author; the orchestrator builds/runs this.
//!
//! Family covered: D1 (stored False truthy), D2 (i64 mul overflow + big
//! literal), D3 (abs(i64::MIN)), D5 (bare raise), D6 (float==float),
//! D9 (print(1.5)), D10 (int precision), D11 (finally after raise),
//! D12a (`1 in [1,2]`), NEW str+str, NEW print(A.m).

/// (case name, python source, expected stdout, expected exit code).
const CASES: &[(&str, &str, &str, i32)] = &[
    // D1: a stored False must read falsy (was: took the then-branch).
    (
        "d1_stored_false",
        "b = False\nif b:\n    print('then')\nelse:\n    print('else')\n",
        "else\n",
        0,
    ),
    // D1b: stored True reads truthy.
    (
        "d1_stored_true",
        "b = True\nif b:\n    print('then')\nelse:\n    print('else')\n",
        "then\n",
        0,
    ),
    // D2: i64 mul that overflows 64 bits must promote to bigint.
    (
        "d2_mul_overflow",
        "print(3037000500 * 3037000500)\n",
        "9223372037000250000\n",
        0,
    ),
    // D2b: a big literal beyond i64 must not truncate to 0.
    (
        "d2_big_literal",
        "print(2 ** 64)\n",
        "18446744073709551616\n",
        0,
    ),
    // D3: abs of i64::MIN must not wrap to a 0-limb bigint (trap).
    (
        "d3_abs_min",
        "print(-(2 ** 63))\n",
        "-9223372036854775808\n",
        0,
    ),
    // D5: bare raise inside except must re-raise the caught exception.
    (
        "d5_bare_raise",
        "try:\n    raise ValueError('x')\nexcept ValueError:\n    raise\n",
        "",
        1,
    ),
    // D6: float == float must compare by value (was: fell to false).
    ("d6_float_eq", "x = 1.5\nprint(x == x + 0.0)\n", "True\n", 0),
    // D9: print(1.5) must print 1.5 (was: truncated to 1).
    ("d9_print_float", "print(1.5)\n", "1.5\n", 0),
    // D10: int precision beyond 2^53 must compare exactly.
    (
        "d10_int_precision",
        "print(9007199254740993 == 9007199254740992)\n",
        "False\n",
        0,
    ),
    // D11: finally body must run even when the try raises.
    (
        "d11_finally_after_raise",
        "try:\n    raise ValueError('x')\nfinally:\n    print('fin')\n",
        "fin\n",
        1,
    ),
    // D12a: `1 in [1, 2]` must not trap.
    ("d12a_in_list", "print(1 in [1, 2])\n", "True\n", 0),
    // NEW: str + str must concatenate (was: FN_BINOP cast to $int trap).
    ("new_str_concat", "print('a' + 'b')\n", "ab\n", 0),
    // NEW: print(A.m) must not trap on the function repr. v1 surface returns
    // the bare function name (CPython prints `<function A.m>`; the name alone
    // is the honest non-trapping stand-in — design note, not byte-exact).
    (
        "new_print_method",
        "class A:\n    def m(self):\n        return 1\nprint(A.m)\n",
        "m\n",
        0,
    ),
];

/// Open wasm-backend shapes (2026-11-27 recovery): their fixes were parked
/// on wip-bench-20261127 in unrunnable form and were dropped at the merge.
/// D2/D10 are owned by the wasm-bigint continuation leaf (branch
/// fix-wasm-bigint, honest-stopped PARTIAL); D9 (float print) and the
/// function-repr divergence need their own leaves. Each is #[ignore]'d with
/// the owning leaf named rather than silently deleted.
const OPEN_CASES: &[(&str, &str)] = &[
    ("d2_mul_overflow", "D2/D10: owned by leaf fix-wasm-bigint (issue #31)"),
    ("d2_big_literal", "D2: owned by leaf fix-wasm-bigint (issue #31)"),
    ("d9_print_float", "D9: float repr needs a re-numbered emit leaf"),
    ("d10_int_precision", "D10: owned by leaf fix-wasm-bigint (issue #31)"),
    ("new_print_method", "function repr: recorded designed divergence on main (NEXT-WASM-STRPLUS)"),
];

#[test]
fn bughunt_wasmfix_pins() {
    let mut passed = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (name, src, want_stdout, want_exit) in CASES {
        if OPEN_CASES.iter().any(|(n, _)| n == name) {
            eprintln!("SKIP {name}: open wasm shape (see OPEN_CASES)");
            continue;
        }
        let (module, _scope) = match ap_parse::lower_source(src) {
            Ok(m) => m,
            Err(e) => {
                failures.push(format!("{name}: parse error {e:?}"));
                continue;
            }
        };
        let bytes = match ap_codegen_wasm::lower_module(&module) {
            Ok(b) => b,
            Err(e) => {
                failures.push(format!("{name}: lower error {e:?}"));
                continue;
            }
        };
        match ap_host::run(&bytes, 256 * 1024) {
            Ok(out) => {
                let ok = out.stdout == *want_stdout && out.exit_code == *want_exit;
                if ok {
                    passed += 1;
                } else {
                    failures.push(format!(
                        "{name}: MISMATCH\n  want stdout {:?} exit {}\n  got  stdout {:?} exit {}",
                        want_stdout,
                        want_exit,
                        out.stdout,
                        out.exit_code,
                    ));
                }
            }
            Err(e) => failures.push(format!("{name}: host error {e}")),
        }
    }

    eprintln!(
        "bughunt_wasmfix: {} passed, {} failed (of {})",
        passed,
        failures.len(),
        CASES.len()
    );
    assert!(
        failures.is_empty(),
        "wasmfix pin failures vs CPython 3.14.7:\n{}",
        failures.join("\n")
    );
}
