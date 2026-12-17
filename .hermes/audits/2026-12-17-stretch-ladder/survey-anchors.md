# Stretch-ladder anchor survey (gh #437–#443)
Checkout: /Volumes/tmp/apwt/stretch-ladder @ ce85c1efa8fe4e7c3c5febbfa7c6d17bad8ab004 (origin/main). Read-only survey; no files edited in the tree, no builds run.

## Q1 — from-import resolution path / F-STRUCT-1 fix seam (gh #437)
- AST ImportFrom handler: `crates/ap-run/src/interp.rs:2246` (`Stmt::ImportFrom(module, aliases, star) =>`).
  - Relative branch → `resolve_relative_base` + `import_module` + `import_from_module`: interp.rs:2276-2284.
  - Native short-circuit (`get_or_make_module` + per-name `attr_get`, `all_found` fall-through on any miss): interp.rs:2296-2327 (break at 2311, fall-through comment 2322-2325).
  - Absolute tail: `importer::import_module(interp, module)` then `import_from_module`: interp.rs:2346-2347.
- `import_from_module` (the F-STRUCT-1 seam): `crates/ap-run/src/importer.rs:2764`.
  - Name lookup order: `attr_on_module` (module_ns dict only) importer.rs:2769 → `attr_get_public` full-protocol fallback importer.rs:2778-2787 (`interp.rs:25313` is `attr_get_public`) → package submodule fallback importer.rs:2790-2818 (re-exec skip when already in sys.modules: 2800-2810) → ImportError `cannot import name '{src}' from '{module}' ({file})` importer.rs:2857-2861.
- PEP 562 module `__getattr__` is consulted ONLY in the interpreter's module-attr path: `crates/ap-run/src/interp.rs` Module arm of `attr_get` (fn starts interp.rs:20566); snapshot-then-call (guard not held, T3 self-deadlock fix) at interp.rs:23285-23359; the actual call `if let Some(f) = has_getattr { ... call_value_pub }` at interp.rs:23347-23358.
- So: `attr_on_module` (importer.rs:2869) reads module_ns directly and NEVER reaches the Module `__getattr__` arm; the `attr_get_public` fallback (importer.rs:2781) does reach it — meaning pydantic's re-entrant `__getattr__ → import_module('.main')` re-enters the importer from inside `import_from_module`'s fallback, not a CPython-style post-sys.modules getattr. That re-entry is the F-STRUCT-1 mechanism the issue describes.
- Bytecode path note: the lowering for the bytecode VM rejects ImportFrom outright (`crates/ap-bytecode/src/lower.rs:706` `Err(Unsupported("import-from statement"))`), and IMPORT_FROM exists only in the opcode-face table (`crates/ap-run/src/opcode_face.rs:83`, `:218`); the AST interpreter above is the live from-import route.

## Q2 — partially-initialized-package guard (reentry marker)
- Partial-module contract = pre-insert into sys.modules BEFORE body exec:
  - `exec_compiled` (fn starts importer.rs:2467): `sys_modules_insert(name, &v)` at importer.rs:2495 with comment "BEFORE body execution (design: CPython circular-import semantics)" importer.rs:2494; a second insert at importer.rs:2408 (Found::... route).
  - Native+augment route: pre-insert before vendored augment importer.rs:1340-1345 (gh #222 comment).
  - `_ast` route: pre-insert partial, drop on failure importer.rs:1376-1390 (W117 leak-fix comment).
  - Dotted walk: sys.modules hit treated as "partial from a circular import", descent continues importer.rs:1785-1800; `import_module_inner` returns the cached (possibly partial) module unconditionally importer.rs:1255-1258.
- THERE IS NO import lock / per-module re-entry marker today: greps for `import_lock|module_lock|_blocking|IMPORTING|already_importing` over importer.rs/ce_bridge.rs/frame.rs return nothing. `sys_modules_get`/`sys_modules_insert` are the only shared state (importer.rs:334, :339). A partially-initialized package is re-entered as a plain sys.modules hit; no "still executing, do not re-enter" flag exists — the only re-entry suppression is the per-callsite `already_registered` skip in the submodule fallback (importer.rs:2801-2810).

## Q3 — dataclasses._add_slots + inspect.unwrap chain (S2 downstream walk)
- Vendored (all `.py`, in `vendored_stdlib/`, served by the file importer):
  - `dataclasses._add_slots`: `vendored_stdlib/dataclasses.py:1363`; `_create_slots` :1338; call site `cls = _add_slots(...)` :1264; `sys._clear_type_descriptors(cls)` :1374.
  - `inspect.unwrap`: `vendored_stdlib/inspect.py:699` (while-loop follows `__wrapped__`, cycle → ValueError).
- Native seams these hit:
  - `sys._clear_type_descriptors` native stub: `crates/ap-run/src/builtins.rs:4959-4966` (mints the sys attr), answered at builtins.rs:5863 (`Some(Ok(Value::None))`).
  - `type_new` `__slots__` validation (the re-created class path): `crates/ap-run/src/classes.rs:1523-1611` (bare-string slot 1524, iterable acceptance 1549-1575, conflict check 1609), plus 2211.
  - `__wrapped__` materialization: set by native wraps-copy `crates/ap-run/src/builtins_modules.rs:8990`; functools wrapper attrs 32705, 32758; dunder allow-lists including `__wrapped__` at `interp.rs:20679`, `21229`, `25123-25130` (T4 inspect.unwrap-chain note: set/frozenset must NOT define it).

## Q4 — ce dlopen seam / APX_EXT_DIR resolution (gh #438 context)
- Env resolution: `crates/ap-run/src/ce_bridge.rs:3437` `ext_lib_candidates(name)` — dirs = ["."], `APX_EXT_DIR` (3440-3442), script dir (3444-3446, `set_script_dir` 3457-3459 / `SCRIPT_DIR` OnceLock 3454); candidates `lib{name}.so` + `{name}.so` (3447-3450).
- Seam entry points: `ext_seam_exists` ce_bridge.rs:3429 (so-file OR `ap_ce::api::module_registered` nested modules — Plan 10.04 pydantic_core._pydantic_core/.core_schema), `ext_lib_exists` ce_bridge.rs:3469, `native_ce_module` ce_bridge.rs:3281.
- Importer hookup: dotted walk falls to the dlopen seam before ModuleNotFoundError at `crates/ap-run/src/importer.rs:1909-1918`; file-suffix probe `.cpython-314-darwin.so/.abi3.so/.so` importer.rs:517-520; `Found::Extension` mint importer.rs:567/611/627, exec arm importer.rs:2411. Nested-ce-fn re-split (core_schema `__getattr__` fns keyed on full module name): ce_bridge.rs:3107-3115.
- CLI build side: `crates/ap-cli/src/build_ext.rs:162-168` (output convention: `-o` wins, else `APX_EXT_DIR/lib<name>.so`).

## Q5 — ap-cli add purity refusal / --pure hook site (gh #440)
- `cmd_add`: `crates/ap-cli/src/main.rs:167`. Flag parsing precedent `--no-deps` at main.rs:175-177 (same position a `--pure` flag would parse).
- Staging + refusal: stage `main.rs:196-200`; the C-11 total refusal `if let Err(diag) = ap_pack::purity::check_pure(&staged.dir)` + `remove_dir_all` + `return Err(diag)`: **main.rs:202-206**. Comment "C-11: total refusal" at main.rs:203; escape-hatch doc (C-11 still fails loud even with --no-deps) main.rs:171-174.
- Diagnostic text: `crates/ap-pack/src/purity.rs:31-40` `cext_diagnostic` — carries the `APX-CEXT` token (purity.rs:33) and cites docs/compat-contract.md C-07 + plans/antipythony/10-c-extensions-stretch/orchestrator.md; `NATIVE_EXTS` list purity.rs:26; `check_pure` purity.rs:44.
- The F-STAGE seam: a `--pure` flag would relax main.rs:202 (promote the pure siblings of a mixed tree instead of refusing) — no such branch exists today (grep `add --pure` absent).

## Q6 — traceback frame attribution for library frames (gh #441)
- Storage: `interp.tb_frames: Mutex<VecDeque<(qualname, line, file)>>` `crates/ap-run/src/frame.rs:818` (init frame.rs:1054); per-exception copy `exc.tb` + carried tb `crates/ap-run/src/exc_hier.rs:205,291`.
- Push sites (this is where file attribution comes from):
  - Function exit: `crates/ap-run/src/interp.rs:14181-14184` — file = `fn_entry_file(interp, &entry)` (interp.rs:2997, def 14144 comment "the DEFINING module's __file__ (entry.globals), not the driver script — T2 gate finding 2"), line = `frame.last_line` (14140).
  - Catch-record insert (except arm): interp.rs:25905-25925 — file = `frame.globals["__file__"]` else `interp.script_path` (25845-25852).
  - Module-frame outermost prepend: interp.rs:1150-1159.
  - Bytecode VM mirrors: `bytecode_interp.rs:560,584,621,668-681,1234-1238,3091-3095`.
  - Generators tb_frames depth bookkeeping: `generators.rs:76,362,409-415`. Threading: `threading.rs:1321`. JIT: `jit_hook.rs:2876`.
- Rendering: `render_traceback` interp.rs:486-500 (empty file → script fallback, per-frame file T2 finding 2); `traceback_value` (exception `__traceback__`) `classes.rs:41-58` (tb_node code-stub attrs 60-137: co_filename/co_name/co_firstlineno/co_positions); `build_tb_chain` interp.rs:3006-3060 (synthetic frames; wave-57/W112 co_positions and getargs patches).
- Scrambling suspects for F-INTERP-2: the two different file sources (fn_entry_file at exit vs frame.globals.__file__ at catch, and the `already` dedupe at interp.rs:25853-25858) plus the module-frame prepend order convention (interp.rs:1146-1149).

## Q7 — typing hang + importlib degradation repro probes (gh #442)
- Named repro probes EXIST and are committed (`git ls-files tests/t5-probe`):
  - `tests/t5-probe/t4_typing_contextmanager_hang.py` (Wall 1, referenced NEXT-T5.md:53-54),
  - `tests/t5-probe/importlib_machinery_stub_repro.py` (Wall 2 F2),
  - `tests/t5-probe/splitlines_keepends_repro.py` + `splitlines_diff_probe.py` (Wall 2 F1),
  - plus torch stage probes (torch_r8_stage_import.py, torch_stage_probes.py) and JSON records.
- Wall text: `plans/antipythony/05-ecosystem-t2/NEXT-T5.md` — Wall 1 header :26 ("from typing import ContextManager HANGS"), getattr route note :36-44 ("Our vendored typing's __getattr__ chain enters an unbounded loop"), Wall 2 header :56, F1/F2/F3 :58-90.
- Vendored typing module-level `__getattr__`: `vendored_stdlib/typing.py:3904` (ContextManager branch :3914-3916 → `_alias(getattr(contextlib, "AbstractContextManager"), 2, name=attr, defaults=(bool | None,))` — the `bool | None` default eval is what hits the module __getattr__/make_union re-lock documented fixed at interp.rs:23285-23301). Other `__getattr__` defs in typing.py: 166, 534, 1312, 2228.

## Q8 — buffer-protocol getbuffer plumbing (gh #443 context / #439 tier)
- C-API band exists: `crates/ap-ce/src/exports_buffer.rs` — `PyObject_GetBuffer` :258, `PyBuffer_Release` :357, `PyObject_CheckBuffer` :378, `PyBuffer_FillInfo` :433, `PyBuffer_FillContiguousStrides` :484, `PyMemoryView_GetContiguous` :509, `PyMemoryView_FromObject` :587, `PyMemoryView_FromMemory` :640, `PyMemoryView_FromBuffer` :672, `PyBuffer_IsContiguous` :720.
- BUT the exporter is payload-limited, not a per-type slot: `buffer_export(h)` exports_buffer.rs:102-115 only accepts `CePayload::BytesMarker`/`Opaque→Value::Bytes`; the type-dispatch is `crate::runtime_ctx::buffer_export_of(&v)` runtime_ctx.rs:310; released-view/readonly semantics :175, :275. No `tp_as_buffer`/`bf_getbuffer` slot struct exists in ap-ce/ap-obj (grep hits are doc comments only) — there is no per-type getbuffer slot registration seam yet; that's exactly the "buffer-protocol tier" gap (gh #439).
- Python-side memoryview state: `crates/ap-run/src/buffers.rs` (`make_memoryview_obj` :45, `mv_state` :101, `exporter_of` :221, `bytearray_data_pub` :242) — exporter set = bytes/bytearray only.

## Q9 — gate suite inventory a fix leaf must run
- `cargo test -p ap-ce`: 173 `#[test]` fns total (159 in `crates/ap-ce/tests/` — 23 files — plus 14 in src).
- `ap-cli --test stdlib*`: 3 files, 61 fns — `crates/ap-cli/tests/stdlib_modules_differential.rs` (52), `crates/ap-cli/tests/gh203_stdlib_exc_lazy_registration.rs` (4), `crates/ap-cli/tests/gh422_stdlib_faces_differential.rs` (5).
- Differential suites: 50 `*differential*` files in `crates/ap-cli/tests/` (e.g. gh418_421_cefaces, t5_*_differential, facenames_*, fw2/fw3_netio) and 51 in `crates/ap-run/tests/` (79 files there total). Import/traceback-touching leaf gates: `crates/ap-cli/tests/gh222_importlib_metadata_differential.rs`, `build_ext_gate.rs` (APX_EXT_DIR gate), and the t3chat driver harness probes `t3chat/probe_s3.py|probe_s5.py|probe_cs.py|probe_phl.py`.

## Q10 — t3chat driver deps
- `t3chat/deps/libpydantic_core.so` IS committed (git ls-files; also `pydantic_core.so`, `pydantic_core.c`, `apx_python.h`, `libhdrmod.so`). The two .so files are DIFFERENT artifacts (md5 libpydantic_core.so 6cb2d74b19c745b2a90ee39b6b2c9a57 vs pydantic_core.so 5dbe2b820763b0f32ee7ed660e65a922); the lib-named one does carry `__version__` + `PyInit`-band strings (it's the `lib{name}.so` spelling `ext_lib_candidates` prefers, ce_bridge.rs:3447). gh #438's "probe .so lacks __version__" premise should be re-verified against the .so the run actually dlopens (order: `.` , APX_EXT_DIR, script dir; lib<name> before <name>).
- `t3chat/colorsys.py` is committed and BYTE-IDENTICAL to `vendored_stdlib/colorsys.py` (diff rc=0). Implication: it's a stale pre-fix shim (the gh #443 "colorsys fixed by T5-prime leaf" state); vendoring is already satisfied via vendored_stdlib — the t3chat copy only shadows it through script-dir sys.path precedence and can be dropped once re-verify passes.

## Cross-cutting notes for the tree
- The single most load-bearing asymmetry for #437: `import_from_module` consults `attr_on_module` (dict-only, importer.rs:2869) before anything resembling PEP 562; the `attr_get_public` fallback does invoke module `__getattr__` (interp.rs:23347) but from inside the fallback it RE-ENTERS import_module for the sibling import while the package ns is still partial — no re-entry marker exists to make that a sys.modules-style wait/fail (Q2).
- Traceback attribution has THREE independent file sources (fn_entry_file at 14144/2997, frame.globals.__file__ at 25845, script fallback at 1150/render 486-500) — #441 fixes should converge these.
