/*
 * g8_frame_rows.c — G8 proof extension (leaf 04-capi-lifecycle).
 *
 * The finding: apx_errtb_frame_rows_len() drives exports_errtb::frame_rows(),
 * which hands the runtime a Vec<FrameRow> with capacity 256 and LEN 0. The
 * runtime's query then did `*out.rows.add(i) = r;` — an ASSIGNMENT, so each
 * store first DROPS the uninitialised (String, String, i64, i64) slot it
 * overwrites and frees whatever garbage pointer sits there:
 *
 *   malloc: pointer being freed was not allocated   (rc 134, abort)
 *
 * The fix writes with std::ptr::write (no drop of uninitialised memory).
 *
 * Contract under test: the call returns the number of live frame rows (>0
 * from inside a Python-driven call) and does NOT abort. Five consecutive
 * runs must exit 0 with no malloc report on stderr.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"
#include <stdio.h>

extern int apx_errtb_frame_rows_len(void);

static PyObject *rows(PyObject *s, PyObject *a) {
    int n1, n2;
    (void)s;
    (void)a;
    n1 = apx_errtb_frame_rows_len();
    n2 = apx_errtb_frame_rows_len();
    printf("rows -> n1=%d n2=%d\n", n1, n2);
    return PyLong_FromLong((long)n1);
}

static PyMethodDef g8_methods[] = {
    {"rows", rows, 1, "apx_errtb_frame_rows_len() twice"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g8_module = {"g8_frame_rows", NULL, -1, g8_methods};

static PyObject *g8_init(void) { return PyModule_Create(&g8_module); }

PyObject *PyInit_g8_frame_rows(void) {
    apx_register_module_init("g8_frame_rows", g8_init);
    return g8_init();
}
