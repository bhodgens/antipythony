# C-extension bridge bughunt — source-only, pinned tree

**Verdict:** the bridge contains additional reachable native-ABI and memory-safety defects beyond today's eight-finding report. The strongest new findings are an unaligned Rust object write in every ordinary string mint, an incorrect exported `PyType_FromSpec` signature, dropped variadic arguments, and a newly introduced `tp_new`/allocator signature mismatch.

- Audit worktree: `/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/ce`.
- Verified HEAD: `fc9ca57104c2b06e5b30889f2b06a983a999b37e`.
- Window base: `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2`.
- Prior report read first: `prior-reports/2026-12-01-bughunt-week.md` (audited `9a09a333`). Also consulted the Nov 26 addendum, Nov 29 fixall/closeout context, and current NEXT-T5-MODATTR / NEXT-T5-QUALNAME records.
- All findings below are **source-confirmed contract violations, not reproduced runtime failures**: **no live probe was run**. No cargo/build/test/interpreter invocation, C compile, extension execution, or dangerous pointer probe was performed. CPython ABI comparisons use the installed headers under `/opt/homebrew/Frameworks/Python.framework/Versions/3.14/include/python3.14`, belonging to the requested `/opt/homebrew/bin/python3.14` installation; the executable version was not queried.
- Native extension use arms these paths; no claim of exposure in ordinary pure-Python execution without the bridge. Several also affect the source-rebuilt apx extension path, noted below.
- Report only. The isolated worktree's initial and last successful `git status --porcelain` reads were empty. No repository files were edited. One later read-only git bundle was denied by the tool and was not retried; historical attribution explicitly marked uncertain below was not upgraded by guessing.

## Severity-ranked new findings

### CE-01 — HIGH: string mint writes a Rust `CeObject` at an unaligned address

**Site:** `crates/ap-ce/src/exports_pyfunc.rs:414-450`, especially `:436-437`; `crates/ap-ce/src/state.rs:179-197`.

**Trigger / reachable caller:** `PyUnicode_FromStringAndSize` (`exports.rs:243-245`), `PyUnicode_FromString`, or a Python string argument converted by `ce_bridge::args_to_handle` → `state::from_value` (`state.rs:590-600`) → `mint_layout_str`. No unusual extension behavior is required; the existing `ce_t5pystr_units.rs:46-48` uses `"torch"` and the internal roundtrip probe uses `"hello"`.

**Evidence:** the allocation base is aligned to 8, but the embedded `CeObject` is placed at `40 + utf8_byte_len + 1`, with no alignment rounding, and initialized using `std::ptr::write`, not an unaligned store. `CeObject` contains `AtomicIsize`, `AtomicU64`, and an `RwLock` and must be correctly aligned. For `"hello"`, the offset is 46 (remainder 6 modulo 8); an empty string uses offset 41. These arithmetic values were calculated with a tool, not a memory probe. The UB happens at the write itself; it does not depend on any later caller using the otherwise currently uncalled `str_block_ce_object` accessor.

**Introducing change:** `b2656d12` added the minter with this offset; `e00c6f8d` restored it. `3b995349` later made the payload an `RwLock`, retaining the misalignment.

**Impact:** undefined behavior on a normal, frequently used bridge path; compatible with layout-sensitive failures but **not established as the cause of gh #87/#96**.

**Fix direction / pin:** align the payload offset using `Layout::extend` or checked alignment rounding, store the exact payload offset/length, and use it consistently. A source/layout assertion should cover byte lengths across all alignment residues; a later fenced sanitizer/Miri-compatible unit probe can verify the write. Do not merely change to an unaligned write and then form aligned references to the embedded lock.

### CE-02 — HIGH: the exported CPython `PyType_FromSpec` still expects a nonexistent second argument

**Site:** `crates/ap-ce/src/exports_alias.rs:406-450`; `crates/ap-ce/c/apx_shim.c:270-293`.

**Trigger / reachable caller:** an ordinary extension compiled with real Python 3.14 headers calls `PyType_FromSpec(&spec)` after loading through `importer.rs:1773` → `dlopen_and_run_pyinit`. For example, a real-header equivalent of `tests/ce-examples/heaptype.c` calling the real API rather than its compatibility macro. The special-cased `pybind11_detail_function_record` name bypasses the buggy walker, explaining why that particular import shape does not prove the general ABI.

**Evidence:** installed `object.h:379-387` defines a five-member `PyType_Spec` containing `slots` and declares `PyType_FromSpec(PyType_Spec *)`. The exported Rust symbol instead has `(spec, slots)` and forwards the second register to a C loop dereferencing `s->pfunc`. A real caller supplies no second argument: the walker reads an unspecified register, rather than `spec->slots`. Depending on register contents this skips the supplied methods or dereferences unrelated memory. This is distinct from the old index-versus-pointer return defect fixed by R10.

**Introducing change:** unprefixed alias family `cd57fd05` (Nov 29); current restored implementation `e00c6f8d`. The two-argument apx source API is intentional, but exporting it under the one-argument CPython symbol is not ABI-compatible.

**Why tests miss it:** `ce_t5r10_units.rs:26-43` labels its model “CPython” but declares a four-member spec and a two-argument symbol. `tests/ce-examples/apx_cpython_compat.h:36-52,80-83` translates the apx two-argument API into CPython's actual API. Those tests compare two adapters, not the binary wheel calling convention.

**Fix direction / pin:** preserve `apx_PyType_FromSpec(spec, slots)` for the rebuilt dialect, but give the unprefixed symbol the exact one-argument declaration and decode its embedded slot pointer. Add a small extension compiled solely against real `Python.h`, without the compat header; exercise a non-special-cased name and real slots.

### CE-03 — HIGH: exported `PyTuple_Pack` discards all of its variadic arguments

**Site:** `crates/ap-ce/c/apx_shim.c:324-325,339-340`; reader `:300-315`.

**Trigger / reachable caller:** a binary extension's ordinary `PyTuple_Pack(2, a, b)` binds to the unprefixed exported symbol. The exact operation appears in `tests/ce-examples/entries.c:81` and `tests/ce-s1/alias38.c:124-134`, but their apx builds use a macro and therefore bypass this symbol.

**Evidence:** both forwarding bodies call `apx_PyTuple_PackV(n)` with **only `n`**. That function executes `va_arg(ap, PyObject *)` `n` times. A variadic function call does not implicitly forward its caller's variadic arguments. This reads nonexistent varargs and can package arbitrary words as object pointers. The `apx_PyTuple_Pack` array backend then preserves those pointer values (`exports_containers.rs:1261-1267`).

**Introducing change:** `cd57fd05`, verified by its introducing diff and line blame.

**Why tests miss it:** `include/apx_python.h:346-349` rewrites `PyTuple_Pack` directly to `apx_PyTuple_PackV`; `alias38.c` does not undefine that macro despite describing the test as exercising the unprefixed export. `ce_s1_alias_units.rs` has no varargs-symbol check.

**Fix direction / pin:** have both variadic entry points build their own `va_list` and forward to one `va_list` helper, or directly build the array. Add an unprefixed-symbol test compiled against real `Python.h` and verify every returned item and identity. Do not accept the existing macro-based differential as coverage.

### CE-04 — HIGH, post-prior-report regression: `tp_new` now interprets the argument-tuple address as an allocation count

**Site:** `crates/ap-ce/src/exports_typelayout.rs:378-395`, particularly `:386,391`; `crates/ap-ce/src/exports_pyfunc.rs:1059-1076`.

**Trigger / reachable caller:** a type allocated via the exported `PyType_Type.tp_alloc` (`exports_typelayout.rs:346-357,464-504`) receives the seeded slot family. A C consumer calls its valid three-argument `T->tp_new(T, args_tuple, kwargs)`, or another type inherits the slot via `PyType_Ready` (`exports.rs:682-692`).

**Evidence:** `seed_heaptype_slot_family` installs **`heaptype_tp_alloc` in both tp_alloc and tp_new**. That function's second parameter is `isize nitems`, and unlike the previously used type allocator it actively multiplies by it. The ordinary non-null argument tuple pointer becomes a huge positive item count. The function can attempt an enormous allocation; overflow/invalid layout falls back to a successful 64-byte allocation, not a failure. Installed `object.h:365-367` explicitly distinguishes `newfunc(type,args,kwds)` and `allocfunc(type,nitems)`. A correct three-argument wrapper already exists at `exports_pyfunc.rs:1109-1114`, but this seeding site does not use it.

**Introducing change:** **`cd10d9e2`** changed this family from `pytype_type_tp_new` to `heaptype_tp_alloc` while retaining the signature pun. Its diff and blame confirm the new bad edge. The prior report predates it.

**Fix direction / pin:** install the exact `heaptype_tp_new` wrapper in tp_new and an exact allocfunc in tp_alloc. Give init/free/dealloc their real signatures rather than “NULL equals int success” puns. Add a native test calling the seeded tp_new with a non-null empty tuple; first inspect slot identity safely before attempting any allocator call.

### CE-05 — HIGH: both native allocator paths violate the requested instance size

**Sites:** `exports_pyfunc.rs:1063-1085`; `exports_pydantic.rs:576-652`; `exports_typelayout.rs:550-569`.

**Trigger / reachable caller:** (a) a variable-sized type calls its seeded `tp_alloc(T,1)` with `tp_basicsize=24` and `tp_itemsize=8`; (b) a valid heaptype requests `PyType_GenericAlloc(T,0)` for a fixed instance larger than 1192 bytes. The exported `PyType_GenericNew` at `exports_t5r4.rs:1888-1895` forwards into (b); `tests/ce-s1/g10_tp_new.c:45-52` is an existing direct GenericAlloc caller, though its zero-sized spec does not expose the sizing defect.

**Evidence:** (a) the slot allocator uses `basicsize * max(nitems,1)`, never reads `tp_itemsize`, and never initializes `ob_size`. The example allocates 24 bytes where the header's `_PyObject_VAR_SIZE` requires 32 (installed `cpython/objimpl.h:23-26`). (b) the exported GenericAlloc ignores `_n`; for heaptype blocks it calls a parameterless allocator that always reserves `0x4A8` bytes and writes `ob_type=PyType_Type`, not the supplied type. Its foreign-type arm likewise writes the **type's metatype**, not `t`, at `exports_pydantic.rs:637-643`. A valid caller writing its declared struct/tail can write past the allocation. These are not merely a too-large-input/OOM edge.

**Introducing change:** generalized slot allocator `a56470f8`; the fixed heaptype and foreign fallbacks are present in the `e00c6f8d` restore (the ordinary GenericAlloc export predates them, `f056ccb8`). The incorrect family remains after `cd10d9e2`.

**Fix direction / pin:** one checked allocation implementation honoring basic size, item size, variable size and alignment; set `Py_TYPE(result)=T`, initialize variable count, and return NULL plus MemoryError on impossible sizes. Remove fallback-small allocations on layout error. Do not execute a payload-writing repro until allocation size can be checked without an out-of-bounds write. This finding is independent of CE-04's wrong argument type and CE-06's pre-dispatch UB.

### CE-06 — HIGH: GenericAlloc payload-borrows native type memory before its block guard

**Site:** `exports_pydantic.rs:580-598`; sibling early borrow `value_conv.rs:125,424-442`.

**Trigger / reachable caller:** `T = PyType_FromSpec(...)` returns a registered native heaptype block; a normal custom constructor calls `PyType_GenericAlloc(T,0)`. `PyType_GenericNew` is another concrete public caller. For the sibling, `PyObject_SetAttrString` on a type minted by `PyType_Type.tp_alloc` reaches `to_value` → transient-payload bookkeeping before the heaptype conversion arm.

**Evidence:** GenericAlloc reads `(&*h).payload.borrow()` at `:585` **before** checking `is_heaptype_block(h)` at `:597`. The earlier lines operate on a native PyTypeObject (ob_size/tp_name/basic size), not a Rust `RwLock<Option<CePayload>>`. The new block branch cannot make the preceding borrow safe. In `to_value`, `opaque_payload_addr` excludes only **spec-associated** heaptype blocks (`:434`), not non-spec blocks from `pytype_type_tp_new`; that allocator explicitly registers them as heaptype blocks (`exports_typelayout.rs:539-540`). Thus the claimed safe heaptype arm at `value_conv.rs:136` is also reached only after a wrong-layout borrow in this population.

**Introducing change:** GenericAlloc's borrow existed at `f056ccb8`; native heaptype inputs made it newly reachable in the restored C-face band (`e00c6f8d`) and FromSpec block return (`a56470f8`).

**Novelty:** same defect class as today's MED-5 (`type_name_of`), but **new reachable sites on successful allocation/setattr**, not a duplicate of that error-message helper. Fixing `type_name_of` alone does not address these.

**Fix direction / pin:** classify exact address ownership/layout before **any** CeObject dereference. Use one discriminator covering ordinary CeObjects, heaptype blocks, instances, functions, strings and modules; membership in the broad “minted” registry is not proof of CeObject layout. Add tests using actual native-layout producers, not hand-made CeObject type tokens. No live probe was run; no claim that this necessarily reproduces a particular recorded SIGBUS.

### CE-07 — HIGH: calling a minted PyCMethod loses `m_self` and conflates equal-named functions

**Site:** `exports_pydantic.rs:1405-1426`; `exports_pyfunc.rs:239-242`; `value_conv.rs:250-259`; `api.rs:263-267`; `crates/ap-run/src/ce_bridge.rs:662-714`.

**Trigger / reachable caller:** the existing descriptor example creates a function with a capsule `self` (`tests/ce-examples/descfunc.c:72-87`) and invokes `PyObject_Call`. Change the callback to actually read its `self`, or mint two functions with the same `ml_name` but different callbacks/self objects in different scopes.

**Evidence:** the C layout stores `m_self` correctly, but conversion discards both block identity and `meth_index`, producing only `__pycmethod__.<name>`. Runtime dispatch finds the **first** registry row with that name. It manufactures `self` from a module named `__pycmethod__`; no such module is installed by `PyCMethod_New`, so the passed `self` becomes `Py_None`. A callback reading its capsule cannot work; same-named methods dispatch to the earlier callback. Conversion back to C also recovers the first method-registry index (`state.rs:723-733`), not the original block.

**Introducing change:** synthetic `__pycmethod__` registration introduced in the T5 cpp-function band `60845ff9` (git pickaxe result). The layout-preserving minter in `b2656d12`/`e00c6f8d` preserves the raw field but not the already-name-based runtime dispatch; `aee02252` made descriptor calls route through it.

**Why tests miss it:** both “dispatcher” callbacks in `descfunc.c:34-52` explicitly ignore `self`; the comments claim capsule-backed state but the output does not depend on it. The tests also use distinct names.

**Fix direction / pin:** carry a unique function/block identity through Value conversion; dispatch through that function's live `m_ml`, `m_self`, flags, and module. Retain/release `self` according to the constructor's ownership contract. Pin two equal-named functions in different scopes, and a callback that asserts pointer identity of its non-null `self`. The prior LOW about FASTCALL prototype mismatch does not cover this lost receiver/wrong-callback defect.

### CE-08 — HIGH: multiphase module init calls `Py_mod_exec` without allocating its required module state

**Site:** `exports_dlopen.rs:238-291`; consumer `exports_t5r4.rs:751-769`; contrast `api.rs:150-177`.

**Trigger / reachable caller:** a normal Python.h-built PEP 489 extension returns `PyModuleDef_Init(&def)` with positive `m_size`, and its `Py_mod_exec(m)` initializes `((State *)PyModule_GetState(m))->field`. Import route: `importer.rs:1755-1773` → `dlopen_and_run_pyinit` → `module_from_cpython_def` → `run_slots_cpython_layout` → extension exec → exported `PyModule_GetState`.

**Evidence:** multiphase module creation reads only name/doc, mints/registers the module, installs methods, and runs exec. It never reads m_size or inserts a module_states entry. The only production insertion found is the separate single-phase `api::module_create` implementation. `PyModule_GetState` is keyed by handle and returns NULL on a miss. A standard exec callback that relies on the promised state dereferences NULL. This is not merely unsupported custom Py_mod_create ownership.

**Introducing change:** multiphase loader `413bcf59`, restored by `e00c6f8d`; the introducing version has the same missing state allocation.

**Why tests miss it:** `exports_dlopen.rs`'s wheel-shaped C fixture sets m_size to zero and its exec callback only toggles a C static, never calls GetState.

**Fix direction / pin:** create module state before exec (including allocation-error handling), share the state-allocation helper with single-phase module creation, and preserve the exact module handle for method dispatch. Add a real-header multiphase extension whose exec and callable both read/write nonzero-sized module state.

### CE-09 — MEDIUM: layout-string round trips truncate at embedded NUL

**Site:** `exports_pyfunc.rs:371-405`; `exports.rs:277-285`; `value_conv.rs:261-263`.

**Trigger / reachable caller:** `PyUnicode_FromStringAndSize("a\0b",3)` followed by `PyUnicode_AsUTF8AndSize`, or passing a Python string containing NUL into a C callback and returning it. Both are valid uses of length-bearing Unicode APIs.

**Evidence:** the minter copies the complete bytes, but `str_block_byte_len` discovers length using a NUL scan. Both `str_block_value` and the AsUTF8AndSize result length use that truncated value. The code-point length in the native header still describes the original string, creating an internally contradictory object. There is also an unrelated arbitrary scan cap/debug assertion for large strings; no large-string probe was run.

**Introducing change:** `b2656d12`, restored `e00c6f8d`; the introducing diff contains this scanner.

**Fix direction / pin:** retain exact byte length separately from code-point length, never recover Python string length with strlen; pin embedded-NUL roundtrip and reported byte size through the actual exports. This is a value defect independent of CE-01's alignment.

### CE-10 — MEDIUM: every non-ASCII string advertises an ASCII canonical representation

**Site:** `exports_pyfunc.rs:408-434`.

**Trigger / reachable caller:** a Python.h-built extension receives `PyUnicode_FromString("é")` and uses the legitimate inline `PyUnicode_IS_ASCII`, `PyUnicode_KIND`/`DATA`, or `PyUnicode_READ_CHAR` surface. The runtime string argument conversion also produces this block.

**Evidence:** state is unconditionally `0x64` (compact, ASCII, one-byte kind); data is UTF-8, but length is Unicode scalar count. Installed `cpython/unicodeobject.h:224-267,288-300,332+` consumes these fields as the canonical code-point array, not a UTF-8 cache. For `é`, an inline one-byte read returns its first UTF-8 byte, not its code point, and IS_ASCII is true. The comment says non-ASCII clears the ASCII bit; the actual write does not. Simply clearing that bit would still be wrong because compact non-ASCII data starts after a different header and UTF-8 is not the required kind-specific array.

**Introducing change:** `b2656d12`, restored `e00c6f8d`.

**Why tests miss it:** `ce_t5pystr_units.rs:98-106` validates non-ASCII only by calling the bridge's own UTF-8 scanner, so producer and consumer share the same wrong representation.

**Fix direction / pin:** implement an actual PEP 393 canonical representation with an appropriate UTF-8 cache, or do not expose these objects as CPython Unicode layout. Test real-header inline access for ASCII, Latin-1, BMP, astral, and embedded-NUL strings; address lone-surrogate support separately.

### CE-11 — MEDIUM: new binary loader bypasses the checked PyInit boundary and leaves failed modules registered

**Site:** `exports_dlopen.rs:273-289,350-385`; `crates/ap-run/src/importer.rs:1773-1791`; `ce_bridge.rs:778-795`.

**Trigger / reachable caller:** (a) binary-wheel PyInit creates a module and returns it with an exception still set; (b) a multiphase exec sets ValueError and returns -1, then user code catches the failure and imports again.

**Evidence:** the new loader consumes the error only for a NULL init return. For a registered non-null module it returns Ok without checking the indicator. The subsequent `native_ce_module` skips `take_init_error` because the module is already registered, then returns its namespace. This bypasses the project's checked-init rule at `ce_bridge.rs:751-764`; it is not the old direct-method G7 question. On failed exec, the loader has already pushed a module_registry row, returns a generic ImportError without consuming/propagating the actual C exception, and never rolls back that row. A retry takes the “already registered” fast path and can succeed with a half-initialized module without rerunning exec.

**Introducing change:** `413bcf59` binary loader; restored `e00c6f8d`. The prior G7 work checked the older `ensure_loaded`/registered-init paths, not this new path.

**Fix direction / pin:** use one checked init/exec boundary for both loaders; preserve the original exception, handle result-plus-error with the appropriate SystemError, and roll back the failed module/method/state registration transaction. Pin a deliberate init-error module and an exec-fails-first-time module; assert the second import really executes the initializer rather than returning the residue.

## Existing known problems / not counted as new

- Today's HIGH-1 remains visible: `state.rs:815-819` excludes heaptype blocks from INCREF; `:844-848` and `:986-990` do not symmetrically exclude them from DECREF/refcount reads.
- Today's HIGH-2 remains visible: incorrect immortal literal at `exports_typelayout.rs:422,455` and `exports_pyfunc.rs:1154`. **Post-report extension:** `cd10d9e2` additionally writes it into function-record type blocks (`exports_pyfunc.rs:659`). Not counted again.
- Today's MED-3 remains: `mint_fromspec_heaptype_block:1152-1210` does not write tp_bases/tp_mro. The separate seed helper writes the same one-element object tuple to both (`exports_typelayout.rs:404-408`), not a true MRO.
- Today's MED-4 remains: `state.rs:740-745` maps bytes/set/frozen values to the str kind; the bytes discriminator regression pin is still ignored (`ce_t5pystr_units.rs:117`).
- Today's MED-5: broad wrong-layout-dereference class is already known. CE-06 names additional successful-path sites, and must be tracked as its expanded blast radius, not silently collapsed into the old type-name-only fix.
- Today's MED-6 remains: metatype allocator writes `1<<14` as “HEAPTYPE” (`exports_typelayout.rs:498-500`).
- `cd10d9e2`'s instance-to-opaque conversion at `value_conv.rs:71-98` creates a fresh runtime object for every projection; `state::from_value` has no reverse lookup for its address-bearing text. **Already structurally disclosed in gh #95 / NEXT-T5-QUALNAME.md:89-100**; do not count it as a newly discovered identity defect. The code comment claiming reverse identity recovery is unsupported by the current from_value implementation. The document also correctly distinguishes the qualname fix merely advancing into the deeper failure from corrupting the mint itself.
- gh #96's layout-sensitive SIGBUS is already documented. CE-01/CE-06 are concrete UB candidates, not a proven root-cause attribution to that flake.
- No generic “handles are leaked” finding: the process-lifetime block model and G12 ownership follow-ups are disclosed architecture. The issue here is incorrect ownership/layout on actual bridge operations, not relitigating that policy.
- `Py_mod_create` gets NULL spec and its result is ignored (`exports_dlopen.rs:200-211`), and exec uses a two-argument function pointer (`:216-218`) rather than the actual one-argument callback. The custom-create limitation is explicitly disclosed in code. These need exact-signature/fail-closed treatment, but are not counted as separate new findings here.
- `PyCapsule_GetPointer` comments claim destructive read, and `capsule_ctx` calls the operation TakePointer. Only the wrapper/seam was inspected, not the runtime implementation; no capsule-consumption finding is asserted from the comment alone.

## Actual coverage and verification ledger

This was a targeted source audit, **not a full line audit of all ap-ce exports or all 76 changed files**. The diff-stat returned the ap-ce/ce-examples band as 76 changed paths. Coverage below records the actual portions examined:

### Full production bodies / broad line reads

- `crates/ap-ce/src/exports_pyfunc.rs`: 1-454 and 850-1218 line reads; function-record changes around 637-730 examined via `cd10d9e2` diff; remaining module-helper regions traced by search and introducing diff. Focus: allocation alignment, Unicode layout, function identity, native instance allocator and FromSpec type mint.
- `crates/ap-ce/src/exports_typelayout.rs`: entire file, 1-666. Focus: type cells, suite pointers, flags, immortal words, slot families, fixed allocations and tuple seeds.
- `crates/ap-ce/src/value_conv.rs`: entire file, 1-508. Focus: discriminator order, wrong-layout borrows, identity and conversion fallbacks.
- `crates/ap-ce/src/state.rs`: 15-274, 570-1099 line reads, registry additions via commit diff, and targeted searches. Focus: CeObject/lock layout, conversion, type recovery, reference-count exclusions and lease ownership.
- `crates/ap-ce/src/exports_dlopen.rs`: production portion 1-442 line-read; entire introducing version including test fixture inspected via `git show`. Focus: module-def dispatch, callback signatures, state initialization, init errors, commit/rollback.
- `crates/ap-ce/src/value_map.rs`: 1-110 line-read. Focus: weak runtime mapping and new payload-exact type fallback.

### Targeted seams, not complete-file coverage

- `exports_alias.rs:395-491` (FromSpec export); `exports.rs:240-339,645-744,895-1200` plus symbol searches (Unicode, Ready, calls, function registration, instance payload).
- `exports_pydantic.rs:440-714,1340-1444` plus symbol searches (type relations, GenericAlloc, type names, PyCMethod creation).
- `exports_method_mem.rs:195-340` (descriptor/function wrappers); `exports_containers.rs:1220-1314` (tuple packing backend).
- `exports_t5r4.rs:220-319,745-779,1850-1979` (exception/token context, module state, slot/generic-new/unicode routes).
- `exports_objproto.rs:45-129,340-444` plus attr/getter symbol searches; `exports_capsule.rs:1-95,125-225`; `capsule_ctx.rs` entire file.
- `crates/ap-ce/c/apx_shim.c:255-484` (slot normalization, varargs, foreign-pointer probes, init registry). Rest not line-audited.
- `crates/ap-run/src/ce_bridge.rs:1-299,325-614,655-854,930-1040`, with repository search for callers. `importer.rs:1750-1844` and native-CE callsite search. `interp.rs` searched only for instance-text reverse conversion; no broad interpreter audit claimed.
- `include/apx_python.h:1-50` and macro declarations for FromSpec/refcounts/Tuple_Pack.

### Tests and examples actually inspected

- Complete: `tests/ce-examples/heaptype.c`, `descfunc.c`, `apx_cpython_compat.h`; `crates/ap-ce/tests/ce_t5pystr_units.rs`, `ce_s1_alias_units.rs`; `tests/ce-s1/g10_tp_new.c`.
- Partial: `tests/ce-s1/alias38.c:1-219`; `ce_t5r10_units.rs:1-174`; remaining test tree searched for GenericAlloc, FromSpec, layout-string and self/identity coverage.
- `entries.c:81` is a **search-confirmed callsite**, not a full-file review. Other ce-examples (geom, g3conv, g10new, g12pay, vectorcall_method, drivers, committed .so artifacts) were not line-audited or executed.
- **Important coverage gap found:** the compatibility header changes signatures and type models between arms; the heaptype example's apx arm has no PyObject_HEAD, uses a global `ht_last_v`, and returns its class rather than exercising native tp_alloc (`heaptype.c:16-48`). Its successful output cannot certify native CPython allocation, function-pointer, or ABI compatibility.

### Checks performed / limits

- Verified the pinned hash and clean isolated status with real git output. Examined relevant commit history/diffs for `cd10d9e2`, `1e14d730`, `a56470f8`, `b2656d12`, `cd57fd05`, and original loader `413bcf59`; used blame to distinguish introduction from restored/last-touched lines.
- Installed CPython header checks: `object.h:365-387` callback/spec contracts; `cpython/object.h:148-289` type/heaptype field order; `cpython/objimpl.h:23-26` variable allocation sizing; `cpython/unicodeobject.h:224-334` representation consumers.
- Verified `cd10d9e2` fixes are real for the inspected diff: NUL-terminator repairs and expanded function-record type allocation are present; did not re-run their previously reported gmalloc/torch gates.
- No tests, reference interpreter, extension, cargo lane, sanitizer, or C layout compile ran. Crash manifestation, exact exception wording, and performance impact remain unmeasured. Recommendations above name the smallest honest future pins instead of presenting invented execution results.
- Only authored file: this report, outside the audited worktree. No fixes or commits; no skills modified because the task permits only the report write.
