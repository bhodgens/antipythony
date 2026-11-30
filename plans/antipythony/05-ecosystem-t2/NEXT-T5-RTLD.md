# NEXT-T5-RTLD — the parked-WIP regression repaired: the whole T5 C face + ctypes face
# restored; torch chain PAST the RTLD_GLOBAL wall 3/3 to the pybind cpp_function
# alloc wall (structural, filed)

Leaf T5-RTLD (main checkout, base main @ 539128f3).

## The root cause discovery (this session's primary finding)

The parent-reported stop (`AttributeError: 'module' object has no attribute
'RTLD_GLOBAL'`) is NOT a missing feature — it is a REGRESSION. Git archaeology:

- The native `_ctypes` face + vendored ctypes v2 shim LANDED in t5-r2
  (32fbe898 + 12eea859, merged 5aa19ab3, 2026-11-29 03:31) and the torch chain
  passed RTLD_GLOBAL then.
- The reprdef trunk (0dc2937d..020978a1, 2026-11-29 21:07–22:19) carried the
  FULL T5 C face (alias band, typelayout, pyfunc, t5small, dlopen+PyInit,
  thread-attach, capsules/weakrefs/buffers seams) and the torch import chain
  COMPLETED rc=0 3/3 (record 85754c63).
- The "parked sibling WIP" commit 755863d0 (2026-11-29 23:17, on main)
  DELETED 271 files' worth of that work (12.9K lines): ctypes_mod.rs,
  exports_alias/typelayout/pyfunc/t5small/dlopen/t5r4/weakdict/buffer/
  capsule/unicode_classify, apx_shim.c, apx_python.h, capsules.rs/weakrefs.rs/
  buffers.rs, the importer extension finder + _datetime band, the t5_ctypes
  differential — every gate-verified leaf since the R2 merge.
- The fixwave merge (74ad3955) built on top of the parked wipe, so main
  (@539128f3) has been running WITHOUT the entire T5 C face since 2026-11-29
  23:17. All T5 chain "advances" recorded after that (openfd/forkexec) were
  real but ran on a crippled face.

## Restored (3 commits)

1. `fff3969f` — the 7-pin t5_ctypes_differential (RED-first re-verified
   first-hand: pre-restore binary = `ModuleNotFoundError: No module named
   '_ctypes'`; CPython 3.14.7 = `8 4 / 4`).
2. `55a296c9` — ctypes_mod.rs (native dlopen/dlsym/dlclose face, handle
   identity table, CPython-exact error texts) + vendored ctypes v2 shim +
   DEVIATIONS.toml + registry/dispatch/native_attr wiring.
3. `e00c6f8d` — the FULL ap-ce C-face band restored from the reprdef trunk
   (0dc2937d) with the fixwave (97f5e9ff) UNION: G3 CeInstance PEEK, G12
   payload free + witness counter, G8 Vec frame-fill + class-dict honor;
   NEW: `PyType_GenericAlloc` foreign/heaptype alloc arms (see below);
   immortal() registered in the minted set; duplicate PyEval_Save/Restore
   dropped (t5small owns them).
4. `a8442d65` — ap-run wiring: registry/dispatch/type-name arms (CDLL/
   _FuncPtr in all 3 type() dispatch sites), `__ap_attr_err__` access-time
   raise, os.RTLD_*, sys.get/setdlopenflags, `platform.system()` →
   **Darwin** (was Rust-consts `macos` — torch gates its .dylib CDLL on it),
   the `_datetime` band, `Found::Extension` + `extension_candidate`
   (CPython FileFinder order: `.cpython-314-darwin.so` beats the
   .pyi-only namespace dir for torch/_C), the dlopen+PyInit exec arm,
   Frame.fn_key/co_name_of.

## THE GATE

- OLD stop: `AttributeError: 'module' object has no attribute 'RTLD_GLOBAL'`
  (torch/__init__.py:380 _load_global_deps).
- NEW stop: **`RuntimeError: cpp_function::cpp_function(): Could not allocate
  function object`** 3/3 (debug AND release, mtime-verified 08:11/08:12 MST
  2026-11-30), rc=0. The chain now: CDLL(libtorch_global_deps.dylib,
  RTLD_GLOBAL) succeeds → torch/_C .so found by the restored extension finder
  → dlopen NOW|LOCAL succeeds (the alias band symbols resolve) → PyInit__C
  runs (module_create(torch._C) + 218 methods + 9 NewException mints) → dies
  in pybind `cpp_function::initialize_generic +3972` inside
  `torch::autograd::initTorchFunctions` ← `THPVariable_initModule` ←
  `initModule +560`. The failing call: `PyType_GenericAlloc` on an UNMINTED
  type object with ob_type=0 and tp_basicsize=0 (pybind's half-ready static
  cpp_function type — never FromSpec'd through us, never PyType_Ready'd).
- ROUND ACCOUNTING: 2 rounds used (round 1 = the restore itself: ctypes face
  + platform + finder + _datetime; round 2 = the GenericAlloc foreign/
  heaptype alloc arms). Honest-stop reached.

## Classification of the new stop

- `pybind cpp_function static type init` — **structural** (not the same
  small-surface class as RTLD/`__file__`/platform): pybind's static type
  objects need REAL PyType_Ready semantics (ob_type/tp_base/tp_dict fill)
  plus allocation honoring a type whose C-level layout pybind owns. Filed as
  a gh issue with the lldb backtrace + trace evidence.
- Follow-on (already proven working this session, no issue needed):
  CDLL(mode=RTLD_GLOBAL) of libtorch_global_deps.dylib + handle caching +
  dlerror OSError texts are byte-exact vs CPython 3.14.7 (t5_ctypes 7/0).

## Gates (first-hand, mtime-verified binaries before every run)

- `cargo test -p ap-run`: **270 passed / 0 failed** (25 suites).
- `cargo test -p ap-ce`: **52 passed / 0 failed** (5 suites) — the two
  fixwave pins (G3 second-conversion, richcompare Bool) RED→GREEN during the
  union integration.
- Prior differentials byte-exact: t5_forkexec **10/0**, t5_ctypes **7/0**,
  t5_openfd **2/0**, build_ext geom **8/0**, tier_seam (tier_mode)
  **3/0**, stdlib_modules **48/0**.
- ctypes-consumer smoke byte-match vs CPython (RTLD consts, CDLL type/repr,
  callable symbols, create_string_buffer).
- Helper bins DEBUG+RELEASE pre-built per the GOTCHA (the 12-suite
  stale-bin failure class avoided).

## Honest gaps

- The `PyType_GenericAlloc` foreign arm (basicsize clamp 16..1MB, ob_type
  wire) is a POSTURE, not byte-exact CPython: real GenericAlloc propagates
  the type's tp_alloc slot and init protocol. Enough for alloc-fail
  elimination; the pybind static-type Ready band is the follow-up.
- The strays I found parked in the working tree (`format.rs` WTF-8 comment
  retarget + 20 FUZZ_SEEDS lines) are NOT this leaf's work — stashed, not
  committed (owner sessions should reclaim via `git stash pop`).
- GOTCHA re-confirmed: the parked-WIP commit class can silently delete
  gate-green work on main. Any session parking "verbatim" state MUST list
  deletions explicitly; the fixwave merge that lands on top of a park
  inherits the wipe.
