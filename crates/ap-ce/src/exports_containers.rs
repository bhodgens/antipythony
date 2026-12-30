//! Leaf 1005a — the S1 container band: the residual PyDict_*/PyList_*/
//! PyTuple_* C-API surface (~60 exported members), wrapper-style over the
//! S0 handle layer (state.rs / value_conv.rs / ap-obj PyDict).
//!
//! Style contract (mirrors exports.rs): CPython-spelled UNPREFIXED
//! `#[no_mangle]` symbols (dlopen resolves against the running binary),
//! thin wrappers over handles, err_set with the CPython 3.14 dialect.
//!
//! ERROR DIALECT: every non-trivial message below was PROBED against the
//! host's real CPython 3.14.7 (scratch probe extensions, 2026-11-22
//! session). Notably, type-mismatched receivers on these internal-API
//! functions raise **SystemError "<file>.c:<line>: bad argument to
//! internal function"** with CPython's EXACT object-file line numbers,
//! NOT TypeErrors — the probe table (dictobject/listobject/tupleobject)
//! is pinned in the tests below. KeyError carries the key's repr in its
//! arg (the runtime's exc_hier KeyError str() = repr(args[0]) contract);
//! `PyDict_GetItem` swallows hash errors (returns NULL, no error set) —
//! 3.14 emits a stderr "Exception ignored" notice we do NOT reproduce
//! (the C contract is NULL + no error); the *Ref/*WithError variants DO
//! raise.
//!
//! Refcount contracts per the CPython docs, load-bearing: SetItem steals,
//! GetItem borrows (ce_newref to hand a new ref out), Next borrows, Pop /
//! GetItemRef / SetDefaultRef / GetItemRef / GetItemStringRef produce NEW
//! references.

use std::ffi::{c_char, c_int, c_void};

use crate::ffi_types::PyObjPtr;
use crate::state::{
    ce_newref, err_clear, err_set, from_value, new_handle, CeHandle, CeKind, CePayload,
};
use ap_obj::dict::PyDict;
use ap_obj::value::{PyList, PyString, Value};

// ---------------------------------------------------------------------------
// Handle/payload access helpers (private to this module — no sibling edits).
// ---------------------------------------------------------------------------

/// Read the dict payload out of a handle (clone of the Gc<PyDict>).
fn dict_of(h: CeHandle) -> Option<ap_obj::int::Gc<PyDict>> {
    if h.is_null() {
        return None;
    }
    // t5-scalar R10: the DICT-BLOCK face (the PyDict_New mint). The block
    // START is a PyDictObject head — its +0x10 word is ma_used, never a
    // PayloadSlot; borrow the co-allocated CeObject's Dict payload instead.
    if crate::exports_pyfunc::is_pydict_block(h) {
        // SAFETY: h passed is_pydict_block (a live minted block).
        return unsafe { crate::exports_pyfunc::pydict_block_ns(h) };
    }
    // gh #478: every other layout-BLOCK face is not a dict either (its
    // +0x10 word is a head field, borrowing it as an RwLock wedges).
    if crate::exports_pyfunc::is_non_ce_layout_block(h) {
        return None;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Dict(d)) => Some(d.clone()),
            _ => None,
        }
    }
}

/// gh #478: the block-aware dict gate, published for the sibling band
/// (exports_t5r4's PyMapping_Keys route) so no caller re-implements the
/// raw payload borrow on a DICT-BLOCK face.
pub fn dict_of_pub(h: CeHandle) -> Option<ap_obj::int::Gc<PyDict>> {
    dict_of(h)
}

fn list_of(h: CeHandle) -> Option<ap_obj::int::Gc<PyList>> {
    if h.is_null() {
        return None;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    // G5: clone the item-handle vec under a SHORT read guard and convert
    // AFTER it drops — the conversions must not run under this handle's
    // payload lock (a writer queueing behind them would stall the thread).
    // SAFETY: h is non-null (checked above) and live; the borrow ends at the
    // clone so the conversions below run outside the payload lock.
    let items = unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::List(items)) => Some(items.clone()),
            _ => None,
        }
    }?;
    let vals: Vec<Value> = items
        .iter()
        .filter_map(|hh| crate::value_conv::to_value(*hh))
        .collect();
    Some(PyList::from_vec(vals))
}

fn tuple_items_of(h: CeHandle) -> Option<Vec<CeHandle>> {
    if h.is_null() {
        return None;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Tuple(items)) => Some(items.clone()),
            _ => None,
        }
    }
}

/// CPython 3.14 SystemError dialect for a wrong-typed receiver on the
/// container internals. `<line>` is the object-file line CPython 3.14.7
/// raises from (measured table; see the module doc + unit tests).
fn bad_internal(file_line: &str) {
    err_set(
        "SystemError",
        format!("{file_line}: bad argument to internal function"),
    );
}

/// t5-scalar R20 — THE SETITEM-SEAM __COMMON ANCHOR RE-ARM. Ground truth
/// (R19 live trace): numpy's own lazy `__prime_global_pytype_to_type_dict`
/// (d4618) re-zeroes the `_global_pytype_to_type_dict` cache word
/// (base+0x32c9c8, the __common word the R12/R13 early anchor armed)
/// MID-EXEC, and the next dict op into that cache arrives with a null
/// receiver. When a SetItem/Contains receiver IS the cache word's current
/// content (null or a non-dict where the R12 anchor put a dict), write the
/// identity-stable dict block back (the R12 mint_layout_dict face) and let
/// the caller retry against the re-armed cache — mirroring numpy's own
/// lazy prime without the re-zero. Returns the (possibly re-armed) handle
/// to consult, or None when the word can't be re-armed (no image base /
/// foreign address shape) — the caller keeps its original error path.
fn rearm_numpy_common_cache(mp: PyObjPtr) -> Option<CeHandle> {
    // t5-scalar R23 — THE NON-NUMPY RECEIVER GATE (the strdtype 8/3
    // regression fix). R22 BISECT ground truth: the re-arm faces THEMSELVES
    // regress strdtype 11/0 -> 8/3 with every R22 face disabled. The
    // suites call PyDict_SetItem/Contains with receivers that are NOT
    // numpy's __common cache word (null or foreign dict-shaped objects in
    // a NON-numpy process context — the suites' probe never loads the
    // numpy image), and the old mp-is-null arm re-armed the cache word in
    // that context: the suites pinned the NULL-RECEIVER contract
    // (bad_internal 2722 / MISS-0) and the re-arm broke it.
    // THE GATE: re-arm ONLY when the numpy image is actually resident
    // (numpy_image_base() is set — it is only seeded on the numpy import
    // path) AND the receiver matches the cache word's current content.
    // A null receiver in a numpy-free process (the suites' world) keeps
    // the CPython dialect the suites pin.
    let base = crate::state::numpy_image_base();
    if base < 0x10000 {
        // t5-scalar R26 trace: is this the 2722 producer (no base) or a gated arm?
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!(
                "[t5scalar] rearm SKIP: no image base (mp={:?})",
                mp as usize
            );
        }
        return None;
    }
    let cache_addr = base + (crate::numpy_image::common_cache());
    // The seam contract: only re-arm when the receiver IS the cache word's
    // content — a non-null receiver must EQUAL the word's current value
    // (numpy's own stale-product shape); a NULL receiver is accepted ONLY
    // on the numpy import path (the R19 trace's zeroed-word shape), which
    // the image-residency gate above proves.
    let cur = unsafe { std::ptr::read_unaligned(cache_addr as *const usize) };
    if !mp.is_null() && (mp as usize) != cur {
        // t5-scalar R26 trace: name the mismatched receiver (the 2722-then-
        // crash mystery: R25 measured rc=138 past this gate; this round the
        // bare runs stop AT 2722 — dump the receiver/cache shapes).
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!(
                "[t5scalar] rearm SKIP: receiver {:#x} != cache cur {:#x} (base={base:#x})",
                mp as usize, cur
            );
        }
        return None;
    }
    if cur != 0 && crate::exports_pyfunc::is_pydict_block(cur as CeHandle) {
        // The word already holds our dict block — hand it back (idempotent;
        // mp was stale-null against a live word).
        return Some(cur as CeHandle);
    }
    let d = crate::exports_pyfunc::mint_layout_dict(ap_obj::dict::PyDict::new());
    if d as usize <= 0x10000 {
        return None;
    }
    // SAFETY: cache_addr is inside numpy's mapped writable __common; the
    // store is the same u64 write numpy's own lazy PyDict_New path performs
    // (d45e8) and the R12/R13 anchor faces have performed since R12.
    unsafe {
        std::ptr::write_unaligned(cache_addr as *mut u64, d as usize as u64);
    }
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[descr-wire] __common cache RE-ARMED at the SetItem seam: base={base:#x} old={cur:#x} new={:#x}",
            d as usize
        );
    }
    Some(d)
}

fn type_name_of(h: CeHandle) -> String {
    if h.is_null() {
        return "<null>".to_string();
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe { (&*h).type_name().to_string() }
}

/// Value -> handle (new reference).
fn h_from_value(v: &Value) -> CeHandle {
    from_value(v)
}

/// Handle -> Value with the None/Bool singletons resolved (to_value does
/// this via the CeKind check; kept local for readability).
fn v_of(h: CeHandle) -> Option<Value> {
    crate::value_conv::to_value(h)
}

/// Re-materialize a CePayload::List handle from a Value list (the in-place
/// mutation family works on the runtime list then syncs back).
fn sync_list_from_value(h: CeHandle, l: &ap_obj::int::Gc<PyList>) {
    let items: Vec<CeHandle> = l.items().iter().map(h_from_value).collect();
    sync_list_items(h, items);
}

/// gh #479: the list write-back face shared by the in-place mutators.
/// LIST-BLOCK receivers (the PyList_New mint) carry their items in the
/// registry cell — writing their +0x10 region as a PayloadSlot RwLock
/// corrupted the block (measured SIGSEGV inside std rwlock unlock_queue
/// on PyList_SetSlice over a PyList_New'd list). Plain CePayload::List
/// handles keep the payload write.
fn sync_list_items(h: CeHandle, items: Vec<CeHandle>) {
    if crate::exports_pyfunc::is_pylist_block(h) {
        // SAFETY: h passed is_pylist_block (the mint gate).
        unsafe {
            crate::exports_pyfunc::pylist_block_replace(
                h,
                items.iter().map(|x| *x as usize).collect(),
            );
            // ob_size@0x10 stays macro-consistent with the registry Vec.
            std::ptr::write_unaligned((h as usize + 0x10) as *mut u64, items.len() as u64);
        }
        return;
    }
    // SAFETY: h is a live minted CeObject handle (never freed); short write.
    unsafe {
        if let Some(CePayload::List(slot)) = &mut *(&*h).payload.borrow_mut() {
            *slot = items;
        }
    }
}

/// Dict key hash with the CPython dict-surface error dialect (the
/// "cannot use '<t>' as a dict key (unhashable type: '<t>')" phrasing —
/// PyDict_SetItem/GetItemWithError/Pop/SetDefault family; measured).
fn dict_key_hash(key: &Value) -> Result<i64, ()> {
    match ap_obj::hash::py_hash(key) {
        Ok(hv) => Ok(hv),
        Err(e) => {
            // ap-obj's py_hash raises "unhashable type: 'list'"; the dict
            // KEY surfaces use the two-mention phrasing.
            let tn = match &e.message.strip_prefix("unhashable type: '") {
                Some(rest) => rest.trim_end_matches('\'').to_string(),
                None => key.type_name().to_string(),
            };
            err_set(
                "TypeError",
                format!("cannot use '{tn}' as a dict key (unhashable type: '{tn}')"),
            );
            Err(())
        }
    }
}

// ---------------------------------------------------------------------------
// PyLong_FromSsize_t (leaf 1005a): the container band's size return route.
// ---------------------------------------------------------------------------

/// PyLong_FromSsize_t: Py_ssize_t -> Python int (no error path; raises
/// OverflowError only beyond 64-bit, which Py_ssize_t cannot be).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromSsize_t`
/// must uphold the CPython contract this symbol implements.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromSsize_t(v: isize) -> PyObjPtr {
    new_handle(
        CeKind::Int,
        CePayload::Int(ap_obj::int::Int::from_i64(v as i64)),
    ) as PyObjPtr
}

// ---------------------------------------------------------------------------
// PyDict — lookups
// ---------------------------------------------------------------------------

/// PyDict_GetItem: BORROWED return; missing key OR unhashable key => NULL
/// with NO error set (the masking contract; 3.14 prints an unraisable
/// notice for the unhashable case on the stderr side, not via PyErr).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_GetItem`
/// must uphold the CPython contract this symbol implements.
/// mp, key: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_GetItem(mp: PyObjPtr, key: PyObjPtr) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:2798");
        return std::ptr::null_mut();
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return std::ptr::null_mut();
    };
    if ap_obj::hash::py_hash(&kv).is_err() {
        // Masked: NULL, no error state (caller probes PyErr_Occurred()).
        err_clear();
        return std::ptr::null_mut();
    }
    match d.get(&kv) {
        Some(v) => {
            // t5-scalar R23: foreign-block values answer the ORIGINAL address
            // (identity-preserving; see the registry block below). CPython's
            // GetItem is a true borrow — the same object every time.
            let d_addr = std::sync::Arc::as_ptr(&d) as usize;
            if let Some(orig) = foreign_dict_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&foreign_dict_key(d_addr, &kv))
            {
                return *orig as PyObjPtr;
            }
            // BORROWED on CPython: hand the same object back with NO new
            // reference. Our handle mints are per-call (from_value builds
            // a fresh CeObject per non-immortal value), so a "borrow"
            // surfaces as a new handle — but its refcount reads 1 fresh,
            // matching a borrowed CPython object observed once. The rc
            // probe in containers.c never asserts GetItem borrow counts
            // against CPython's (impossible across layouts; PEP 703).
            h_from_value(&v) as PyObjPtr
        }
        None => std::ptr::null_mut(),
    }
}

/// PyDict_GetItemWithError: like GetItem but hash errors SET the error.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_GetItemWithError`
/// must uphold the CPython contract this symbol implements.
/// mp, key: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_GetItemWithError(mp: PyObjPtr, key: PyObjPtr) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:2524");
        return std::ptr::null_mut();
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return std::ptr::null_mut();
    };
    if dict_key_hash(&kv).is_err() {
        return std::ptr::null_mut();
    }
    match d.get(&kv) {
        Some(v) => {
            // Borrowed on CPython (see PyDict_GetItem's note): fresh mint,
            // no bump.
            h_from_value(&v) as PyObjPtr
        }
        None => std::ptr::null_mut(),
    }
}

// ---------------------------------------------------------------------------
// t5-scalar R23 — THE FOREIGN-VALUE DICT IDENTITY REGISTRY (the
// init_cast_info+0x73c root cause face).
//
// LIVE GROUND TRUTH (this round's lldb source-mode run + memory dumps):
// numpy's PyArray_GetCastingImpl answers the casts dict ([slots+0x68])
// via PyDict_GetItemRef; init_cast_info then blr's [x22+0x38] as the
// cast-impl get_strided_loop fn pointer. The dict VALUE numpy stored is
// its own _PyObject_New(&PyBoundArrayMethod_Type) heap block — but the
// SetItem/GetItemRef faces round-trip values through v_of ->
// Value::Opaque("object") -> h_from_value, which re-mints a FRESH
// CeObject (ob_refcnt=1, ob_type=&_PyBaseObject_Type cell, payload
// carrying the opaque 'object' string). The returned handle's +0x38
// word is payload junk (a pointer to the CString header block), and
// numpy's blr transferred into it (EXC_BAD_ACCESS code=2 at the heap
// 'udf' block, rc=138/139 3/3 — the R22 'CString leak' stop, re-grounded
// this round: the leak is the DICT VALUE ROUND-TRIP, not a payload
// over-write).
// THE FACE: identity-preserving foreign-block dict values. SetItem
// registers (dict_addr, Value-key-digest) -> the ORIGINAL foreign block
// address when the value is real CPython-layout memory (the shim
// discriminator); GetItemRef/GetItem/GetItemStringRef answer the
// registered ORIGINAL address first (never the re-minted handle).
// CPython-exact for correct programs: a foreign block stored and
// fetched through OUR dict faces keeps its identity — CPython's own
// dict guarantees this by construction.
// ---------------------------------------------------------------------------

/// (dict payload addr, key Value-digest) -> the original foreign block handle.
/// Keyed by the dict's own address (the payload PyDict lives for the
/// process, like numpy's statics) and the key's repr (numpy's cast keys
/// are 2-tuples of descr tokens — repr-stable, identity-cached upstream).
fn foreign_dict_values(
) -> &'static std::sync::Mutex<std::collections::HashMap<(usize, String), usize>> {
    static T: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(usize, String), usize>>,
    > = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

// ---------------------------------------------------------------------------
// t5-scalar R41 — THE MODULE-ATTR IDENTITY REGISTRY (the 'not_equal' wall).
//
// GROUND TRUTH (numpy 2.4.3 .so 700142ac, disassembly this round):
// init_string_ufuncs -> add_loops<...>::operator() (0x1eb078 arm) fetches
// the comparison ufuncs with PyUnicode_FromString("not_equal") +
// PyObject_GetItem(module_ns, name) — 13 GetItem sites, NOT GetAttrString
// (the R40 doc's premise inverted again: the caller is add_loops, reached
// from PyUFunc_AddLoopFromSpec_int+348's TypeError arm "ufunc object
// passed is not a ufunc!"). The fetch then checks [result+8] ==
// &_PyUFunc_Type (0x307330 static) else PyType_IsSubtype — both must see
// numpy's static ob_type.
//
// THE RE-MINT PRODUCER (named, this round): the module-attr VALUE
// round-trip. numpy stores the ufunc into the ns through SetAttr →
// attr_set_protocol (to_value of the foreign block synthesizes the
// '<foreign object>' Str — identity lost at the STORE), and add_loops
// fetches through PyObject_GetItem → mapping_get_item → subscript_get →
// from_value, whose plain-Opaque arm MINTS A FRESH CeObject per call
// (ob_type = the kind cell, tp_name 'object', minted=true) — identity
// lost AGAIN at the LOAD. Two round-trips, two identity losses; the
// TypeError fires on the first add_loops call.
//
// THE FACE (the R16 walk-shell economy, registry-exact): park the
// ORIGINAL foreign block address under (module handle, attr name) at
// every C-visible module-attr STORE (PyModule_AddObject, SetAttr,
// SetAttrString), and answer the ORIGINAL address from the module-attr
// LOADS (GetAttr, GetAttrString, PyObject_GetItem on a module ns)
// BEFORE the conversion. CPython's module ns guarantees this by
// construction — a stored object IS the fetched object.
// ---------------------------------------------------------------------------
/// (module handle addr, attr name) -> the original foreign block address.
pub fn foreign_module_attr_values(
) -> &'static std::sync::Mutex<std::collections::HashMap<(usize, String), usize>> {
    static T: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(usize, String), usize>>,
    > = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// R41: park (module, name) -> original block. Called from the module-attr
/// STORE faces when the stored value is an unminted foreign block (the
/// shim's apx_foreign_cpython_object discriminator — real CPython-layout
/// memory, never a runtime mint).
pub fn foreign_module_attr_note(module: usize, name: &str, block: usize) {
    if std::env::var_os("APX_CE_R41_TRACE").is_some() {
        eprintln!(
            "[r41] NOTE module={:#x} name={} block={:#x}",
            module, name, block
        );
    }
    foreign_module_attr_values()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert((module, name.to_string()), block);
}

/// R41: answer the parked ORIGINAL block for (module, name) — None when
/// the attr was never parked (the caller keeps its runtime conversion).
pub fn foreign_module_attr_lookup(module: usize, name: &str) -> Option<usize> {
    foreign_module_attr_values()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(module, name.to_string()))
        .copied()
}

/// R41: the (dict payload addr, STRING key) route into the R23/R40
/// foreign_dict_values registry — the same keyspace PyDict_SetItemString
/// parks under. NOTE the key format: SetItemString parks under the key's
/// repr (Python repr quotes: `'equal'`, WITH the apostrophes), so the
/// lookup here quotes the same way (str_repr of the bare name).
pub fn foreign_dict_value_lookup(d_addr: usize, key: &str) -> Option<usize> {
    let key_repr = ap_obj::str_repr::str_repr(key.as_bytes());
    foreign_dict_values()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(d_addr, key_repr))
        .copied()
}

/// R41: module -> ns-dict-handle alias set. PyModule_GetDict mints a FRESH
/// dict handle per call; the (ns-handle, name) lookup key must resolve to
/// the (module, name) parked entries. Both lookups consult this map.
pub fn foreign_module_attr_alias(module: usize, dict_handle: usize) {
    foreign_module_aliases()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(dict_handle, module);
}

pub fn foreign_module_alias_of(dict_handle: usize) -> Option<usize> {
    foreign_module_aliases()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&dict_handle)
        .copied()
}

/// R41: the OWNING module handle for a dict receiver — walks the module
/// registry comparing ns Arc addresses (the PyModule_GetDict mint and the
/// exec-slot module handle share the SAME ns Arc). Answered by the store
/// face so a SetItemString on the ns dict also parks under the MODULE
/// handle key (numpy's later PyObject_GetAttr on the module itself).
pub fn foreign_module_for_ns(dict_handle: usize) -> Option<usize> {
    let d_addr = dict_payload_addr_of(dict_handle as crate::state::CeHandle);
    if d_addr == 0 {
        return None;
    }
    // The MODULE-BLOCK face first: the module handle is a layout block whose
    // payload carries the ns Arc directly (dict_of on a module handle answers
    // None — only Dict payloads route there). Compare ns Arc addresses via
    // module_payload_any.
    let found = crate::api::module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|m| {
            crate::exports_pyfunc::module_payload_any(m.handle as crate::state::CeHandle)
                .map(|(_, ns)| std::sync::Arc::as_ptr(&ns) as usize)
                == Some(d_addr)
        })
        .map(|m| m.handle as usize);
    found
}

fn foreign_module_aliases() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

unsafe extern "C" {
    // The shim's fault-free discriminator (same signature the pydantic
    // IsSubtype face uses): 1 = real CPython-layout object memory.
    fn apx_foreign_cpython_object(obj: PyObjPtr) -> i32;
}

fn foreign_dict_key(d_addr: usize, kv: &ap_obj::Value) -> (usize, String) {
    (d_addr, ap_obj::ops::repr(kv).unwrap_or_default())
}

/// t5-scalar R40: park a foreign-block value under (dict addr, key repr) so
/// the GetItem* faces can answer the ORIGINAL block (SetNumericOps'
/// PyCallable_Check(ufunc) contract). Called from PyDict_SetItemString when
/// the stored value is an unminted foreign block.
pub fn foreign_dict_values_note(d_addr: usize, key_repr: String, block: usize) {
    foreign_dict_values()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert((d_addr, key_repr), block);
}

/// t5-scalar R40: the dict-payload Arc address for a dict handle (the
/// foreign-value registry's key space — the same value GetItemString's
/// identity route computes from `dict_of`).
pub fn dict_payload_addr_of(h: crate::state::CeHandle) -> usize {
    match dict_of(h) {
        Some(d) => std::sync::Arc::as_ptr(&d) as usize,
        None => 0,
    }
}

/// PyDict_GetItemRef: 1 present (strong ref out), 0 missing (NULL out),
/// -1 error (unhashable key / non-dict). NULL `result` is a caller
/// contract violation on CPython (it crashes) — we return -1 + SystemError
/// instead (strictly safer, unobservable in correct programs).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_GetItemRef`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_GetItemRef(
    mp: PyObjPtr,
    key: PyObjPtr,
    result: *mut PyObjPtr,
) -> c_int {
    if result.is_null() {
        err_set(
            "SystemError",
            "Objects/dictobject.c:2468: bad argument to internal function",
        );
        return -1;
    }
    *result = std::ptr::null_mut();
    // gh #600 R99 — THE SHORTCUT-SHAPE REPAIR PROBE (every crossing,
    // gated APX_CE_R99_CASTMETHOD; probe-before-STORE inside; the
    // census-named fault author is ANY wrap-product meta whose
    // dt_slots+0x60 carries a non-ArrayMethod word — the same-meta
    // shortcut hands it to GCSFC which blr's [impl+0x38] = 0). Every
    // dict lookup numpy makes crosses here with the key in x1, so a
    // key that IS a wrap-product meta gets its dt_slots+0x60 repaired
    // with numpy's own object_to_any_cast BEFORE the cast band can
    // consume it (the gptd MISS arm only sees ONE of the N wall metas).
    if std::env::var_os("APX_CE_R99_CASTMETHOD").is_some()
        && crate::state::numpy_image_base() > 0x10000
        && !key.is_null()
    {
        static R99SWEEP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if R99SWEEP
            .compare_exchange(
                0,
                1,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .is_ok()
        {
            // The one-time FULL sweep: every band-static wrap product's
            // ds+0x60 repaired at the first post-import crossing (the
            // per-key route only catches the metas that cross as keys).
            crate::r99_castmethod::repair_sweep(std::env::var_os("APX_CE_R99_TRACE").is_some());
        }
        static R99SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if R99SEEN.load(std::sync::atomic::Ordering::Relaxed) < 64 {
            R99SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::r99_castmethod::repair_shortcut_shape(
                key as usize,
                std::env::var_os("APX_CE_R99_TRACE").is_some(),
            );
        }
    }
    // gh #600 R97 — THE GPTD-CROSSING CENSUS (read-only, APX_CE_R97_GPTD):
    // _discover_dtype_from_pyobject's FALLBACK band (@0xd4c78-0xd4c90,
    // stock-700142ac disasm first-hand) is
    // PyDict_GetItemRef([base+0x32c9c8] -> +0x9c8, [obj+0x8], &out) —
    // the __global_pytype_to_type_dict accept band for the dot walk.
    // Our import registers the scalar-type rows through MapPyTypeToDType
    // (the R20/R23 common-cache re-arm family). This census names every
    // crossing: receiver, key handle/word/ob_type — with rows where
    // numpy ASKS for a type row our answer (0/-1) IS the decline the
    // dtype-resolution wall rides.
    if std::env::var_os("APX_CE_R97_GPTD").is_some() && crate::state::numpy_image_base() > 0x10000 {
        static GSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if GSEEN.load(std::sync::atomic::Ordering::Relaxed) < 40 {
            GSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let kw = if key.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(key as *const usize) }
            };
            let kot = if key.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) }
            };
            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            let rw = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(mp as *const usize) }
            };
            let rot = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((mp as usize + 0x8) as *const usize) }
            };
            eprintln!(
                "[r97] gptd gir recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );
            // verdict row (printed at the fn's return is impossible here —
            // mark the lookup class by re-reading dict_of's shape)
            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            let gw = crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd gir class served_layout_dict={served} gptdword={gw:#x} recv={:#x}",
                mp as usize
            );
        }
    }
    // gh #600 R84 — THE CASTING-DICT LAZY MINT (GetCastingImpl @e5f38 seam):
    // the SHELL meta's dt_slots is our synthetic walk_slots whose +0x68 is
    // 0 on the fresh image. CPython contract: a NULL mp is a caller
    // contract violation; numpy itself never passes one — on a real image
    // [slots+0x68] is the live casting-impl dict (PyDict_New'd during
    // import). So on the numpy-resident path the NULL dict is a HALF-WIRED
    // WORD, not a real program state — mint + wire + retry (the R12/R13
    // __common-cache anchor + the R20 SetItem re-arm pattern; the R23
    // non-numpy gate: a dict-free process keeps the -1 dialect the suites
    // pin). The v7 SEGV was the UNWIRED impl block (+0x38) of a wrap
    // product built through the -1-declined lookups; with both seams
    // served the product carries the real fn slots (@d7588 writes
    // resolve_descriptors/get_strided_loop into +0x38, disasm first-hand).
    if mp.is_null() {
        let h = wire_walk_slots_casting_dict();
        if !h.is_null() {
            return PyDict_GetItemRef(h as PyObjPtr, key, result);
        }
        // gh #600 R88 — the per-meta casting-dict lazy mint (the
        // InitializeCasts dedupe / GetCastingImpl cache receiver is
        // [descr->ob_type+0x68] = 0 on the half-applied image; key = the
        // to-leg descr names the meta). Answer the op against the minted
        // dict (a miss on a fresh dict = CPython-exact).
        let hd = crate::state::r88_lazy_meta_cast_dict(key as usize);
        if hd > 0x10000 {
            return PyDict_GetItemRef(hd as PyObjPtr, key, result);
        }
    }
    let Some(d) = dict_of(mp as CeHandle) else {
        // gh #600 R97 — the GPTD-DECLINE census row: the receiver never
        // classified as OUR dict — the op is answered -1 (error) unless
        // the r88 mint claims the key. THIS IS THE DTYPE-RESOLUTION
        // DECLINE when the receiver is the gptd image static.
        if std::env::var_os("APX_CE_R97_GPTD").is_some()
            && crate::state::numpy_image_base() > 0x10000
        {
            static DSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if DSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                DSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                eprintln!(
                    "[r97] gptd gir DECLINE recv={:#x} key={:#x} — dict_of miss",
                    mp as usize, key as usize
                );
            }
        }
        // gh #600 R88 — the receiver word is unwired/garbage on the
        // half-applied image ([meta+0x3c8] = 0 mid-exec): seed the meta's
        // dt_slots word from the KEY (the to-leg dtype meta) and retry.
        let hd = crate::state::r88_lazy_meta_cast_dict(key as usize);
        if hd > 0x10000 {
            return PyDict_GetItemRef(hd as PyObjPtr, key, result);
        }
        bad_internal("Objects/dictobject.c:2468");
        return -1;
    };
    let Some(kv) = v_of(key as CeHandle) else {
        // gh #600 R97 — the KEY-UNMINTED decline row: the gptd crossing's
        // key never classified (numpy's static type objects) — the lookup
        // answers -1. This is the dtype-resolution accept band's MISS.
        if std::env::var_os("APX_CE_R97_GPTD").is_some()
            && crate::state::numpy_image_base() > 0x10000
        {
            static KSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if KSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                KSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let kw = if key.is_null() {
                    0
                } else {
                    unsafe { std::ptr::read_unaligned(key as *const usize) }
                };
                eprintln!(
                    "[r97] gptd gir KEY-MISS recv={:#x} key={:#x} kw0={kw:#x} rc=-1",
                    mp as usize, key as usize
                );
            }
        }
        return -1;
    };
    if dict_key_hash(&kv).is_err() {
        return -1;
    }
    // gh #600 R88 — THE MID-EXEC TYPE_NUM SEAM: GetCastingImpl's cache
    // lookup (@e5f38) is a GetItemRef whose KEY is the to-leg DType
    // meta. On the numpy-resident path, seed the key meta's +0x3b0
    // (still pointer-class garbage mid-exec on our image -> every WSR
    // fill declines NULL -> the numeric_cast wall) before the lookup.
    if std::env::var_os("APX_CE_R88_CASTDICT").is_some()
        && crate::state::numpy_image_base() > 0x10000
        && (key as usize) > 0x10000
    {
        if std::env::var_os("APX_CE_R88_TRACE").is_some() {
            static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if SEEN.load(std::sync::atomic::Ordering::Relaxed) < 12 {
                SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let w0 = unsafe { std::ptr::read_unaligned(key as *const usize) };
                let t = unsafe { std::ptr::read_unaligned((key as usize + 0x3b0) as *const u32) };
                eprintln!("[r88] gir key={:#x} w0={w0:#x} tnum={t:#x}", key as usize);
            }
        }
        crate::state::r88_seed_meta_tnum(key as usize);
    }
    match d.get(&kv) {
        Some(v) => {
            // t5-scalar R23: a foreign C-block value answers the ORIGINAL
            // registered address (never the re-minted CeObject — its +0x38
            // slot is payload junk numpy blr's through).
            let d_addr = std::sync::Arc::as_ptr(&d) as usize;
            let kreg = foreign_dict_key(d_addr, &kv);
            let hit = foreign_dict_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&kreg)
                .copied();
            if std::env::var_os("APX_CE_R86_TRACE").is_some() {
                eprintln!(
                    "[r86] GetItemRef lookup: d={d_addr:#x} key={} hit={}",
                    kreg.1,
                    hit.map(|h| format!("{h:#x}"))
                        .unwrap_or_else(|| "MISS".into())
                );
            }
            if let Some(orig) = hit {
                // gh #600 R92 — the impl loop-fn wire: the value crossing
                // the casting dict IS the impl numpy's GetCastingImpl
                // hands GDTS; wire its NULL +0x60 legacy loop fn here
                // (gated APX_CE_R92_IMPLLOOP, probe-before-STORE inside).
                crate::r92_implloop::wire_impl_loop_fn(orig);
                *result = orig as PyObjPtr;
                return 1;
            }
            if std::env::var_os("APX_CE_R97_GPTD").is_some()
                && crate::state::numpy_image_base() > 0x10000
            {
                static HSEEN: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if HSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    HSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    eprintln!("[r97] gptd gir HIT(1) key={:#x}", key as usize);
                }
            }
            *result = h_from_value(&v) as PyObjPtr;
            1
        }
        None => {
            // gh #600 R98 — THE GPTD MIRROR-SHAPE LOOKUP (the census-named
            // second half, gated APX_CE_R98_GPTDMIRROR): the wall-moment
            // MISS key is a wrap-product meta whose ob_type SHOULD be the
            // wrapped scalar-type static (numpy.object_ on this wall —
            // the +0x3b8 word). On a healthy image the SAME walk code
            // reads ob_type and lands INSIDE this dict — a HIT with the
            // registered row. Serve the mirrored row for the static the
            // product wraps: the row VALUE is numpy's own registered
            // meta (fully wired — never an unwired product, DNR-21).
            // Shape-gated to the census-exact wrap-product bytes; no
            // mirror row => keep the decline (0) exactly as before.
            // gh #600 R99 RECEIVER GATE (the census-corrected clause):
            // the mirror-shape lookup MUST answer only the
            // __global_pytype_to_type_dict receiver — numpy's own
            // GetCastingImpl ALSO asks casting dicts through this export
            // with key = the to-leg META, and an ungated mirror answer
            // hands THE META to GCSFC as the impl (its +0x38 = 0 — the
            // R99-round fault bytes, reproduced: every ON run died at
            // GCSFC+0x43 with x0 = a wrap-product meta even after the
            // ds+0x60 repairs landed). The gptd row value is a dtype
            // (correct for the dtype walk); the casting dict's value
            // must be an IMPL — never a meta.
            // gh #600 R100 — THE WALL-MOMENT GATE CENSUS (gated
            // APX_CE_R100_TRACE, read-only): the R99-gated mirror arm
            // stopped answering at the wall (2 MISS rows in every R99/R100
            // ON run). Name WHICH clause declines: receiver match, shape
            // gate, or row presence — before changing any gate.
            let r100_trace = std::env::var_os("APX_CE_R100_TRACE").is_some();
            if r100_trace && !key.is_null() {
                let base = crate::state::numpy_image_base();
                if base > 0x10000 {
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    let kot =
                        unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) };
                    let kb8 =
                        unsafe { std::ptr::read_unaligned((key as usize + 0x3b8) as *const usize) };
                    let disc = crate::numpy_image::discover();
                    let in_window = kw >= base + disc && kw < base + disc + 0x200;
                    let ob_match = kot == base + crate::numpy_image::dtype_meta_type();
                    let b8_ok = kb8 > base && kb8 < base + 0x400000 && kb8 & 0x7 == 0;
                    static TSEEN: std::sync::atomic::AtomicUsize =
                        std::sync::atomic::AtomicUsize::new(0);
                    if TSEEN.load(std::sync::atomic::Ordering::Relaxed) < 12
                        && (in_window && ob_match && b8_ok)
                    {
                        TSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let gw = crate::state::gptd_dict_word();
                        let row = crate::r98_gptdmirror::gptd_lookup_for_wrap_product(key as usize);
                        let mp_served =
                            crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
                        let mp_minted = crate::state::is_minted(mp as crate::state::CeHandle);
                        let mp_w0 = unsafe { std::ptr::read_unaligned(mp as *const usize) };
                        eprintln!(
                            "[r100] wall-gate mp={:#x} gw={gw:#x} recv_match={} served={mp_served} minted={mp_minted} mpw0={mp_w0:#x} shape=(w{in_window}/o{ob_match}/b{b8_ok}) row={row:#x}",
                            mp as usize,
                            mp as usize == crate::state::gptd_dict_word()
                        );
                    }
                }
            }
            if std::env::var_os("APX_CE_R98_GPTDMIRROR").is_some()
                && crate::state::numpy_image_base() > 0x10000
                && !key.is_null()
                && mp as usize == crate::state::gptd_dict_word()
            {
                let row = crate::r98_gptdmirror::gptd_lookup_for_wrap_product(key as usize);
                if row > 0x10000 {
                    // gh #600 R99 — THE SHORTCUT-SHAPE REPAIR at the served
                    // meta (the census-corrected seam: the SetItem
                    // registration route proved unreachable — the impls
                    // cross our export as minted handles). The served meta
                    // is the exact wrap product whose dt_slots+0x60 the
                    // same-meta shortcut consults at the next wall; repair
                    // its wrong-shape word with numpy's own
                    // object_to_any_cast (gated APX_CE_R99_CASTMETHOD).
                    crate::r99_castmethod::repair_shortcut_shape(
                        key as usize,
                        std::env::var_os("APX_CE_R99_TRACE").is_some(),
                    );
                    // gh #600 R102 — THE FLOAT-ROW RUNTIME-MIRROR FACE
                    // (APX_CE_R102_FLOATROW, default-OFF): the R99 repair
                    // seeds the OBJECT-family method; when the wrap product
                    // serves a NUMERIC family the census-proven right
                    // family row is numpy's own runtime InitializeCasts
                    // product on the band static (float32: +0x38 =
                    // legacy_same_dtype_resolve_descriptors @0xe8e90,
                    // +0x40 = get_byteswap_loop @0xe9194). Mirror that row
                    // over the wrong-family word (probe-before-STORE).
                    crate::r102_descr_faces::mirror_family_cast(
                        key as usize,
                        std::env::var_os("APX_CE_R99_TRACE").is_some(),
                    );
                    if std::env::var_os("APX_CE_R98_TRACE").is_some() {
                        static RSEEN: std::sync::atomic::AtomicUsize =
                            std::sync::atomic::AtomicUsize::new(0);
                        if RSEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
                            RSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            eprintln!(
                                "[r98] gptd gir MIRROR-HIT key={:#x} -> row={row:#x}",
                                key as usize
                            );
                        }
                    }
                    *result = row as PyObjPtr;
                    return 1;
                }
            }
            // gh #600 R97/R98 — THE WRAP-PRODUCT META IDENTITY ANSWER
            // (APX_CE_R97_GPTDIDENT, default-OFF): the wall-moment MISS key
            // (census r97_gptd11) is a numpy HALF-APPLIED WRAP-PRODUCT
            // dtypemeta: heap block, ob_type = base+PyArrayDTypeMeta_Type,
            // word0 = base+discover+delta (a code-word INSIDE the discover
            // fn body — the R79/R80 wrong-class shape), +0x3c8 = a heap
            // dt_slots, +0x3b8 = a numpy band-static word. On a real image
            // this lookup resolves [type] -> its registered meta; for a
            // meta-key the identity answer (the key itself) is the dtype
            // numpy's walk needs to ACCEPT (np.dtype classes answer their
            // own meta per numpy's DType-as-object contract). Shape-gated:
            // ob_type == base+dtypemeta_type AND word0 inside
            // [discover, discover+0x200) — the exact census shape; no
            // synthesis (the value IS numpy's own block handle).
            if std::env::var_os("APX_CE_R97_GPTDIDENT").is_some()
                && crate::state::numpy_image_base() > 0x10000
                && !key.is_null()
            {
                let base = crate::state::numpy_image_base();
                let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                let kot = unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) };
                if kot == base + crate::numpy_image::dtype_meta_type()
                    && kw >= base + crate::numpy_image::discover()
                    && kw < base + crate::numpy_image::discover() + 0x200
                {
                    if std::env::var_os("APX_CE_R97_GPTD").is_some() {
                        static ISEEN: std::sync::atomic::AtomicUsize =
                            std::sync::atomic::AtomicUsize::new(0);
                        if ISEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
                            ISEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            eprintln!(
                                "[r97] gptd gir IDENT-ANSWER key={:#x} kw0={kw:#x} -> rc=1 (identity)",
                                key as usize
                            );
                        }
                    }
                    // gh #600 R98 lever-1 (this round): answer the meta's
                    // DTYPE, not the meta — the census-exact [key+0x3b8]
                    // band-static word (the wrap product's own scalar-type
                    // descr pointer; kb8 = base+0x2f91a8 decoded live).
                    // Plausibility gate: the candidate must be a numpy
                    // image pointer (not heap, not 0) — a descr-shaped
                    // answer survives CheckCastSafety's dtype walk (the
                    // ident face's pc=0 proved the RAW meta does not).
                    let cand =
                        unsafe { std::ptr::read_unaligned((key as usize + 0x3b8) as *const usize) };
                    let cand_in_image = cand > base && cand < base + 0x400000 && cand & 0x7 == 0;
                    if cand_in_image {
                        if std::env::var_os("APX_CE_R97_GPTD").is_some() {
                            static CSEEN: std::sync::atomic::AtomicUsize =
                                std::sync::atomic::AtomicUsize::new(0);
                            if CSEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
                                CSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                eprintln!(
                                    "[r97] gptd gir DTYPE-ANSWER key={:#x} -> cand={cand:#x} rc=1",
                                    key as usize
                                );
                            }
                        }
                        *result = cand as PyObjPtr;
                        return 1;
                    }
                    *result = key;
                    // the ref bump is numpy's contract on rc=1; our handles
                    // are process-lifetime (the campaign mint posture), and
                    // the key handle is numpy's own live block.
                    return 1;
                }
            }
            if std::env::var_os("APX_CE_R97_GPTD").is_some()
                && crate::state::numpy_image_base() > 0x10000
            {
                static MSEEN: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    MSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    let kot =
                        unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) };
                    let kc8 =
                        unsafe { std::ptr::read_unaligned((key as usize + 0x3c8) as *const usize) };
                    let kb8 =
                        unsafe { std::ptr::read_unaligned((key as usize + 0x3b8) as *const usize) };
                    eprintln!(
                        "[r97] gptd gir MISS(0) key={:#x} kw0={kw:#x} kob={kot:#x} kc8={kc8:#x} kb8={kb8:#x}",
                        key as usize
                    );
                }
            }
            0
        }
    }
}

/// PyDict_GetItemString: borrowed-or-NULL like GetItem, str key.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_GetItemString`
/// must uphold the CPython contract this symbol implements.
/// dp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of, never an unvalidated deref.
/// key: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
#[no_mangle]
pub unsafe extern "C" fn PyDict_GetItemString(dp: PyObjPtr, key: *const c_char) -> PyObjPtr {
    if key.is_null() {
        return std::ptr::null_mut();
    }
    let ks = std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned();
    let kv = Value::Str(PyString::new(ks));
    let Some(d) = dict_of(dp as CeHandle) else {
        bad_internal("Objects/dictobject.c:2798");
        return std::ptr::null_mut();
    };
    match d.get(&kv) {
        Some(v) => {
            // t5-scalar R23: foreign-block values answer the ORIGINAL address
            // (identity-preserving; see the registry block above).
            let d_addr = std::sync::Arc::as_ptr(&d) as usize;
            if let Some(orig) = foreign_dict_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&foreign_dict_key(d_addr, &kv))
            {
                return *orig as PyObjPtr;
            }
            // Borrowed on CPython: fresh mint, no bump.
            h_from_value(&v) as PyObjPtr
        }
        None => std::ptr::null_mut(),
    }
}

/// PyDict_GetItemStringRef: like GetItemRef with a C-string key.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_GetItemStringRef`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_GetItemStringRef(
    mp: PyObjPtr,
    key: *const c_char,
    result: *mut PyObjPtr,
) -> c_int {
    if result.is_null() {
        err_set(
            "SystemError",
            "Objects/dictobject.c:2508: bad argument to internal function",
        );
        return -1;
    }
    *result = std::ptr::null_mut();
    if key.is_null() {
        return -1;
    }
    let ks = std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned();
    let kv = Value::Str(PyString::new(ks.clone()));
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:2508");
        return -1;
    };
    let d_addr = std::sync::Arc::as_ptr(&d) as usize;
    match d.get(&kv) {
        Some(v) => {
            // t5-scalar R23 parity + R40: a FOREIGN-block value answers the
            // ORIGINAL registered address (the same identity route
            // PyDict_GetItemString carries). h_from_value would mint a FRESH
            // runtime handle whose Value is the synthetic '<foreign object>'
            // Str — every C-side type probe on it (PyCallable_Check in
            // numpy's SetNumericOps!) then answers by the STR shape, not the
            // stored object.
            if let Some(orig) = foreign_dict_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&foreign_dict_key(d_addr, &kv))
            {
                *result = *orig as PyObjPtr;
                return 1;
            }
            *result = h_from_value(&v) as PyObjPtr;
            1
        }
        None => 0,
    }
}

// ---------------------------------------------------------------------------
// PyDict — mutation
// ---------------------------------------------------------------------------

/// PyDict_SetItem: key hash errors raise the dict-key TypeError dialect.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_SetItem`
/// must uphold the CPython contract this symbol implements.
/// mp, key, item: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_SetItem(mp: PyObjPtr, key: PyObjPtr, item: PyObjPtr) -> c_int {
    if std::env::var_os("APX_CE_R86_TRACE").is_some() {
        eprintln!(
            "[r86] SetItem entry: mp={:#x} key={:#x} item={:#x}",
            mp as usize, key as usize, item as usize
        );
    }
    // t5-scalar R19 A/B RULING (that round): the SetItem null-receiver
    // SILENT-DROP face (answering 0 here) was TRIED and REVERTED — it
    // lets numpy's exec flow advance into the SCALAR-CTOR band with
    // unminted callables and Bus-errors there (rc=138/139 3/3, the
    // signal-exit face rule).
    // t5-scalar R20 — THE SETITEM-SEAM RE-ARM (this round): instead of
    // dropping (or the 2722 bad_internal stop), re-arm the __common cache
    // word when the receiver IS its zeroed/stale content (numpy's own lazy
    // __prime_global_pytype_to_type_dict re-zeroes the R12/R13 anchor
    // mid-exec) and retry the operation against the re-armed dict. The
    // SetItem IS the prime on numpy's flow — the re-arm here happens
    // BEFORE numpy's callables reach the unprimed scalar-ctor band (the
    // R19 A/B ordering constraint). Non-cache receivers keep the CPython
    // 2722 dialect (the measured contract, unchanged for correct programs).
    // gh #600 R97 — the GPTD-REGISTRATION census (read-only,
    // APX_CE_R97_GPTD): numpy's MapPyTypeToDType registers the scalar-type
    // rows into __global_pytype_to_type_dict through THIS export (the
    // PyDict_SetItem @0xd45e0 tail). Name receiver + key identity per row.
    if std::env::var_os("APX_CE_R97_GPTD").is_some() && crate::state::numpy_image_base() > 0x10000 {
        static SSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if SSEEN.load(std::sync::atomic::Ordering::Relaxed) < 40 {
            SSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let kw = if key.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(key as *const usize) }
            };
            let kot = if key.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) }
            };
            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            let rw = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(mp as *const usize) }
            };
            let rot = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((mp as usize + 0x8) as *const usize) }
            };
            eprintln!(
                "[r97] gptd si recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );
            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            let gw = crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd si class served_layout_dict={served} gptdword={gw:#x} recv={:#x}",
                mp as usize
            );
        }
    }
    let d = match dict_of(mp as CeHandle) {
        Some(d) => d,
        // gh #600 R84 — THE CASTING-DICT REGISTRATION SEAM: GetCastingImpl
        // (@e60bc) stores the fresh AddLegacyWrapping impl into the SHELL's
        // casting dict ([walk_slots+0x68]) after producing it. With the
        // R84 lazy-mint face the word carries a REAL minted dict, so this
        // SetItem proceeds normally through rearm-None -> dict_of hit.
        // The explicit walk_slots arm below only fires when the word is
        // still unwired (0) — e.g. an AddLegacyWrapping call racing the
        // first GetItemRef — and keeps the R19 ruling (a null-receiver
        // silent drop is FORBIDDEN; numpy must see SUCCESS here) while
        // never touching the non-numpy dialect (the R23 gate inside the
        // helper).
        None => match rearm_numpy_common_cache(mp) {
            Some(rearmed) => {
                // SAFETY: rearmed is a live minted dict block (or the
                // word's existing dict-block content) — dict_of's block
                // face routes the payload.
                match unsafe { dict_of(rearmed) } {
                    Some(d) => d,
                    None => {
                        bad_internal("Objects/dictobject.c:2722");
                        return -1;
                    }
                }
            }
            None => {
                // R84: the receiver IS the shell's walk_slots (mp == the
                // walk_slots block address) with an unwired +0x68 — serve
                // the registration against the freshly minted casting dict.
                if !mp.is_null() {
                    let h = wire_walk_slots_casting_dict();
                    if !h.is_null() && mp as usize == h as usize {
                        if let Some(dd) = dict_of(h) {
                            return pydict_setitem_served(dd, key, item);
                        }
                    }
                }
                // gh #600 R88 — the per-meta casting-dict lazy mint: the
                // registration (@0xe9a54 PyDict_SetItem) crosses
                // [descr->ob_type+0x68] = 0 with key = the to-leg descr.
                // Mint + wire [meta+0x68] + serve — numpy must see
                // SUCCESS (the R19 ruling: the registration is what
                // makes the SECOND GetCastingImpl hit the cached impl).
                let hd = crate::state::r88_lazy_meta_cast_dict(key as usize);
                if hd > 0x10000 {
                    if let Some(dd) = dict_of(hd as crate::state::CeHandle) {
                        return pydict_setitem_served(dd, key, item);
                    }
                }
                bad_internal("Objects/dictobject.c:2722");
                return -1;
            }
        },
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return -1;
    };
    let vv = v_of(item as CeHandle).unwrap_or(Value::None);
    if dict_key_hash(&kv).is_err() {
        return -1;
    }
    // t5-scalar R23: when the VALUE is a foreign C-layout block (numpy's
    // bound-arraymethod / ArrayMethod heap products), register the ORIGINAL
    // address so the getter faces answer the same block (the
    // identity-preserving dict contract; CPython dicts never re-mint).
    // gh #600 R86 — THE CASTING-DICT IDENTITY EXTENSION: the AddLegacy-
    // Wrapping impl (numpy's own FromSpec product, REAL fn slots at
    // +0x30..+0x48) fails apx_foreign_cpython_object on this image (the
    // R84 CASTDICT face minted the dict, but the impl itself crosses the
    // bridge as a handle-shaped block), so the discriminator-only
    // registration MISSED and the next GetCastingImpl lookup re-minted a
    // fresh CeObject whose +0x38 fn-slot word is payload/stack junk —
    // numpy blr's it (the SafeCast+0xd0 garbage-pc crash, deterministic
    // 6/6). On the CASTING DICT receiver the value is identity-live by
    // numpy's own contract (GetCastingImpl @e60bc stores, @e5f38 fetches,
    // and blr's [+0x38]) — register UNCONDITIONALLY there.
    let is_casting_dict_receiver = {
        let (_, ws) = crate::state::numpy_walk_shells();
        if ws > 0x10000 {
            let cd = unsafe { std::ptr::read_unaligned((ws + 0x68) as *const usize) };
            cd > 0x10000 && cd == mp as usize
        } else {
            false
        }
    };
    if unsafe { apx_foreign_cpython_object(item) } == 1 || is_casting_dict_receiver {
        let d_addr = std::sync::Arc::as_ptr(&d) as usize;
        let k = foreign_dict_key(d_addr, &kv);
        if std::env::var_os("APX_CE_R86_TRACE").is_some() {
            eprintln!(
                "[r86] SetItem foreign register: d={d_addr:#x} key={} item={:#x}",
                k.1, item as usize
            );
        }
        foreign_dict_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(k, item as usize);
    }
    // gh #600 R92 — THE REGISTRATION MIRROR: numpy's same-dtype
    // GetCastingImpl shortcut reads the casting sentinel
    // [dt_slots+0x60] (and its own duplicate-add guard @0xe8db4
    // requires it to stay 0 until the FIRST registration completes).
    // When a registration lands on the walk_slots casting dict,
    // mirror the registered impl into [walk_slots+0x60] — numpy's own
    // order, the dedup semantics intact (probe-before-STORE; gated
    // APX_CE_R92_IMPLLOOP).
    if std::env::var_os("APX_CE_R92_IMPLLOOP").is_some() && is_casting_dict_receiver {
        crate::r92_implloop::mirror_registration(item as usize);
    }
    // gh #600 R99 — THE SAME-DTYPE CAST-METHOD MIRROR (the VALUE-SHAPE
    // round; gated APX_CE_R99_CASTMETHOD default-OFF). Census ground
    // truth: numpy's AddCastingImplementation same-dtype arm
    // (@0xe8d8c..0xe8e20) does `str item,[ds+0x60]` RIGHT AFTER this
    // SetItem — ds = [key_descr -> ob_type meta + 0x3c8]. On our
    // half-applied image the OBJECT-family +0x60 carries THE META
    // ITSELF (the R98 pc=0 fault author: the same-meta shortcut hands
    // it to GCSFC, which blr's [meta+0x38] = 0). Mirror numpy's OWN
    // registered cast ArrayMethod (the item of THIS registration) into
    // [ds+0x60] — the exact block numpy itself stores on a healthy
    // image; identity proven by the +0x38 resolve pair inside the
    // mirror (never an unwired answer, DNR-21; probe-before-STORE,
    // never-clobber except the census-named wrong-shape self word).
    if std::env::var_os("APX_CE_R99_CASTMETHOD").is_some() {
        // SAFETY: the key crossed as a dict key; the descr-shaped reads
        // below are pointer-gated inside the mirror (the R52 rule).
        // THE RECEIVER IDENTITY (the census-corrected gate — the first
        // draft's walk-slots-only gate NEVER FIRED, r99_on3): the
        // same-dtype arm's receiver is the KEY'S OWN FAMILY casting
        // dict ([key_descr -> ob_type meta -> +0x3c8 ds -> +0x68]); a
        // registration fires only when mp IS that dict (numpy's own
        // store pairing: AddCastingImplementation SetItems into [ds+0x68]
        // then str's the SAME item into [ds+0x60]) or the walk-slots
        // casting dict (the shell route).
        let kw8 = unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) };
        let trace99 = std::env::var_os("APX_CE_R99_TRACE").is_some();
        if kw8 > 0x10000 && kw8 & 0x7 == 0 && (kw8 >> 56) != 0x5 {
            let ds = unsafe { std::ptr::read_unaligned((kw8 + 0x3c8) as *const usize) };
            let own_dict = if ds > 0x10000 && ds & 0x7 == 0 {
                unsafe { std::ptr::read_unaligned((ds + 0x68) as *const usize) }
            } else {
                0
            };
            let hit = (own_dict > 0x10000 && own_dict == mp as usize) || is_casting_dict_receiver;
            if trace99 {
                // Trace ONLY impl-shaped items (the cast registrations) —
                // the generic dict traffic drowns the census otherwise.
                let i38 = if item as usize > 0x10000 {
                    unsafe { std::ptr::read_unaligned((item as usize + 0x38) as *const usize) }
                } else {
                    0
                };
                let i40 = if item as usize > 0x10000 {
                    unsafe { std::ptr::read_unaligned((item as usize + 0x40) as *const usize) }
                } else {
                    0
                };
                let implish = i38 > 0x10000
                    && i38 & 0x7 == 0
                    && (i38 >> 56) != 0x5
                    && i40 > 0x10000
                    && i40 & 0x7 == 0
                    && (i40 >> 56) != 0x5;
                if implish {
                    static GSEEN: std::sync::atomic::AtomicUsize =
                        std::sync::atomic::AtomicUsize::new(0);
                    if GSEEN.load(std::sync::atomic::Ordering::Relaxed) < 40 {
                        GSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        eprintln!(
                            "[r99] gate: key={:#x} kw8={kw8:#x} ds={ds:#x} own_dict={own_dict:#x} mp={:#x} casting_recv={is_casting_dict_receiver} hit={hit} item={:#x} +0x38={i38:#x}",
                            key as usize,
                            mp as usize,
                            item as usize
                        );
                    }
                }
            }
            if hit {
                crate::r99_castmethod::mirror_same_dtype_cast(ds, kw8, item as usize, trace99);
            }
        }
    }
    // gh #600 R98 — THE GPTD REGISTRATION MIRROR (the R92 rule shape,
    // gated APX_CE_R98_GPTDMIRROR default-OFF): when the receiver IS
    // the __global_pytype_to_type_dict dict (numpy's MapPyTypeToDType
    // tail @0xd45e0 serves through THIS export), mirror the row
    // (scalar-type static -> registered meta) into the gptd mirror
    // registry — numpy's own row, numpy's own order, never-clobber.
    if std::env::var_os("APX_CE_R98_GPTDMIRROR").is_some() && !mp.is_null() {
        crate::r98_gptdmirror::mirror_gptd_registration(mp as usize, key as usize, item as usize);
    }
    match d.set(kv, vv) {
        Ok(()) => {
            // t5-scalar R10: keep the dict block's ma_used@0x10 in lockstep
            // (the block face routes through the same dict_of payload).
            if crate::exports_pyfunc::is_pydict_block(mp as CeHandle) {
                // SAFETY: mp passed is_pydict_block.
                unsafe { crate::exports_pyfunc::pydict_block_sync_used(mp as CeHandle) };
            }
            0
        }
        Err(e) => {
            err_set(e.class, e.message);
            -1
        }
    }
}

/// gh #600 R84 — the PyDict_SetItem tail factored out so the walk_slots
/// casting-dict arm can serve a registration against a freshly minted
/// dict when the CALLER's receiver word was still unwired. Same body as
/// PyDict_SetItem's post-`d` tail (R23 foreign-value registration + the
/// ma_used lockstep keyed on the DICT BLOCK (not the caller's mp — here
/// the block is the minted casting dict itself)).
unsafe fn pydict_setitem_served(
    d: std::sync::Arc<ap_obj::dict::PyDict>,
    key: PyObjPtr,
    item: PyObjPtr,
) -> c_int {
    let Some(kv) = v_of(key as CeHandle) else {
        return -1;
    };
    let vv = v_of(item as CeHandle).unwrap_or(Value::None);
    if dict_key_hash(&kv).is_err() {
        return -1;
    }
    // gh #600 R86: the casting-dict served arm registers identity-
    // UNCONDITIONALLY (the receiver here IS the minted casting dict by
    // construction — see the extension comment in PyDict_SetItem).
    {
        let d_addr = std::sync::Arc::as_ptr(&d) as usize;
        let k = foreign_dict_key(d_addr, &kv);
        if std::env::var_os("APX_CE_R86_TRACE").is_some() {
            eprintln!(
                "[r86] SetItem(served) register: d={d_addr:#x} key={} item={:#x}",
                k.1, item as usize
            );
        }
        foreign_dict_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(k, item as usize);
    }
    // gh #600 R92: the served arm registers identity-UNCONDITIONALLY,
    // so mirror here too (the receiver IS the minted casting dict by
    // construction — see the extension comment in PyDict_SetItem).
    if std::env::var_os("APX_CE_R92_IMPLLOOP").is_some() {
        crate::r92_implloop::mirror_registration(item as usize);
    }
    // gh #600 R99 — the served-arm twin of the same-dtype cast-method
    // mirror (the R92 twin pattern; gated APX_CE_R99_CASTMETHOD):
    // the walk_slots casting route serves numpy's cast registrations
    // too, so the same +0x60 value-shape mirror must ride both arms.
    if std::env::var_os("APX_CE_R99_CASTMETHOD").is_some() {
        // SAFETY: descr-shaped reads are pointer-gated (the R52 rule).
        let kw8 = unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) };
        if kw8 > 0x10000 && kw8 & 0x7 == 0 && (kw8 >> 56) != 0x5 {
            let ds = unsafe { std::ptr::read_unaligned((kw8 + 0x3c8) as *const usize) };
            crate::r99_castmethod::mirror_same_dtype_cast(
                ds,
                kw8,
                item as usize,
                std::env::var_os("APX_CE_R99_TRACE").is_some(),
            );
        }
    }
    // gh #600 R98 — the served-arm GPTD mirror: the served arm's
    // receiver is a MINTED dict (walk_slots casting route), never the
    // gptd image static — the main arm owns the gptd receiver identity.
    // No mirror call here (documented seam decision, not a gap).
    match d.set(kv, vv) {
        Ok(()) => 0,
        Err(e) => {
            err_set(e.class, e.message);
            -1
        }
    }
}

/// gh #600 R84 — THE CASTING-DICT LAZY MINT HELPER (the GetCastingImpl
/// @e5f38/@e60bc seams): when numpy's legacy wrap path looks up or stores
/// a casting impl through [walk_slots+0x68] and the word is still 0, mint
/// ONE CPython-layout empty dict block, wire it into walk_slots+0x68, and
/// answer the block handle. The R83 v7 A/B proved the UNWIRED variant of
/// this word SEGVs only when the AddLegacyWrapping product was built
/// through -1-declined lookups (its ArrayMethod +0x38 fn slots unwired);
/// with the seams served (this face + the GetItemRef face) the product is
/// built by numpy's own FromSpec code which writes the real fn slots
/// (@d7588, disasm first-hand). Gated APX_CE_R84_CASTDICT (default-OFF);
/// the R23 non-numpy gate (no image base => None) keeps the dict-free
/// suites' CPython dialect untouched. Returns 0 when not served.
pub fn wire_walk_slots_casting_dict() -> CeHandle {
    if std::env::var_os("APX_CE_R84_CASTDICT").is_none() {
        return std::ptr::null_mut();
    }
    if crate::state::numpy_image_base() < 0x10000 {
        return std::ptr::null_mut();
    }
    let (walk_meta, walk_slots) = crate::state::numpy_walk_shells();
    let _ = walk_meta;
    if walk_slots <= 0x10000 {
        return std::ptr::null_mut();
    }
    // gh #600 R86 — the +0x70 cast-fn window wire rides the proven-live
    // casting-dict seam. Idempotent probe-before-STORE inside; takes the
    // already-resolved walk_slots (never re-enters numpy_walk_shells).
    crate::state::wire_castfn_window(walk_slots);
    // gh #600 R94 — the ObjectDType getitem wire rides the same seam.
    crate::state::wire_objgetitem(walk_slots);
    // gh #600 R96 — the ObjectDType legacy-setitem wire (+0x120; the
    // object-cast temp WRITE path) rides the same seam.
    crate::state::wire_objsetitem(walk_slots);
    // gh #600 R97 — the dt_slots+0x8 is_known_scalar_type wire (the
    // _discover_dtype_from_pyobject FIRST probe; the OBJECT-dtype
    // mis-resolution fix) rides the same seam.
    crate::state::wire_is_known_scalar_type(walk_slots);
    let cur = unsafe { std::ptr::read_unaligned((walk_slots + 0x68) as *const usize) };
    if cur > 0x10000 && crate::exports_pyfunc::is_pydict_block(cur as CeHandle) {
        return cur as CeHandle;
    }
    let d = crate::exports_pyfunc::mint_layout_dict(ap_obj::dict::PyDict::new());
    if (d as usize) <= 0x10000 {
        return std::ptr::null_mut();
    }
    // R77 probe-before-STORE: only wire when the word still reads 0 (the
    // unwired fresh shell); never clobber a word numpy already stored to.
    if cur != 0 {
        return std::ptr::null_mut();
    }
    unsafe {
        std::ptr::write_unaligned((walk_slots + 0x68) as *mut u64, d as usize as u64);
    }
    if std::env::var_os("APX_CE_R84_TRACE").is_some() {
        eprintln!(
            "[r84] walk_slots+0x68 casting dict minted: walk_slots={walk_slots:#x} dict={:#x}",
            d as usize
        );
    }
    d
}

/// PyDict_DelItem: missing key => KeyError carrying the key's repr (the
/// runtime renders KeyError str() = repr(args[0]); the arg IS the key).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_DelItem`
/// must uphold the CPython contract this symbol implements.
/// mp, key: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_DelItem(mp: PyObjPtr, key: PyObjPtr) -> c_int {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:2854");
        return -1;
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return -1;
    };
    if dict_key_hash(&kv).is_err() {
        return -1;
    }
    match d.pop(&kv) {
        Ok(Some(_)) => 0,
        Ok(None) => {
            err_set("KeyError", ap_obj::ops::repr(&kv).unwrap_or_default());
            -1
        }
        // gh #638: a user __eq__ raise aborts the del (CPython surface).
        Err(e) => {
            err_set("SystemError", format!("{}: {}", e.class, e.message));
            -1
        }
    }
}

/// PyDict_DelItemString.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_DelItemString`
/// must uphold the CPython contract this symbol implements.
/// dp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// key: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyDict_DelItemString(dp: PyObjPtr, key: *const c_char) -> c_int {
    if key.is_null() {
        return -1;
    }
    let ks = std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned();
    let kv = Value::Str(PyString::new(ks));
    // SAFETY: forwarding to PyDict_DelItem; kv is a freshly minted Str
    unsafe { PyDict_DelItem(dp, h_from_value(&kv) as PyObjPtr) }
}

/// PyDict_Clear: void on CPython; we no-op NULL (CPython crashes; strict
/// superset, unobservable in correct programs).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Clear`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Clear(mp: PyObjPtr) {
    if mp.is_null() {
        return;
    }
    if dict_of(mp as CeHandle).is_none() {
        bad_internal("Objects/dictobject.c:2019");
        return;
    }
    if let Some(d) = dict_of(mp as CeHandle) {
        // No PyDict::clear on ap-obj's surface — drain via popitem (LIFO
        // order irrelevant; the dict ends empty either way).
        while d.popitem().is_some() {}
    }
}

/// PyDict_Contains: 1/0; unhashable key raises (measured 3.14: TypeError
/// dict-key dialect, rc -1).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Contains`
/// must uphold the CPython contract this symbol implements.
/// mp, key: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Contains(mp: PyObjPtr, key: PyObjPtr) -> c_int {
    let d = match dict_of(mp as CeHandle) {
        Some(d) => d,
        None => {
            // t5-scalar R19 — THE CACHE-RECEIVER FACE. GROUND TRUTH (objdump
            // e8cfc): numpy's AddCastingImpl dedupe reads Contains' rc with
            // `cbz w0 -> register`; ANY non-zero — including our -1 error rc —
            // falls through to the PyErr_Format "A cast was already added"
            // raise (the R18 doc had the polarity inverted; the live trace
            // settles it: the fatal pass received mp=0x0 and the old
            // bad_internal(-1) was misread as a cache HIT). A null/non-dict
            // receiver answers MISS (0) — the numpy-correct flow (register
            // again this pass).
            // t5-scalar R20 CONSISTENCY: re-arm the __common cache word at
            // the Contains seam too (the same zeroed/stale word the SetItem
            // seam re-arms), so the register path that follows the MISS
            // stores into a LIVE anchor instead of the re-zeroed word.
            // Contains stays MISS-shaped (0) either way — the R19 gate
            // contract is unchanged.
            if let Some(rearmed) = rearm_numpy_common_cache(mp) {
                // SAFETY: rearmed is a live minted dict block — dict_of's
                // block face routes the payload.
                if let Some(d) = unsafe { dict_of(rearmed) } {
                    return contains_answer(d, key);
                }
            }
            // gh #600 R88 — the per-meta casting-dict lazy mint (the
            // InitializeCasts dedupe reads [descr->ob_type+0x68] = 0; key
            // = the to-leg descr names the meta). A miss on the fresh
            // dict = the CPython-exact answer (register).
            let hd = crate::state::r88_lazy_meta_cast_dict(key as usize);
            if hd > 0x10000 {
                if let Some(dd) = unsafe { dict_of(hd as crate::state::CeHandle) } {
                    return contains_answer(dd, key);
                }
            }
            return 0;
        }
    };
    contains_answer(d, key)
}

/// The shared Contains answer body (t5-scalar R20): unconsummated key
/// handle or unhashable key answer MISS (0) — the R19 polarity face; a
/// hashable key answers the payload lookup 1/0.
unsafe fn contains_answer(d: ap_obj::int::Gc<PyDict>, key: PyObjPtr) -> c_int {
    let kv_opt = if key.is_null() {
        None
    } else {
        crate::value_conv::to_value(key as CeHandle)
    };
    let Some(kv) = kv_opt else {
        // t5-scalar R19: an unconsummated key handle answers MISS (0),
        // never -1 (numpy's cbz polarity raises on -1 — see the receiver
        // face comment in PyDict_Contains).
        return 0;
    };
    if dict_key_hash(&kv).is_err() {
        // gh #472: CPython-exact raise face for the UNHASHABLE key (the
        // TypeError is set by dict_key_hash; rc -1 lets the ce bridge's
        // handle_to_result NULL path surface it as the real exception —
        // returning 0 here with the indicator SET was the uncleared-error
        // leak: the next call-boundary check wrapped it in SystemError).
        // The t5-scalar R19 MISS(0) posture is KEPT for the null/non-dict
        // receiver and unconsummated-handle arms above (numpy's cbz
        // polarity never passes an unhashable key — its dedupe keys are
        // live dtype objects); CPython's own PyDict_Contains raises for
        // unhashable, so this arm is strictly more faithful.
        return -1;
    }
    let hit = d.contains_key(&kv);
    if hit {
        1
    } else {
        0
    }
}

/// PyDict_ContainsString (3.13+).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_ContainsString`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// key: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyDict_ContainsString(mp: PyObjPtr, key: *const c_char) -> c_int {
    if key.is_null() {
        return -1;
    }
    let ks = std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned();
    let kv = Value::Str(PyString::new(ks));
    // SAFETY: forwarding to PyDict_Contains; kv is a freshly minted Str
    unsafe { PyDict_Contains(mp, h_from_value(&kv) as PyObjPtr) }
}

/// PyDict_Pop: 1 popped (strong ref out unless result NULL), 0 missing
/// (NULL out), -1 error (non-dict / unhashable key — measured 3.14 raises
/// for unhashable).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Pop`
/// must uphold the CPython contract this symbol implements.
/// mp, key, result: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
/// result: caller-allocated PyObjPtr with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
#[no_mangle]
pub unsafe extern "C" fn PyDict_Pop(mp: PyObjPtr, key: PyObjPtr, result: *mut PyObjPtr) -> c_int {
    if mp.is_null() {
        bad_internal("Objects/dictobject.c:3166");
        return -1;
    }
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:3166");
        return -1;
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return -1;
    };
    if dict_key_hash(&kv).is_err() {
        return -1;
    }
    match d.pop(&kv) {
        Ok(Some(v)) => {
            if !result.is_null() {
                *result = h_from_value(&v) as PyObjPtr;
            }
            1
        }
        Ok(None) => {
            if !result.is_null() {
                *result = std::ptr::null_mut();
            }
            0
        }
        // gh #638: a user __eq__ raise aborts the pop (CPython surface).
        Err(_) => {
            if !result.is_null() {
                *result = std::ptr::null_mut();
            }
            -1
        }
    }
}

/// PyDict_PopString.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_PopString`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyDict_PopString(
    mp: PyObjPtr,
    key: *const c_char,
    result: *mut PyObjPtr,
) -> c_int {
    if key.is_null() {
        if !result.is_null() {
            // SAFETY: result was null-checked above and points at the caller's
            unsafe { *result = std::ptr::null_mut() };
        }
        return -1;
    }
    let ks = std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned();
    let kv = Value::Str(PyString::new(ks));
    // SAFETY: forwarding to PyDict_Pop; kv is a freshly minted Str handle
    unsafe { PyDict_Pop(mp, h_from_value(&kv) as PyObjPtr, result) }
}

/// PyDict_SetDefault: borrowed-or-new STRONG ref return (CPython returns a
/// borrowed ref; we hand a new ref — INCREF-safe superset, per the S0
/// convention that C code DECREFs what it receives from any non-borrow
/// call... GetItem-family borrows are the exception; SetDefault sits in
/// the Ref family on 3.14's docs). Unhashable key raises.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_SetDefault`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyDict_SetDefault(
    mp: PyObjPtr,
    key: PyObjPtr,
    defaultobj: PyObjPtr,
) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:4421");
        return std::ptr::null_mut();
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return std::ptr::null_mut();
    };
    let dv = v_of(defaultobj as CeHandle).unwrap_or(Value::None);
    if dict_key_hash(&kv).is_err() {
        return std::ptr::null_mut();
    }
    let v = match d.get(&kv) {
        Some(existing) => existing,
        None => {
            let _ = d.set(kv.clone(), dv.clone());
            dv
        }
    };
    let r = h_from_value(&v);
    ce_newref(r);
    r as PyObjPtr
}

/// PyDict_SetDefaultRef: -1 error / 0 inserted / 1 existing (strong ref in
/// *result on 0 AND 1; *result untouched... measured 3.14: set on both).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_SetDefaultRef`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_SetDefaultRef(
    mp: PyObjPtr,
    key: PyObjPtr,
    defaultobj: PyObjPtr,
    result: *mut PyObjPtr,
) -> c_int {
    if result.is_null() {
        err_set(
            "SystemError",
            "Objects/dictobject.c:4470: bad argument to internal function",
        );
        return -1;
    }
    *result = std::ptr::null_mut();
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:4470");
        return -1;
    };
    let Some(kv) = v_of(key as CeHandle) else {
        return -1;
    };
    let dv = v_of(defaultobj as CeHandle).unwrap_or(Value::None);
    if dict_key_hash(&kv).is_err() {
        return -1;
    }
    match d.get(&kv) {
        Some(existing) => {
            *result = h_from_value(&existing) as PyObjPtr;
            1
        }
        None => {
            let _ = d.set(kv, dv.clone());
            *result = h_from_value(&dv) as PyObjPtr;
            0
        }
    }
}

// ---------------------------------------------------------------------------
// PyDict — views / bulk
// ---------------------------------------------------------------------------

fn dict_list_of(d: &ap_obj::int::Gc<PyDict>, f: fn(&PyDict) -> Vec<Value>) -> PyObjPtr {
    let vals = f(d);
    let handles: Vec<CeHandle> = vals.iter().map(h_from_value).collect();
    new_handle(CeKind::List, CePayload::List(handles)) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Keys`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_list_of/dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Keys(mp: PyObjPtr) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:3561");
        return std::ptr::null_mut();
    };
    dict_list_of(&d, PyDict::keys)
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Values`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Values(mp: PyObjPtr) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:3610");
        return std::ptr::null_mut();
    };
    let vals: Vec<Value> = d.items().into_iter().map(|(_, v)| v).collect();
    let handles: Vec<CeHandle> = vals.iter().map(h_from_value).collect();
    new_handle(CeKind::List, CePayload::List(handles)) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Items`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Items(mp: PyObjPtr) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:3658");
        return std::ptr::null_mut();
    };
    let pairs: Vec<CeHandle> = d
        .items()
        .into_iter()
        .map(|(k, v)| {
            new_handle(
                CeKind::Tuple,
                CePayload::Tuple(vec![h_from_value(&k), h_from_value(&v)]),
            )
        })
        .collect();
    new_handle(CeKind::List, CePayload::List(pairs)) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Size`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Size(mp: PyObjPtr) -> isize {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:4248");
        return -1;
    };
    d.len() as isize
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Copy`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Copy(mp: PyObjPtr) -> PyObjPtr {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:4231");
        return std::ptr::null_mut();
    };
    let fresh = PyDict::new();
    for (k, v) in d.items() {
        let _ = fresh.set(k, v);
    }
    new_handle(CeKind::Dict, CePayload::Dict(fresh)) as PyObjPtr
}

/// dict_update_impl: dict source merges (override=false keeps existing);
/// non-dict source => the keys()-AttributeError chain CPython surfaces as
/// AttributeError: '<t>' object has no attribute 'keys' (measured).
fn dict_update_from_dict(
    d: &ap_obj::int::Gc<PyDict>,
    other: &ap_obj::int::Gc<PyDict>,
    override_: c_int,
) -> c_int {
    for (k, v) in other.items() {
        if override_ == 0 && d.contains_key(&k) {
            continue;
        }
        if let Err(e) = d.set(k, v) {
            err_set(e.class, e.message);
            return -1;
        }
    }
    0
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Merge`
/// must uphold the CPython contract this symbol implements.
/// mp, other: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_of/v_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Merge(mp: PyObjPtr, other: PyObjPtr, override_: c_int) -> c_int {
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:4003");
        return -1;
    };
    let Some(ov) = v_of(other as CeHandle) else {
        return -1;
    };
    match ov {
        Value::Dict(od) => dict_update_from_dict(&d, &od, override_),
        // CPython's non-dict path goes through .keys() -> AttributeError.
        other => {
            let tn = other.type_name();
            err_set(
                "AttributeError",
                format!("'{tn}' object has no attribute 'keys'"),
            );
            -1
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Update`
/// must uphold the CPython contract this symbol implements.
/// mp, other: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyDict_Update(mp: PyObjPtr, other: PyObjPtr) -> c_int {
    // SAFETY: PyDict_Merge re-validates both handles (live minted, never
    // freed), so forwarding the caller's (mp, other) unchanged is sound.
    unsafe { PyDict_Merge(mp, other, 1) }
}

/// PyDict_MergeFromSeq2: pairs iterable into the dict. CPython 3.14
/// measured texts: non-iterable => TypeError "object is not iterable";
/// bad item arity (after iterating the item) => ValueError "dictionary
/// update sequence element #N has length L; 2 is required" or TypeError
/// "element N is a tuple of length 1; 2 is required" family. We support
/// the iterable-of-2-sequence shapes ap-obj carries natively (list/tuple
/// of pairs) and raise the measured texts otherwise.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_MergeFromSeq2`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_MergeFromSeq2(
    d_obj: PyObjPtr,
    seq2: PyObjPtr,
    override_: c_int,
) -> c_int {
    let Some(d) = dict_of(d_obj as CeHandle) else {
        bad_internal("Objects/dictobject.c:3767");
        return -1;
    };
    let Some(sv) = v_of(seq2 as CeHandle) else {
        return -1;
    };
    let pairs: Vec<(Value, Value)> = match sv {
        Value::List(l) => {
            let mut out = Vec::new();
            for (i, item) in l.items().iter().enumerate() {
                match pair_of(item) {
                    Ok(p) => out.push(p),
                    Err(msg) => {
                        if msg.is_empty() {
                            // pair_of already set the exact error
                            // (non-iterable item -> bare TypeError).
                            return -1;
                        }
                        err_set(
                            "ValueError",
                            format!("dictionary update sequence element #{i} {msg}"),
                        );
                        return -1;
                    }
                }
            }
            out
        }
        Value::Tuple(t) => {
            let mut out = Vec::new();
            for (i, item) in t.0.iter().enumerate() {
                match pair_of(item) {
                    Ok(p) => out.push(p),
                    Err(msg) => {
                        if msg.is_empty() {
                            return -1;
                        }
                        err_set(
                            "ValueError",
                            format!("dictionary update sequence element #{i} {msg}"),
                        );
                        return -1;
                    }
                }
            }
            out
        }
        // CPython's MergeFromSeq2 on a dict source iterates its KEYS (a
        // plain iterable, not items()): each key then fails pair_of with
        // its own length (measured: {'a':1} -> element #0 has length 1).
        Value::Dict(od) => {
            let keys = od.keys();
            let mut out = Vec::new();
            for (i, item) in keys.iter().enumerate() {
                match pair_of(item) {
                    Ok(p) => out.push(p),
                    Err(msg) => {
                        if msg.is_empty() {
                            return -1;
                        }
                        err_set(
                            "ValueError",
                            format!("dictionary update sequence element #{i} {msg}"),
                        );
                        return -1;
                    }
                }
            }
            out
        }
        // Non-iterable OUTER seq: the type-mentioning TypeError (measured
        // for MergeFromSeq2(42)).
        other => {
            let tn = other.type_name();
            err_set("TypeError", format!("'{tn}' object is not iterable"));
            return -1;
        }
    };
    for (k, v) in pairs {
        if override_ == 0 && d.contains_key(&k) {
            continue;
        }
        if let Err(e) = d.set(k, v) {
            err_set(e.class, e.message);
            return -1;
        }
    }
    0
}

/// (key, value) pair extraction for MergeFromSeq2 with the measured
/// length-error suffix ("has length L; 2 is required"). CPython uses
/// PySequence_Size on the item: a STR item of len 2 is a valid pair
/// ("ab" -> ('a','b')) — measured; a non-sequence item gives the bare
/// "object is not iterable" TypeError.
fn pair_of(item: &Value) -> Result<(Value, Value), String> {
    match item {
        Value::Tuple(t) => {
            if t.0.len() == 2 {
                Ok((t.0[0].clone(), t.0[1].clone()))
            } else {
                Err(format!("has length {}; 2 is required", t.0.len()))
            }
        }
        Value::List(l) => {
            let items = l.items();
            if items.len() == 2 {
                Ok((items[0].clone(), items[1].clone()))
            } else {
                Err(format!("has length {}; 2 is required", items.len()))
            }
        }
        Value::Str(sv) => {
            // CPython: PySequence consideration for str items — chars as
            // the pair elements (measured: {'ab': 1} merges 'a'->'b').
            let n = sv.as_str().chars().count();
            if n == 2 {
                let mut it = sv.as_str().chars();
                let c0 = it.next().unwrap();
                let c1 = it.next().unwrap();
                Ok((
                    Value::Str(PyString::new(c0.to_string())),
                    Value::Str(PyString::new(c1.to_string())),
                ))
            } else {
                Err(format!("has length {n}; 2 is required"))
            }
        }
        other => {
            let _ = other.type_name();
            err_set("TypeError", "object is not iterable");
            Err(String::new()) // error already set; caller just returns -1
        }
    }
}

/// PyDict_Next: iteration with a pos cursor; returns 0 when exhausted /
/// on a non-dict (CPython crashes on non-dict — measured via omission; we
/// return 0 with the line-pinned SystemError, strictly safer). Keys and
/// values are BORROWED (we hand new refs; ce DECREF discipline treats
/// them like GetItem borrows).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Next`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Next(
    mp: PyObjPtr,
    ppos: *mut isize,
    pkey: *mut PyObjPtr,
    pvalue: *mut PyObjPtr,
) -> c_int {
    if ppos.is_null() {
        return 0;
    }
    let Some(d) = dict_of(mp as CeHandle) else {
        bad_internal("Objects/dictobject.c:678");
        return 0;
    };
    let items = d.items();
    let i = *ppos as usize;
    if i >= items.len() {
        return 0;
    }
    *ppos = (i + 1) as isize;
    if !pkey.is_null() {
        let k = h_from_value(&items[i].0);
        ce_newref(k);
        *pkey = k as PyObjPtr;
    }
    if !pvalue.is_null() {
        let v = h_from_value(&items[i].1);
        ce_newref(v);
        *pvalue = v as PyObjPtr;
    }
    1
}

// ---------------------------------------------------------------------------
// PyList — element access
// ---------------------------------------------------------------------------

/// PyList_GetItem: borrowed; negative or OOB => IndexError (measured:
/// "list index out of range"; NEGATIVE indexes also fail here — the C
/// API does not wrap). Borrow on CPython = fresh handle mint, no bump.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_GetItem`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of/v_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_GetItem(o: PyObjPtr, i: isize) -> PyObjPtr {
    let Some(items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:388");
        return std::ptr::null_mut();
    };
    if i < 0 || i as usize >= items.len() {
        err_set("IndexError", "list index out of range");
        return std::ptr::null_mut();
    }
    // Fresh mint via to_value round-trip keeps the SAME item object.
    let Some(v) = v_of(items[i as usize]) else {
        return std::ptr::null_mut();
    };
    h_from_value(&v) as PyObjPtr
}

/// The live item handles of a CePayload::List handle (clone of the Vec).
/// t5-addloop: LIST BLOCKS answer from the registry item cell (no payload).
fn list_items_of(h: CeHandle) -> Option<Vec<CeHandle>> {
    if h.is_null() {
        return None;
    }
    if crate::exports_pyfunc::is_pylist_block(h) {
        // SAFETY: h passed is_pylist_block (the mint gate).
        return unsafe { crate::exports_pyfunc::pylist_block_items(h) };
    }
    // gh #479: other layout-BLOCK faces are not CePayload::List receivers —
    // their +0x10 word is a head field; the borrow below would park/corrupt.
    if crate::exports_pyfunc::is_non_ce_layout_block(h) {
        return None;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::List(items)) => Some(items.clone()),
            _ => None,
        }
    }
}

/// PyList_GetItemRef (3.13+): NEW strong reference out, NULL + IndexError
/// out-of-band (no -1 path: only IndexError exists per CPython docs).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_GetItemRef`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_GetItemRef(o: PyObjPtr, i: isize) -> PyObjPtr {
    // t5-addloop: the list BLOCK face (no payload RwLock; the AddLoop
    // GetItemRef dedup loop runs on this face inside the foreign call).
    let h = o as CeHandle;
    if crate::exports_pyfunc::is_pylist_block(h) {
        let r = crate::exports_pyfunc::pylist_block_get_item_ref(h, i);
        if r.is_null() {
            err_set("IndexError", "list index out of range");
            return std::ptr::null_mut();
        }
        // gh #472 (R1 row): the new-reference bump must be OBSERVABLE
        // through Py_Refcnt even on layout-BLOCK faces — the generic
        // ce_newref no-ops on a str block (the pybind immortal-encoding
        // posture), which silently swallowed the GetItemRef +1 contract.
        // CPython's GetItemRef is REFCNT(op)+=1 on the real object; mirror
        // that on the block's own refcnt word (word 0 of the CPython
        // layout head; never drives reclamation here — the GC owns
        // lifetime — so the bump is purely the observable contract).
        ce_newref_refcnt_observable(r);
        return r as PyObjPtr;
    }
    let Some(items) = list_items_of(h) else {
        bad_internal("Objects/listobject.c:419");
        return std::ptr::null_mut();
    };
    if i < 0 || i as usize >= items.len() {
        err_set("IndexError", "list index out of range");
        return std::ptr::null_mut();
    }
    let r = items[i as usize];
    ce_newref_refcnt_observable(r);
    r as PyObjPtr
}

/// gh #472: the GetItemRef new-reference bump with the refcnt word kept
/// observable on layout-BLOCK faces (str blocks carry their refcount in
/// word 0 of the CPython head — the same field Py_REFCNT reads). Plain
/// CeObject handles ride the normal ce_newref.
fn ce_newref_refcnt_observable(h: CeHandle) {
    if crate::exports_pyfunc::is_pystr_block(h) {
        // SAFETY: h passed is_pystr_block — a live minted block; word 0 is
        // the mint's own refcnt field (the minter wrote 1 there).
        unsafe {
            let w = h as *mut std::sync::atomic::AtomicIsize;
            (*w).fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        return;
    }
    ce_newref(h);
}

/// PyList_SetItem: STEALS on success (no INCREF — the item handle moves
/// into the list); negative/OOB => "list assignment index out of range".
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_SetItem`
/// must uphold the CPython contract this symbol implements.
/// o, newitem: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_SetItem(o: PyObjPtr, i: isize, newitem: PyObjPtr) -> c_int {
    // t5-addloop: the list BLOCK face (registry-cell items; STEAL semantics —
    // the block owns the handle).
    let hb = o as CeHandle;
    if crate::exports_pyfunc::is_pylist_block(hb) {
        let Some(mut items) = (unsafe { crate::exports_pyfunc::pylist_block_items(hb) }) else {
            bad_internal("Objects/listobject.c:453");
            return -1;
        };
        if i < 0 || i as usize >= items.len() {
            err_set("IndexError", "list assignment index out of range");
            return -1;
        }
        items[i as usize] = newitem as CeHandle;
        {
            let mut cell = crate::exports_pyfunc::pylist_block_items_cell()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some(c) = cell.get_mut(&(hb as usize)) {
                let mut b = c.borrow_mut();
                b.items = items.iter().map(|h| *h as usize).collect();
                // R118 ob_item-array fix: rewrite the C slot array in lockstep.
                unsafe { crate::exports_pyfunc::list_block_sync_slots(hb as usize, &mut b) };
            }
        }
        // ob_size unchanged (same length).
        return 0;
    }
    let Some(mut items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:453");
        return -1;
    };
    if i < 0 || i as usize >= items.len() {
        err_set("IndexError", "list assignment index out of range");
        return -1;
    }
    items[i as usize] = newitem as CeHandle;
    sync_list_items(o as CeHandle, items);
    0
}

// ---------------------------------------------------------------------------
// PyList — size / slice / in-place
// ---------------------------------------------------------------------------

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Size`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyList_Size(o: PyObjPtr) -> isize {
    // t5-addloop: the list BLOCK face (ob_size read; no payload RwLock).
    let h = o as CeHandle;
    if crate::exports_pyfunc::is_pylist_block(h) {
        return crate::exports_pyfunc::pylist_block_size(h);
    }
    let Some(items) = list_items_of(h) else {
        bad_internal("Objects/listobject.c:306");
        return -1;
    };
    items.len() as isize
}

/// PyList_GetSlice: clamped like CPython (both bounds clamp into
/// [0, len]; lo > hi => empty list; NO error on OOB).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_GetSlice`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
#[no_mangle]
pub unsafe extern "C" fn PyList_GetSlice(o: PyObjPtr, ilow: isize, ihigh: isize) -> PyObjPtr {
    let Some(items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:717");
        return std::ptr::null_mut();
    };
    let len = items.len() as isize;
    let lo = ilow.clamp(0, len);
    let hi = ihigh.clamp(0, len);
    let slice: Vec<CeHandle> = if lo < hi {
        items[lo as usize..hi as usize].to_vec()
    } else {
        Vec::new()
    };
    // gh #420 C1 parity: the slice product mints the SAME layout-backed
    // BLOCK face PyList_New uses (the t5-addloop economy) — a later
    // PyList_Insert/SetItem over the slice then takes the block route (a
    // plain CePayload::List CeObject here would leave the in-family write
    // faces one registry-class below their receivers).
    crate::exports_pyfunc::mint_layout_list(slice) as PyObjPtr
}

/// PyList_SetSlice: assign an iterable (list/tuple/dict-shapes ap-obj
/// carries) over [ilow, ihigh), clamped; NULL value deletes the range;
/// non-iterable value => TypeError "can only assign an iterable" (measured).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_SetSlice`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_SetSlice(
    o: PyObjPtr,
    ilow: isize,
    ihigh: isize,
    newitems: PyObjPtr,
) -> c_int {
    let Some(items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:1026");
        return -1;
    };
    let len = items.len() as isize;
    let lo = ilow.clamp(0, len);
    let hi = ihigh.clamp(0, len);
    let replacement: Vec<CeHandle> = if newitems.is_null() {
        Vec::new()
    } else {
        match v_of(newitems as CeHandle) {
            Some(Value::List(l)) => l.items().iter().map(h_from_value).collect(),
            Some(Value::Tuple(t)) => t.0.iter().map(h_from_value).collect(),
            Some(Value::Dict(d)) => d.keys().iter().map(h_from_value).collect(),
            Some(other) => {
                let _ = other.type_name();
                err_set("TypeError", "can only assign an iterable");
                return -1;
            }
            None => return -1,
        }
    };
    let mut out: Vec<CeHandle> = Vec::with_capacity(items.len());
    out.extend_from_slice(&items[..lo as usize]);
    out.extend(replacement);
    // CPython's tail starts at max(lo, hi) — a reversed range (lo > hi)
    // keeps the tail from lo, giving the measured insert shape.
    let tail_from = lo.max(hi) as usize;
    out.extend_from_slice(&items[tail_from..]);
    sync_list_items(o as CeHandle, out);
    0
}

/// NOTE (sibling-boundary, like the tuple block below): PyList_Append is
/// ALREADY exported by exports.rs (S0). Its wrong-receiver text is
/// "expected list, not '<t>'" (SystemError) rather than the measured
/// 3.14 "Objects/listobject.c:542: bad argument..." — divergent dialect,
/// recorded as a finding for the exports.rs owner (cannot fix without
/// touching off-limits exports.rs). The steal-on-success contract is
/// already faithful on S0. The differential probe exercises Append on
/// VALID receivers only (identical both runtimes).

/// PyList_Insert: clamps like CPython's list.insert (negative wraps from
/// the end clamped at 0; beyond-len clamps at len). Measured:
/// [-1, 0, 9, 1, 8] for inserts (0,0)(0,0)(1,9)(100,8)(-100,-1).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Insert`
/// must uphold the CPython contract this symbol implements.
/// o, newitem: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
#[no_mangle]
pub unsafe extern "C" fn PyList_Insert(o: PyObjPtr, i: isize, newitem: PyObjPtr) -> c_int {
    // gh #420 C1: the list BLOCK face route. `l` minted by PyList_New is a
    // layout-backed BLOCK (registry-cell items; NOT a CeObject) — the old
    // path fell through to the plain-CeObject arm whose
    // `(&*h).payload.borrow_mut()` reinterpreted the block's ob_item/
    // allocated words as a PayloadSlot RwLock (writes into random block
    // words + drop glue over garbage bytes = the measured SIGSEGV on the
    // FIRST Insert over a PyList_New'd list, rc=139 zero-flushed-stdout).
    // SetItem/Append/Size already had this route (t5-addloop); Insert was
    // the one in-family face that missed it.
    let hb = o as CeHandle;
    if crate::exports_pyfunc::is_pylist_block(hb) {
        let Some(mut items) = (unsafe { crate::exports_pyfunc::pylist_block_items(hb) }) else {
            bad_internal("Objects/listobject.c:507");
            return -1;
        };
        // CPython list.insert clamp: negative wraps from the end (clamped
        // at 0), beyond-len clamps at len.
        let len = items.len() as isize;
        let idx = if i < 0 { (len + i).max(0) } else { i.min(len) } as usize;
        items.insert(idx, newitem as CeHandle);
        {
            let mut cell = crate::exports_pyfunc::pylist_block_items_cell()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some(c) = cell.get_mut(&(hb as usize)) {
                let mut b = c.borrow_mut();
                b.items = items.iter().map(|h| *h as usize).collect();
                // R118 ob_item-array fix: rewrite the C slot array + ob_size.
                unsafe { crate::exports_pyfunc::list_block_sync_slots(hb as usize, &mut b) };
            }
        }
        return 0;
    }
    let Some(mut items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:507");
        return -1;
    };
    let len = items.len() as isize;
    let idx = if i < 0 { (len + i).max(0) } else { i.min(len) } as usize;
    items.insert(idx, newitem as CeHandle);
    sync_list_items(o as CeHandle, items);
    0
}

/// PyList_Extend: append every item of an iterable. Measured non-iterable
/// text: TypeError "'int' object is not iterable" (mention included here,
/// unlike MergeFromSeq2's bare text).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Extend`
/// must uphold the CPython contract this symbol implements.
/// o, iterable: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of/v_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_Extend(o: PyObjPtr, iterable: PyObjPtr) -> c_int {
    let Some(mut items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:755");
        return -1;
    };
    let Some(iv) = v_of(iterable as CeHandle) else {
        return -1;
    };
    let add: Vec<Value> = match iv {
        Value::List(l) => l.items().to_vec(),
        Value::Tuple(t) => t.0.to_vec(),
        Value::Dict(d) => d.keys(),
        Value::Str(st) => st
            .as_str()
            .chars()
            .map(|c| Value::Str(PyString::new(c.to_string())))
            .collect(),
        other => {
            let tn = other.type_name();
            // Measured 3.14 for PyList_Extend(5): type-mentioning text.
            err_set("TypeError", format!("'{tn}' object is not iterable"));
            return -1;
        }
    };
    items.extend(add.iter().map(|v| h_from_value(v)));
    sync_list_items(o as CeHandle, items);
    0
}

/// PyList_Clear (3.13+).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Clear`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyList_Clear(o: PyObjPtr) -> c_int {
    let Some(mut items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:1498");
        return -1;
    };
    items.clear();
    sync_list_items(o as CeHandle, items);
    0
}

/// PyList_Sort: homogeneous int/str sorts byte-exact; mixed types raise
/// the CPython text "'<' not supported between instances of 'str' and
/// 'int'" (measured; ORDER of type names follows the compared pair).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Sort`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of/v_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_Sort(o: PyObjPtr) -> c_int {
    let Some(mut items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:3170");
        return -1;
    };
    let mut vals: Vec<Value> = items.iter().filter_map(|hh| v_of(*hh)).collect();
    if vals.len() != items.len() {
        // Unconvertible handles (raw Opaque mints) sort as their values.
        vals.clear();
    }
    // Sort by ap-obj ordering; raise the CPython '<' text on incompatibles.
    let mut err: Option<(String, String)> = None;
    let mut key_vals = vals.clone();
    key_vals.sort_by(|a, b| match ap_obj::dict::values_cmp(a, b) {
        Ok(ord) => ord,
        Err(e) => {
            if err.is_none() {
                err = Some((e.class.to_string(), e.message.clone()));
            }
            std::cmp::Ordering::Equal
        }
    });
    if let Some((class, msg)) = err {
        err_set(&class, msg);
        return -1;
    }
    // Map sorted values back onto handles (identity-preserving via lookup).
    let mut sorted: Vec<CeHandle> = Vec::with_capacity(items.len());
    let mut pool = items.clone();
    for v in &key_vals {
        // Find a pool handle whose Value equals v (stable enough: equal
        // values are interchangeable for a sorted list).
        let mut pick = 0usize;
        for (j, cand) in pool.iter().enumerate() {
            if let Some(cv) = v_of(*cand) {
                if ap_obj::ops::eq(&cv, v) {
                    pick = j;
                    break;
                }
            }
        }
        sorted.push(pool.remove(pick));
    }
    sync_list_items(o as CeHandle, sorted);
    0
}

/// PyList_Reverse.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Reverse`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyList_Reverse(o: PyObjPtr) -> c_int {
    let Some(mut items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:3204");
        return -1;
    };
    items.reverse();
    sync_list_items(o as CeHandle, items);
    0
}

/// PyList_AsTuple: non-list => the measured line-pinned SystemError.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_AsTuple`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through list_items_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyList_AsTuple(o: PyObjPtr) -> PyObjPtr {
    let Some(items) = list_items_of(o as CeHandle) else {
        bad_internal("Objects/listobject.c:3219");
        return std::ptr::null_mut();
    };
    let out: Vec<CeHandle> = items
        .iter()
        .map(|hh| {
            let r = *hh;
            ce_newref(r);
            r
        })
        .collect();
    new_handle(CeKind::Tuple, CePayload::Tuple(out)) as PyObjPtr
}

// ---------------------------------------------------------------------------
// PyTuple — residual.
//
// NOTE (sibling-boundary): PyTuple_New/Size/SetItem/GetItem are ALREADY
// exported by exports.rs (S0, leaf-owned by the session record NEXT-1004).
// Duplicate #[no_mangle] symbols in the same crate are a link error, so
// THIS module does NOT re-export them; the S0 spellings stay the ones
// extensions resolve. KNOWN DIVERGENCE RECORDED (finding, cannot fix
// without touching off-limits exports.rs):
//   - S0 PyTuple_Size/GetItem/SetItem raise "expected tuple, not '<t>'"
//     (TypeError/SystemError) on a wrong-typed receiver instead of the
//     measured 3.14 "Objects/tupleobject.c:{96,107,123}: bad argument to
//     internal function" SystemError.
//   - S0 PyTuple_GetItem ACCEPTS negative indexes (CPython does not;
//     IndexError on both — divergent only for i<0 AND i>=-len).
//   - S0 PyTuple_SetItem GROWS the tuple for i >= len (CPython raises
//     IndexError).
// The differential probe (containers.c) exercises tuple Size/GetItem/
// SetItem only on VALID inputs (identical behavior both runtimes) and
// pins the OOB paths on GetItem ("tuple index out of range", matching)
// — the wrong-receiver + negative-index divergences are recorded as
// findings for the exports.rs owner, not assertable here.
// ---------------------------------------------------------------------------

/// PyTuple_GetSlice: clamped, lo > hi => () (measured incl. negatives).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyTuple_GetSlice`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through tuple_items_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
#[no_mangle]
pub unsafe extern "C" fn PyTuple_GetSlice(o: PyObjPtr, ilow: isize, ihigh: isize) -> PyObjPtr {
    let Some(items) = tuple_items_of(o as CeHandle) else {
        bad_internal("Objects/tupleobject.c:479");
        return std::ptr::null_mut();
    };
    let len = items.len() as isize;
    let lo = ilow.clamp(0, len);
    let hi = ihigh.clamp(0, len);
    let slice: Vec<CeHandle> = if lo < hi {
        items[lo as usize..hi as usize].to_vec()
    } else {
        Vec::new()
    };
    new_handle(CeKind::Tuple, CePayload::Tuple(slice)) as PyObjPtr
}

/// apx_PyTuple_Pack's mint: the CPython-layout tuple BLOCK face (the gh #100
/// PyTuple_New pattern — mint_layout_tuple is the one owner; see the
/// t5-addloop comment in apx_PyTuple_Pack for the AddLoop ground truth).
fn new_handle_or_block(items: Vec<CeHandle>) -> PyObjPtr {
    crate::exports_pyfunc::mint_layout_tuple(items) as PyObjPtr
}

/// PyTuple_Pack: new tuple from n C args (array form; varargs cross in
/// the shim's apx_PyTuple_PackV — see apx_shim.c + the header macro).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_PyTuple_Pack`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// args: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// args: caller-allocated PyObjPtr with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn apx_PyTuple_Pack(n: isize, args: *const PyObjPtr) -> PyObjPtr {
    if n < 0 {
        err_set(
            "SystemError",
            "Objects/tupleobject.c:207: bad argument to internal function",
        );
        return std::ptr::null_mut();
    }
    let items: Vec<CeHandle> = if args.is_null() || n == 0 {
        Vec::new()
    } else {
        // G4 (bughunt 2026-11-28): n is extension-controlled. Reserve the
        // destination FALLIBLY before forming a slice over the caller's argv —
        // an impossible n must be MemoryError, not the from_raw_parts UB abort
        // (rc 134) the unchecked slice produced, and not an over-read.
        let mut v: Vec<CeHandle> = Vec::new();
        if v.try_reserve_exact(n as usize).is_err() {
            err_set("MemoryError", "");
            return std::ptr::null_mut();
        }
        // SAFETY: the varargs shim guarantees args points at n live handle
        // slots for the duration of the call, and n > 0 here.
        let argv = std::slice::from_raw_parts(args, n as usize);
        v.extend(argv.iter().map(|p| *p as CeHandle));
        v
    };
    // t5-addloop (gh #189 band, the PyUFunc_AddLoop tuple-layout wall): the
    // packed info tuple MUST be a CPython-layout tuple BLOCK. numpy's
    // PyUFunc_AddLoop validates the info object with the raw CPython MACRO
    // reads — PyTuple_CheckExact is `ob_type@+0x8 == &PyTuple_Type` (the
    // literal static the .so's literal pool binds: `ldr x8, [x1, #0x8]; cmp
    // x8, x9(=_PyTuple_Type)`), then GET_SIZE reads +0x10 (ob_size) and
    // GET_ITEM reads +0x18+8i directly. The CeObject payload form has the
    // PayloadSlot word at +0x10 (not ob_size) and a kind discriminant at +0x8
    // (not the PyTuple_Type cell address), so the walk failed CheckExact =>
    // "TypeError: Info must be a tuple: (tuple of DTypes or None, ArrayMethod
    // or promoter)" => exec slot failed => numpy._core ImportError
    // (ground-truthed 2026-12-06 against the .so's disassembly of
    // PyUFunc_AddLoop @0x1c1e6c). THE FIX (the gh #100 PyTuple_New pattern):
    // mint the SAME layout-backed block face PyTuple_New uses —
    // ob_refcnt@0x0 = 1, ob_type@0x8 = the PyTuple_Type CELL ADDRESS (the
    // one our exports bind; numpy's static binds ITS OWN _PyTuple_Type copy,
    // but the CheckExact word compare is satisfied by the address our
    // runtime resolves into the extension's import stub — see the block-face
    // contract in exports_pyfunc), ob_size@0x10, ob_item[i]@0x18+8i, with
    // the CeObject payload co-allocated AFTER the slots (the Rust reader
    // route: to_value/SetItem/GetItem/newref/decref all classify via
    // is_pytuple_block). The prior PARKED attempt crashed AddLoop with a
    // NULL item0 — the root cause was NOT the block itself but that the
    // parked arm minted via a variant path that skipped the payload
    // co-allocation, so the handle flipped identity class between the pack
    // and the SetItem/ref crossings (a plain Vec payload handle on
    // block-shaped memory). mint_layout_tuple is the ONE OWNER mint the
    // whole block-face economy already routes (PyTuple_New's root fix) —
    // pack goes through it too, and the crossing family (SetItem writes
    // real slots, GetItem reads real slots + ce_newref no-ops per the
    // block refcnt contract in state.rs, to_value restores from slots)
    // needs NO further work. Refcount parity: the caller keeps each arg's
    // reference (Pack borrows); the block stores the same handles — no
    // ownership change, identical to the CePayload::Tuple face it replaces.
    new_handle_or_block(items)
}

// ---------------------------------------------------------------------------
// apx line-pinned dialect table (exposed for the unit gate + probe parity
// checks; the values are the measured CPython 3.14.7 object-file lines).
// ---------------------------------------------------------------------------

/// (fn-family, line) pairs the differential asserts.
pub fn dialect_table() -> Vec<(&'static str, &'static str)> {
    vec![
        ("PyList_Size", "Objects/listobject.c:306"),
        ("PyList_GetItem", "Objects/listobject.c:388"),
        ("PyList_GetItemRef", "Objects/listobject.c:419"),
        ("PyList_SetItem", "Objects/listobject.c:453"),
        ("PyList_Insert", "Objects/listobject.c:507"),
        ("PyList_Append", "Objects/listobject.c:542"),
        ("PyList_GetSlice", "Objects/listobject.c:717"),
        ("PyList_SetSlice", "Objects/listobject.c:1026"),
        ("PyList_Sort", "Objects/listobject.c:3170"),
        ("PyList_Reverse", "Objects/listobject.c:3204"),
        ("PyList_AsTuple", "Objects/listobject.c:3219"),
        ("PyDict_GetItemWithError", "Objects/dictobject.c:577"),
        ("PyDict_Next", "Objects/dictobject.c:678"),
        ("PyDict_SetItem", "Objects/dictobject.c:2722"),
        ("PyDict_DelItem", "Objects/dictobject.c:2854"),
        ("PyDict_GetItem", "Objects/dictobject.c:2798"),
        ("PyDict_GetItemRef", "Objects/dictobject.c:2468"),
        ("PyDict_GetItemStringRef", "Objects/dictobject.c:2508"),
        ("PyDict_Keys", "Objects/dictobject.c:3561"),
        ("PyDict_Values", "Objects/dictobject.c:3610"),
        ("PyDict_Items", "Objects/dictobject.c:3658"),
        ("PyDict_MergeFromSeq2", "Objects/dictobject.c:3767"),
        ("PyDict_Merge", "Objects/dictobject.c:4003"),
        ("PyDict_Copy", "Objects/dictobject.c:4231"),
        ("PyDict_Size", "Objects/dictobject.c:4248"),
        ("PyDict_SetDefault", "Objects/dictobject.c:4421"),
        ("PyDict_Pop", "Objects/dictobject.c:3166"),
        ("PyTuple_Size", "Objects/tupleobject.c:96"),
        ("PyTuple_GetItem", "Objects/tupleobject.c:107"),
        ("PyTuple_SetItem", "Objects/tupleobject.c:123"),
        ("PyTuple_GetSlice", "Objects/tupleobject.c:479"),
    ]
}

// Keep the c_void import referenced (header shim uses it through this module).
#[allow(unused)]
fn _unused(_: *mut c_void) {}
