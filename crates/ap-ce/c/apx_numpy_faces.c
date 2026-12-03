//! apx_numpy_faces.c — gh #189 band helper: the tuple-check behind the
//! shim's _PyArg_UnpackTuple face (the CeObject Tuple payload / the
//! layout-backed tuple block discriminator, mirrored C-side from
//! exports_pyfunc::tuple_payload_handles' gate).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
#include <stdint.h>

/* The Rust side mints a per-call identifier via dlsym-free extern — the
 * one symbol this file exports; the body routes through the same
 * PyTuple_Size owner the shim already links (a non-tuple answers -1). */
extern long PyTuple_Size(void *o);

int apx_PyTuple_Check(void *o) {
    if (!o) {
        return 0;
    }
    return PyTuple_Size(o) >= 0;
}
