# NEXT-T5-PYINIT — issue #42: the PyInit-registration wall + the 13 remaining _Type cells

Leaf: `fix-t5-pyinit` (worktree `~/.git/worktrees/leaf-t5-pyinit`, base main @
cc2976d). Task: after R14 cleared the static-init SEGV, torch/_C dlopened but
never invoked `PyInit__C` — "loaded but has no registered PyInit surface"
(graceful rc=0, 3/3). Fix the registration wall, convert the remaining 13
`_Type` token cells, record the new stop.

## SURVEY (first-hand)

CPython 3.14.7 flow mirrored: `dlopen(RTLD_NOW|RTLD_LOCAL)` →
`dlsym(handle, "PyInit_" + shortname)` (PEP 489: shortname = everything after
the last dot) → call → EITHER single-phase (returns a module; exec is the
create) OR multi-phase (`PyModuleDef_Init` returned the RAW def; create via
FromDefAndSpec semantics, then walk `m_slots`: Py_mod_create=1 consulted,
every Py_mod_exec=2 run with the module). Our importer's `Found::Extension`
arm (importer.rs:1628) dlopened via `ctypes_mod::dlopen_slot` then consulted
the ce module registry — populated only by source-shim extensions via
`apx_register_module_init`, never by real binaries → the graceful ImportError.

KEY FINDING (the conversion gap the leaf was priced for): a binary wheel's
static `PyModuleDef` uses CPython's FULL layout — 40-byte `PyModuleDef_Base`
first, so `m_name` sits at +40, `m_methods` at +64, `m_size` at +56,
`m_slots` at +72 — while our `apx_python.h` header's 4-field PyModuleDef has
`m_name` at 0 / `m_methods` at 24 (the `antipythony build-ext` dialect).
`api::module_create` read offsets 0/24 blindly: torch's `initModule` →
`PyModule_Create2(def)` → `cstr(def+0)` read the ob_refcnt word as a char*
→ strlen SEGV (the first post-registration crash, lldb-verified).

## LANDED

### 1. The PyInit face (`crates/ap-ce/src/exports_dlopen.rs`, new)
`dlopen_and_run_pyinit(path, module_name)`: dlopen → dlsym
`PyInit_<short_name(full)>` → call → convert the return through BOTH
dialects:
- OWN-HANDLE (single-phase against our bridge): recognized exactly by
  module-registry membership (PyModule_Create2 pushed the row before PyInit
  returned; zero derefs on possibly-foreign pointers), then re-keyed to the
  full dotted module name.
- CPython-LAYOUT DEF (multi-phase OR single-phase compiled against real
  CPython headers): `module_from_cpython_def` mints our module handle,
  registers under the def's m_name, walks `m_slots` (Py_mod_exec slots run
  with the module handle; Py_mod_create consulted), installs the method
  table at the CPython offsets.
The importer's `Found::Extension` arm now calls this face, then the EXISTING
ce seam (`native_ce_module`/`finish_module` — the pydantic_core path)
materializes the runtime module Value and inserts sys.modules.

### 2. The dialect discriminator (fault-free, lldb-driven)
Probing a bogus candidate m_name pointer with a plain load SEGVs (the fault
address IS the immortal ob_refcnt word reused as a pointer — hit twice
during bring-up). Fix: `apx_cstr_plausible` (apx_shim.c) —
`vm_read_overwrite`-backed printable-NUL-string test, never faults;
`api::module_create` picks the layout dialect by m_name plausibility on both
candidates.

### 3. Per-module state (`api::module_states` + PyModule_GetState)
torch's `initModule` writes its per-module dict through
`PyModule_GetState(module)` UNCONDITIONALLY (no NULL check — our constant
NULL was the second crash). `module_create` now allocates a zeroed m_size
buffer for dialect-b defs (m_size at +56) and GetState resolves it.

### 4. Companion faces hit by torch's init
- `PyModule_AddStringConstant`: real exported symbol (wheels reference the
  symbol, not CPython's macro).
- `PyObject_SetAttrString`: foreign-static-type arm — torch sets
  `__module__` on RAW static PyTypeObjects (THPDtypeType etc.); the
  fault-free `apx_foreign_cpython_object` probe routes those writes to a
  side table instead of a value_of deref on foreign memory.

## THE NEW STOP (past PyInit, precisely characterized)

`tests/t5-probe/torch_t5_pyinit_after.json`. Chain: PyInit__C resolved and
CALLED → initModule runs → PyModule_Create2 (dialect-b) OK → GetState OK →
THPGenerator_init, THPException_init, THPSize_init COMPLETE → SEGV inside
torch's `THPDtype_init` at ITS call `PyDict_SetItemString(state_dict, key,
NULL)`: torch passes a still-NULL class-object global (libtorch local
`__DATA` word, symbol-stripped) because an earlier init step's class mint
did not produce the object torch expects against our partial C-API surface.
rc=139 SIGSEGV, 3/3 deterministic. NEXT WALL: deeper torch type-object
class minting (the `*_init` steps that store class pointers into torch
globals — needs our PyErr_NewException/PyType_FromSpec faces to satisfy
torch's exact expectations, or the missing C-API call they route through).
NOT attempted past honest-stop: 2 attempts spent (module dialect + state
were en-route fixes that advanced the chain; the foreign-attr table was the
2nd attempt on the next sub-wall).

## SECONDARY: the 13 remaining _Type cells → TypeLayoutCell

`exports_alias.rs`: the 13 tokens (PyCFunction/PyCell/PyCode/PyFrame/PyGen/
PyProperty/PySlice/PyCapsule/PyMethod/PyFunction/PyClassMethod/
PyStaticMethod/PyInstanceMethod `_Type`) moved from `alias_data!` to
`alias_type_layout!`; `exports_typelayout.rs` LAYOUT_NAMES 15 → 28 with
live-probed CPython 3.14.7 arm64 `tp_basicsize` values (ctypes probe:
PyCFunction 56, PyCell 24, PyCode 208, PyFrame 152, PyGen 152, PyProperty
64, PySlice 40, PyCapsule 64, PyMethod 48, PyFunction 152, PyClassMethod 32,
PyStaticMethod 32, PyInstanceMethod 24) + tp_name python names. CORRECTION
en route: the live probe also fixed `PyTuple_Type` 40 → 32 and
`PyBytes_Type` 40 → 33 (the R14 table had two wrong values; round-2 test
updated). `populate_all` is now slice-length-generic.

## PINS (RED-first)

- PRE-fix pin (captured on this branch before the fix): graceful ImportError
  `extension module 'torch._C' loaded but has no registered PyInit surface`,
  rc=0, 3/3.
- POST-fix pin (CI-portable unit test, no CPython headers needed):
  `exports_dlopen::tests::dlopen_and_run_pyinit_wheel_shaped_so` — builds a
  header-free hand-rolled CPython-layout PyModuleDef .so (PyModuleDef_Init
  face + Py_mod_exec slot + method table), runs the face, asserts
  registration under the def name AND the rekeyed full name, exec-slot
  execution (read back via the .so's own counter), and ns method-table
  install.
- Live-wheel probe: /tmp staged t5wheel (compiled against real CPython 3.14
  headers) imports, probe() callable, exec_ran present, sys.modules True.
- geom source-shim regression: byte-identical vs CPython post-change.

## GATES (first-hand)

- `cargo test -p ap-ce`: 16 suites ok, 107 passed / 0 failed.
- `cargo test -p ap-run`: 25 suites ok, 266 passed / 0 failed — EXCEPT
  `tier_seam_differential`: memory-pressure preflight REFUSAL (machine-wide,
  co-tenant sessions; same recorded refusal as R14). It cleared ONCE during
  retries (1 test passed) before pressure returned; not a code failure.
- Wheel probe + geom differential: green. Torch chain: rc=139 3/3 at the
  new named stop.

## Honest gaps

- tier_seam_differential unverifiable this session (documented preflight
  refusal; re-verify in a quiet window).
- torch's THPDtype_init wall needs the class-mint work above — filed as the
  next T5 leaf.
- Py_mod_create consult is best-effort (a create fn returning its OWN module
  object is unsupported; recorded divergence).
