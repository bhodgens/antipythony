# NEXT-T5-ADDTYPE — session record (the numpy dtypemeta _add_dtype_helper
# silent NULL root-caused + fixed — ONE shim face; the ENTIRE legacy wrap
# band now runs; the NEXT stop is classified LANDABLE)

Date: 2026-12-06. Branch fix-t5-addtype (worktree
~/.git/worktrees/fix-t5-addtype, CARGO_TARGET_DIR target-exec). Base:
fix-189 tip 304cef84. Commit: f6b48d67. One heavy cargo lane
(target-exec), CARGO_BUILD_JOBS=4.

## Verdict

The dtypemeta_wrap_legacy_descriptor final PyObject_CallFunction(
_add_dtype_helper, "Os", dtype_class, alias) NULL was NOT a numpy-side
descr corruption: the 's' va arg IS the wrap fn's `alias` parameter,
and numpy passes alias=NULL for every dtype without a second name
(BoolDType — wrap #1 — has none). CPython's va-'s' CONTRACT maps a
NULL C string to the None singleton: probed CPython 3.14.7 with a
built cc extension (nulltest4 shape: a module-level def with
(a, alias=None)): CallFunction(fn, "Os", obj, NULL) hands None to the
callee and returns its result (repr probe: (-5, None)). OUR shim's
's' arm did `v = s ? PyUnicode_FromString(s) : NULL; if (!v) return
NULL;` — returning NULL WITHOUT setting any error state. That is the
classified silent NULL: PyErr_Occurred() read FALSE at wrap+852, the
wrap propagated the bare NULL, and the exec slot died '<no error
state>'.

## Root cause + fix (this leaf)

crates/ap-ce/c/apx_shim.c — PyObject_CallFunction's va-'s'/'U' arm:
NULL char* now mints Py_None (INCREF) and the call proceeds. Error
discipline restored (a real callee exception propagates; the NULL->
None path is not an error). No other faces touched; all session trace
instrumentation (APX_PYCALL_TRACE shim/objcall/pycall + the
apx_state_is_minted helper) was removed before commit — the landed
diff is one file of fix + one new test file.

## TRACE method (recorded for the next leaf)

lldb batch with a python script: bp the wrap ENTRY by symbol (address
bps set pre-load DON'T slide — entry-stop then BreakpointCreateByAddress
with slide = pc - 0x108608). Ground truth chain: entry x19(descr)
NULL? No — x19(descr) valid, Py_TYPE(descr)==PyArrayDescr_TypeFull
passes; PyType_Ready rc=0; MapPyTypeToDType rc=0; the +836 call ran
with [sp]=type, [sp+8]=NULL. Runtime trace confirmed the whole
pycall route works (conv=function, ok NoneType x24) once the shim no
longer drops the NULL.

## Chain before / after

BEFORE: wrap #1 (BoolDType) NULL'd silently => exec slot failed,
0 of 25 legacy DType classes registered in numpy.dtypes
(DTYPES-REGISTERED 0 on the fix-189 tip binary — RED-first evidence).
AFTER: the ENTIRE legacy band runs — 24 successful _add_dtype_helper
calls (traced), 16 DType classes registered (DTYPES-REGISTERED 16,
3/3 stable) before the NEXT wall.

## The NEXT STOP (evidence; classified LANDABLE)

The exec slot's stringdtype init constructs the wrapped StringDType
CLASS (a C-malloc'd PyArray_DTypeMeta; numpy static _PyArray_StringDType
at +0x306d18; the exec's own CallFunction at +0x13ca90 — same "Os"
shape, arg0 = the descr global, alias NULL). Our runtime receives that
dtypemeta call as a plain USER-CLASS ctor (to_value's foreign-type arm
mints a UserClass named numpy.dtypes.StringDType; pycall -> make_class
-> 'SystemError: created class without payload'). In CPython the call
lands in the DTypeMeta's tp_new (legacy_dtype_default_new /
string_unicode_new) and returns the singleton descr. FACE: calling a
foreign/C-layout TYPE token must route through the type's C ctor
shape (the FromSpec heaptype ctor family already exists — same face
class, applied to numpy-malloc'd dtypemeta blocks). LANDABLE. Entry
point for the next leaf: break classes.rs 'created class without
payload' raise sites during `import numpy`; the callable block is the
dtypemeta (its tp_new word carries numpy's newfunc). Note the import
still FAILS at this wall (numpy._core.__init__:24 'from . import
multiarray' => ImportError), so the advance gate pins the
registration band, not NUMPY-OK.

## Differential pin (RED-first -> GREEN)

crates/ap-cli/tests/t5_addtype_differential.rs (2 tests):
1. addtype_exec_gets_past_dtypemeta_add_helper_wall — `import numpy`
   on the release binary must register >=16 of the 25 legacy DType
   classes in numpy.dtypes (pre-fix binary: 0; RED-first verified on
   fix-189 tip 304cef84's binary before this branch's build).
2. callfunction_os_null_alias_face_byte_exact — a build-ext module
   whose fn calls PyObject_CallFunction(fn, "Os", obj, NULL) (the
   exact dtypemeta shape): byte-identical vs CPython 3.14.7 (repr
   "(-5, None)", call succeeds).

## Gates (this branch, release binary mtime-verified)

- t5_addtype_differential 2/0 (new); t5_numpyexec 3/0; t5_numpy189
  3/0 (census comparator re-green); t5_detach 2/0; t5_descfunc 2/0;
  t5_entries 1/0; build_ext_gate 8/0 (debug binary rebuilt in
  target-exec — the gate spawns the DEBUG profile; first run failed
  NotFound until `cargo build -p ap-cli` populated
  target-exec/debug/antipythony — same gotcha family as the stale
  binary records).
- ap-ce suites: 166 passed / 0 failed (release).
- ap-conform values: 53 cases, 53 passed / 0 failed (tier-0,
  --impl '<binary> run').
- Reproduction: DTYPES-REGISTERED 16 on 3/3 consecutive runs.

## Files (fix-t5-addtype)

- crates/ap-ce/c/apx_shim.c (the va-'s' NULL->None face + contract
  comment with the CPython probe)
- crates/ap-cli/tests/t5_addtype_differential.rs (new; 2 tests)
