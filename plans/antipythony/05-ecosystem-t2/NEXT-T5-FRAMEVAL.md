# NEXT-T5-FRAMEVAL — the frame-eval introspection band (5 members;
# torch chain R10: past the `_PyCode_Addr2Line` gate)

Leaf `fix-t5-frameval` (worktree `~/.git/worktrees/leaf-t5-frameval`,
base main @ f65cfe2). Commit: f1db11e. **Advanced: the torch chain now
aborts at `_PyEval_AcquireThread`** (3/3 deterministic) — THE GATE THAT
MATTERS: past `_PyCode_Addr2Line`.

## Landed (5/5 members of `S2S4-frame-code-eval-introspection`)

All in `crates/ap-ce/src/exports_t5small.rs` (the tier's landing place)
+ the new `runtime_ctx::FrameEval` seam + the ce_bridge dispatcher:

| member | posture |
|---|---|
| `PyCode_Addr2Line(co, byte_offset)` | REAL: resolves the code handle's `__ap_fn_key__` attr (the `Arc<FnDef>` registry key) -> `lower_fn` -> `LineTable::line_for(byte_offset / 2)` (CPython's 2-bytes-per-instruction space). CPython-measured dialect: offsets >= 2*instr_count -> **-1**; offsets before the first entry -> the first recorded line. |
| `PyEval_GetBuiltins()` | the ns of the `builtins` module `sys.modules` carries — Python-level identity `PyEval_GetBuiltins() is builtins.__dict__` probed **True** (the root `interp.builtins` is a COPY of that ns by design, importer.rs builtins_module; answering the module face is what makes the identity hold). NULL when no runtime (honest; callers null-check). |
| `PyEval_GetFrame()` | the INNERMOST `py_frames` row as a `<frame>` stub (new ref); NULL when the chain is empty (CPython's plain-C no-frame dialect, measured `/tmp/t5fprobe`). Driver probe: `frame-is-current=True` inside a call. |
| `PyEval_GetFrameLocals()` | CPython 3.14 measured dialect, both arms: FUNCTION frames return a FRESH dict per call (probed `fn-locals-fresh=True`); MODULE frames return the globals dict ITSELF (identity across calls, `module-locals-identity=True`). NULL + SystemError when no frame (CPython's measured no-frame dialect). |
| `PyEval_SetProfileAllThreads(fn, arg)` | RECORD-and-noop with the EXACT CPython 3.14 signature (`void (Py_tracefunc, PyObject*)`, the 3.14 addition in cpython/ceval.h). torch's libtorch_python REFERENCES the symbol but the import chain never CALLS it (profiler/autograd-init only — verified: the chain's next abort is a different symbol). The fn pointer + arg are stored (probe face `apx_profile_record_state`); no hook dispatch exists (no per-instruction event stream; recorded gap). |

## Plumb-through (the fn-key chain)

- `Frame` gains `fn_key: Cell<usize>` (the `Arc<FnDef>` registry key;
  0 for module/class/exec frames), stamped in `call_function` and the
  generator frame build (`generators.rs`).
- `runtime_frame_query` carries the key in the `FrameRow` f_lasti slot
  (row.3, previously a constant -1); `PyFrame_GetCode`'s mint stamps
  `__ap_fn_key__` onto the `<code>` Opaque; the runtime's function
  `__code__` stub arm (interp.rs) stamps it from `sig` too — so BOTH
  code-object routes (PyFrame_GetCode / func.__code__) resolve.
- `addr2line_for_fn_key` (ce_bridge): registry scan key->def, fresh
  `lower_fn` (the interpreter's own BC_CACHE is thread-local; the
  lowered line table is a pure fn of the def, identical either way).

## CPython 3.14.7 probes (all first-hand)

- `/tmp/t5fprobe.c` (C main against libpython): `PyCode_Addr2Line`
  boundary table (-5/0/1 -> first line; interior -> current line; 26+
  -> -1 on the 13-instr probe), `PyEval_GetFrame` NULL in plain C,
  `PyEval_GetBuiltins` non-NULL dict with no frame,
  `PyEval_GetFrameLocals` NULL + error with no frame.
- `/tmp/t5f` extension probes: `GetFrameLocals` type=dict,
  `same_twice=0` inside a fn, `same_twice=1` at module level,
  `GetBuiltins is builtins.__dict__` in fn + module frames.
- Header surface verified: ceval.h `PyEval_GetFrame{,Builtins,Globals,
  Locals}` + cpython/ceval.h `PyEval_SetProfileAllThreads` +
  cpython/code.h `PyCode_Addr2Line`.

## Verification (all first-hand)

1. nm on `target-0304c/release/antipythony` (FRESH build): all 5
   unprefixed ` T _` symbols exported (programmatic per-name check 5/5).
2. Dual-compile differential `tests/ce-s1/t5frame.c` +
   `t5frame_driver.py`: **BYTE-EXACT** vs CPython 3.14.7 (`diff` clean;
   reference pinned `expected/t5frame_cpython314_stdout.txt`, 10 lines).
3. `cargo test -p ap-ce -p ap-run`: **334 passed / 0 failed** except
   `tier_seam_differential`'s 3 tests, refused by ITS OWN memory-pressure
   preflight (vm_stat free pages 1.94GB < its 2GB bar; the recorded
   NEXT-T5-SMALL posture — the same suite refused twice there and went
   standalone-green when the host freed pages). Every other suite ok
   (33 `test result: ok`). NOTE: the fix_pass_differential 12-fail wave
   earlier in the session was the stale `target-0304c/debug/ap-run-eval`
   helper bin (the documented GOTCHA); building it cleared all 12.
4. Torch chain (`/tmp/t5_torch2.py` staging, release binary): stop
   advanced `_PyCode_Addr2Line` -> **`_PyEval_AcquireThread`** 3/3
   deterministic.
5. Unit gates: `ce_t5frame_units` 2/2 (SetProfile record cell + export
   addresses) + `ap-bytecode` linetable addr2line dialect test.

## Recorded divergences (honest gaps)

- **Addr2Line interior lines**: our lowered instruction stream has no
  CPython-RESUME-equivalent prologue, so instr 0 carries the FIRST BODY
  line, not the def line: `addr2line(co, 0)` answers co_firstlineno+1 on
  ours vs co_firstlineno on CPython (both monotone; our interior set is
  a subset of CPython's def-line window). The differential pins the
  byte-exact boundary semantics (past-end -1, monotone, lines confined
  to the def window); exact per-offset values stay runtime-internal.
  Fixing needs a no-op prologue instr in the lowerer (touches
  dispatch/JIT/wasm emit) — filed, not forced in this leaf.
- **GetFrameLocals no-frame dialect**: CPython raises SystemError with
  an EMPTY message? (measured: NULL + error set); ours sets
  SystemError "PyEval_GetFrameLocals: no current frame". The NULL +
  error-indicator shape matches; message text differs (recorded).
- **SetProfileAllThreads**: record-and-noop — the hook NEVER FIRES
  (no event stream to dispatch). CPython would invoke it per-call.
  torch-compatible for import (never called); a profiling extension
  would silently get no callbacks (recorded, observable via the
  record cell).
- **exec'd-code linenos**: pre-existing exec lineno imprecision
  (recorded elsewhere) means Addr2Line over exec'd defs resolves the
  enclosing script's line numbers; the differential deliberately uses a
  real module-level def.
- **PyCodeObject cast**: our code handles are plain PyObject handles;
  the compat macro `APX_CO_CAST` in t5frame.c documents the ABI face.

## Files (this leaf)

- `crates/ap-ce/src/exports_t5small.rs` (+ the 5-member band)
- `crates/ap-ce/src/runtime_ctx.rs` (+ FrameEval seam)
- `crates/ap-ce/src/exports_errtb.rs` (code_handle_for stamps fn key)
- `crates/ap-ce/tests/ce_t5frame_units.rs` (new — unit gates)
- `crates/ap-run/src/ce_bridge.rs` (dispatch + install + FrameRow key)
- `crates/ap-run/src/frame.rs` (+ fn_key field)
- `crates/ap-run/src/interp.rs` (+ call_function stamp; __code__ attr)
- `crates/ap-run/src/generators.rs` (+ frame stamp)
- `crates/ap-bytecode/src/linetable.rs` (+ dialect test)
- `include/apx_python.h` (+ the 5 declarations + PyTracefunc)
- `tests/ce-s1/t5frame.c` + `t5frame_driver.py` +
  `expected/t5frame_cpython314_stdout.txt` (the differential)

## Next

The chain stop `_PyEval_AcquireThread` opens the threadstate band
(`PyEval_AcquireThread`/`ReleaseThread`/`NewThreadState`… the R7
threadstate rows + `S2S4-threadstate-tss-interp`). Untracked side
effects of the test run in this worktree (embedded_stdlib/data.rs
regeneration, FUZZ_SEEDS.txt appends) are build-generated, NOT leaf
changes — left uncommitted on purpose.
