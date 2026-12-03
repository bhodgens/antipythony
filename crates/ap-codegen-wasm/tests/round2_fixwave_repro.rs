//! Round-2 codegen fixwave repro pins (2026-12-01, issues #159/#160/#161/
//! #162/#163/#167/#168 + CG-L3/CG-L10). SOURCE-ONLY LEAF: written but NOT
//! executed — the host load policy forbade cargo/build/test during this
//! wave; the orchestrator builds and runs this at the merge gate.
//!
//! Expected values are CPython 3.14 semantics per the audit report
//! (.hermes/audits/2026-12-01-round2-codegen-report.md). Each row is
//! designed to FAIL on the pre-fix tree (bdd2b191) and PASS on the fixed
//! tree, driving ONLY paths whose state transitions the fix touches (no
//! reliance on unrun planner fall-through behaviour). Harness mirrors
//! bughunt_wasmfix.rs exactly (same imports/flow: ap_parse::lower_source ->
//! ap_codegen_wasm::lower_module -> ap_host::run).

const CASES: &[(&str, &str, &str, i32)] = &[
    // ------------------------------------------------------------------
    // #159 (CG-M2): try/except/else/finally — an exception raised in the
    // ELSE must NOT be caught by the except clauses; the finally still
    // runs, then the ValueError propagates.
    // PRE-FIX: `except ValueError` printed 'caught' and exit 0 (the merged
    // body put the else inside the handler-guarded region).
    (
        "m2_else_raise_not_caught_by_except",
        "try:\n    x = 1\nexcept ValueError:\n    print('caught')\nelse:\n    raise ValueError('from else')\nfinally:\n    print('fin')\n",
        "fin\n",
        1,
    ),
    // #159 companion: the else still runs on the clean path, finally once.
    (
        "m2_else_runs_on_clean_with_finally",
        "try:\n    x = 1\nexcept ValueError:\n    print('caught')\nelse:\n    print('else ran')\nfinally:\n    print('fin')\n",
        "else ran\nfin\n",
        0,
    ),
    // #159 companion: a MATCHED handler skips the else (Br(2) over the
    // $else-wrap), finally once. (Passes pre-fix too — regression guard.)
    (
        "m2_matched_handler_skips_else",
        "try:\n    raise ValueError('x')\nexcept ValueError:\n    print('caught')\nelse:\n    print('NO')\nfinally:\n    print('fin')\n",
        "caught\nfin\n",
        0,
    ),
    // ------------------------------------------------------------------
    // #160 (CG-M3): the return OPERAND is evaluated before the pending
    // finalbodies. PRE-FIX printed B then A (side() ran after the finally).
    (
        "m3_return_operand_evaluated_before_finally",
        "def side():\n    print('A')\n    return 1\ndef f():\n    try:\n        return side()\n    finally:\n        print('B')\nprint(f())\n",
        "A\nB\n1\n",
        0,
    ),
    // #160 companion: nested fin bodies run innermost-first AFTER the
    // operand, and the stashed value survives the finalbodies (which
    // clobber TEMP_LOCAL_A/B/S).
    (
        "m3_nested_finally_order",
        "def side():\n    print('s')\n    return 7\ndef f():\n    try:\n        try:\n            return side()\n        finally:\n            print('inner')\n    finally:\n        print('outer')\nprint(f())\n",
        "s\ninner\nouter\n7\n",
        0,
    ),
    // ------------------------------------------------------------------
    // #161 (CG-M4): fraction digits DROPPED past the 18-significant-digit
    // budget must not decrement the decimal exponent.
    // PRE-FIX: float('0.10000000000000000001') -> 0.001 (100x small),
    //          float('123456789012345678.9') -> 1.2345678901234568e+16.
    (
        "m4_float_frac_budget_exponent",
        "print(float('0.10000000000000000001'))\nprint(float('123456789012345678.9'))\n",
        "0.1\n1.2345678901234568e+17\n",
        0,
    ),
    // #161 companion: leading-zero fraction digits ARE positional (kept,
    // e decrements) — 0.01/0.001 must stay exact; plain values unaffected.
    (
        "m4_float_leading_zeros_and_plain",
        "print(float('0.01'))\nprint(float('0.001'))\nprint(float('0.1'))\nprint(float('123.456'))\nprint(float('1.5e3'))\nprint(float('12345678901234567.8'))\n",
        "0.01\n0.001\n0.1\n123.456\n1500.0\n1.2345678901234568e+16\n",
        0,
    ),
    // ------------------------------------------------------------------
    // #162 (CG-M5): `<<` must promote to the bigint when the i64 result
    // does not hold. PRE-FIX: 1 << 64 printed 1, 1 << 100 printed
    // 1099511627776 (i64.shl masks the count mod 64).
    (
        "m5_lshift_overflow_promotes",
        "print(1 << 100)\nprint(1 << 64)\nprint(3 << 62)\nprint(1 << 62)\nprint(1 << 3)\n",
        "1267650600228229401496703205376\n18446744073709551616\n13835058055282163712\n4611686018427387904\n8\n",
        0,
    ),
    // #162 companion: exact smi rows stay smi (no over-reject), zero and
    // in-range negatives unaffected; 1 << 63 = 2**63 DOESN'T fit i64 (the
    // smi arm would print -9223372036854775808) -> must promote.
    (
        "m5_lshift_exact_rows",
        "print(-1 << 40)\nprint(0 << 100)\nprint(5 << 10)\nprint(1 << 63)\n",
        "-1099511627776\n0\n5120\n9223372036854775808\n",
        0,
    ),
    // ------------------------------------------------------------------
    // #163 (CG-M6): gen.throw on a NOT-STARTED generator must park it
    // CLOSED. PRE-FIX: the later next() printed 'started' and yielded 1.
    (
        "m6_throw_not_started_closes_gen",
        "def g():\n    print('started')\n    yield 1\n\nout = []\ngen = g()\ntry:\n    gen.throw(ValueError('boom'))\nexcept ValueError as e:\n    out.append('caught ' + str(e))\ntry:\n    out.append(str(next(gen)))\nexcept StopIteration:\n    out.append('stopped')\nprint(out)\n",
        "['caught boom', 'stopped']\n",
        0,
    ),
    // ------------------------------------------------------------------
    // #167 (CG-A1), wrapper-scope pin: a throw at a park inside the
    // SECOND sequential try must dispatch THAT try's handler. PRE-FIX the
    // close chain used the first wrapper only (KeyError fell through its
    // ValueError clause and re-raised out of the frame).
    (
        "a1_second_wrapper_span_dispatch",
        "def g():\n    try:\n        print('w1 body')\n    except ValueError:\n        print('A')\n    try:\n        y = yield 2\n    except KeyError:\n        yield 'B'\n    yield 'end'\n\nout = []\ngen = g()\nout.append(next(gen))\nout.append(gen.throw(KeyError('k')))\nprint(out)\n",
        "w1 body\n[2, 'B']\n",
        0,
    ),
    // #167 (CG-A1), per-handler pin: two PARK-YIELD clauses in one
    // wrapper — the throw must stage the MATCHED clause's own prefix seg.
    // PRE-FIX both clauses dispatched the FIRST handler's prefix, so
    // throw(KeyError) returned 'V' instead of 'K'.
    (
        "a1_per_handler_prefix",
        "def g():\n    try:\n        x = yield 1\n    except ValueError:\n        yield 'V'\n    except KeyError:\n        yield 'K'\n    yield 'z'\n\ngen = g()\nprint(next(gen))\nprint(gen.throw(KeyError('k')))\n",
        "1\nK\n",
        0,
    ),
    // ------------------------------------------------------------------
    // CG-L3: str()/print() of a bigint past CPython's 4300-digit
    // int->str limit must raise CPython's limit ValueError instead of
    // scribbling over the LIMB_SCRATCH/DIGIT_SCRATCH regions (pre-fix
    // printed garbage / walked the cursor under the scratch floor).
    // 2**20000: bitlen 20001 -> CPython's digit estimate (20001*1233>>12)
    // + 1 = 6021 (matches its true digit count; the MESSAGE carries the
    // estimate, exactly as CPython's does). 2**14000 stays UNDER the
    // limit (est 4215) and must still render EXACTLY (4215 digits).
    (
        "l3_bigint_str_limit",
        "x = 2 ** 20000\ntry:\n    s = str(x)\n    print('NO LIMIT', len(s))\nexcept ValueError as e:\n    print('VE', str(e))\nprint(len(str(2 ** 14000)))\n",
        "VE Exceeds the limit (4300 digits) for integer string conversion; use sys.set_int_max_str_digits() to increase the limit\n4215\n",
        0,
    ),
    // ------------------------------------------------------------------
    // CG-L10: the int() ValueError message carries the repr-ESCAPED body
    // (newline -> backslash-n, backslash -> doubled, tab -> backslash-t)
    // instead of the raw bytes embedded pre-fix.
    //   int('a\nb'):  real newline in the string -> message shows a\nb
    //   int('c\\d'):   real backslash -> message shows c\\d
    //   int('\t'):    real tab -> message shows \t
    (
        "l10_int_repr_escaping",
        "try:\n    int('a\\nb')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('c\\\\d')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('\\t')\nexcept ValueError as e:\n    print(e)\n",
        "invalid literal for int() with base 10: 'a\\nb'\ninvalid literal for int() with base 10: 'c\\\\d'\ninvalid literal for int() with base 10: '\\t'\n",
        0,
    ),
];

#[test]
fn round2_fixwave_repro_pins() {
    let mut passed = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (name, src, want_stdout, want_exit) in CASES {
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
                        want_stdout, want_exit, out.stdout, out.exit_code,
                    ));
                }
            }
            Err(e) => failures.push(format!("{name}: host error {e}")),
        }
    }

    // #168 (CG-A2): a class statement inside a generator must be REJECTED
    // at scan (CodegenError::Unsupported — the #168 gate) and never reach
    // the planner's fail_closed_gen panic. Pre-fix: Unsupported never
    // fires; the panic path is unwrapped here so the pin FAILS rather than
    // aborting the suite on the pre-fix tree... (a panic IS a test failure
    // — acceptable signal either way).
    {
        let src = "def g():\n    class C:\n        x = 1\n    yield C.x\n";
        let (module, _scope) = ap_parse::lower_source(src).expect("parse");
        match ap_codegen_wasm::lower_module(&module) {
            Err(e) if format!("{e:?}").contains("class statement in a generator") => {
                passed += 1;
            }
            Err(e) => failures.push(format!(
                "a2_class_in_gen_rejected: rejected with the WRONG reason {e:?}"
            )),
            Ok(_) => failures.push(
                "a2_class_in_gen_rejected: lowered without error — the scan gate is not \
                 firing (the planner fail_closed_gen panics on this shape: LOWER-PANIC \
                 contract violation, issue #168)"
                    .to_string(),
            ),
        }
    }

    eprintln!(
        "round2_fixwave_repro: {} passed, {} failed (of {})",
        passed,
        failures.len(),
        CASES.len() + 1,
    );
    assert!(
        failures.is_empty(),
        "round2 fixwave repro failures vs CPython 3.14 semantics:\n{}",
        failures.join("\n")
    );
}
