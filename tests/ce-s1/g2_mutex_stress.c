/*
 * g2_mutex_stress.c — G2 proof extension (leaf 02-capi-mutex-errors).
 *
 * The finding: PyMutex_Lock on a CONTENDED mutex self-deadlocked. The
 * implementation held the process-global registry `MutexGuard` across the
 * wait loop and then re-locked the same non-reentrant mutex from inside it
 * (exports_method_mem.rs), so the first contended Lock wedged the calling
 * thread AND the registry — every later PyMutex call in the process blocked
 * behind it, including the Unlock that would have released the owner.
 * Uncontended lock/unlock was fine, which is why the S0 surface looked green.
 *
 * RED: contended handoff never completes; the process must be killed
 * (timeout -> rc 124). GREEN: handoff completes and 4 threads x N
 * lock/unlock iterations finish in well under the 5s budget.
 *
 * No CPython arm: with the GIL a thread parked inside PyMutex_Lock holds the
 * GIL, so main can never run the Unlock — CPython itself deadlocks on this
 * probe shape. The pin is termination + the deterministic stdout rows.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"

static PyMutex g_mux = {0};

static PyObject *lock_it(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyMutex_Lock(&g_mux);
    Py_RETURN_NONE;
}

static PyObject *unlock_it(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyMutex_Unlock(&g_mux);
    Py_RETURN_NONE;
}

static PyObject *is_locked(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    return PyLong_FromLong(PyMutex_IsLocked(&g_mux));
}

/* Pure-C lock/unlock loop: no Python round-trip per iteration, so the
 * contention is entirely inside the PyMutex implementation. */
static PyObject *stress(PyObject *s, PyObject *a) {
    long n = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "l", &n)) {
        return NULL;
    }
    for (long i = 0; i < n; i++) {
        PyMutex_Lock(&g_mux);
        PyMutex_Unlock(&g_mux);
    }
    Py_RETURN_NONE;
}

static PyMethodDef M[] = {
    {"lock", lock_it, 1, 0},
    {"unlock", unlock_it, 1, 0},
    {"is_locked", is_locked, 1, 0},
    {"stress", stress, 1, 0},
    {0, 0, 0, 0}};

static PyModuleDef D_ = {"g2_mutex_stress", 0, -1, M};

static PyObject *mi(void) { return PyModule_Create(&D_); }

PyObject *PyInit_g2_mutex_stress(void) {
    apx_register_module_init("g2_mutex_stress", mi);
    return mi();
}
