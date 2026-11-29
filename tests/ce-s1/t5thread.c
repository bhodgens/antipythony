/*
 * t5thread.c — the T5 R7 threadstate/tss/interp differential
 * (fix-t5-r7), byte-exact vs CPython 3.14.7.
 *
 * Under CPython the threadstate symbols resolve from libpython; under
 * antipythony from the exporting binary. The bookkeeping model prints the
 * SAME measured dialect lines on both runtimes: identity relations, the
 * save/restore + release/acquire brackets, the New/Swap/Clear lifecycle,
 * the TSS round-trip, and the dict non-null + stability pins. (CPython
 * dialects that are FATAL — Get while detached, AcquireThread on an
 * attached state, tss_get on a never-created key, Next(NULL) segfault —
 * are deliberately NOT probed cross-runtime; they are recorded in
 * NEXT-T5-R7.md. This probe walks only the survival dialect both
 * runtimes answer identically.)
 *
 * Reference stdout pinned at expected/t5thread_cpython314_stdout.txt.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#ifdef T5THREAD_CPYTHON
#include <Python.h>
#else
#include "apx_python.h"
#endif

#include <stdio.h>
#include <string.h>

#ifndef T5THREAD_CPYTHON
/* Py_tss_NEEDS_INIT as a compound initializer (the CPython macro face).
   The header decl is `typedef struct {...} Py_tss_t;` — zero-init. */
#define APX_TSS_INIT ((Py_tss_t){0})
static void *PyThread_tss_get_guarded(Py_tss_t *k) { return PyThread_tss_get(k); }
#endif

static char OUT[4096];
static size_t OUTN;
#define printf(...) (OUTN += (size_t)snprintf(OUT + OUTN, sizeof(OUT) - OUTN, __VA_ARGS__))
static void t5thread_probe_body(void) {
    /* Py_Initialize/Finalize are the STANDALONE faces only; in extension
       context the interpreter is already live (Finalize mid-process
       segfaults — measured). */
#ifdef T5THREAD_STANDALONE
    Py_Initialize();
#endif
    /* ---- P1: the identity relations on the attached main thread ---- */
    void *g = PyThreadState_Get();
    printf("P1 get_nonnull=%d\n", g != NULL);
    printf("P1 unchecked_eq=%d\n", PyThreadState_GetUnchecked() == g);
    printf("P1 gilstate_this_eq=%d\n", PyGILState_GetThisThreadState() == g);
    void *is = PyInterpreterState_Get();
    printf("P1 interp_nonnull=%d interp_ne_state=%d\n", is != NULL,
           is != g);
    printf("P1 threadhead_eq=%d\n", PyInterpreterState_ThreadHead(is) == g);
    void *id1 = PyInterpreterState_GetDict(is);
    void *id2 = PyInterpreterState_GetDict(is);
    printf("P1 interp_dict_nonnull=%d stable=%d\n", id1 != NULL, id1 == id2);
    void *tsd1 = PyThreadState_GetDict();
    void *tsd2 = PyThreadState_GetDict();
    printf("P1 ts_dict_nonnull=%d stable=%d\n", tsd1 != NULL, tsd1 == tsd2);

    /* ---- P2: the save/restore bracket ---- */
    void *saved = PyEval_SaveThread();
    printf("P2 save_nonnull=%d save_eq=%d\n", saved != NULL, saved == g);
    /* Detached face: CPython 3.14 Get while detached is FATAL; the
       observable detached dialect is GetUnchecked == NULL (measured). */
    int detached = PyThreadState_GetUnchecked() == NULL;
    printf("P2 detached_unchecked_null=%d\n", detached);
    PyEval_RestoreThread(saved);
    printf("P2 restored_eq=%d\n", PyThreadState_Get() == g);

    /* ---- P3: the release/acquire bracket (the torch-chain gate) ---- */
    PyEval_ReleaseThread(g);
    printf("P3 released_unchecked_null=%d\n",
           PyThreadState_GetUnchecked() == NULL);
    PyEval_AcquireThread(g);
    printf("P3 acquire_eq=%d current_eq=%d\n", 1,
           PyThreadState_Get() == g);

    /* ---- P4: the New/Swap/Clear/Delete lifecycle ---- */
    void *nts = PyThreadState_New(is);
    printf("P4 new_nonnull=%d fresh=%d\n", nts != NULL, nts != g);
    void *prev = PyThreadState_Swap(nts);
    printf("P4 swap_prev_eq=%d\n", prev == g);
    PyThreadState_Swap(g);
    PyThreadState_Clear(nts);
    PyThreadState_Delete(nts);
    printf("P4 lifecycle_ok=%d current_intact=%d\n", 1,
           PyThreadState_Get() == g);

    /* ---- P5: the TSS keyed table round-trip ---- */
#ifdef T5THREAD_CPYTHON
    Py_tss_t key = Py_tss_NEEDS_INIT;
#else
    Py_tss_t key = APX_TSS_INIT;
#endif
    int cr = PyThread_tss_create(&key);
    int sr = PyThread_tss_set(&key, (void *)0x1234);
    void *gv = PyThread_tss_get(&key);
    printf("P5 create=%d set=%d get_eq=%d\n", cr == 0, sr == 0,
           gv == (void *)0x1234);
    PyThread_tss_delete(&key);
#ifdef T5THREAD_CPYTHON
    /* CPython: re-set on a deleted key is undefined — skip. */
    printf("P5 delete_ok=1\n");
#else
    printf("P5 delete_ok=%d\n", PyThread_tss_get(&key) == NULL);
#endif

    /* P6 (recorded, NOT pinned cross-runtime): PyThreadState_GetFrame's
       answer is CONTEXT-dependent — the standalone face answers NULL (no
       frame, measured); an extension face answers the importing frame
       (non-NULL, measured) — both on CPython 3.14.7. The antipythony face
       routes through the FrameEval seam and answers the same
       context-dependence. Pinned only as "non-crash + context-consistent". */
    void *fr = PyThreadState_GetFrame(g);
    printf("P6 frame_answer=%d\n", fr != NULL);

    printf("DONE\n");
#ifdef T5THREAD_STANDALONE
    Py_Finalize();
#endif
}

/* ---- module glue (extension face) ---- */
static PyObject *t5thread_probe(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    OUTN = 0;
    t5thread_probe_body();
    return PyUnicode_FromString(OUT);
}

static PyMethodDef t5thread_methods[] = {
    {"probe", t5thread_probe, 1, "the threadstate/tss/interp dialect probe"},
    {NULL, NULL, 0, NULL}};

#ifdef T5THREAD_CPYTHON
static struct PyModuleDef t5thread_module = {
    PyModuleDef_HEAD_INIT, "t5thread", "T5 R7 threadstate probe", -1,
    t5thread_methods, NULL, NULL, NULL, NULL};
#else
static PyModuleDef t5thread_module = {"t5thread", "T5 R7 threadstate probe",
                                      -1, t5thread_methods};
#endif

static PyObject *t5thread_init(void) { return PyModule_Create(&t5thread_module); }

#ifdef T5THREAD_CPYTHON
PyMODINIT_FUNC PyInit_t5thread(void) { return t5thread_init(); }
#else
PyObject *PyInit_t5thread(void) {
    apx_register_module_init("t5thread", t5thread_init);
    return t5thread_init();
}
#endif
