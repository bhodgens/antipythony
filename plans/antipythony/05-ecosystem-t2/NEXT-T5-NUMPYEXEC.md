# NEXT-T5-NUMPYEXEC — session record (gh #189 successor LANDED: the numpy
# Py_mod_exec silent -1 root-caused + fixed — TWO faces and one ce_bridge
# route; the chain now runs the exec slot deep into numpy's dtypes
# machinery; the NEXT stop is classified LANDABLE)

Date: 2026-12-03. Branch fix-t5-exec (worktree
~/.git/worktrees/fix-t5-exec, CARGO_TARGET_DIR target-exec). Base: fix-189
@ c994b272. One heavy cargo lane (target-exec), CARGO_BUILD_JOBS=4.

## Verdict

The Py_mod_exec "silent -1" was NOT silent and NOT a numpy guard: the exec
slot died at numpy_pydatetime_import ->
PyCapsule_Import("datetime.datetime_CAPI", 0) returning NULL because OUR
S1 stub unconditionally err_set(ImportError) + NULL'd. Two instrumentation/
face bugs fixed; the chain now runs exec past the capsule, past
intern_strings/initialize_static_globals/init_extobj/npy_imports, past the
51-call PyType_Ready family, into numpy.dtypes (pure-Python, imports OK)
and dies inside dtypemeta_wrap_legacy_descriptor's final
PyObject_CallFunction(_add_dtype_helper, "Os") returning NULL SILENTLY
(the classified next stop; evidence below).

## Root causes found + fixed (this leaf)

1. THE CAPSULE STOP (the -1 itself): PyCapsule_Import was the pydantic-tier
   S1 stub (exports_pydantic.rs:1740, "capsule namespaces are an S3
   member"). numpy's exec calls it FIRST (numpy_pydatetime_import ->
   exec+120 PyErr_Occurred guard -> NULL -> -1). MOVED to
   exports_capsule.rs (one-owner) with CPython 3.14 semantics: split
   "module.attr" at the LAST dot, import via the mapping vtable, attr_get
   via the objproto vtable, capsule-shape check, hand out the pointer
   (no consume — probed CPython: idempotent reads). The datetime case
   synthesizes the PyDateTime_CAPI block (datetime.h:158-186 layout, 13
   words: 5 type-object ptrs + UTC ptr + 8 ctor fn ptrs) whose ctor slots
   are LOUD stubs (campaign convention: a call through them names the next
   wall, never a pc=0 crash), minted ONCE (OnceLock identity economy) and
   wrapped in a real runtime capsule named "datetime.datetime_CAPI".
2. THE INSTRUMENTATION FALSE-NEGATIVE: the exec-slot peek face read ONLY
   the rich ERRTB; PyErr_SetString (exports.rs:854) writes ONLY the S0
   machine (state::ERR) — so the capsule ImportError displayed as
   "<no error state>". Fixed: state::err_peek() (non-consuming S0 read)
   added; the exec-slot face reads errtb_peek().or_else(err_peek()).
3. THE CLASS __BASE__ GAP (a Python-level wall the exec walk crosses):
   numpy/_core/_exceptions.py `_display_as_base` reads cls.__base__ —
   the interpreter's type-attr face served __bases__/__mro__ but NOT
   __base__ (AttributeError 'type' object has no attribute '__base__',
   reproduced standalone). Fixed in classes.rs: __base__ = first base,
   object fallback for base-less, None for object itself (probed
   CPython 3.14.7 shapes).
4. THE CE_BRIDGE ENSURE_LOADED ROUTE BUG (en-route, pre-existing):
   ce_bridge.rs ensure_loaded dlopen'd + called PyInit DIRECTLY, leaving
   MULTI-PHASE (CPython-layout PyModuleDef) results unconverted — no slot
   walk, no registration — so a top-level extension .so failed "init
   failed" while the identical .so imported fine as a DOTTED submodule
   (the find_submodule -> Found::Extension -> dlopen_and_run_pyinit
   route). Fixed: ensure_loaded routes through dlopen_and_run_pyinit
   (ONE OWNER — both init dialects, slot walk, register + rekey).

## En-route ABI lesson (recorded)

Darwin arm64 VARIADIC calls: the CALLER places the variadic args ON THE
STACK beyond the named registers (observed first-hand: numpy's
dtypemeta_wrap_legacy_descriptor +836 `stp x20, x19, [sp]` spills the two
"Os" args to [sp]/[sp+8] and NEVER writes x2/x3; CPython's own
PyObject_CallFunction wrapper disassembly confirms — `add x3, x29, #0x10`
hands va_list's __stack at the CALLER's stack-args area to
_PyObject_CallFunctionVa). cc-compiled callers + our cc-compiled shim
agree (the cfm probe: CallFunction(fn, "Os", obj, str) round-trips
byte-exact). An lldb register read at the callee entry showing "garbage"
x2/x3 is EXPECTED on this platform — registers are NOT the vararg
carriers past the named ones.

## The NEXT STOP (evidence; classified LANDABLE)

numpy's exec dies inside set_typeinfo -> dtypemeta_wrap_legacy_descriptor
(numpy.dtypes.BoolDType, the first legacy-dtype wrap; lldb: exec lr=+2112
-> set_typeinfo+928 cbz x0 -> wrap NULL -> set_typeinfo -1 -> exec -1):
the wrap's final PyObject_CallFunction(_add_dtype_helper, "Os") returns
NULL and PyErr_Occurred() reads FALSE at wrap+852. Deeper ground truth
(memory read at the call site): the descr operand x19 is NULL in our
process (CPython run at the same instruction: x19 = the live BOOL_Descr
PyArray_Descr object) — an upstream numpy C-global (a descr object) is
NULL because an earlier exec step's OUR-face value was wrong/NULL, and
numpy propagates it silently (CPython would have errored earlier). CLASS:
LANDABLE — same face class (a face returning a wrong/NULL Value that
numpy stores into its C globals; the errtb/S0 error-state discipline is
already correct). Entry point for the next leaf: bp
dtypemeta_wrap_legacy_descriptor, read [sp]/[sp+8] at the +848 call,
walk back to which face filled the descr global with NULL.

## Differential pin (RED-first -> GREEN)

crates/ap-cli/tests/t5_numpyexec_differential.rs (3 tests, first-hand vs
CPython 3.14.7):
1. numpyexec_capsule_import_datetime_capi — a build-ext module (hand-
   rolled CPython-layout def, dotted npexpkg/npexmod route) whose exec
   slot calls PyCapsule_Import("datetime.datetime_CAPI", 0): RED on the
   fix-189 binary (PIN-CAPSULE null err=1 + import fails), GREEN on this
   branch (PIN-CAPSULE nonnull err=0, PROBE-DONE).
2. numpyexec_import_gets_past_datetime_capi_stop — `import numpy` on the
   release binary: the exec slot must progress past the capsule guard;
   ground truth = numpy.dtypes lands in sys.modules (the exec walk's own
   import, AFTER the capsule fetch). RED pre-leaf, GREEN post.
3. numpyexec_class_base_face_byte_exact — the __base__ shapes (user
   class -> object, subclass -> parent, object -> None,
   Exception.__base__.__name__ == BaseException) byte-identical vs
   CPython.

## Gates (this branch, release binary mtime-verified)

- t5_numpyexec_differential 3/0; t5_numpy189_differential 3/0 (the census
  comparator re-green); t5_detach_differential 2/0; t5_descfunc 2/0;
  t5_entries 1/0; build_ext_gate 8/0; name_resolution_differential 26/0.
- ap-ce suites 25 units, 166 passed / 0 failed (incl. the dlopen pin,
  which exercises the slot walk through the new ensure_loaded route).

## Files (fix-t5-exec)

- crates/ap-ce/src/exports_capsule.rs (PyCapsule_Import real face + the
  synthesized PyDateTime_CAPI block)
- crates/ap-ce/src/exports_pydantic.rs (S1 stub removed)
- crates/ap-ce/src/state.rs (err_peek)
- crates/ap-ce/src/exports_dlopen.rs (exec-slot peek reads BOTH machines)
- crates/ap-run/src/classes.rs (the __base__ type-attr face)
- crates/ap-run/src/ce_bridge.rs (ensure_loaded routes through
  dlopen_and_run_pyinit)
- crates/ap-cli/tests/t5_numpyexec_differential.rs (new; 3 tests)
