# gh #444 design-enum — PEP 489 multi-phase init surface map

Read-only enumeration (no cargo, no repo edits). Evidence collected 2026-12-17 on this machine.

## 1. Staged binary survey (cp314 macos arm64)

Exact paths inspected (homebrew site-packages; uv archive-v0 cache had no
numpy/torch donor dirs):

| .so | PyInit export | init style | confidence |
|---|---|---|---|
| `/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so` (3.6M) | `_PyInit__multiarray_umath` @ 0x136008 | **MULTI-PHASE** | **HIGH** |
| `/opt/homebrew/lib/python3.14/site-packages/torch/_C.cpython-314-darwin.so` (49K) | `_PyInit__C` @ 0xd48 | **SINGLE-PHASE against real libpython** | **HIGH** |

### numpy `_multiarray_umath` — static evidence chain

1. `nm -gU`: exports `_PyInit__multiarray_umath`.
2. Disassembly (`objdump -d --disassemble-symbols`):
   ```
   adrp x0, 0x305000 ; add x0, x0, #0x38   ; -> 0x305038 = static PyModuleDef
   b    _PyModuleDef_Init                  ; tail-call
   ```
   `nm -u` confirms `_PyModuleDef_Init` and `_PyObject_InitVar` are undefined
   imports (resolved against the host interpreter at dlopen).
3. Static def at file/vaddr 0x305038 (dyld hard-linked base == vaddr), raw dump
   (`otool -l` segments + byte read, slots targets cross-checked with
   `dyld_info -fixups` since file bytes are pre-fixup):
   - def+32 (m_base.m_copy) = 0 (pre-fixup; rebase target 0x2AB95E =
     `multiarray_umath` name string region — actually fixup at +24/+32 band;
     see slots row below), m_size (+56) = **0**, m_slots (+72) rebase target
     **0x305A60**.
   - Slots table @0x305A60 (raw file ints; pointers are fixups):
     ```
     slot=2 (Py_mod_exec)            -> value 0x13c51c  (exec fn, in __text)
     slot=3 (Py_mod_multiple_interpreters) -> value 0 (NOT_SUPPORTED)
     slot=4 (Py_mod_gil)             -> value 1 (GIL_NOT_USED)
     slot=0 terminator
     ```
   So numpy's def = HEAD_INIT, m_size=0, m_slots with **Py_mod_exec,
   Py_mod_multiple_interpreters=0, Py_mod_gil=1**. No Py_mod_create slot.
   (The +24..+32 words hold m_index/m_copy; m_copy raw 0x2ab95e fixups to the
   name area only after PyModuleDef_Init runs — pre-run static def shows the
   HEAD_INIT zeros, matching the layout.)

### torch `_C` — static evidence chain

1. `nm -gU`: exports `_PyInit__C` only.
2. `otool -tV -p _PyInit__C`: the whole function is
   `b 0xd4c ; symbol stub for: _initModule` — a tail-call to **`_initModule`,
   which `nm -u` lists as UNDEFINED**: it resolves at dlopen against the host
   process (real CPython exports `initModule` from torch's C++ side via
   libtorch_python/`torch/csrc` — not present in this .so itself).
   No PyModuleDef struct is referenced inside `_C.so` text; there is no
   `PyModuleDef_Init` import.
3. Therefore torch._C is **single-phase**: its PyInit calls into C++ `initModule`
   which does `PyModule_Create`-style creation against the host libpython.
   Confidence HIGH for "not multiphase-in-this-image"; the def itself lives in
   libtorch_python's data (outside this .so), so we cannot statically read its
   m_size from `_C.so` alone — but the dispatch style is settled by the
   undefined-import + tail-call shape.

**Consequence for the seam:** the #444 wall text for torch ("no registered
PyInit surface") is NOT fundamentally a multiphase problem — torch._C's PyInit
runs C++ that calls *CPython's* `PyModule_Create2`, not ours; the returned
pointer is neither an own CeObject handle nor a CPython-layout def we minted —
it's a real `PyModuleObject*` from the host libpython. The multiphase fix for
numpy and the "foreign single-phase module object" case for torch are two
distinct arms of the same seam (see §5).

## 2. Current ce init path — exact sequence today

Two entry routes into the same executor:

**Route A (top-level, ap-run):** `crates/ap-run/src/importer.rs`
`find_on_path` → `Found::Extension` minted at **importer.rs:567** (dir-sibling
candidate) — dispatch arm at **importer.rs:2411**:

```
import_module(name)
 └─ importer.rs:2429  ap_ce::exports_dlopen::dlopen_and_run_pyinit(file, name)
     ├─ exports_dlopen.rs:442   dlopen(path, RTLD_NOW|RTLD_LOCAL)
     ├─ exports_dlopen.rs:460   dlsym("PyInit_<shortname>")   [short_name: rsplit('.')]
     ├─ exports_dlopen.rs:461   NULL -> ImportError "'{path}' does not export {sym}"
     ├─ exports_dlopen.rs:506-507  call PyInit -> ret
     ├─ exports_dlopen.rs:548   ret==0 -> err_take() or "{sym} returned NULL without setting an error"
     ├─ exports_dlopen.rs:559   is_own_handle(ret)?  -> SINGLE-phase our-bridge arm
     │     └─ rekey_module(def_name, full)  (:617)  -> Ok
     └─ exports_dlopen.rs:572   module_from_cpython_def(ret)  -> MULTI-phase / foreign-def arm
           ├─ :132 is_cpython_layout_def gate (m_name readable at +40)
           ├─ :315 mint ns (__name__/__doc__ from def) ; :327 mint_layout_module
           ├─ :328 registry push under def's m_name
           ├─ :365 read m_size (+56); >=0 -> alloc module-state buffer (:371-388)
           ├─ :392 install_methods_cpython_layout (+64 walk, 4096-row cap)
           └─ :397 run_slots_cpython_layout (:211): walk m_slots (+72),
                 Py_mod_create(1) best-effort f(0, def)  [DIVERGENCE: return ignored]
                 Py_mod_exec(2)  f(h, 0)  [DIVERGENCE: wrong 2nd arg, see §5]
                 rc!=0 -> Err("exec slot failed") -> ImportError
                 "extension '{name}' exec slot failed: {e}"  (exports_dlopen.rs:399-402)
 └─ importer.rs:2432 native_ce_module(interp, base)  (base = short name)
     └─ None -> importer.rs:2444 retry native_ce_module(interp, name)
         └─ None -> **ImportError minted at importer.rs:2449-2454**:
            "extension module '{name}' loaded but has no registered PyInit surface"
```

**Route B (dotted submodule, ce_bridge):** `crates/ap-run/src/ce_bridge.rs`
`ensure_loaded` :3482-3541 — dlopen_fullname; ImportError texts minted at
**:3507-3510** (`dlopen {}: {}`) and **:3517-3521** (`extension '{}' has no
PyInit symbol`) — then at **:3533** routes the SAME two-dialect conversion via
`dlopen_and_run_pyinit` (t5-exec leaf comment :3523-3531; the old direct-call
arm that left multiphase results unconverted is gone).

**Where the observed stops are minted today:**
- torch._C: dlopen OK; `PyInit__C` tail-calls the undefined `initModule`
  stub; if that C++ runs against our exported fake libpython symbols it
  produces an object that is neither own-handle nor layout-def-passing, or
  registers nothing under our `PyModule_Create2` — the import lands at
  importer.rs:2452 "loaded but has no registered PyInit surface"
  (recorded in tests/t5-probe/torch_r14_after_typelayout_r2.json, 3/3 runs).
- numpy: the t5 chain shows a **Py_mod_exec stop** — that is exports_dlopen.rs
  run_slots `rc != 0` → `Err("exec slot failed")` → ImportError
  "extension '{name}' exec slot failed: exec slot failed" (the gh#189 debug
  face at :268-274 prints the slot's own error state under APX_CE_TRACE).

So the slot walk ALREADY EXISTS and numpy already reaches its exec slot —
#444's wall is the exec slot *failing under our bridge*, not absent dispatch.
(The 09b brief's "negative m_init" framing needs correcting — see §3.)

## 3. CPython 3.14 semantics (verified against headers + upstream source)

Sources: `/opt/homebrew/Cellar/python@3.14/3.14.7/.../Headers/moduleobject.h`
(official, byte-matches upstream 3.14 branch), upstream
`Objects/moduleobject.c` + `Python/import.c` @ 3.14 (raw.githubusercontent,
fetched).

**Slot ids (moduleobject.h:74-85):** `Py_mod_create=1`, `Py_mod_exec=2`,
`Py_mod_multiple_interpreters=3` (≥3.12), `Py_mod_gil=4` (≥3.13),
`_Py_mod_LAST_SLOT=4`. Any slot id outside 0..4 →
`SystemError: module %s uses unknown slot ID %i` (FromDefAndSpec2) /
`initialized with unknown slot %i` (ExecDef). Slot values for 3:
0=NOT_SUPPORTED, 1=SUPPORTED, 2=PER_INTERPRETER_GIL; for 4: 0=GIL_USED,
1=GIL_NOT_USED. PyModuleDef_Slot = `{int slot; void *value;}` (16B stride on
LP64); table NULL-terminated by slot==0.

**The `m_init` name collision — resolve before designing:**
- `PyModuleDef.m_base.m_init` is **`PyObject *(*)(void)` — a POINTER field,
  never negative**. Set by `_PyImport_RunModInitFunc` for single-phase
  m_size≥0 modules; read by `reload_singlephase_extension` on re-import.
  There is NO "negative m_init" in CPython.
- **`m_size`** (Py_ssize_t, offset +56) is the field that goes negative:
  single-phase legacy = **-1**; multiphase must be **≥ 0**
  (`PyModule_FromDefAndSpec2`: `def->m_size < 0` →
  `SystemError: module %s: m_size may not be negative for multi-phase
  initialization`). numpy's is 0 — legal; our seam allocs an 8-byte block for
  m_size==0 which matches CPython's own PyMem_Malloc(0)-ish marker behavior
  (md_state always set as a reload-skip marker).
- Kind classification (import.c `_get_extension_kind`): `def->m_slots != NULL`
  → MULTIPHASE; else `m_size == -1` or `m_base.m_init != NULL` → SINGLEPHASE;
  else UNKNOWN ("a multi-phase module *can* have NULL m_slots").

**Dispatch rules (create_dynamic / exec_dynamic split, import.c flow comment
+moduleobject.c):**
- `PyInit_x()` returns for multiphase: the **PyModuleDef\*** itself
  (`PyModuleDef_Init(&def)` — the def is dressed as a PyObject).
- Loader then calls `PyModule_FromDefAndSpec2(def, spec, apiver)`:
  PyModuleDef_Init(def) → name from SPEC (not m_name!) → api-version check →
  m_size≥0 gate → slot gather (duplicate create/exec/multi-interp/gil slots →
  SystemError) → `create(spec, def)` if Py_mod_create else `PyModule_NewObject(name)`
  → set md_def/md_state=NULL (+md_gil) → methods → doc. Non-module from create
  + (m_size>0 or traverse/clear/free or exec slots) → SystemError.
- Separately `PyModule_ExecDef(module, def)`: if m_size≥0 and md_state==NULL →
  malloc(m_size) zeroed (marker that skips re-exec on reload); then walk slots:
  create/multi-interp/gil skipped (handled in create), **every** Py_mod_exec
  called as `int (*)(PyObject *module)` **ONE ARG**, rc!=0 without exception →
  `SystemError: execution of module %s failed without setting an exception`;
  rc!=0 WITH exception propagates it; rc==0 with stale exception →
  `_PyErr_FormatFromCause(SystemError, "... raised unreported exception")`.
- Single-phase: PyInit returns a real module object; exec step is a no-op.
  m_size==-1: re-import serves def->m_base.m_copy dict snapshot;
  m_size≥0: re-import calls def->m_base.m_init again.

**PyModuleDef_Init interning requirement (moduleobject.c):**
```c
if (def->m_base.m_index == 0) {
    Py_SET_REFCNT(def, 1);
    Py_SET_TYPE(def, &PyModuleDef_Type);
    def->m_base.m_index = _PyImport_GetNextModuleIndex();
}
```
Process-global monotonic index; the m_index==0 guard makes it idempotent and
**two different modules may not share one def** (index collision silently
aliases them in `modules_by_index`). Our `PyModuleDef_Init` (exports_pydantic.rs
:1811) is a bare pass-through returning `def` — no type/refcnt dressing, no
index. Fine for the S1 face, but anything we mint from a foreign def that later
gets re-exec'd must not double-run this path.

## 4. Test-extension shape (build-ext / pin .so)

Precedent already in-repo: the header-free raw-layout pin in
`exports_dlopen.rs` tests (wheel_shaped_so, :690+) hand-rolls the 104-byte
CPython layout with `RawSlot { int slot; int _pad; void *pfunc; }`. A committed
MINIMAL multiphase extension via build-ext (compiled against apx_python.h once
it gains slot decls, or CPython-shaped via `-I` real headers is NOT an option —
build-ext compiles against our include/) should be:

```c
/* minimal_pin_multiphase.c — single .so, Py_mod_exec proven by a counter */
#include <stddef.h>
typedef struct { int slot; void *value; } PinSlot;          /* LP64: 16B */
static int g_exec_ran = 0;
static int pin_exec(void *mod) { (void)mod; g_exec_ran = 1; return 0; }
static PinSlot pin_slots[] = {
    { 1 /*Py_mod_create*/, NULL },      /* OMIT create slot in the minimal case */
    { 2 /*Py_mod_exec*/, (void *)pin_exec },
    { 0, NULL },
};
/* full CPython 3.14 PyModuleDef laid out as raw bytes (offsets 0/8/.../72/...),
   m_base HEAD_INIT zeros, m_name at +40, m_size=0 at +56, m_slots at +72 */
static char pin_def[104];
void *PyInit_pinmp(void) { /* fill def fields, return (void*)pin_def */ }
int pinmp_exec_ran(void) { return g_exec_ran; }
```
plus a second exec slot (two Py_mod_exec rows) to pin the "every exec slot
runs, in order" semantics, and one variant with a Py_mod_create that returns
its own object to pin the divergence decision (§5 item 1). The existing pin
builds via `find_cc()` + `cc -shared -fPIC`; mirror that (skip-guarded when no
compiler) rather than build-ext, so the test .so carries CPython layout, not
the 4-field apx dialect.

## 5. Design sketch for the seam (what #444 must actually change)

The walk exists; the gaps are CPython-semantics divergences in
`run_slots_cpython_layout` + the post-PyInit classification, enumerated:

1. **Py_mod_exec calling convention (BUG).** exports_dlopen.rs:247 transmutes
   the slot fn as `unsafe extern "C" fn(PyObjPtr, c_int) -> c_int` and calls
   `f(h, 0)`. CPython calls exec slots with **exactly one argument**
   (`int (*)(PyObject *)`). On arm64 the extra register is harmless today,
   BUT the handle `h` is our `mint_layout_module` block — a slot calling
   `PyModule_AddFunctions(module, ...)` or `PyModule_GetState(module)` hits
   OUR exported C-API shims with a ce handle (that works — it's the designed
   two-dialect surface), while a slot calling **real CPython internals reached
   through host libpython** (numpy's exec fn is compiled expecting a genuine
   PyModuleObject; it derefs `((PyModuleObject*)m)->md_dict` at fixed offsets)
   reads our block layout. The numpy stop is precisely at such internal
   layout assumptions inside exec — the seam cannot fix that by slot-walking;
   it needs the exec-phase module object to BE layout-compatible (mint is
   already layout-backed per T5 pyfunc round-2b; the remaining stop is the
   specific field/ABI the slot touches). Enumerate per-wheel via APX_CE_TRACE
   `[gh189] exec slot rc!=0: <class>: <msg>` (exports_dlopen.rs:268-274).
2. **Create-slot ownership (DIVERGENCE).** :231-243 passes `f(0, def)`
   (spec=NULL — CPython passes the real spec) and **ignores the returned
   module**, continuing to exec against OUR minted handle. CPython: if
   create returns non-NULL, THAT object is the module (exec runs against it);
   create returning NULL without exception → SystemError
   "creation of module %s failed without setting an exception". numpy 2.x has
   no create slot (verified in its slots table above), so minimal scope:
   keep best-effort, but if pfunc!=0 and returns a handle that is neither
   ours nor 0, record and switch subsequent execs to it (or fail loud).
3. **Unknown-slot validation.** CPython hard-errors on slot ids >4. Our walk
   `=> {}` ignores (:279-281). Add the SystemError to keep byte-parity with
   probe messages — a wheel using a 3.15+ slot would otherwise silently
   mis-initialize.
4. **Duplicate-slot validation.** CPython: multiple create slots / multiple
   multi-interp / gil slots → SystemError. Not checked today.
5. **m_size<0 + m_slots!=0** → must fail `SystemError: module %s: m_size may
   not be negative for multi-phase initialization` (our :367 allocs only when
   ≥0 and silently tolerates the illegal def).
6. **Foreign single-phase module object (the torch arm).** PyInit returning a
   host-CPython `PyModuleObject*` (neither own-handle nor layout-def):
   today `is_cpython_layout_def` gate rejects it (its +40 word isn't an
   m_name), and we fall to "unreadable module def"/2452 ImportError. Minimal
   support: detect via our own PyModule_Type-token check and graft the object
   into the registry (module_from_cpython_def-style: registry push + rekey)
   without conversion — this is what advances torch past the 2452 stop.
7. **Dispatch rule to encode**: kind = (ret is own-handle) ? single-our-bridge
   : (m_slots word at +72 non-null) ? multiphase : (m_size at +56 == -1) ?
   single-cpython : unknown — mirroring `_get_extension_kind` (m_slots first;
   m_slots==NULL does not prove single-phase).
8. **Reload/re-exec marker**: CPython skips PyModule_ExecDef when
   `md_state != NULL`; our state buffer is allocated at mint time always, so
   a second import of the same name must take the already-registered fast
   path WITHOUT re-running exec (gh#110 rollback at :335-349 already guards
   the failure side; verify the success side short-circuits in
   native_ce_module before re-dlopening).

### Skip-guarded numpy probe leg (per master.md 09b task 2b)

Follow `crates/ap-cli/tests/t5_numpyexec_differential.rs` shape:
`site_packages()` helper (:63) resolves the ORACLE interpreter's purelib
(`/opt/homebrew/bin/python3.14 -c 'import sysconfig;print(sysconfig.get_paths()["purelib"])'`
— same derivation rule); the leg:

```rust
let sp = site_packages();
let wheel = Path::new(sp).join("numpy/_core/_multiarray_umath.cpython-314-darwin.so");
if !wheel.is_file() { eprintln!("SKIP: numpy wheel not staged"); return; } // never counted PASS
// run ap-cli `import numpy` probe; compare stop line vs CPython arm output
// activation proof required (vacuity rule): assert the probe reached the
// named numpy exec stage (counter / output-differ vs the no-wheel run), not
// just "process exited 0".
```
Recording contract: either "advanced past Py_mod_exec stop" with the exact
bytes, or "honest-blocked-at-next-wall" with the `[gh189] exec slot rc!=0`
line from APX_CE_TRACE.

## Confidence summary
- numpy multiphase + exact slot table: HIGH (disasm + fixup-verified struct/slots).
- torch single-phase-against-host: HIGH for the dispatch shape (undefined
  `initModule` import + tail-call); MEDIUM on where its def lives (libtorch_python,
  not statically read here).
- Slot ids / dispatch / m_size semantics: HIGH (installed 3.14.7 headers ==
  upstream 3.14 source, cross-checked).
- "negative m_init" in the 09b brief: WRONG field name (it is m_size);
  m_base.m_init is a fn pointer — flagged for the implementer.
