# T5 SCALAR ROUND 40 — SESSION RECORD

Date: 2026-12-14 (MST). Worktree: **fix-t5-r40** branched at aba0fef0
(the R39 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build.
numpy .so sha256 700142ac stock verified before AND after all runs.

VERDICT: **GATE NOT MET for NUMPY-OK** — but the wall ADVANCED THROUGH
three stacked faces to a NEW NAMED, NON-SIGNAL stop, 3/3 clean rc=1:

    TypeError: ufunc object passed is not a ufunc!

(from install_logical_ufunc_promoter's PyErr_Format arm — the face that
verifies Py_TYPE(op) == &PyUFunc_Type before installing the promoter).

## EXECUTED — the R39-priced bytes/str face + the three follow-on walls

1. **THE BYTES/STR FACE (the R39-priced wall)** — apx_BytesData gains
   the CPython-exact Str arm. Disassembly ground truth (numpy 2.4.6 .so
   700142ac): LONGDOUBLE_setitem's string face is
   PyObject_Str → PyBytes_AsString → NumPyOS_ascii_strtold, with
   PyErr_Clear + PyNumber_Float fallback (MyPyFloat_AsDouble). The face:
   `bytes_data_of` answers UTF-8-encoded bytes of the Str payload (same
   leak posture); non-bytes/non-str raise CPython-exact
   `TypeError: expected bytes, <type> found` (measured on the live 3.14.7
   oracle). **GONE: the LONGDOUBLE_setitem stop.**
2. **THE PyErr_Clear BOTH-MACHINES FIX** — numpy's fallback swallow calls
   PyErr_Clear; our face cleared only the S0 machine, leaving a stale
   ERRTB row that resurfaced as the exec peek's error. Now clears both.
3. **THE Py_BuildValue "[...]"/"(...)" FACES + the {s, [...]} COMMA** —
   the NEXT wall: numpy's SetNumericOps builds the ufunc signature
   objects via Py_BuildValue("{s, [(i), (i, i), (i)]}", ...) and returns
   -1 when it answers NULL. Our face lacked list/tuple recursion AND the
   {s, [...]} comma-between-key-and-value shape. apx_build_one now walks
   '[' → list, '(' → tuple (recursive), and the dict walker skips the
   comma. **GONE: the SetNumericOps silent -1.**
4. **THE PyDict_GetItemStringRef/SetItemString FOREIGN-BLOCK ROUTES** —
   SetItemString parked only to_value'd Values (the ufunc became a
   synthetic '<foreign object>' Str); GetItemStringRef lacked the R23
   foreign-block identity route GetItemString already carried. Both now
   park/answer the ORIGINAL block address. **GONE: the SetNumericOps
   'add not callable' stop.**
5. **THE PyCallable_Check FOREIGN-MACRO ARM** — CPython's macro is
   Py_TYPE(op)->tp_call != NULL; for foreign ufunc blocks (ob_type =
   numpy's own PyUFunc_Type static, tp_name "numpy.ufunc" — the
   two-level bind resolves numpy's _PyUFunc_Type to its own static, NOT
   our cells) answer the macro: tp_call != 0. **GONE: the 'add not
   callable' confirm.**
6. **THE PyObject_Type FUNCTION FACE** — CPython's PyObject_Type is a
   FUNCTION; our alias_type_layout band registered the NAME as a layout
   CELL (a DATA symbol), so numpy's install_logical_ufunc_promoter
   jumped into non-executable memory (KERN_PROTECTION_FAILURE at the
   cell address, .ips install_logical_ufunc_promoter+28 → PyObject_Type).
   The cell is renamed PyObject_Type_Cell (its name never served a bind)
   and a real function face lands: read ob_type word, ce_newref the type
   block, answer it. **GONE: the SIGBUS at the cell.**

## RESULT: the exec slot now dies at install_logical_ufunc_promoter's
own TypeError arm (Py_TYPE(ufunc) != &PyUFunc_Type — our ufunc blocks'
ob_type word carries a DIFFERENT address than numpy's static; a heap
copy written by an earlier face — the R41-priced wall).

## GATE RULING: NOT MET (NUMPY-OK is the charter; the chain reached a
NEW band one stop deeper, cleanly, 3/3 rc=1 at the named stop).

## SUITES (release, own target dir, fresh binaries, mtime-verified)

- probe rc **1 3/3** clean (named TypeError stop, deterministic text)
- numpyexec **11 passed / 0 failed**
- strdtype **11 passed / 0 failed**
- addtype **10 passed / 0 failed**
- numpy189 **10 passed / 1 failed** (the documented pre-existing baseline
  row numpy189_family_differential_byte_exact_vs_cpython)
- numpy .so sha256 **700142ac** stock verified BEFORE and AFTER all runs.

## R41 PRICED

1. The ufunc ob_type word: WHO rewrites it to the non-numpy-static
   address (heap copy)? lldb watchpoint on the block's +0x8 between
   PyUFunc_FromFuncAndData... and install_logical_ufunc_promoter.
2. PyObject_Type identity: consider answering base+0x307330 exactly when
   the ob_type block's tp_name is "numpy.ufunc" and the word is NOT the
   static (band-legal identity mirror — the R16 walk-shell posture).
3. install_logical_ufunc_promoter's PyTuple_New(3)/PyCapsule_New band
   (the promoter registration) — the faces it will hit after the
   identity compare passes.
