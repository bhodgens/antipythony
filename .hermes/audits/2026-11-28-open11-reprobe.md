# The 11 open bughunt issues — probe-verified status at fixwave-unsafe-soundness @ 3d08819

Source: .hermes/audits/2026-11-27-fixwave-incident.md §OPEN LEDGER + the
2026-11-26/27 bughunt reports. Every row re-probed first-hand on this
branch's own build (target-0304c/debug/antipythony, rebuilt 11-28 21:42)
against /opt/homebrew/bin/python3.14 (3.14.7). Wasm rows probed through
`build --wasm` + `host`. C rows through build-ext modules (probes saved in
/tmp/bh11/, G-probe sources also copied to ~/.git/worktrees/bughunt-verify/ce/).

## Fixed by the unsafe-fixwave (this branch) — were on the open ledger

| ID | Was | Now |
|---|---|---|
| G2 | PyMutex_Lock contention self-deadlock (hang) | FIXED — the 8af9b9f registry-guard rewrite; 8-thread contention gate passes |
| G4 | negative len from extension → abort/segv | FIXED — exports.rs strlen path; probe: `PyUnicode_FromStringAndSize("hello",-1)` len=5 |
| G11 | NULL args → abort "null pointer dereference" | FIXED — the exports.rs NULL guards; probe: float(null)=NaN, utf8(null)=NULL+size −1 |
| G5 | 4 threads sharing one dict handle → RefCell abort | SURVIVED the probe (4×500 SetItem, no abort) — RefCell race surface is gone post-Mutex sweep |
| wasm D5 | bare raise trapped | PASSES: clean traceback + rc semantics |
| wasm D11 | finally skipped after raise | PASSES byte-identical (a wasm leaf landed it; no pin recorded — N2 tracking item) |
| wasm D1/D6/D12a | False truthy / float eq / `1 in [1,2]` | ALL PASS now |

## Closed as audit-error

| ID | Note |
|---|---|
| G6 | PyErr_NewException("othermod.Box", NULL, NULL): ours gives bases=(Exception,) and `except ValueError` falls to generic — exactly CPython. The audit's "should be a ValueError subclass" expectation contradicts CPython semantics. |

## Still OPEN (reproduced today)

1. **A2** [crash] `'a'.rjust(2**62)` → process abort "memory allocation of
   4611686018427387904 bytes failed" rc=134. CPython: MemoryError.
   Root: builtins_modules.rs ljust/rjust/center allocate before a
   CPython-shaped length check. Fix shape: pre-check
   `new_len > sys.maxsize` / allocation-guard → MemoryError (CPython also
   allows an arbitrary-precision fallback? No — CPython raises MemoryError).
2. **A11** [wrong result] negative-step `slice.indices`: ours (2,2,-1) /
   (4,4,-2) / (4,5,-1) vs CPython (2,-1,-1) / (4,-1,-2) / (4,-1,-1) — the
   STOP bound for negative step with None stop must clamp to len-1 → -1
   (indices returns an EXCLUSIVE stop; ours returns len and a wrong stop).
   5 shapes wrong, positive-step shapes fine. Root: interp.rs:7936
   slice.indices arm.
3. **B2/F1** [crash/UB] lone surrogate: `json.dumps('\ud800')` panics
   "unsafe precondition(s) violated: invalid value for `char`" rc=134.
   CPython escapes it as "\ud800". Root: surrogates.rs treats the Python
   str as a Rust char sequence; a lone surrogate is not a char. Fix shape:
   keep lone surrogates as WTF-8-style payloads (audit: from_utf8_unchecked
   is the UB source; the honest fix is a surrogate-preserving repr).
4. **C1** [wrong result] weakref dead-flip: probe with NO explicit
   gc.collect — 48/50 false-alives (a successor reusing the address makes
   the dead weakref answer alive). WITH explicit gc.collect it passes.
   Audit root: sweep only flips sweep-judged garbage; refcount-death never
   flips. Fix shape (audit's): registry-count-vs-external-refs liveness
   rule in ap-gc gcmod.rs weakref_alive. (Two prior repair attempts failed.)
5. **I5** [import gap] `import json.decoder` AND
   `from json.decoder import JSONDecodeError` → ModuleNotFoundError. Root:
   native modules have no dotted-submodule importer surface (needs
   parent-attr fallback in importer.rs — the vendored json is a native
   module, decoder is not a real submodule).
6. **G9** [C-API divergence] `apx_PyExc_ValueError() == apx_PyExc_ValueError()`
   → 0 (fresh object per call). CPython: PyExc_ValueError is a stable
   singleton (Py_None IS stable in ours — g9b probe = 1). Fix shape: cache
   the exception-class handles in state.rs OnceLocks (same pattern as
   py_none/py_true/py_false).
7. **G7** [C-API contract] a C function that sets an error AND returns a
   value: ours keeps the error flag set after the call (probe: err_set=1
   after ret=None). CPython: the non-NULL return wins, error cleared. The
   follow-up call worked (alloc ok) but the stale flag is a landmine for
   any caller that checks PyErr_Occurred(). Fix shape: ce_bridge pycall seam
   clears the error when the C fn returns non-NULL.
8. **G1** [changed: UB → wrong result] `PyObject_VectorcallMethod("upper",
   [str])` returns AttributeError "'str' object has no attribute 'upper'"
   — no crash anymore (the misaligned-deref crash is gone), but str.upper
   is missing from the attr surface the vectorcall route resolves. Likely
   the method table behind the C route differs from the interpreter's.
9. **wasm D9** [designed-gap?] float print truncation in the wasm backend:
   1.5→1, 0.1+0.2→0, -3.25→-3, 1e20→i64::MAX. Native matches CPython; the
   wasm emit is i64-only. The fix-wave dropped the float-repr helpers as
   unvalidatable; a re-derived validated leaf is owed (recorded gap).
10. **wasm D10/D2** [wrong result] bigint: wasm `0xFFFFFFFFFFFFFFFF**2 % 1000`
    → 736 vs 376 — i64 wraparound in the wasm int backend (fix-wasm-bigint
    continuation). Native correct.
11. **wasm Dnew3** [designed divergence] function repr traps the wasm host
    (recorded designed divergence, NEXT-WASM-STRPLUS).

## Could not reproduce (likely fixed or probe-shape-dependent)

- **E1** JIT match_region SystemError: find/re.search/match/alternation/
  groups all CPython-identical under APX_TIER=jit + APX_SYNC_TIERUP=1.
  The original failing shape was not preserved verbatim in the audit
  (disclosure ledger item 5 of the 11-27 reverify). Needs the original
  probe to close.

## Provenance notes

- One probe run per case; the wasm probes ran through the debug-host path.
- G3 (two conversions of one instance) and G8/G10/G12 (source-only) were
  NOT re-probed this pass — no probe module written for them; they stay as
  recorded.
- The G-probe C sources live in /tmp/bh11/ (volatile) and
  ~/.git/worktrees/bughunt-verify/ce/Gprobe2.c (persistent copy).
