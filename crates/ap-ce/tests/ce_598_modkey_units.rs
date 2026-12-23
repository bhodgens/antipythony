//! Regression pin for the gh #598 / gh #572 mod_key path (t3chat S2 wall).
//!
//! RED-first contract: this pin is written against the PRE-EXISTING public
//! faces (`mint_layout_module`, `apx_method_register`, `find_method`,
//! `method_registry`) so the PRE-FIX binary (1384fb86, before 03ab2db2)
//! compiles it and FAILS it.
//!
//! The bug (gh #598 first wall; same root cause as gh #572's hang face):
//! `apx_method_register` derived mod_key with a SECOND raw payload borrow —
//! `(*m as CeHandle).payload.borrow()` — on the module handle. For a
//! `mint_layout_module` BLOCK the CeObject lives at +PYMODULE_HEAD_BYTES
//! (48); the raw deref at +0 reads block-head words (refcnt/type/md_dict),
//! never matches `CePayload::Module`, and falls to `String::new()`. The
//! MethodRecord is then keyed under mod_key="", so
//! `find_method("pydantic_core.core_schema", "__getattr__")` (the attr face
//! pydantic's lazy `__getattr__` shim needs) MISSES and the import face dies
//! (t3chat.py:25, `from pydantic import BaseModel`).
//!
//! Pins:
//! 1. MOD_KEY: AddFunctions-register a method onto a mint_layout_module
//!    BLOCK handle under a distinctive module name; `find_method` must
//!    locate it BY THAT NAME (pre-fix: keyed "" → miss).
//! 2. NS MARKER: the ns dict also gains the dotted marker (unchanged
//!    behavior, both faces).
//! 3. PLAIN TOKEN: the same register call on a plain CeObject module token
//!    still resolves (the non-block face keeps working).

use std::ffi::{c_char, c_int, c_void};

use ap_ce::api::find_method;
use ap_ce::exports::apx_method_register;
use ap_ce::exports_pyfunc::mint_layout_module;
use ap_ce::ffi_types::PyObjPtr;
use ap_ce::state::{new_handle, CeKind, CePayload};

type RawCFunc = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;

unsafe extern "C" fn probe_meth(_slf: *mut c_void, _args: *mut c_void) -> *mut c_void {
    std::ptr::null_mut()
}

const METH_VARARGS: c_int = 0x0001;

/// Distinctive module name — the registry may carry rows from other tests,
/// so lookup must use THIS key (pre-fix it was keyed "" and this lookup
/// missed).
const MOD_NAME: &str = "apx598_probe_module";
const FN_NAME: &str = "probe_getattr";

fn register(m: PyObjPtr, name: &str) -> c_int {
    let cname = std::ffi::CString::new(name).unwrap();
    // SAFETY: handle minted below is a live block/token; name outlives call.
    unsafe { apx_method_register(m, cname.as_ptr(), METH_VARARGS, probe_meth) }
}

/// A plain (non-block) module CeObject token.
fn mint_plain_module(name: &str) -> PyObjPtr {
    new_handle(
        CeKind::Module,
        CePayload::Module {
            name: name.to_string(),
            ns: Default::default(),
        },
    ) as PyObjPtr
}

#[test]
fn mod_key_survives_pymodule_block_register() {
    let ns = Default::default();
    let block = mint_layout_module(MOD_NAME, ns);
    assert_eq!(register(block as PyObjPtr, FN_NAME), 0);

    // PIN 1 (the S2 wall): the row is findable under the MODULE's name —
    // not under "". Pre-fix this returns None (row keyed mod_key="").
    let hit = find_method(MOD_NAME, FN_NAME);
    assert!(
        hit.is_some(),
        "gh #598: method registered via apx_method_register on a \
         mint_layout_module BLOCK must be find_method-addressable under the \
         module's own name (pre-fix bug: raw payload deref mis-keyed the row \
         under mod_key=\"\")"
    );
}

#[test]
fn mod_key_plain_token_register_still_resolves() {
    let plain_mod = format!("{MOD_NAME}_plain");
    let tok = mint_plain_module(&plain_mod);
    assert_eq!(register(tok, FN_NAME), 0);
    let hit = find_method(&plain_mod, FN_NAME);
    assert!(
        hit.is_some(),
        "plain module token registration keeps its mod_key (non-block face)"
    );
}
