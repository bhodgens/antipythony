# NEXT-T5-R2 — native _ctypes/dlopen surface: the torch chain reaches the symbol wall

Date: 2026-11-29. Worktree: `~/.git/worktrees/leaf-t5-r2` (branch
`fix-t5-r2`, off main `8e58f7d`). Target dir: `target` (CARGO_BUILD_JOBS=4,
one cargo lane). Helper bins built BEFORE every suite measurement
(`cargo build -p ap-cli --bin ap-run-eval --bins --release`); binary mtime
verified before each measurement round.

## Survey (what the chain needs at the stop point)

torch/__init__.py:380 `_load_global_deps()`:
`ctypes.CDLL(global_deps_lib_path, mode=ctypes.RTLD_GLOBAL)` (an identical
retry in the OSError arm at :403). After it, `from torch._C import *`
loads `_C.cpython-314-darwin.so`, whose dep chain
(`@rpath/libtorch_python.dylib`) carries 345 undefined `Py*` symbols. The
vendored ctypes shim (v0, scrapy-era) had NO RTLD_* constants and an
inert CDLL (attr calls returned 0). CPython 3.14.7 live pins captured
first: RTLD_GLOBAL=8, RTLD_LOCAL=4, DEFAULT_MODE=4 (darwin), CDLL repr
`<CDLL 'name', handle <hex> at 0x<hex>>`, dlopen-refcount handle identity
(`a._handle == b._handle` for the same file), missing lib -> OSError
`dlopen(<path>, 0x000A): tried: ...` (CPython _ctypes ORs RTLD_NOW into
every mode — pinned mode=1 -> 0x0003), dunder getattr -> AttributeError(name),
missing symbol -> AttributeError `dlsym(0x…, name): symbol not found`,
libtorch_global_deps.dylib loads rc=0 under real CPython.

## Shape decision (recorded per the contract)

NATIVE `_ctypes` module + the vendored shim extended to import from it
(Option B) — NOT full-Rust ctypes. Rationale: CPython itself splits this
way (thin ctypes.py over the C _ctypes); the shim's inert
Structure/POINTER/CFUNCTYPE/c_* surfaces serve other chains (scrapy
display, webbrowser, platform) that the torch chain doesn't touch, and
re-implementing them in Rust buys nothing for the gate. New file:
`crates/ap-run/src/ctypes_mod.rs` (registry entry `("_ctypes", …)`;
vendored `ctypes/__init__.py` v2 does
`from _ctypes import RTLD_LOCAL, RTLD_GLOBAL, dlopen as _dlopen, CDLL`).

Handle model: dlopen pointers live in a process-global table; the
Python-facing `_handle` is the table KEY; same-name loads reuse the SAME
slot (preserves the CPython handle-identity pin; dlclose not on the chain
path). CDLL is an Opaque named `ctypes.CDLL` with `_name`/`_handle` attrs
+ CPython repr; `type(lib).__name__ == "CDLL"` wired through the three
type arms (interp.rs Type-call arm, builtin_type arm, interp.rs
:9xxx builtin-fallback arm). getattr = dlsym via the `cdll_attr_pub`
native_attr arm; an access-time AttributeError is signaled through the
`__ap_attr_err__` marker raised inside attr_get (CPython-exact texts).
_FuncPtr markers are callable; CALLING through the raw address raises
loud NotImplementedError (v0 gap, never silent-0 like the old shim).

## En-route chain fixes (discovered at the new stops)

1. `platform.system()` returned "macos" (env::consts::OS); torch gates
   `lib_ext = ".dylib" if platform.system() == "Darwin"` on the kernel
   name. Fixed: macos->Darwin, windows->Windows, linux->Linux.
2. The file finder adopted `torch/_C` (a .pyi-only DIR beside the real
   `_C.cpython-314-darwin.so`) as an empty namespace package. Fixed:
   extension-suffix probe (`.cpython-314-darwin.so` / `.abi3.so` / `.so`)
   before the namespace fallback in `find_on_path` + `find_submodule`
   (CPython FileFinder order), plus a `Found::Extension` arm in
   `exec_found`: dlopen NOW|LOCAL -> dlerror surfaced as ImportError;
   successful dlopen -> PyInit through the ap-ce bridge.
3. `sys.getdlopenflags`/`setdlopenflags` + `os.RTLD_{LAZY,NOW,LOCAL,GLOBAL}`
   landed (the torch USE_RTLD_GLOBAL arm reads them; default off).

## NEW CHAIN STOP (named precisely; the RTLD_GLOBAL stop is cleared)

```
STAGE1 comfy.options OK
STAGE2 folder_paths OK
STAGE3 import torch (the wall)
ImportError: dlopen(/opt/homebrew/lib/python3.14/site-packages/torch/
  _C.cpython-314-darwin.so, 0x0006): dlopen(...): symbol not found in
  flat namespace '_PyBaseObject_Type'
```

The chain advances PAST ctypes.RTLD_GLOBAL, through
`_load_global_deps` (the real `CDLL(libtorch_global_deps.dylib,
mode=RTLD_GLOBAL)` dlopens rc=0), deep into torch/__init__ (line ~1050),
and dies AT the dlopen undefined-symbol wall — `_PyBaseObject_Type` is
the first `Py*` symbol dyld cannot resolve against our binary (delta now
173 undefined vs ~172 covered exports of 291; the NEXT-T5 delta was 161
at e95174e — the binary evolved). This is exactly R8's capture scope;
reaching it is this leaf's SUCCESS gate. Reproduced 3/3 with
byte-identical stop text.

## Gates (all first-hand)

- RED-first pins: 7 new differential tests
  (crates/ap-cli/tests/t5_ctypes_differential.rs). Each demonstrated RED
  on the pre-fix binary FIRST (exit-code/stdout mismatches captured in
  the session), then GREEN after: `t5_ctypes_rtld_constants`,
  `t5_ctypes_cdll_load_and_repr`, `t5_ctypes_handle_caching`,
  `t5_ctypes_missing_lib_oserror`, `t5_ctypes_getattr_surfaces`,
  `t5_ctypes_cdll_call_shape` (the exact torch call shape on the staged
  wheel), `t5_os_rtld_constants`. Final: 7 passed / 0 failed.
- `cargo test -p ap-run`: 25 suites, 260 passed, 0 failed (unchanged from
  R1 — zero regressions).
- `cargo test -p ap-cli --test stdlib_modules_differential`: 51 passed /
  1 failed — the 1 (`a3_oserror_str_format_differential`) PROVEN
  PRE-EXISTING first-hand this session: stashed ALL worktree changes,
  rebuilt, re-ran the a3 test on the clean tree -> same failure (the
  R1-documented except-tombstone engine bug; out of scope).
- ctypes-consumer smoke (scrapy/platform chains): `import ctypes,
  ctypes.util, platform; from ctypes import CDLL, c_char_p,
  create_string_buffer, Structure, POINTER` — RC=0, outputs byte-match
  CPython except `find_library` (returns None — the DOCUMENTED v0
  ctypes/util.py deviation, unchanged).
- stdlib-provenance --check OK (508 files, 156 deviated); embedded store
  regenerated (include_bytes! face — no data.rs delta; shim v2 bytes ride
  the file).
- Zero NEW unsafe beyond the FFI blocks (each with a SAFETY comment:
  CString liveness, dlerror single-read, table-owned handle); pre-commit
  unsafe gate passed with the [unsafe-ok] tag.
- Torch chain stop reproducible 3/3 on the final mtime-verified binary.

## Files

- crates/ap-run/src/ctypes_mod.rs (NEW — native _ctypes face)
- crates/ap-run/src/lib.rs (module decl), builtins_modules.rs (registry
  entry, `_ctypes` dispatch arm, os.RTLD_* consts, platform.system fix)
- crates/ap-run/src/importer.rs (Found::Extension, extension-suffix
  probe, dlopen exec arm)
- crates/ap-run/src/interp.rs (CDLL/_FuncPtr type naming,
  __ap_attr_err__ raise arm)
- crates/ap-run/src/builtins.rs (sys.get/setdlopenflags, type-naming,
  _FuncPtr call-through guard)
- vendored_stdlib/ctypes/__init__.py (v2), vendored_stdlib/DEVIATIONS.toml
- crates/ap-cli/tests/t5_ctypes_differential.rs (NEW — 7 pins)

Commits: 32fbe89 (native _ctypes + shim v2 + provenance), 12eea85
(extension finder + dlopen seam), 4a4-trio (pins + type naming).

## Honest gaps / filed for later

- CDLL func-pointer CALL-THROUGH is not implemented (loud
  NotImplementedError naming the symbol). The chain doesn't need it
  before the symbol wall; real C f-call machinery is Plan-10 territory.
- `_ctypes` lacks the C data-type machinery (Structure/Union as native
  objects, CFuncPtr, ArgumentError semantics) — the shim's inert Python
  classes keep serving; file when a chain needs real ones.
- `ctypes.util.find_library` still returns None (documented v0 deviation).
- The wall symbol `_PyBaseObject_Type` is a DATA symbol (type object
  struct), not a function — R8 should note dyld resolves data symbols
  eagerly; the 173-symbol delta re-measure belongs to R8.
- sys.getdlopenflags reports the CPython-darwin default (RTLD_NOW|LOCAL=6)
  and setdlopenflags is a no-op (no per-dlopen mode plumbing) — the torch
  USE_RTLD_GLOBAL arm is default-off; noted for when it matters.
- FUZZ_SEEDS.txt rows appended by test runs were reverted (test-generated).
