//! Leaf 10.04 (S1 item 2): C-visible instance payloads (the pydantic-core
//! requirement).
//!
//! Payload model decision (tradeoffs recorded in
//! docs/plan10-1004-s1-bridge-report.md): a SIDE REGISTRY here, keyed by
//! the runtime object's stable address (Arc::as_ptr of the instance's
//! Gc<PyObject>), with tp_basicsize-sized malloc'd blocks allocated at
//! tp_new time by ap-run's ce_bridge.
//!
//! Rejected alternative: an opaque pointer slot directly ON the CeObject
//! handle. That would make payloads visible only while a handle exists —
//! but handles are MINTED PER CALL (from_value), so a handle-slot payload
//! would either be re-minted empty on every method/getset call (losing
//! the C struct) or force the bridge to thread a persistent per-instance
//! handle everywhere. The side registry decouples C payload lifetime from
//! handle minting: any handle for the same runtime object resolves to the
//! same block (via the payload_key carried in CePayload::Instance).
//!
//! Lifetime (G12, bughunt 2026-11-28): blocks are released when the runtime
//! object dies. ap-obj's PyObject drop calls the injected free hook
//! ([`install_free_hook`] -> ap_obj::gc_gate), which frees the address-keyed
//! block AND drops the parked runtime Value in value_map — the two halves of
//! the old unbounded leak. A re-alloc for a key that still has a block also
//! detaches and frees the replaced one under the lock (address recycling),
//! and counts it in STALE_FREED: the pre-G12 code's plain `insert` dropped
//! only the `PayloadSlot` (a usize, no Drop) and leaked the previous malloc.
//! Both routes are live; neither is a follow-up.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;

struct PayloadSlot {
    spec: usize,
    /// Raw block pointer held as usize so the slot is Send (the pointer is
    /// never dereferenced through this table without re-materialization).
    data: usize,
    basicsize: usize,
}

static SLOTS: Mutex<Option<HashMap<usize, PayloadSlot>>> = Mutex::new(None);

/// G12 (bughunt 2026-11-28): the teardown hook ap-obj calls when a PyObject's
/// last reference dies. Address-keyed exactly like this table (both use the
/// object's Arc payload address), so the block is freed and the parked runtime
/// Value released at the same moment the object dies.
///
/// ap-obj cannot depend on ap-ce, so the hook is injected there as a function
/// pointer (ap_obj::gc_gate::set_free_hook) — the same inverted-dependency
/// seam the GC registration hook uses. Installed from payload_alloc /
/// set_runtime_value, i.e. before any block can be orphaned.
fn ce_object_freed(addr: usize) {
    payload_take(addr);
    crate::value_map::forget(addr);
}

/// Install the object-free hook (idempotent; first install wins).
pub fn install_free_hook() {
    ap_obj::gc_gate::set_free_hook(ce_object_freed);
}

/// G12 diagnostic observable (main/T5 wave-p): how many stale payload blocks
/// have been freed by a re-attach. The address-reuse proof (free then
/// same-size malloc returns the same pointer) depended on allocator LIFO
/// behavior, which the C standard does not guarantee — it was flaky across
/// build states. This counter is the deterministic witness that re-attach
/// actually frees.
static STALE_FREED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Number of stale payload blocks freed on re-attach (G12 witness).
pub fn payload_stale_free_count() -> u64 {
    STALE_FREED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Allocate (zeroed) the C payload block for a runtime object. Called by
/// ap-run's ce_bridge right after instance allocation when the spec's
/// tp_basicsize > 0. Re-attachment for the same key FREES the stale block
/// before installing the replacement (G12): detach it under the lock, count
/// it (STALE_FREED), then malloc. The pre-fix code used a plain `insert`,
/// which dropped only the `PayloadSlot` (a usize — no Drop) and leaked the
/// previous malloc block on the address-recycling path. The object-death
/// route (ap-obj drop -> ce_object_freed -> payload_take) is installed first
/// so no block can be orphaned while this alloc runs.
pub fn payload_alloc(key: usize, spec: usize, basicsize: usize) -> *mut c_void {
    install_free_hook();
    // Detach any stale block for this key FIRST, under the lock, so the
    // registry owns exactly one live block per key.
    let stale: usize = {
        let mut g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
        g.get_or_insert_with(HashMap::new)
            .remove(&key)
            .map(|s| s.data)
            .unwrap_or(0)
    };
    // SAFETY: the libc allocator has no preconditions beyond a non-zero
    // size (the .max(1) guard pins that). `stale` (when non-zero) came from
    // a previous payload_alloc malloc and its slot was just removed under
    // the lock, so no alias remains — the free is single. The returned block
    // is owned by the ce payload registry and released via payload_take.
    // SAFETY: stale (when non-zero) is exactly one malloc from a previous
    // payload_alloc whose registry slot was removed under this lock moments ago
    // — single-owner free, no alias; malloc takes a non-zero size (.max(1)).
    let data = unsafe {
        if stale != 0 {
            libc::free(stale as *mut c_void);
            STALE_FREED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        libc::malloc(basicsize.max(1))
    };
    if !data.is_null() {
        // SAFETY: data was just allocated with exactly basicsize.max(1) bytes
        unsafe {
            std::ptr::write_bytes(data as *mut u8, 0, basicsize.max(1));
        }
    }
    // The replaced entry (if any) is returned and freed OUTSIDE the lock: a
    // free can run nothing user-visible, but keeping the critical section small
    // is the module's standing discipline.
    let replaced = {
        let mut g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
        g.get_or_insert_with(HashMap::new).insert(
            key,
            PayloadSlot {
                spec,
                data: data as usize,
                basicsize,
            },
        )
    };
    if let Some(old) = replaced {
        if old.data != 0 && old.data != data as usize {
            // SAFETY: old.data came from payload_alloc's malloc route, the slot
            // is already gone from the table, so no alias remains.
            // [unsafe-ok: G12 frees the replaced payload block]
            unsafe { libc::free(old.data as *mut c_void) };
        }
    }
    data
}

/// Move a block from one key to another (G10: a handle minted by
/// PyType_GenericAlloc carries a counter key until the bridge adopts it under
/// the runtime instance's address — the key the teardown path frees by).
pub fn payload_rekey(from: usize, to: usize) -> bool {
    if from == to {
        let g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
        return g.as_ref().map(|m| m.contains_key(&from)).unwrap_or(false);
    }
    let mut g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
    let Some(m) = g.as_mut() else {
        return false;
    };
    match m.remove(&from) {
        Some(slot) => {
            m.insert(to, slot);
            true
        }
        None => false,
    }
}

/// The payload block for a runtime object (NULL when none was attached —
/// e.g. instances of non-ce classes, or specs with basicsize 0).
pub fn payload_of(key: usize) -> *mut c_void {
    let g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
    g.as_ref()
        .and_then(|m| m.get(&key))
        .map(|s| s.data as *mut c_void)
        .unwrap_or(std::ptr::null_mut())
}

/// Is `key` attached to a payload of spec `spec`?
pub fn payload_is_spec(key: usize, spec: usize) -> bool {
    let g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
    g.as_ref()
        .and_then(|m| m.get(&key))
        .map(|s| s.spec == spec)
        .unwrap_or(false)
}

/// Detach + free the block for `key` (the instance-teardown route: called from
/// the ap-obj PyObject drop hook via `ce_object_freed`, and the tp_dealloc
/// route used by tests and the S1 dealloc wiring). G12: also releases the
/// runtime-side Value the bridge parked for this key, so the two registries
/// (SLOTS + value_map) stay in lockstep and a freed ce instance stops pinning
/// its object. `ce_object_freed` additionally calls value_map::forget; the
/// take is harmless when no entry remains.
pub fn payload_take(key: usize) {
    let mut g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(m) = g.as_mut() {
        if let Some(s) = m.remove(&key) {
            // SAFETY: s.data came from payload_alloc's malloc route and the slot is
            // removed under the same lock, so no alias remains — a single free.
            unsafe { libc::free(s.data as *mut c_void) };
        }
    }
    // Release the runtime-side Value for this key (drop the strong Arc the
    // G3 peek-store left in value_map). Harmless when no entry exists.
    let _ = crate::value_map::take_runtime_value(key);
}
