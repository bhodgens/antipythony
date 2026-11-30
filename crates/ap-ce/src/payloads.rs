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
//! Known limitation (honest gap, G12): blocks are freed at re-attachment
//! (payload_alloc frees the stale block) and through the `payload_take`
//! seam — but `payload_take` is still NOT wired to object death: the GC
//! cycle collector does not know about the registry, so a LIVE-then-dead
//! instance's block is released only at process exit unless something calls
//! payload_take. At-GC free (tp_dealloc -> payload_take) remains the S1
//! follow-up; the bound is tp_basicsize bytes per ce instance ever created
//! (measured in tests/ce-examples/g12pay_probe.py).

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

/// G12 diagnostic observable: how many stale payload blocks have been freed
/// by a re-attach. The address-reuse proof (free then same-size malloc
/// returns the same pointer) depended on allocator LIFO behavior, which the
/// C standard does not guarantee — it was flaky across build states. This
/// counter is the deterministic witness that re-attach actually frees.
static STALE_FREED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Number of stale payload blocks freed on re-attach (G12 witness).
pub fn payload_stale_free_count() -> u64 {
    STALE_FREED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Allocate (zeroed) the C payload block for a runtime object. Called by
/// ap-run's ce_bridge right after instance allocation when the spec's
/// tp_basicsize > 0. Re-attachment for the same key FREES the stale block
/// before installing the replacement (G12, bughunt fixwave): the old code
/// used a plain `insert`, which dropped only the `PayloadSlot` struct (a
/// `usize` — no Drop) and leaked the previous malloc block on the
/// address-recycling path.
pub fn payload_alloc(key: usize, spec: usize, basicsize: usize) -> *mut c_void {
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
    let mut g = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
    g.get_or_insert_with(HashMap::new).insert(
        key,
        PayloadSlot {
            spec,
            data: data as usize,
            basicsize,
        },
    );
    data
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

/// Detach + free (the tp_dealloc route; used by tests and the S1 dealloc
/// wiring). G12: also releases the runtime-side Value the bridge parked for
/// this key, so the two registries (SLOTS + value_map) stay in lockstep and
/// a freed ce instance stops pinning its object.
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
