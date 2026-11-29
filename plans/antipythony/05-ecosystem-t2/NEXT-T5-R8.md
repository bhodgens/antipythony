# NEXT-T5-R8 — the torch symbol wall CAPTURED (R8)

Leaf: T5 chain R8. Goal: convert the torch dlopen abort from an opaque
one-symbol-per-run crash into a COMPLETE work list, bucket it against the
R4/R5/R7 pricing (NEXT-T5 refresh), and land a small alias down-payment.
**Scope held: the capture + bucket diff, not the R4/R5 implementation.**

## What was measured (method (b), deterministic + corroborated)

macOS dyld reports ONE undefined symbol per dlopen abort (flat namespace),
so the abort alone can never enumerate the wall. Method (b) per the leaf
contract: read the undefined-symbol table directly and diff against the
exporting binary's export set.

- `nm -u torch/_C.cpython-314-darwin.so` → **2 symbols** (`_initModule`,
  `dyld_stub_binder`). The bundle only FORWARDS — it carries no C-API demand
  (confirms the NEXT-T5 note).
- `nm -u torch/lib/libtorch_python.dylib` → 5701 undefined total; the
  **C-API demand is 345** (`^__Py|^_Py|^Py`; 320 public + 25 double-underscore
  private-API names). ALL torch C-API demand lives in this one dylib; the
  other 5 linked dylibs (libtorch, libtorch_cpu, libc10, libshm,
  libtorch_global_deps) carry **zero** Py* demand.
- Out of scope: **89 mangled C++** (`_ZN2at…`, `_ZN3c10…`, `SafePyObject`
  parameter types) — those bind against libtorch_cpu/libc10 at load, not
  against the Python exporter.
- Diff vs `nm -gU` on `target/release/ap-run-eval` (Mach-O dialect: strip
  exactly ONE leading underscore on both sides).

Corroboration (method (a) equivalent): the live abort symbol ADVANCES as
bands land — R3 moved it `_PyBaseObject_Type` → `_PyCFunction_Type`; the R8
down-payment moved it `_PyCFunction_Type` → `_PyMemoryView_Type` (3/3
deterministic at every stage). The nm diff predicts each stage's abort
exactly: `_PyCFunction_Type` and `_PyMemoryView_Type` were both at the head
of the captured remaining set at their stage.

## The numbers

| stage | C-API demand | covered | remaining |
|---|---|---|---|
| pre-R3 (NEXT-T5 pricing refresh) | 320 public | 134 | 186 priced |
| post-R3 alias band (38 syms) | 345 (incl 25 private) | 171 | 174 |
| post-R8 down-payment (13 syms) | 345 | 184 | **161** |

The prior pricing counted only public names (320/186); the capture adds 25
double-underscore private-API names the pricing never saw
(`_Py_NoneStruct`-family singletons, `_PyWeakref_*Type` data tokens,
`_PyObject_{New,GC_New,GC_NewVar,GetDictPtr}`, `_PyType_Lookup`, `_Py_Dealloc`,
`_PyEval_EvalFrameDefault`/eval-frame hooks, `_PyUnicode_Is*` classifiers,
`_PyThreadState_GetCurrent`). It also over-counted: 37 of the priced 186
were already landed by the R3 alias band (33 tokens) and 4 fn aliases
(`PyIter_Check`, `PyModule_AddFunctions`, `PyTuple_Pack`, `PyType_FromSpec`).

## The CAPTURED remaining 161, bucketed

| bucket | n | class / note |
|---|---|---|
| S1-wrapper | 81 | priced 85; R3 landed 4. Mechanical wrappers |
| S1-token (`PyMemoryView_Type`) | 1 | priced 47; **46 landed** (R3 33 + R8 13) |
| S1-era-manageddict-unstable | 7 | unchanged from pricing |
| S2-buffer-protocol | 7 | `PyObject_GetBuffer`, `PyBuffer_*`, `PyMemoryView_{FromBuffer,FromMemory,FromObject}` + `PyMemoryView_Type` token (→ S1-token count above is that token only) |
| S2-capsule | 8 | unchanged |
| S2-weakref (fns) | 3 | `PyWeakref_{NewRef,GetRef}`, `PyObject_ClearWeakRefs` |
| S2-structsequence | 3 | unchanged |
| S2-dict-watchers | 3 | unchanged |
| S2S4-threadstate-tss-interp | 17 | unchanged (R7 priced) |
| S2S4-frame-code-eval-introspection | 5 | unchanged |
| S2S4-arena | 1 | unchanged |
| **NEW S1-token-private-singletons** | 8 | `_Py_{None,True,False,NotImplemented,Ellipsis}Struct` + `_PyWeakref_{Ref,Proxy,CallableProxy}Type` — data cells; alias-shaped like the R3/R8 token mints |
| **NEW S2-private-object-core** | 6 | `_PyObject_{New,GC_New,GC_NewVar,GetDictPtr}`, `_PyType_Lookup`, `_Py_Dealloc` — NOT aliases: real GC/type-introspection semantics |
| **NEW S2S4-eval-frame-hooks** | 6 | `_PyEval_EvalFrameDefault`, `_PyEval_SliceIndex`, `_PyEval_{Start,Stop}TheWorld`, `_PyInterpreterState_{Get,Set}EvalFrameFunc` — PEP-723-style eval-frame override surface |
| **NEW S2S4-threadstate-extra** | 1 | `_PyThreadState_GetCurrent` |
| **NEW S1-unicode-private-classify** | 4 | `_PyUnicode_Is{Alpha,Digit,DecimalDigit,Numeric}` — cheap; the runtime's char-class tables already exist |
| **TOTAL** | **161** | |

## Revised R4/R5/R7 effort estimate vs the priced buckets

- **R4 (S1-wrapper) under-counted by the pricing's framing but over-counted
  in absolute size**: 81 remain (priced 85). At the 1003 band rate
  (10–15 min/fn): ≈ 14–20 h mechanical. UNCHANGED in class.
- **R5 (S1-token) is ~98% DONE, not 47 wide**: 46 of 47 landed (R3 33 +
  R8 13); `PyMemoryView_Type` belongs with the S2 buffer band (a token with
  no real type object until memoryview exists). The pricing table's "R5:
  47" should be retired.
- **R7 (threadstate 17) unchanged**, plus 7 new S2/S4 stragglers discovered
  by the capture (eval-frame hooks 6 + `_PyThreadState_GetCurrent`) — the
  eval-frame override pair is the only structurally new surface (our no-GIL
  runtime has no per-interp eval-frame indirection yet; model as a
  no-op-default pair returning the default walker + world-stop bookkeeping).
- **NEW work the pricing missed entirely** (25 syms): private-singleton
  data cells (8, alias-shaped, ~2 h), private object-core fns (6,
  `PyObject_New`/`GC_New*` map to handle minting, `_PyType_Lookup` +
  `_Py_Dealloc` need REAL semantics — refcount/GC hook protocol, ~1 day),
  unicode classifiers (4, ~1 h each off existing tables).
- Net: the wall is **139 S1-class (81 wrapper + 1 token + 7 era + 8
  singletons + 4 unicode + 6 object-core-with-semantics-caveat) + 29
  structural (buffer 7(+1 token) + capsule 8 + weakref 3 + structseq 3 +
  watchers 3 + eval-frame 6 + threadstate extra 1 + arena 1) + 17 R7
  threadstate**. Slightly better than the priced 139/24/23 split: the token
  band is done, but 25 private-API symbols are new information.

## R8 down-payment LANDED (13 syms, all alias-shaped)

`crates/ap-ce/src/exports_alias.rs` + `exports_pydantic.rs` + `exports.rs`:
8 `_Type` token cells (`PyCFunction_Type`, `PyCell_Type`, `PyCode_Type`,
`PyFrame_Type`, `PyGen_Type`, `PyProperty_Type`, `PySlice_Type`,
`PyCapsule_Type`) + 5 `PyExc_` tokens (`BufferError`, `FutureWarning`,
`ModuleNotFoundError`, `StopIteration`, `SyntaxError`), all through the
established identity-stable OnceLock mint (apx_type!/apx_exc!) wired into
`resolve_all()`. nm-verified exported on the release binary; the live abort
advanced `_PyCFunction_Type` → `_PyMemoryView_Type` 3/3.

NOT landed (the remaining 148 of the capture): recorded in
`tests/t5-probe/torch_r8_capture.json` + `torch_r8_remaining_delta.txt`.

## Gates (first-hand)

- `cargo test -p ap-ce -p ap-run`: **300 passed / 0 failed** (32 suites).
  GOTCHA re-confirmed: the first run failed 7 `fix_pass_differential` tests
  with "spawn fenced cmd: No such file or directory" — missing DEBUG helper
  bins in the fresh worktree; `cargo build -p ap-cli --bins` (dev profile)
  cleared it. Pre-verified the same 7 fail identically on main @d5f9cb6
  without debug bins, so not a regression from the band.
- Torch chain: abort advances as predicted by the capture at every stage.

## Files (this leaf)

- `crates/ap-ce/src/exports_alias.rs` — 13 new cells + resolve_all wiring
- `crates/ap-ce/src/exports_pydantic.rs` — 8 apx_type! accessors
- `crates/ap-ce/src/exports.rs` — 5 apx_exc! accessors
- `tests/t5-probe/torch_r8_libtorch_python_undef.txt` — raw nm -u (5701)
- `tests/t5-probe/torch_r8_C_so_undef.txt` — raw nm -u (2)
- `tests/t5-probe/torch_r8_capi_undef.txt` — the 345-symbol C-API demand
- `tests/t5-probe/torch_r8_remaining_delta.txt` — the 161 remaining
- `tests/t5-probe/torch_r8_capture.json` — machine-readable capture + buckets
- `tests/t5-probe/torch_r8_stage_import.py` — the 3/3 chain-repro staging
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-R8.md` — this file

## Honest gaps

- Method (a) full iterative-abort loop was NOT run (each advance needs a
  rebuild+land; two stage advances observed, which corroborate the diff —
  the contract's preference for (b) held).
- `PyMemoryView_Type` and the 6 buffer fns need the S2 buffer protocol
  tier; no alias shortcut exists for a real memoryview.
- `_Py_Dealloc` semantics under our refcount emulation (CeHandle
  ob_refcnt) must be designed before landing — an alias to a no-op would
  corrupt torch's object lifetime assumptions.
- torch 2.13.0 measured (local wheel), same caveat as NEXT-T5.
