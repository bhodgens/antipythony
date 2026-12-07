|# NEXT-T5-SCALAR round 9 — the registration-order face was attempted and
|# GATED OUT: the signed-scalar block mint + the _PyObject_New descr arm
|# REGRESS the probe to SIGSEGV rc=139 3/3. Stashed; no commit. The real
|# wall is the STALE SCALAR-TYPE REGISTRY (R7 face (a)), not the descr
|# list — and new ground truth pins it to numpy's own __common cache.
|
|Date: 2026-12-06. Branch fix-t5-strdtype @ 2bae88e5 (worktree
|~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd,
|CARGO_BUILD_JOBS=4). Working tree CLEAN at close (both edits stashed as
|`t5-scalar r9 WIP`; exports_containers.rs untouched). Baseline
|re-verified after the stash: probe rc=0 3/3 at numpy's own clean
|OverflowError stop, strdtype 11/0, addtype 10/0, numpyexec 11/0,
|numpy189 11/0, detach 10/0, values 53/53 (env -u CARGO_TARGET_DIR,
|fresh target-0304c build).
|
|## What this round implemented (the task's priced faces, both)
|
|1. crates/ap-run/src/ce_bridge.rs — scalar_type_ctor_value: for the
|   identity set (-1/0/1) answer a PyLongScalarObject-shaped block mint
|   whose ob_type @0x8 = the SIGNED scalar type (the registered
|   numpy.dtypes.Int64DType dtypemeta's singleton descr typeobj word
|   @+0x10 — CPython's np.int64 scalar carries exactly that static),
|   with the no-Int64-registered fallback to the raw mint (the R5 face).
|2. crates/ap-ce/src/exports_t5small.rs — _PyObject_New descr-instance
|   arm: the byte-for-byte mirror of R8's GC_New arm. numpy 2.4.3's
|   PyArray_DescrNew allocates via __PyObject_New (DescrNew+0x20 stub),
|   NOT GC_New; the R8 arm never fired on DescrNew'ed instances. The new
|   arm serves the full 0x400 window (+0x3c8 = meta dt_slots, +0x3a8 =
|   self-singleton, +0x40 = hash -1).
|
|## Ground truth gained (all first-hand this session: disassembly of the
|## 2.4.3 wheel, real-CPython memory reads, live lldb on our image)
|
|1. THE REAL CPython IDENTITY CHAIN (wheel disasm + live memory):
|   - PyArray_NewLegacyWrappingArrayMethod (so+0x1c5298) builds the info
|     tuple with the identity packed by _get_initial_from_ufunc
|     (so+0x1c5608); the -1 identity goes through
|     CallFunctionObjArgs(&PyLongArrType_Type @0x2f9828, -1).
|   - PyArray_Pack(descr0, value): discover_dtype_from_pyobject on a
|     plain PyLong reads the _PyArray_PyLongDType slot (so+0x2ff1c0 —
|     symbol CONFIRMED by nm) -> x23 = the heap LONG DTypeMeta;
|     [meta+0x3c8] = dt_slots; [dt_slots+0] =
|     _discover_descriptor_from_pylong; the slot-0x30 setitem then runs
|     on the returned SIGNED singleton; UBYTE low-byte cast = 0xFF.
|   - REAL CPython MEMORY (ctypes string_at under python3.14 + numpy
|     2.4.3): np.dtype("int64") IS the raw static _LONG_Descr
|     (id(d) == slide+0x2f5218 EXACTLY); the singleton @meta+0x3a8 IS
|     the static. numpy's init REWIRES the statics in place — the
|     runtime [descr+0x3c8] reads a HEAP pointer (file bytes there are
|     the adjacent-static garbage; the tail only exists wired at
|     runtime). File offset == vmaddr in __DATA re-confirmed.
|2. OUR IMAGE (lldb, 3/3): the crash is UNCHANGED by both edits —
|   Pack+116 `blr` to 0xc0000000 (address 0x50000c0000000), x23 traced
|   back to the stale __common cache (so+0x32c9c8) subtype walk on the
|   block mint (ob_type = the raw static whose ob_type word is 0 — the
|   R6/R7 face). The FIRST identity call of the run (n=0, BoolDType
|   wrap) crashes BEFORE Int64's registration is classified, and the
|   trace confirms the mint fires with scalar_type = the raw static —
|   discover's PyObject_TypeCheck against the STALE cache pointer
|   (0x8b78138e0-family, unreadable) faults. THE R6 STASH NOTE STANDS:
|   the block mint face cannot advance until the registry is
|   identity-stable (R7 face (a)); do not re-land either edit without
|   it.
|3. THE STASH contains both faces, self-contained: ce_bridge.rs +78
|   (signed-block arm + fallback) and exports_t5small.rs +44
|   (_PyObject_New descr-instance arm). The _PyObject_New arm alone is
|   still LIKELY REQUIRED for any future advance (DescrNew allocates
|   through it) — it is correct-by-construction and cost nothing while
|   live, but could not be verified independently of the registry fix
|   within this leaf's budget.
|
|## Verdict (all first-hand, release target-strd, mtime-verified)
|
|- GATE NOT MET: probe rc=139 3/3 WITH the edits (was rc=1 3/3) —
|  regression, not advance. Stashed per discipline; no commit.
|- Baseline intact post-stash: probe rc=0 3/3 (numpy's clean
|  ImportError wrapper over the classified OverflowError), all six
|  suites green (numbers above), values 53/53.
|- exports_containers.rs untouched throughout.
|
|## NEXT stop (classified — the R7 face (a), now narrowed)
|
|THE STALE SCALAR-TYPE REGISTRY: numpy's
|PyType_IsSubtype-based known-scalar-type checks read the __common
|cache (so+0x32c9c8) that our image populated with a pointer that later
|became unreadable. Priced faces (in order):
| (a) lldb watchpoint on so+0x32c9c8 to find the writer; make whatever
|     block our runtime handed numpy at registration identity-stable
|     (leaked/static — the token economy), then the TypeCheck succeeds
|     and numpy's own code takes the wired path.
| (b) THEN re-land the stash: the _PyObject_New descr-instance arm
|     (DescrNew's real allocation face) + the signed-scalar block mint
|     (ob_type = the SIGNED static; with the registry live the subtype
|     walk answers and discovery maps SIGNED — the -1 identity packs
|     0xFF and the probe passes the registration wall).
|Expected walls after: ndarray-machinery and SetItemObject (R4's
|forecast, unchanged). exports_containers.rs untouched.
|
|## Files (this leaf)
|
|- crates/ap-run/src/ce_bridge.rs (+78, STASHED — gate failed)
|- crates/ap-ce/src/exports_t5small.rs (+44, STASHED — gate failed)
|- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R9.md (this file)
