//! t5_heapaudit — the gh #87 malloc-zone corruption class: C-string faces
//! handed to C consumers MUST be NUL-terminated inside their allocation.
//!
//! RED-first pins (2026-12-01, leaf fix-t5-heapaudit): the libgmalloc run
//! faulted strlen AT the exact-fit "torch._C" block minted by
//! PyModule_GetName's Box::leak (no NUL) — pybind's def_submodule scans it.
//! The same leak shape lived in apx_errtb_obj_text (PyErr_Format %s) and
//! Py_buffer.format (strcmp typestring contract).
//!
//! The pins call the PRODUCTION faces and assert the terminator byte inside
//! the same allocation (bounded canary scan — never runs unbounded).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_ce::state::{new_handle, CeHandle, CeKind, CePayload};

/// Bounded strlen canary: scans at most `cap` bytes; (found_nul, len_at_nul).
fn cstrlen_canary(p: *const std::ffi::c_char, cap: usize) -> (bool, usize) {
    // SAFETY: pin-owned leaked allocation, bounded scan.
    unsafe {
        let mut i = 0usize;
        while i < cap {
            if *p.add(i) == 0 {
                return (true, i);
            }
            i += 1;
        }
        (false, cap)
    }
}

/// PyModule_GetName production face: mint a module handle, resolve the name
/// the way PyModule_GetName does, and take the leaked char* it hands C.
#[test]
fn py_module_get_name_is_nul_terminated() {
    ap_ce::exports_alias::resolve_all();
    let ns = ap_obj::dict::PyDict::new();
    let m = new_handle(
        CeKind::Module,
        CePayload::Module {
            name: "torch._C".to_string(), // EXACTLY the 8-byte crash shape
            ns,
        },
    );
    let ptr = ap_ce::exports_t5small::module_get_name_cstr_audit(m as CeHandle);
    let (found, len) = cstrlen_canary(ptr, 8 + 16);
    assert!(
        found,
        "gh #87 RED: PyModule_GetName's leaked char* has NO NUL terminator \
         within the allocation — strlen() by C consumers (pybind \
         def_submodule) runs off the exact-fit block (the corrupting read)"
    );
    assert_eq!(len, 8, "terminator at the content length");
}

/// apx_errtb_obj_text production face: str(o) text for PyErr_Format's %s.
#[test]
fn errtb_obj_text_is_nul_terminated() {
    let v = ap_obj::value::Value::Str(ap_obj::value::PyString::new("torch._C"));
    let h = ap_ce::state::from_value(&v);
    let ptr = ap_ce::exports_errtb::obj_text_cstr_audit(h as CeHandle, 0);
    let (found, len) = cstrlen_canary(ptr, 8 + 16);
    assert!(
        found,
        "gh #87 RED: apx_errtb_obj_text's leaked char* has NO NUL \
         terminator — PyErr_Format snprintf %s scans past the block"
    );
    assert_eq!(len, 8);
}

/// Py_buffer.format production face: the strcmp()-consumed typestring.
#[test]
fn buffer_format_is_nul_terminated() {
    let ptr = ap_ce::exports_buffer::format_cstr_audit("l");
    let (found, len) = cstrlen_canary(ptr, 1 + 16);
    assert!(
        found,
        "gh #87 RED: Py_buffer.format leaked WITHOUT a NUL — CPython's \
         strcmp()-consumed typestring contract violated"
    );
    assert_eq!(len, 1);
}
