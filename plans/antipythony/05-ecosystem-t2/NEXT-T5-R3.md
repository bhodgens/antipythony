# NEXT-T5-R3 — the alias/re-export band (T5 chain R3)

Session record for leaf `fix-t5-alias` (worktree `~/.git/worktrees/leaf-t5-alias`,
base main @ 4a37ba9). Method per the R3 pricing row: the alias-shaped delta
members get UNPREFIXED C symbols forwarding to the existing `apx_*` owners —
re-export, not reimplementation.

## What landed

**`exports_alias.rs` (ap-ce)** — the band:
- 34 DATA symbols exported as `#[no_mangle] static AtomicUsize` cells
  (pointer-width, external in `__DATA,__common`): the 19 `_Type` tokens in
  the torch demand (`PyType_Type`…`PyUnicode_Type` + the method-family
  `PyMethod/Function/ClassMethod/StaticMethod/InstanceMethod_Type`) + the
  14 `PyExc_*` tokens + `PyClassMethod_Type` (in-family bonus, not in the
  torch demand — the header already had the accessor).
- 4 FUNCTION symbols with exact CPython signatures:
  `PyIter_Check` (forwards to `apx_PyIter_Check`), `PyModule_AddFunctions`
  (forwards to the C shim's walker), `PyType_FromSpec` (2-arg face → the
  shim's spec-walker), `PyTuple_Pack` — the varargs face LIVES IN C
  (`apx_shim.c`), because stable Rust 1.94 cannot declare C-variadic fns
  (`c_variadic` nightly-only; repo pins no bootstrap). The shim
  `#undef`s the header's `PyTuple_Pack` macro before defining the real
  symbol (the macro and the symbol were the same name — the collision).
- `resolve_all()` mints every data cell through its `apx_*` accessor (the
  ONE OWNER of the mint) and publishes the pointer; wired into ap-run's
  `ce_bridge::ensure_pycall_installed` — the earliest runtime-ready moment,
  before any dlopen consumer can bind the cells.

**Identity-stability fix (en-route, contract-level)**: the `apx_exc!` /
`apx_type!` token accessors and `exports_method_mem::type_token` minted a
FRESH handle per call. CPython's data symbols are process-lifetime
singletons — two reads of `PyType_Type` must answer the same pointer. Now
cached (per-fn `OnceLock` / name-keyed cache): first mint wins, every later
read answers the same handle. This is what makes the exported cells and the
accessor face agree.

**Header**: `APX_TYPE_TOKEN(t)` — the arm-neutral POINTER spelling of a
_Type token (`&(*accessor())` here; `(&t)` on CPython where the struct
address IS the type pointer), for the same-source differential.

## Verification (all first-hand)

1. `nm target/release/antipythony`: all 38 unprefixed symbols present —
   34 data cells external in `__DATA,__common`, 4 fn faces in `__TEXT`.
   Measured against the libtorch_python.dylib 320-symbol demand: **37 of
   the 161 delta closed → delta 124** (the task brief said 38 closed /
   delta 123; the fresh measurement shows 37 of the delta are
   alias-shaped — recorded honestly in the updated
   `torch_symbol_delta_20261129.json` under `r3_alias_band`).
2. `tests/ce-s1/alias38.c` + `alias38_driver.py` +
   `expected/alias38_cpython314_stdout.txt`: the dual-compile differential
   (antipythony `build-ext` vs real Python.h). 13-line stdout BYTE-EXACT
   vs CPython 3.14.7 (reference captured first-hand from
   `/opt/homebrew/bin/python3.14`): `_Type` token nonnull/stable/distinct
   battery, `PyBool_FromLong(1) is Py_True` identity, `PyExc_*` nonnull +
   a REAL `ValueError` raise through the unprefixed token the driver
   catches + `PyErr_ExceptionMatches(PyExc_KeyError/LookupError)` yes /
   `TypeError` no, `PyTuple_Pack(3,…)` round-trip (len/items/repr),
   `PyIter_Check` iterator/list dialects, `PyModule_AddFunctions`
   installing a callable the driver invokes (`added_fn(21) == 42`),
   `PyType_FromSpec` success-code probe.
3. Torch chain re-run (`torch_stage_probes.py`): stages 1+2 still green
   (comfy.options, folder_paths RC=0); stage 3 stop point UNCHANGED —
   `ModuleNotFoundError: No module named 'timeit'` (vendored_stdlib gap,
   `_ctypes` native module behind it). The 124-symbol dlopen wall is NOT
   yet the live failure; R3 moves the wall's size, not the chain's stop.

## Gates

- `cargo test -p ap-ce`: 40 passed / 0 failed (incl. the new
  `ce_s1_alias_units` 4-gate: token identity stability, cell==token,
  forwarder==owner).
- `cargo test -p ap-run`: 258 tests, 255 passed / 3 preflight-refused;
  the 3 are tier_seam_differential's vm_stat free-pages preflight
  (>2GB FREE required) refusing under sibling-leaf memory load on this
  shared host — the suite itself is GREEN (verified standalone twice in
  quiet windows: 19.91s and 1.85s runs, 3/3). Zero assertion failures
  anywhere; helper bins pre-built (debug `ap-run-probe`/`antipythony`
  into target-0304c AND release `antipythony`).
- rustfmt --edition 2021 clean; zero unsafe on `+` lines beyond the
  documented `[unsafe-ok]` band comment (the resolve_all install write).

## Honest gaps / recordings

- **DATA-symbol layout posture (the known S1-token contract)**: the cells
  hold our minted Str/Opaque token handles, NOT CPython `PyTypeObject`
  layouts. A binary wheel's `&PyType_Type` relocation resolves to our
  cell and dlopen SUCCEEDS (the R3 goal — the abort moves past these
  symbols), but a wheel that DEREFERENCES the token as a real
  `PyTypeObject` (layout reads: tp_basicsize, tp_flags) hits the S2-core
  static-header story, already priced in the survey. Identity consumers
  (`ob_type == &PyType_Type` style) work once the cells are read as
  pointers.
- **FromSpec-owner dialects observed, NOT fixed** (out of R3 scope,
  recorded in the driver comments): (a) a tp_new-less spec type raises
  AttributeError on instantiation on ours vs CPython's
  `TypeError: cannot create ... instances`; (b) only the CPython arm
  self-installs the heap type into the module (our compat impl does
  `PyModule_AddObject`; the walker does not). 2-attempt honest-stop:
  both are FromSpec-owner leaves, not alias-band members.
- `PyImport_Import`'s name arg: CPython takes a PyObject* (str), the
  antipythony header spells `const char*` — arm-split in the driver;
  worth unifying in a future header pass (recorded, not landed).

## Files

- `crates/ap-ce/src/exports_alias.rs` (new — the band)
- `crates/ap-ce/c/apx_shim.c` (+ PyTuple_Pack varargs face)
- `crates/ap-ce/src/{exports,exports_pydantic,exports_method_mem}.rs`
  (identity-stable token mints)
- `crates/ap-ce/src/lib.rs`, `crates/ap-run/src/ce_bridge.rs` (module +
  resolve_all wiring)
- `include/apx_python.h` (+ APX_TYPE_TOKEN)
- `tests/ce-s1/apx_cpython_compat.h` (+ arm-neutral token spelling)
- `tests/ce-s1/alias38.c`, `alias38_driver.py`, `alias38_cpy_driver.py`,
  `expected/alias38_cpython314_stdout.txt` (the differential)
- `crates/ap-ce/tests/ce_s1_alias_units.rs` (4 unit gates)
- `tests/t5-probe/torch_symbol_delta_20261129.json` (+ `r3_alias_band`)
