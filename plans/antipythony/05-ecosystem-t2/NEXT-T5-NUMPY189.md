# NEXT-T5-NUMPY189 — session record (gh #189 function-symbol band LANDED:
# the numpy `_multiarray_umath` dlopen census 63 -> 0; the dlopen symbol
# wall is CLOSED; the chain's new stop is numpy's Py_mod_exec returning -1
# with NO error state — landable, one instrumentation leaf)

Date: 2026-12-03. Branch fix-189 (worktree
~/.git/worktrees/fix-189, CARGO_TARGET_DIR target-f189 → merged into the
worktree's target-0304c). Base: main @ e080a636.
Commits: 45d3851f (the band) + 54609701 (merge of fix-t5-detach per the
parent's post-landing instruction — gh #188's faces kept BOTH bands).

## Verdict

The gh #189 band is LANDED and the census gate is MET: every Py-facing
symbol in `nm -u numpy/_core/_multiarray_umath.cpython-314-darwin.so`
(numpy 2.4.3 @ ~/.venv/lib/python3.14) resolves against `nm -gU` of the
release binary — 63 missing → 0 missing, plus the 8 walk-through faces the
dlopen surfaced BEHIND the 63 once they resolved (`__Py_ascii_whitespace`
data table, `_Py_HashDouble`, `_PyErr_BadInternalCall`, `_PyObject_NewVar`,
`_PyUnicode_Is{Lowercase,Uppercase,Titlecase,Whitespace}`). The dlopen
symbol wall itself is CLOSED — `import numpy` on the release binary no
longer fails with ANY `symbol not found`.

## The band (63 + 8 faces)

`crates/ap-ce/src/exports_numpy.rs` (new) + `apx_shim.c` varargs faces +
`apx_numpy_faces.c` (the UnpackTuple tuple-check helper) + header protos
in `include/apx_python.h` (the gh #189 section with the Py_UCS4/PyVarObject/
PyThreadState fwd typedefs — numpy's build reads them):

- F1 `_PyNumber_*` (10): ap-obj ops core (Absolute incl. Bool/Float arms,
  AsSsize_t with the index-clamp + `exc`-class overflow dialect, Divmod,
  FloorDivide, Lshift, Multiply, Negative, Positive, Power with the
  NotImplementError modulo arm, Rshift, Subtract).
- F2 `_PyUnicode_*` (12): AsASCIIString/AsLatin1String (strict/replace/
  ignore with CPython error texts), AsUCS4 (caller-buffer fill) +
  AsUCS4Copy (malloc'd), CompareWithASCIIString, Concat, Contains,
  Format (ap-obj percent_format), FromEncodedObject (bytes/bytearray/str
  over the UTF-8/ASCII/Latin-1 decode face), Replace (incl. empty-from
  insertion semantics), Substring (clamped), Tailmatch (startswith/endswith
  code-point windows).
- F3 `_PySequence_*` (4) + `_PySeqIter_New`: Concat/Repeat/InPlaceConcat/
  InPlaceRepeat — lists mutate IN PLACE through the handle payload
  (receiver identity pinned `same=1`), immutables answer NEW objects.
- F4 `_PyOS_*`: strtol/strtoul (consumed-prefix walk, ERANGE clamp),
  string_to_double (inf/nan spellings, ValueError/OverflowError dialects);
  `PyOS_snprintf` is the shim varargs face (glibc would-be-length returns).
- F5 `_PyArg_UnpackTuple` (shim vararg writer with the pinned arity error
  texts) + `_PyArg_VaParseTupleAndKeywords` (va_list form routed through
  the shared fmt walker).
- F6 `_PyContextVar_*` (3): identity-token model (`_contextvar:<name>:<n>`
  opaque tokens, `<default>` attr read/write); the seam has no task
  contexts — the LAST Set is observable, Set answers None instead of a
  Token (documented divergence; the import path never reads the token).
- F7 misc: PyErr_CheckSignals (0), PyErr_SetFromErrno (`__error()` +
  strerror), PyObject_Bytes/Format/InitVar/Malloc/Realloc/Print,
  PyDictProxy_New (opaque `mappingproxy` token over the PyDictProxy_Type
  cell face), PyFloat_FromString, PyLong_FromUnicodeObject/IsZero,
  PyModule_AddIntConstant/GetDict (module-block ns face), PySys_GetObject
  (`lost sys.<name>` dialect via the import seam), PyInterpreterState_Main
  (the t5small token), PyVectorcall_Call (PyObject_Call forward),
  Py_Enter/LeaveRecursiveCall (release-build no-op), Py_GenericAlias
  (__origin__/__args__ token), TraceMalloc Track/Untrack (**-2** =
  not-tracing, CPython 3.14 probed — NOT 0), PyUnstable unique-ref pair.

## ABI lesson (recorded — cost the leaf its round-1 build)

mach-o C symbols carry the linking underscore: a Rust `#[no_mangle] fn
_PyNumber_Absolute` exports as `__PyNumber_Absolute` (TWO underscores)
and numpy's reference to `_PyNumber_Absolute` does NOT bind. CPython's
private C functions are spelled WITHOUT the leading underscore
(`PyNumber_Absolute` etc.) — the C identifier supplies the single
underscore. EXCEPT `_Py_ascii_whitespace`, whose C name genuinely has the
underscore (export `__Py_ascii_whitespace`). All 71 faces are spelled
accordingly; the census comparator is the exact symbol string.

## En-route fixes

1. `PyTraceMalloc_Track` answered 0; CPython 3.14 probed answers **-2**
   when tracemalloc is not tracing (the differential caught it).
2. `PyOS_strtol` parsed the whole NUL-terminated string; CPython parses
   only the consumed prefix ("123abc" → 123, endptr at 'a').
3. `PyGILState_GetThisThreadState` / `_PyThreadState_GetCurrent` had
   bodies machine-code identical with their twins
   (`PyThreadState_Get` / `PyThreadState_GetUnchecked`) → the linker's
   identical-code-folding merged the exports to ONE address and the
   ce_t5thread_units distinctness pin failed. Fixed with semantic-
   preserving distinct bodies (Ensure-contract attach-if-detached read;
   volatile load) — CPython exports them as separate functions.
4. `exports_dlopen.rs` exec-slot rc!=0 arm now peeks the error state under
   APX_CE_TRACE (`[gh189] exec slot rc!=0: <state>`) — persisted, the
   next-wall diagnostic.

## Differential pin (RED-first → GREEN)

`crates/ap-cli/tests/t5_numpy189_differential.rs` (3 tests):
1. `numpy189_census_zero_missing_py_facing_symbols` — the exact nm census
   comparator; RED on main's binary (62 Py misses), GREEN on the band.
2. `numpy189_dlopen_no_symbol_not_found` — `import numpy` on the release
   binary must never surface a dlopen `symbol not found`.
3. `numpy189_family_differential_byte_exact_vs_cpython` — one build-ext
   module calling ~35 faces across all seven families; pinned lines
   byte-exact vs CPython 3.14.7 (the two internal-signature faces —
   PyObject_Bytes/PyObject_Format on the CPython arm — are ifdef'd to
   their public equivalents and the OBJBYTES line is filtered from the
   compare; recorded in the source). RED on main (link failure), GREEN.

## Gates (merged tree 54609701, release binary mtime-verified)

- t5_numpy189_differential 3/0; t5_detach_differential 2/0 (the gh #188
  sibling's pin — BOTH bands coexist).
- ap-ce units 166/0 (incl. the re-pinned t5thread distinctness).
- build_ext_gate 8/0; t5_{docstr 2,cppfn 2,descfunc 2,entries 1,openfd 2,
  forkexec 10,ctypes 7,genalloc 1,heaptype 1,release_chain_smoke 1} all ok.
- Census after merge: 0 Py-facing missing.

## NEXT STOP (classified LANDABLE — one instrumentation leaf)

`import numpy` now reaches the Py_mod_exec slot of `_multiarray_umath` and
the slot returns -1 with **NO error state set** (the `[gh189] exec slot
rc!=0: <no error state>` trace line — the peek face is already landed in
exports_dlopen.rs). numpy's exec (`__multiarray_umath_exec`) registers its
types/ufuncs in C; the silent -1 needs the exec-slot call walked under a
debugger or an instrumentation shim (lldb batch hangs on this chain per
prior leaves — an lldb-alternative route, e.g. a dlopen probe calling the
exec fn directly with the band faces loud, is the suggested approach).
NOT a symbol wall; the import machinery, dlopen conversion, and module
mint paths all worked. numpy/_core helpers (dtype/_dtype etc.) are pure
Python and import fine up to the exec wall.

## Files (fix-189)

- crates/ap-ce/src/exports_numpy.rs (new; the 63+8 band)
- crates/ap-ce/c/apx_numpy_faces.c (new; the tuple-check helper)
- crates/ap-ce/c/apx_shim.c (+varargs faces: PyErr_FormatV,
  PyErr_WarnFormat, PyOS_snprintf, PyArg_UnpackTuple,
  PyArg_VaParseTupleAndKeywords)
- include/apx_python.h (+gh #189 prototypes section + fwd typedefs)
- crates/ap-ce/build.rs (+apx_numpy_faces.c)
- crates/ap-ce/src/exports_t5small.rs (Main token re-export; the two
  distinct-body fixes)
- crates/ap-ce/src/exports_dlopen.rs (exec-slot peek face)
- crates/ap-cli/tests/t5_numpy189_differential.rs (new; 3 tests)
