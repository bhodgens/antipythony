# gh #465 leg: t5r4w2 — antipythony arm HANG (rc=124 at 90s)

## Classification
LIVE-BUG. Pin fresh: committed `expected/t5r4w2_cpython314_stdout.txt`
(d91a2b02, 2026-11-29) is BYTE-EXACT vs the live CPython 3.14.7 twin
(`.scratch/465/cpyrun/oracle_t5r4w2.txt`, rc=0, 11 lines). Antipythony arm
hangs at `w.probe2()` (prefix bisect: HANG at driver line 10).

## Minimal repro
`.scratch/465/minigc.c` `r_keys` op reproduces the hang standalone:

```c
PyObject *d = PyDict_New();
PyDict_SetItemString(d, "k", PyLong_FromLong(9));
PyObject *ks = PyMapping_Keys(d);   /* <-- wedges here (rc=124) */
```

(`mapmiss2` — GetItemString miss + PyErr_Occurred + PyErr_Clear — is clean,
rc=0; so the wedge is in `PyMapping_Keys` (or its keys-view repr chain)
for a dict handle, not the mapping get path.)

## Evidence
- Battery log: `t5r4w2 [FAIL(rc=124)]`, 0 stdout lines (strict-stdout pin).
- probe2 body (t5r4w2.c:64-83): PyMapping_GetItemString hit/miss,
  PyMapping_Keys, PyObject_Repr, PyLong_AsLong, PyUnicode_AsUTF8, Py_DECREF(d).

## Suspect seam
ap-ce `PyMapping_Keys` → `PyDict_Keys`/view mint on the block-backed dict
(the #420 d02ac15e list/dict block route era) looping or locking. Same
crash-class as longgc's error-state cascade (t5small: "object has no type
dict") — one fix-draft covers the dict-view family.

Pin stays (oracle-correct). Table reason updated to LIVE-BUG pointer.
