/*
 * g7_init_stale.c — G7b: the import seam's error-state rule.
 *
 * PyInit hands back a module object with the error indicator still set
 * (a sloppy-but-legal C shape). CPython's import machinery treats that as
 *   SystemError: initialization of <mod> raised unreported exception
 * and CONSUMES the indicator. Our native_ce_module seam returned the module
 * and left the flag set, so the next unrelated C call observed a stale error
 * — the same defect as G7 at a second boundary.
 *
 * RED: "import: OK g7_init_stale" (the stale ValueError survives the import).
 * GREEN: "import: SystemError: initialization of g7_init_stale raised
 * unreported exception" (cpython314 pin, byte-exact).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif

static PyMethodDef M[] = {{0, 0, 0, 0}};

static PyModuleDef D_ = {"g7_init_stale", 0, -1, M};

static PyObject *mi(void) {
    PyObject *m = PyModule_Create(&D_);
    if (!m) {
        return 0;
    }
    /* The defect shape: error set, module still returned. */
    PyErr_SetString(PyExc_ValueError, "init-stale");
    return m;
}

PyObject *PyInit_g7_init_stale(void) {
    apx_register_module_init("g7_init_stale", mi);
    return mi();
}
