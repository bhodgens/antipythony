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
//! D12a (`1 in [1,2]`), NEW str+str, Dnew3 function repr (masked address,
//! class-qualified name, per-object identity distinctness).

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
    // D9: print(1.5) must print 1.5 (was: truncated to 1 — the py_str
    // float arm went through int_to_str(trunc(v))). FN_FLOAT_REPR (87).
    ("d9_print_float", "print(1.5)\n", "1.5\n", 0),
    // D9: the rest of the pinned float slice (kept green by leaf i43, which
    // replaced the fixed-decimal driver with shortest-round-trip Dragon4).
    ("d9_float_two", "print(2.0)\n", "2.0\n", 0),
    ("d9_float_half", "print(0.5)\n", "0.5\n", 0),
    ("d9_float_negative", "print(-3.25)\n", "-3.25\n", 0),
    (
        "d9_float_dyadic",
        "print(0.25)\nprint(-0.125)\nprint(0.0625)\n",
        "0.25\n-0.125\n0.0625\n",
        0,
    ),
    // D9/i43: shortest-round-trip repr (Dragon4 shortest mode) — 123.456 and
    // 1.1 print their shortest repr, not the double's long exact expansion.
    (
        "d9_float_shortest_literal",
        "print(123.456)\nprint(1.1)\nprint(1234567890.0)\n",
        "123.456\n1.1\n1234567890.0\n",
        0,
    ),
    // D9: IEEE specials by bit pattern (nan via 0.0 * inf — `float('nan')`
    // needs the float() builtin, outside this pin's surface).
    (
        "d9_float_special",
        "print(1e400)\nprint(-1e400)\nprint(0.0 * 1e400)\n",
        "inf\n-inf\nnan\n",
        0,
    ),
    (
        "d9_float_div",
        "print(1.0 / 3.0)\nprint(7.0 / 2.0)\n",
        "0.3333333333333333\n3.5\n",
        0,
    ),
    // ---- leaf i43 (issue #43): shortest round-trip + CPython notation ----
    // Plain notation (no exponent): the class that a fixed-decimal expansion
    // gets wrong (1.2 -> 1.1999999999999999 before this leaf).
    (
        "i43_float_plain_shortest",
        "print(1.2)\nprint(2.2)\nprint(2.675)\nprint(3.14159)\nprint(0.1)\nprint(0.2)\nprint(0.3)\nprint(0.30000000000000004)\nprint(1.0000000000000002)\n",
        "1.2\n2.2\n2.675\n3.14159\n0.1\n0.2\n0.3\n0.30000000000000004\n1.0000000000000002\n",
        0,
    ),
    // Plain notation at the top/bottom of CPython's plain range: k <= 16 keeps
    // 1e15 plain ("1000000000000000.0") and -4 < k keeps 1e-4 plain.
    (
        "i43_float_plain_range",
        "print(1e15)\nprint(1e-4)\nprint(0.0001234)\nprint(123456789012345.0)\nprint(9007199254740993.0)\nprint(2.220446049250313e-16)\n",
        "1000000000000000.0\n0.0001\n0.0001234\n123456789012345.0\n9007199254740992.0\n2.220446049250313e-16\n",
        0,
    ),
    // e-notation, positive exponent: k > 16 -> d[.ddd]e+NN with >= 2 digits.
    (
        "i43_float_enotation_pos",
        "print(1e16)\nprint(1e300)\nprint(1.5e300)\nprint(1.7976931348623157e308)\nprint(123456789012345678.0)\n",
        "1e+16\n1e+300\n1.5e+300\n1.7976931348623157e+308\n1.2345678901234568e+17\n",
        0,
    ),
    // e-notation, negative exponent: k <= -4 -> d[.ddd]e-NN (zero-padded).
    (
        "i43_float_enotation_neg",
        "print(1e-5)\nprint(1e-300)\nprint(-1e-7)\n",
        "1e-05\n1e-300\n-1e-07\n",
        0,
    ),
    // Subnormals (binary exponent pinned at -1074; exact bignum path).
    (
        "i43_float_subnormal",
        "print(5e-324)\nprint(1e-323)\nprint(4.9406564584124654e-324)\nprint(1e-320)\n",
        "5e-324\n1e-323\n5e-324\n1e-320\n",
        0,
    ),
    // Signed zero keeps the sign (both spellings), and the smallest normal.
    (
        "i43_float_signed_zero",
        "print(-0.0)\nprint(0.0)\nprint(0.0 - 0.0)\nprint(-1.0 * 0.0)\n",
        "-0.0\n0.0\n0.0\n-0.0\n",
        0,
    ),
    // Specials through the bit-pattern arms (NaN/Inf never reach the digits).
    (
        "i43_float_specials",
        "print(1e400)\nprint(-1e400)\nprint(0.0 * 1e400)\n",
        "inf\n-inf\nnan\n",
        0,
    ),
    // D10: int precision beyond 2^53 must compare exactly.
    (
        "d10_int_precision",
        "print(9007199254740993 == 9007199254740992)\n",
        "False\n",
        0,
    ),
    // D11: finally body must run even when the try raises (unhandled
    // exception path — the parked half of the finding already covered by
    // emit_try_finally's try_table catch).
    (
        "d11_finally_after_raise",
        "try:\n    raise ValueError('x')\nfinally:\n    print('fin')\n",
        "fin\n",
        1,
    ),
    // D11: ...and on the NORMAL path (was: skipped entirely — the shape had
    // only the exception-path copy, so `try: print('body') finally: print`
    // never printed fin).
    (
        "d11_finally_normal",
        "try:\n    print('body')\nfinally:\n    print('fin')\nprint('after')\n",
        "body\nfin\nafter\n",
        0,
    ),
    // D11: ...and after a MATCHED handler (the handler Br exits $out inside
    // the try_table region; the normal-path copy must run — once).
    (
        "d11_finally_handled",
        "try:\n    raise ValueError('x')\nexcept ValueError:\n    print('caught')\nfinally:\n    print('fin')\nprint('after')\n",
        "caught\nfin\nafter\n",
        0,
    ),
    // D11: nested try/finally on the unhandled path: inner then outer, once
    // each, then the rethrow.
    (
        "d11_finally_nested",
        "try:\n    try:\n        raise ValueError('x')\n    finally:\n        print('inner-fin')\nfinally:\n    print('outer-fin')\n",
        "inner-fin\nouter-fin\n",
        1,
    ),
    // D11: an exception raised inside a handler still runs the finally
    // exactly once before it propagates.
    (
        "d11_finally_handler_raises",
        "try:\n    raise ValueError('x')\nexcept ValueError:\n    raise TypeError('y')\nfinally:\n    print('fin')\n",
        "fin\n",
        1,
    ),
    // D11: `return` in the body runs the finalbody before the wasm return
    // (ctx.fin_bodies inlining) — must not double-run with the new copy.
    (
        "d11_finally_return",
        "def f():\n    try:\n        return 1\n    finally:\n        print('fin')\nprint(f())\n",
        "fin\n1\n",
        0,
    ),
    // D12a: `1 in [1, 2]` must not trap.
    ("d12a_in_list", "print(1 in [1, 2])\n", "True\n", 0),
    // NEW: str + str must concatenate (was: FN_BINOP cast to $int trap).
    ("new_str_concat", "print('a' + 'b')\n", "ab\n", 0),
    // NEW (Dnew3, owner ruling option 1 = match CPython): the function repr
    // is `<function QUALNAME at 0xHEX>` — class-qualified for a method, a
    // minted lowercase-hex per-object identity for the address. The address
    // is masked (mask_addrs) because a minted identity and CPython's real
    // pointer can never agree; the SHAPE is what is pinned.
    (
        "new_print_method",
        "class A:\n    def m(self):\n        return 1\nprint(A.m)\n",
        "<function A.m at 0xADDR>\n",
        0,
    ),
    // module-level function: bare name, no owner qualifier.
    (
        "new_print_function",
        "def f():\n    pass\nprint(f)\n",
        "<function f at 0xADDR>\n",
        0,
    ),
    // lambda: the code name is <lambda>.
    ("new_print_lambda", "g = lambda: 0\nprint(g)\n", "<function <lambda> at 0xADDR>\n", 0),
    // a function stored in a container, printed by the list repr.
    (
        "new_print_fn_list",
        "def f():\n    pass\nclass A:\n    def m(self):\n        pass\nprint([f, A.m])\n",
        "[<function f at 0xADDR>, <function A.m at 0xADDR>]\n",
        0,
    ),
    // DISTINCTNESS (the property option 1 buys): two distinct function
    // objects must carry different minted identities (a fixed placeholder
    // prints False on line 1) and one object's identity must be stable
    // across reads (line 2). Neither line shows an address, so nothing here
    // needs masking — these are raw CPython bytes.
    (
        "new_print_fn_identity",
        "g = lambda: 0\nh = lambda: 1\ndef f():\n    pass\nprint(repr(g) != repr(h))\nprint(repr(f) == repr(f))\n",
        "True\nTrue\n",
        0,
    ),
    // ---- issue #44: break/continue out of a try/finally run the finalbody
    // exactly once (ctx.fin_bodies inlined at the loop-jump site, narrowed
    // by try_table region depth). CPython 3.14.7 rows, verified on
    // /opt/homebrew/bin/python3.14.
    // The issue's own repro: the break leaves the try, so `fin 0` prints
    // BEFORE the loop exit (`after`).
    (
        "i44_break_finally",
        "for i in range(3):\n    try:\n        break\n    finally:\n        print('fin', i)\nprint('after')\n",
        "fin 0\nafter\n",
        0,
    ),
    // continue: every iteration that continues runs the finalbody once; the
    // body prints are interleaved exactly as CPython orders them.
    (
        "i44_continue_finally",
        "for i in range(5):\n    try:\n        if i % 2 == 0:\n            continue\n        print('body', i)\n    finally:\n        print('fin', i)\nprint('after')\n",
        "fin 0\nbody 1\nfin 1\nfin 2\nbody 3\nfin 3\nfin 4\nafter\n",
        0,
    ),
    // nested try/finally, both INSIDE the loop: innermost first, then the
    // enclosing one, then the loop exit — once each.
    (
        "i44_break_nested_finally",
        "for i in range(2):\n    try:\n        try:\n            break\n        finally:\n            print('inner-fin', i)\n    finally:\n        print('outer-fin', i)\nprint('after')\n",
        "inner-fin 0\nouter-fin 0\nafter\n",
        0,
    ),
    // break with a PENDING exception (raised and caught just before the
    // break): the handler's break still runs the finalbody once, with the
    // caught exception still published.
    (
        "i44_break_pending_exception",
        "for i in range(3):\n    try:\n        try:\n            raise ValueError('x')\n        except ValueError:\n            print('caught', i)\n            break\n    finally:\n        print('fin', i)\nprint('after')\n",
        "caught 0\nfin 0\nafter\n",
        0,
    ),
    // the try ENCLOSES the loop: the break must NOT run the finalbody at the
    // jump (the break stays inside the region) — the region's normal-path
    // copy runs it once, AFTER the loop.
    (
        "i44_break_outer_try_finally",
        "try:\n    for i in range(3):\n        break\nfinally:\n    print('outer-fin')\nprint('after')\n",
        "outer-fin\nafter\n",
        0,
    ),
    // mixed depths: inner try inside the loop (runs at the break), outer try
    // around the loop (runs at region completion). Exactly one copy each.
    (
        "i44_break_mixed_nesting",
        "try:\n    for i in range(2):\n        try:\n            break\n        finally:\n            print('inner', i)\nfinally:\n    print('outer')\nprint('after')\n",
        "inner 0\nouter\nafter\n",
        0,
    ),
    // `while` + continue out of a try/finally (the While continue target is
    // the body-block end, a different depth than the For loop head).
    (
        "i44_continue_while_finally",
        "i = 0\nwhile i < 4:\n    i = i + 1\n    try:\n        if i % 2 == 0:\n            continue\n        print('body', i)\n    finally:\n        print('fin', i)\nprint('after')\n",
        "body 1\nfin 1\nfin 2\nbody 3\nfin 3\nfin 4\nafter\n",
        0,
    ),
    // break INSIDE the finally body: runs once (the normal-path copy) and
    // then leaves the loop — must not re-enter the (already running) finally.
    (
        "i44_break_in_finally_body",
        "for i in range(3):\n    try:\n        print('body', i)\n    finally:\n        print('fin', i)\n        if i == 1:\n            break\nprint('after')\n",
        "body 0\nfin 0\nbody 1\nfin 1\nafter\n",
        0,
    ),
    // non-regression: nested return still runs inner then outer once.
    (
        "i44_return_nested_once",
        "def f():\n    try:\n        try:\n            return 7\n        finally:\n            print('inner')\n    finally:\n        print('outer')\nprint(f())\n",
        "inner\nouter\n7\n",
        0,
    ),
    // break exits only the INNER (for) loop from inside a try/finally; the
    // enclosing while resumes. (A nested `for`+`break` shape is NOT pinned:
    // it hangs on a PRE-EXISTING nested-For defect unrelated to #44 — see
    // the issue close comment.)
    (
        "i44_break_for_in_while_finally",
        "i = 0\nwhile i < 2:\n    for j in range(2):\n        try:\n            break\n        finally:\n            print('fin', i, j)\n    print('outer-body', i)\n    i = i + 1\nprint('after')\n",
        "fin 0 0\nouter-body 0\nfin 1 0\nouter-body 1\nafter\n",
        0,
    ),
    // continue with NO try inside the loop, only around it: nothing inlines,
    // the region's own copy runs once after the loop.
    (
        "i44_continue_outer_try",
        "try:\n    for i in range(3):\n        if i == 1:\n            continue\n        print('body', i)\nfinally:\n    print('outer')\nprint('after')\n",
        "body 0\nbody 2\nouter\nafter\n",
        0,
    ),
    // ---- issue #72 part 1: nested `for` loops each take their OWN iterator
    // slot (TEMP_LOCAL_IT is depth 0 only; deeper levels get NEST_ITER_BASE +
    // (d-1), declared per frame from the body's static `for` nesting). Before
    // the fix the inner loop's iter_of overwrote the outer cursor, so the
    // outer next() pulled across the wrong iterator (silent truncation) and
    // nested-for + break HUNG. CPython 3.14.7 rows, verified on
    // /opt/homebrew/bin/python3.14.
    (
        "i72_nested_for",
        "for i in range(2):\n    for j in range(2):\n        print('b', i, j)\n",
        "b 0 0\nb 0 1\nb 1 0\nb 1 1\n",
        0,
    ),
    // the hang shape: break out of the inner loop must exit normally, and the
    // OUTER loop must keep producing rows.
    (
        "i72_nested_for_break",
        "for i in range(3):\n    for j in range(3):\n        print('b', i, j)\n        if j == 1:\n            break\n    print('o', i)\nprint('end')\n",
        "b 0 0\nb 0 1\no 0\nb 1 0\nb 1 1\no 1\nb 2 0\nb 2 1\no 2\nend\n",
        0,
    ),
    // continue in the inner loop: the outer loop still advances.
    (
        "i72_nested_for_continue",
        "for i in range(3):\n    for j in range(3):\n        if j == 1:\n            continue\n        print('b', i, j)\n    print('o', i)\nprint('end')\n",
        "b 0 0\nb 0 2\no 0\nb 1 0\nb 1 2\no 1\nb 2 0\nb 2 2\no 2\nend\n",
        0,
    ),
    // three levels: d = 0,1,2 must all hold distinct iterators.
    (
        "i72_nested_for_3deep",
        "for i in range(2):\n    for j in range(2):\n        for k in range(2):\n            print('c', i, j, k)\n",
        "c 0 0 0\nc 0 0 1\nc 0 1 0\nc 0 1 1\nc 1 0 0\nc 1 0 1\nc 1 1 0\nc 1 1 1\n",
        0,
    ),
    // inner `for ... else`: the else runs on inner exhaustion, per outer row.
    (
        "i72_nested_for_else",
        "for i in range(3):\n    for j in range(2):\n        print('b', i, j)\n    else:\n        print('inner-else', i)\nelse:\n    print('outer-else')\n",
        "b 0 0\nb 0 1\ninner-else 0\nb 1 0\nb 1 1\ninner-else 1\nb 2 0\nb 2 1\ninner-else 2\nouter-else\n",
        0,
    ),
    // a return out of the inner loop (function frame, not the module frame).
    (
        "i72_nested_for_return",
        "def f(n):\n    for i in range(3):\n        for j in range(3):\n            if i * 3 + j == n:\n                return i * 10 + j\n    return -1\nprint(f(0))\nprint(f(4))\nprint(f(8))\nprint(f(99))\n",
        "0\n11\n22\n-1\n",
        0,
    ),
    // nested loop inside a class body (emitted INLINE in the enclosing frame).
    (
        "i72_nested_for_class_body",
        "class C:\n    for i in range(2):\n        for j in range(2):\n            print('c', i, j)\nprint('after')\n",
        "c 0 0\nc 0 1\nc 1 0\nc 1 1\nafter\n",
        0,
    ),
    // nested loop inside a try/finally (both grids live at once).
    (
        "i72_nested_for_finally",
        "for i in range(2):\n    for j in range(2):\n        try:\n            print('b', i, j)\n        finally:\n            print('f', i, j)\n",
        "b 0 0\nf 0 0\nb 0 1\nf 0 1\nb 1 0\nf 1 0\nb 1 1\nf 1 1\n",
        0,
    ),
    // ---- issue #72 part 2: a finalbody that RAISES runs exactly once. The
    // inline copy at a return/break/continue jump sits INSIDE the region's own
    // try_table; before the fix the copy's raise was caught there and the
    // finalbody re-ran on the unwind path (twice the side effects). Now the
    // copy arms a per-region "finalbody entered" flag and the unwind path
    // rethrows instead of re-running. CPython 3.14.7 rows.
    // The issue's own repro, made observable (print before the raise): ONE
    // `fin`, then a single propagated ValueError.
    (
        "i72_fin_raise_on_return",
        "def f():\n    for i in range(3):\n        try:\n            return i\n        finally:\n            print('fin')\n            raise ValueError('x')\ntry:\n    f()\nexcept ValueError as e:\n    print('caught', e)\n",
        "fin\ncaught x\n",
        0,
    ),
    // same on break: the ValueError replaces the break and propagates once
    // (the finalbody's own print is the SINGLE-EXECUTION evidence).
    (
        "i72_fin_raise_on_break",
        "for i in range(3):\n    try:\n        break\n    finally:\n        print('fin', i)\n        raise ValueError('x')\nprint('after')\n",
        "fin 0\n",
        1,
    ),
    // same on continue.
    (
        "i72_fin_raise_on_continue",
        "for i in range(2):\n    try:\n        continue\n    finally:\n        print('fin', i)\n        raise ValueError('x')\nprint('after')\n",
        "fin 0\n",
        1,
    ),
    // three nested regions: the raising innermost runs once, then b and a run
    // once each on the way out.
    (
        "i72_fin_raise_3deep",
        "def f():\n    try:\n        try:\n            try:\n                return 1\n            finally:\n                print('c')\n                raise ValueError('x')\n        finally:\n            print('b')\n    finally:\n        print('a')\ntry:\n    f()\nexcept ValueError as e:\n    print('caught', e)\n",
        "c\nb\na\ncaught x\n",
        0,
    ),
    // inner finally raising on continue: inner once, outer once, per row.
    (
        "i72_fin_raise_in_loop",
        "for i in range(3):\n    try:\n        try:\n            continue\n        finally:\n            print('inner', i)\n            if i == 1:\n                raise ValueError('x')\n    finally:\n        print('outer', i)\n",
        "inner 0\nouter 0\ninner 1\nouter 1\n",
        1,
    ),
    // a raising finalbody beats a `return` and a handled-exception path still
    // runs the finally once.
    (
        "i72_fin_raise_after_handler",
        "def f():\n    try:\n        raise KeyError('k')\n    except KeyError:\n        print('handled')\n        return 5\n    finally:\n        print('fin')\n        raise ValueError('x')\ntry:\n    f()\nexcept ValueError as e:\n    print('caught', e)\n",
        "handled\nfin\ncaught x\n",
        0,
    ),
    // a finalbody that RETURNS still overrides, once.
    (
        "i72_fin_return_override",
        "def f():\n    try:\n        return 1\n    finally:\n        print('fin')\n        return 2\nprint(f())\n",
        "fin\n2\n",
        0,
    ),
    // a try/finally INSIDE a finalbody: the outer finally's inline copy runs at
    // the outer region's own depth, so the inner region needs a slot deeper
    // than the outer flag (the aliasing shape the two-pass grid sizing covers).
    (
        "i72_fin_try_in_finalbody",
        "def f():\n    try:\n        return 1\n    finally:\n        try:\n            return 2\n        finally:\n            print('inner-fin')\nprint(f())\n",
        "inner-fin\n2\n",
        0,
    ),
    // the raising finalbody's exception is CAUGHT inside the loop: the region
    // is re-entered next iteration and its flag reset, so both rows run their
    // finally once and the loop still finishes normally.
    (
        "i72_fin_raise_caught_in_loop",
        "def f():\n    for i in range(2):\n        try:\n            try:\n                return i\n            finally:\n                print('f', i)\n                raise ValueError('x')\n        except ValueError:\n            print('caught', i)\n    return -1\nprint(f())\n",
        "f 0\ncaught 0\nf 1\ncaught 1\n-1\n",
        0,
    ),
    // ---- leaf i61 (issue #61): the `float` builtin on the wasm slice ----
    // The headline defect: `float('inf')` aborted with a host error inside
    // the first user function (the `float` name was never a supported
    // builtin, so the call fell to the generic path and ref.cast'ed a null
    // to $function). CPython prints `inf`.
    ("i61_float_inf_no_trap", "print(float('inf'))\n", "inf\n", 0),
    // string shapes: decimal, signed zero, exponent, surrounding whitespace.
    (
        "i61_float_str_basic",
        "print(float('1.5'))\nprint(float('-0.0'))\nprint(float('1e10'))\nprint(float(' 2 '))\n",
        "1.5\n-0.0\n10000000000.0\n2.0\n",
        0,
    ),
    // inf / infinity / nan, case-insensitive, optional sign. "infinity" must
    // win over the "inf" prefix match.
    (
        "i61_float_specials",
        "print(float('inf'))\nprint(float('infinity'))\nprint(float('nan'))\nprint(float('-Inf'))\nprint(float('+NaN'))\nprint(float('INFINITY'))\nprint(float('-inf'))\n",
        "inf\ninf\nnan\n-inf\nnan\ninf\n-inf\n",
        0,
    ),
    // number shapes: int, bools, the 0-arg form, a float identity, a negative
    // int and a $bigint (2**63) through the limb-Horner coercion.
    (
        "i61_float_number",
        "print(float(2))\nprint(float(True))\nprint(float(False))\nprint(float())\nprint(float(1.25))\nprint(float(-3))\nprint(float(2 ** 63))\n",
        "2.0\n1.0\n0.0\n0.0\n1.25\n-3.0\n9.223372036854776e+18\n",
        0,
    ),
    // shortest-repr round-trip through the decimal driver (the exact
    // |e| <= 22 power-of-ten window), plus overflow / underflow.
    (
        "i61_float_str_precision",
        "print(float('0.1'))\nprint(float('3.141592653589793'))\nprint(float('2.675'))\nprint(float('1e-7'))\nprint(float('1e400'))\nprint(float('1e-400'))\nprint(float('+1.5e2'))\nprint(float('  7  '))\n",
        "0.1\n3.141592653589793\n2.675\n1e-07\ninf\n0.0\n150.0\n7.0\n",
        0,
    ),
    // grammar edges: no integer part, no fraction, zero significand with a
    // huge exponent (must be 0.0, not 0*inf = nan), subnormals.
    (
        "i61_float_str_edges",
        "print(float('.5'))\nprint(float('5.'))\nprint(float('00.5'))\nprint(float('0e999'))\nprint(float('1e-320'))\nprint(float('5e-324'))\n",
        "0.5\n5.0\n0.5\n0.0\n1e-320\n5e-324\n",
        0,
    ),
    // ValueError with CPython's exact message (the whole original string,
    // quoted) for the empty / non-numeric / hex / double-dot / blank /
    // truncated-infinity shapes.
    (
        "i61_float_valueerror",
        "try:\n    float('')\nexcept ValueError as e:\n    print(e)\ntry:\n    float('abc')\nexcept ValueError as e:\n    print(e)\ntry:\n    float('0x10')\nexcept ValueError as e:\n    print(e)\ntry:\n    float('1.2.3')\nexcept ValueError as e:\n    print(e)\ntry:\n    float('  ')\nexcept ValueError as e:\n    print(e)\ntry:\n    float('infinit')\nexcept ValueError as e:\n    print(e)\n",
        "could not convert string to float: ''\ncould not convert string to float: 'abc'\ncould not convert string to float: '0x10'\ncould not convert string to float: '1.2.3'\ncould not convert string to float: '  '\ncould not convert string to float: 'infinit'\n",
        0,
    ),
    // TypeError for a non-string / non-number argument, CPython's message.
    (
        "i61_float_typeerror",
        "try:\n    float([1])\nexcept TypeError as e:\n    print(e)\ntry:\n    float(None)\nexcept TypeError as e:\n    print(e)\n",
        "float() argument must be a string or a real number, not 'list'\nfloat() argument must be a string or a real number, not 'NoneType'\n",
        0,
    ),
    // =====================================================================
    // issue #72 part 3 (leaf i72c): the `int` builtin moved from the generic
    // call path (which trapped) to the FN_INT_PARSE prelude driver. Every
    // row below is CPython 3.14.7 stdout, byte-exact.
    // =====================================================================
    // base-10 grammar: optional surrounding ASCII whitespace, optional sign,
    // digits with '_' only BETWEEN digits (0x/0o/0b prefixes are NOT accepted
    // without a base, and neither is a trailing/leading separator).
    (
        "i72c_int_str_basic",
        "print(int('42'))\nprint(int('-0'))\nprint(int(' 7 '))\nprint(int('1_000'))\nprint(int('+5'))\nprint(int('-0007'))\nprint(int('0_0'))\nprint(int('12_34'))\n",
        "42\n0\n7\n1000\n5\n-7\n0\n1234\n",
        0,
    ),
    // numeric coercion: float truncates toward zero, bool becomes a plain
    // int, the 0-arg form is 0, int(x) is x for an $int (the 2**63 $bigint
    // payload comes back unchanged), -0.0 is 0.
    (
        "i72c_int_number",
        "print(int(2.9))\nprint(int(-2.9))\nprint(int(True))\nprint(int(False))\nprint(int())\nprint(int(2 ** 63))\nprint(int(7))\nprint(int(-0.0))\n",
        "2\n-2\n1\n0\n0\n9223372036854775808\n7\n0\n",
        0,
    ),
    // > i64 magnitudes: the staged digit run folds through FN_BIG_FROM_DIGITS
    // (25 digits, a signed 23-digit value, the 18/19-digit boundary and a
    // leading-zero run that must still print as the small value).
    (
        "i72c_int_str_big",
        "print(int('1' * 25))\nprint(int('-12345678901234567890123'))\nprint(int('9' * 18))\nprint(int('9' * 19))\nprint(int('0' * 30 + '5'))\n",
        "1111111111111111111111111\n-12345678901234567890123\n999999999999999999\n9999999999999999999\n5\n",
        0,
    ),
    // ValueError with CPython's exact message and the WHOLE original string.
    (
        "i72c_int_valueerror",
        "try:\n    int('')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('abc')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('0x10')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('0b101')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('   ')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('3.0')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('1e3')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('_1')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('1__0')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('1_')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('-  5')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('5 5')\nexcept ValueError as e:\n    print(e)\ntry:\n    int('+')\nexcept ValueError as e:\n    print(e)\n",
        "invalid literal for int() with base 10: ''\ninvalid literal for int() with base 10: 'abc'\ninvalid literal for int() with base 10: '0x10'\ninvalid literal for int() with base 10: '0b101'\ninvalid literal for int() with base 10: '   '\ninvalid literal for int() with base 10: '3.0'\ninvalid literal for int() with base 10: '1e3'\ninvalid literal for int() with base 10: '_1'\ninvalid literal for int() with base 10: '1__0'\ninvalid literal for int() with base 10: '1_'\ninvalid literal for int() with base 10: '-  5'\ninvalid literal for int() with base 10: '5 5'\ninvalid literal for int() with base 10: '+'\n",
        0,
    ),
    // the repr quote rule: double quotes when the text carries ' and no ".
    (
        "i72c_int_repr_quote",
        "try:\n    int(\"a'b\")\nexcept ValueError as e:\n    print(e)\ntry:\n    int('a\"b')\nexcept ValueError as e:\n    print(e)\n",
        "invalid literal for int() with base 10: \"a'b\"\ninvalid literal for int() with base 10: 'a\"b'\n",
        0,
    ),
    // TypeError for a non-string / non-number argument, CPython's message.
    (
        "i72c_int_typeerror",
        "try:\n    int(None)\nexcept TypeError as e:\n    print(e)\ntry:\n    int([1])\nexcept TypeError as e:\n    print(e)\n",
        "int() argument must be a string, a bytes-like object or a real number, not 'NoneType'\nint() argument must be a string, a bytes-like object or a real number, not 'list'\n",
        0,
    ),
    // float -> int failures: NaN is ValueError, +-inf is OverflowError (the
    // class is APPENDED to EXC_TREE by this leaf, so `except OverflowError`
    // resolves).
    (
        "i72c_int_float_errors",
        "try:\n    int(float('nan'))\nexcept ValueError as e:\n    print('ValueError:', e)\ntry:\n    int(float('inf'))\nexcept OverflowError as e:\n    print('OverflowError:', e)\ntry:\n    int(float('-inf'))\nexcept OverflowError as e:\n    print('OverflowError:', e)\n",
        "ValueError: cannot convert float NaN to integer\nOverflowError: cannot convert float infinity to integer\nOverflowError: cannot convert float infinity to integer\n",
        0,
    ),
    // CPython's 4300-digit str->int conversion limit, verbatim, counting the
    // DIGITS only (separators excluded) and INCLUDING leading zeros.
    (
        "i72c_int_limit",
        "try:\n    int('1' * 4301)\nexcept ValueError as e:\n    print(e)\ntry:\n    int('0' * 5001)\nexcept ValueError as e:\n    print(e)\ntry:\n    int('1_1' * 2151)\nexcept ValueError as e:\n    print(e)\n",
        "Exceeds the limit (4300 digits) for integer string conversion: value has 4301 digits; use sys.set_int_max_str_digits() to increase the limit\nExceeds the limit (4300 digits) for integer string conversion: value has 5001 digits; use sys.set_int_max_str_digits() to increase the limit\nExceeds the limit (4300 digits) for integer string conversion: value has 4302 digits; use sys.set_int_max_str_digits() to increase the limit\n",
        0,
    ),
    // the driver is reachable from a user FUNCTION body (free-name
    // resolution) and from a GENERATOR body (the gen_emit_builtin arm);
    // the ValueError stays catchable inside a function.
    (
        "i72c_int_in_fn",
        "def f(s):\n    return int(s)\nprint(f('17'))\ndef g(n):\n    return int(n)\nprint(g(2.9))\ndef h(x):\n    try:\n        return int(x)\n    except ValueError as e:\n        return type(e).__name__ + ': ' + str(e)\nprint(h('zz'))\nprint(h(' 12 '))\ndef gen():\n    yield int('5')\n    yield int(2.7)\nfor v in gen():\n    print(v)\n",
        "17\n2\nValueError: invalid literal for int() with base 10: 'zz'\n12\n5\n2\n",
        0,
    ),
    // ---- issue #73: `a + b` with a NEGATIVE operand printed 0 ----
    // Root cause: FN_BIG_CMP's equal-length limb walk exited on the FIRST
    // iteration (an `I32Eqz` sat in front of the BrIf meant to leave the loop
    // once a differing limb had decided the comparison), so cmp == 0 for
    // EVERY equal-length magnitude pair. Opposite-sign ADD with both
    // magnitudes nonzero takes FN_BIG_ADDSIG's cmp==0 arm, which returns a
    // zero int. Negatives always materialize as kind=1 (FN_INT_FROM_I64's
    // smi test covers [0, 2^32-1] only), so any `+` touching a negative hit
    // this path. Full sign table, literal + variable + loop-var + function.
    (
        "i73_neg_add_signs",
        "print(-9 + 1)\nprint(5 + -9)\nprint(-9 + -1)\nprint(-1 + -1)\nprint(0 + -9)\nprint(-9 + 0)\nprint(-9 - 1)\nprint(-9 * 2)\nprint(-(9) + 1)\n",
        "-8\n-4\n-10\n-2\n-9\n-9\n-10\n-18\n-8\n",
        0,
    ),
    (
        "i73_neg_add_vars_fn_loop",
        "a = -9\nb = 1\nprint(a + b)\nbase = -9\nfor i in range(2):\n    print(base + i)\ndef f(x, y):\n    return x + y\nprint(f(-9, 1))\nprint(f(5, -9))\n",
        "-8\n-9\n-8\n-8\n-4\n",
        0,
    ),
    // the positive shapes must stay byte-exact.
    (
        "i73_pos_add_still_ok",
        "print(3 + 4)\nprint(1000000 + 1)\n",
        "7\n1000001\n",
        0,
    ),
    // same root cause, comparison face: two ints of EQUAL limb count that
    // differ were reported equal (`-9 == -1` -> True).
    (
        "i73_big_cmp_equal_limbs",
        "print(-9 == -1)\nprint(-9 == -9)\nprint(-9 > -1)\nprint(-9 < -1)\nprint((2 ** 64 - 1) == (2 ** 64 - 2))\nprint(2 ** 64 == 2 ** 64)\n",
        "False\nTrue\nFalse\nTrue\nFalse\nTrue\n",
        0,
    ),
    // and the multi-limb opposite-sign ADD it unblocks.
    (
        "i73_big_opposite_sign_add",
        "print(-(2 ** 64) + 1)\nprint(2 ** 64 - (2 ** 64 - 1))\n",
        "-18446744073709551615\n1\n",
        0,
    ),
    // ---- AUDIT (wasm big-int sign canonicalization; issue #73 follow-up):
    // a -0 (sign=1, zero magnitude) must compare EQUAL to 0, never rank
    // BEFORE it. big_norm now collapses every zero to sign 0 and big_cmp
    // early-returns 0 for two empty magnitudes (belt) — prelude.rs. A live
    // -0 is UNREACHABLE through the wasm constructors on this backend
    // (verified by probe: pre-fix and post-fix observable output is
    // byte-identical for every neg-zero shape below), so these rows guard
    // the canonical-zero invariant BEHAVIORALLY; the RED face is the
    // big_norm/big_cmp code itself. CPython 3.14.7 rows.
    (
        "audit_bigint_neg_zero_compare",
        "print(-(2 ** 64 - 2 ** 64) < 0)\nprint(-(2 ** 64 - 2 ** 64) == 0)\nz = 2 ** 64 - 2 ** 64\nprint(-z <= 0)\nprint((0 - 2 ** 64) + 2 ** 64 == 0)\nprint(-(2 ** 64) + 2 ** 64 == 0)\nprint(-(2 ** 64 - 2 ** 64) == (2 ** 64 - 2 ** 64))\n",
        "False\nTrue\nTrue\nTrue\nTrue\nTrue\n",
        0,
    ),
];

/// Replace every `0x<hex>` run with the literal `0xADDR` — the masking
/// tests/corpus/gc/gc009_finalizer_raises_unraisable.py applies to function
/// addresses (its line 35). Applied ONLY to the `new_print_*` function-repr
/// rows: a wasm MINTED identity can never equal CPython's real pointer, and
/// both differ per run, so the address is a harness concern; the words, the
/// qualifier and the join stay pinned byte-exactly.
fn mask_addrs(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < c.len() {
        if c[i] == '0' && i + 1 < c.len() && c[i + 1] == 'x' {
            let mut k = i + 2;
            while k < c.len() && c[k].is_ascii_hexdigit() {
                k += 1;
            }
            if k > i + 2 {
                out.push_str("0xADDR");
                i = k;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Open wasm-backend shapes (2026-11-27 recovery): their fixes were parked
/// on wip-bench-20261127 in unrunnable form and were dropped at the merge.
/// D2/D10 are owned by the wasm-bigint continuation leaf (branch
/// fix-wasm-bigint, honest-stopped PARTIAL). The function-repr divergence
/// LEFT this list when leaf bughunt Dnew3 landed FN_FN_REPR (owner ruling:
/// option 1, match CPython) — its rows are real masked pins above. Each
/// remaining entry is skipped with the owning leaf named rather than
/// silently deleted.
const OPEN_CASES: &[(&str, &str)] = &[
    (
        "d2_mul_overflow",
        "D2/D10: owned by leaf fix-wasm-bigint (issue #31)",
    ),
    (
        "d2_big_literal",
        "D2: owned by leaf fix-wasm-bigint (issue #31)",
    ),
    // d10_int_precision was flipped out of OPEN_CASES by issue #73: the
    // equality row (9007199254740993 == 9007199254740992) was FN_BIG_CMP's
    // inverted equal-limb branch, not an f64 promotion, and now passes.
];

/// Emit-order proof (leaf i61, issue #61): function indices ARE emit order, so
/// a driver appended at the prelude tail must show up at exactly its
/// `FN_*` constant in the emitted module, and `FN_FIRST_USER` must be the
/// first `FT_PY_RO` entry. This is the guard for the phantom-index failure
/// class that has bitten this backend three times (main's FN_APPEND_F64 /
/// FN_FLOAT_TO_STR / FN_WIDEN_128 constants point at nothing).
#[test]
fn i61_emit_order_float_parse_index() {
    use ap_codegen_wasm::emitter_state as fx;
    use ap_codegen_wasm::types;
    // fd_write, abort_msg, proc_exit — the three imports precede rt_init(3).
    const N_IMPORTS: u32 = 3;

    fn scan(src: &str) -> (Vec<u32>, usize, Option<u32>) {
        let (module, _scope) = ap_parse::lower_source(src).expect("parse");
        let bytes = ap_codegen_wasm::lower_module(&module).expect("lower");
        let mut fn_types: Vec<u32> = Vec::new();
        let mut n_types = 0usize;
        let mut start_export: Option<u32> = None;
        for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
            match payload.expect("payload") {
                wasmparser::Payload::TypeSection(ts) => {
                    // the type section is rec-GROUP encoded: type indices are
                    // the FLATTENED entries across groups, so the FT index
                    // space is the sum of the group sizes.
                    n_types = ts
                        .into_iter()
                        .map(|g| g.expect("rec group").types().count())
                        .sum();
                }
                wasmparser::Payload::FunctionSection(fs) => {
                    for t in fs {
                        fn_types.push(t.expect("functype idx"));
                    }
                }
                wasmparser::Payload::ExportSection(es) => {
                    for e in es {
                        let e = e.expect("export");
                        if e.name == "_start" {
                            start_export = Some(e.index);
                        }
                    }
                }
                _ => {}
            }
        }
        (fn_types, n_types, start_export)
    }

    // (a) module-level source: no user functions, only prelude + _start.
    let (fn_types, n_types, start_export) = scan("print(float('inf'))\n");
    assert!(
        (n_types as u32) > types::FT_FLOAT_PARSE,
        "type section carries FT_FLOAT_PARSE={} but has only {} entries",
        types::FT_FLOAT_PARSE,
        n_types
    );
    let at = |abs: u32| fn_types[(abs - N_IMPORTS) as usize];
    // The new driver sits at its constant, typed FT_FLOAT_PARSE (o) -> o.
    assert_eq!(
        at(fx::FN_FLOAT_PARSE),
        types::FT_FLOAT_PARSE,
        "function {} must be the float-parse driver",
        fx::FN_FLOAT_PARSE
    );
    // The Dragon4 block still owns 89..=94 (FN_BN_*), the driver follows it.
    assert_eq!(
        at(fx::FN_BN_COPY),
        types::FT_BN_COPY,
        "FN_BN_COPY moved — the dense append order broke"
    );
    assert_eq!(
        fn_types.len() as u32 + N_IMPORTS,
        fx::FN_FIRST_USER + 1,
        "prelude must end exactly at FN_FIRST_USER with _start after it"
    );
    assert_eq!(start_export, Some(fx::FN_FIRST_USER));

    // (b) one user function: FN_FIRST_USER is that function's FT_PY_RO body
    // and _start shifts with it.
    let user_src = "def f(x):\n    return float(x)\nprint(f('1e3'))\n";
    let (fn_types2, _, start_export2) = scan(user_src);
    let at2 = |abs: u32| fn_types2[(abs - N_IMPORTS) as usize];
    assert_eq!(at2(fx::FN_FIRST_USER), types::FT_PY_RO);
    assert_eq!(
        fn_types2.len() as u32 + N_IMPORTS,
        fx::FN_FIRST_USER + 2,
        "one user function: prelude + 1 body + _start"
    );
    assert_eq!(start_export2, Some(fx::FN_FIRST_USER + 1));
}

/// Emit-order proof (leaf i72c, issue #72 part 3): the `int` driver is
/// APPENDED at the prelude tail, so its function index must equal
/// `FN_INT_PARSE` in the emitted module (function indices ARE emit order),
/// it must be typed `FT_INT_PARSE`, the driver it follows
/// (`FN_FLOAT_PARSE`) and the Dragon4 block before that must still sit on
/// their constants, and `_start` must land exactly at `FN_FIRST_USER`. This
/// is the guard for the phantom-index class (main's FN_APPEND_F64 /
/// FN_FLOAT_TO_STR / FN_WIDEN_128 constants point at nothing) — a driver
/// appended WITHOUT the constant move still compiles and then ref-casts a
/// module slot nobody wrote.
#[test]
fn i72c_emit_order_int_parse_index() {
    use ap_codegen_wasm::emitter_state as fx;
    use ap_codegen_wasm::types;
    // fd_write, abort_msg, proc_exit — the three imports precede rt_init(3).
    const N_IMPORTS: u32 = 3;

    fn scan(src: &str) -> (Vec<u32>, usize, Option<u32>) {
        let (module, _scope) = ap_parse::lower_source(src).expect("parse");
        let bytes = ap_codegen_wasm::lower_module(&module).expect("lower");
        let mut fn_types: Vec<u32> = Vec::new();
        let mut n_types = 0usize;
        let mut start_export: Option<u32> = None;
        for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
            match payload.expect("payload") {
                wasmparser::Payload::TypeSection(ts) => {
                    // the type section is rec-GROUP encoded: type indices are
                    // the FLATTENED entries across groups.
                    n_types = ts
                        .into_iter()
                        .map(|g| g.expect("rec group").types().count())
                        .sum();
                }
                wasmparser::Payload::FunctionSection(fs) => {
                    for t in fs {
                        fn_types.push(t.expect("functype idx"));
                    }
                }
                wasmparser::Payload::ExportSection(es) => {
                    for e in es {
                        let e = e.expect("export");
                        if e.name == "_start" {
                            start_export = Some(e.index);
                        }
                    }
                }
                _ => {}
            }
        }
        (fn_types, n_types, start_export)
    }

    // The constants themselves must be dense: the driver directly follows the
    // float driver, and the user-function base directly follows the driver.
    assert_eq!(
        fx::FN_INT_PARSE,
        fx::FN_FLOAT_PARSE + 1,
        "FN_INT_PARSE must be the slot right after the float driver"
    );
    assert_eq!(
        fx::FN_FIRST_USER,
        fx::FN_INT_PARSE + 1,
        "FN_FIRST_USER must move with the appended driver"
    );
    assert_eq!(
        types::FT_INT_PARSE,
        types::FT_FLOAT_PARSE + 1,
        "FT_INT_PARSE must append at the type-section tail"
    );

    // (a) module-level source: no user functions, only prelude + _start.
    let (fn_types, n_types, start_export) = scan("print(int('42'))\n");
    assert!(
        (n_types as u32) > types::FT_INT_PARSE,
        "type section carries FT_INT_PARSE={} but has only {} entries",
        types::FT_INT_PARSE,
        n_types
    );
    let at = |abs: u32| fn_types[(abs - N_IMPORTS) as usize];
    // The new driver sits at its constant, typed FT_INT_PARSE (o) -> o.
    assert_eq!(
        at(fx::FN_INT_PARSE),
        types::FT_INT_PARSE,
        "function {} must be the int-parse driver",
        fx::FN_INT_PARSE
    );
    // The float driver and the Dragon4 block it follows did not move.
    assert_eq!(
        at(fx::FN_FLOAT_PARSE),
        types::FT_FLOAT_PARSE,
        "FN_FLOAT_PARSE moved — the dense append order broke"
    );
    assert_eq!(
        at(fx::FN_BN_COPY),
        types::FT_BN_COPY,
        "FN_BN_COPY moved — the Dragon4 block broke"
    );
    assert_eq!(
        fn_types.len() as u32 + N_IMPORTS,
        fx::FN_FIRST_USER + 1,
        "prelude must end exactly at FN_FIRST_USER with _start after it"
    );
    assert_eq!(start_export, Some(fx::FN_FIRST_USER));

    // (b) one user function: FN_FIRST_USER is that function's FT_PY_RO body
    // and _start shifts with it.
    let user_src = "def f(x):\n    return int(x)\nprint(f('7'))\n";
    let (fn_types2, _, start_export2) = scan(user_src);
    let at2 = |abs: u32| fn_types2[(abs - N_IMPORTS) as usize];
    assert_eq!(at2(fx::FN_FIRST_USER), types::FT_PY_RO);
    assert_eq!(
        fn_types2.len() as u32 + N_IMPORTS,
        fx::FN_FIRST_USER + 2,
        "one user function: prelude + 1 body + _start"
    );
    assert_eq!(start_export2, Some(fx::FN_FIRST_USER + 1));
}

/// issue #72 part 3: the DELIBERATELY unsupported `int` shapes raise a TYPED,
/// catchable error instead of trapping. This is a divergence pin, not a
/// CPython-byte pin: CPython returns 66 for int('42', 16), raises TypeError
/// ("int() can't convert non-string with explicit base") for int(42, 16), and
/// returns a 31-digit int for int(1e30). The wasm slice names the gap loudly
/// and lets the program catch it.
#[test]
fn i72c_int_unsupported_shapes_typed() {
    const CASE_MSG: &[(&str, &str, &str)] = &[
        (
            "explicit-base",
            "try:\n    int('42', 16)\nexcept NotImplementedError as e:\n    print(e)\n",
            "wasm int(): the explicit base argument is not supported on this backend\n",
        ),
        (
            "explicit-base-nonstr",
            "try:\n    int(42, 16)\nexcept NotImplementedError as e:\n    print(e)\n",
            "wasm int(): the explicit base argument is not supported on this backend\n",
        ),
        (
            "float-over-i64",
            "try:\n    int(1e30)\nexcept NotImplementedError as e:\n    print(e)\n",
            "wasm int(): a float magnitude of 2**63 or more is not supported on this backend\n",
        ),
    ];
    for (name, src, want) in CASE_MSG {
        let (module, _scope) = ap_parse::lower_source(src).expect("parse");
        let bytes = ap_codegen_wasm::lower_module(&module).expect("lower");
        let out = ap_host::run(&bytes, 256 * 1024).expect("host run");
        assert_eq!(out.stdout, *want, "{name}: typed message");
        assert_eq!(out.exit_code, 0, "{name}: caught by its handler");
    }
}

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
                // dnew3 function-repr rows compare MASKED (a minted identity,
                // like CPython's real pointer, is per-run and never equal).
                let got = if name.starts_with("new_print_") {
                    mask_addrs(&out.stdout)
                } else {
                    out.stdout.clone()
                };
                let ok = got == *want_stdout && out.exit_code == *want_exit;
                if ok {
                    passed += 1;
                } else {
                    failures.push(format!(
                        "{name}: MISMATCH\n  want stdout {:?} exit {}\n  got  stdout {:?} exit {}",
                        want_stdout, want_exit, got, out.exit_code,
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
