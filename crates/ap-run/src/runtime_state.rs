// 02.09a P3 (SPLIT-02.09.md; census punch-list P3): interpreter confinement
// of the (c)-class registries. THIS FILE IS THE MECHANISM.
//
// Design (constrained by the split's file ownership — interp.rs's
// run_module body belongs to 02.09-b, so 02.09a cannot hang the tables off
// new Interpreter FIELDS; instead the tables live HERE, keyed by the
// interpreter payload address, and the per-interp semantics are carried by
// the key):
//
//   * One process-global table per registry family (Mutex + HashMap).
//   * Key = Arc::as_ptr(interp) payload address, the identity the GC and
//     the registry walk already use everywhere (value_addr/gcmod.rs,
//     WORKER_INTERP, THREADS by_addr).
//   * run_module SEEDS the active handle via set_active_interp (the two
//     allowed interp.rs declaration sites are the CELL_BACKING /
//     MODULE_FRAME_CELLS moves; the seeding call lives in
//     gcsupport::install, which 02.09a owns and which already runs at
//     run_module entry before any module allocation).
//   * Registry accessors take &Interpreter (explicit interp passing — the
//     census's named fix for the dual-handle CURRENT_INTERP/builtins-
//     CURRENT bug) and route through the ACTIVE handle for the hot call
//     sites that cannot thread the interp parameter (native-marker
//     dispatch deep in builtins_modules).
//
// Behavior under GIL v1: byte-identical. One live Interpreter per process
// (a second in-process run REPLACES the active handle at its run_module
// entry — exactly the semantics of the thread_locals these tables replace,
// minus the thread-keyed aliasing that broke worker visibility).
//
// 02.09-b contract: when interpreters become per-thread, the active
// handle becomes per-worker (installed from worker_bootstrap through the
// WORKER_INTERP table); the table shape here does not change.

use std::cell::RefCell as TlsRefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ap_obj::int::Gc;
use ap_obj::value::PyList;
use ap_obj::{PyDict, Value};

use crate::frame::{CellSlot, Interpreter};

type InterpKey = usize;

#[inline]
fn interp_key(interp: &Arc<Interpreter>) -> InterpKey {
    Arc::as_ptr(interp).addr()
}

// ---------------------------------------------------------------------------
// The per-registry families. Each is `Mutex<HashMap<InterpKey, T>>` — the
// Mutex satisfies Sync for the static; under the GIL it is uncontended.
// ---------------------------------------------------------------------------

macro_rules! registry_table {
    ($slot:ident, $acc:ident, $ty:ty, $doc:literal) => {
        static $slot: OnceLock<Mutex<HashMap<InterpKey, $ty>>> = OnceLock::new();
        #[allow(non_snake_case)]
        pub(crate) fn $acc() -> &'static Mutex<HashMap<InterpKey, $ty>> {
            $slot.get_or_init(|| Mutex::new(HashMap::new()))
        }
    };
}

registry_table!(
    SYS_MODULES_T,
    SYS_MODULES_T_acc,
    HashMap<String, Value>,
    "the import cache (importer.rs thread_local)"
);
registry_table!(
    SYS_PATH_T,
    SYS_PATH_T_acc,
    Vec<String>,
    "bootstrap search path (importer.rs thread_local)"
);
registry_table!(
    SYS_PATH_VIEW_T,
    SYS_PATH_VIEW_T_acc,
    Option<Gc<PyList>>,
    "live sys.path PyList (importer.rs thread_local)"
);
registry_table!(
    SYS_MODULES_VIEW_T,
    SYS_MODULES_VIEW_T_acc,
    Option<Arc<PyDict>>,
    "python-visible sys.modules dict (importer.rs thread_local)"
);
registry_table!(
    BOOTSTRAP_SEEDED_T,
    BOOTSTRAP_SEEDED_T_acc,
    bool,
    "once-flag for _bootstrap seeding (importer.rs thread_local)"
);
registry_table!(
    MODULE_CACHE_T,
    MODULE_CACHE_T_acc,
    HashMap<String, Value>,
    "native-registry modules (builtins_modules.rs thread_local)"
);
registry_table!(
    NAMED_CALLABLES_T,
    NAMED_CALLABLES_T_acc,
    HashMap<String, Value>,
    "marker-name -> callable (builtins_modules.rs thread_local)"
);
registry_table!(
    ATEXIT_FNS_T,
    ATEXIT_FNS_T_acc,
    Vec<(String, Vec<Value>)>,
    "atexit registry (builtins_modules.rs thread_local)"
);
registry_table!(
    INTERNED_T,
    INTERNED_T_acc,
    HashMap<String, Value>,
    "sys.intern canonical table (builtins.rs fn-local thread_local)"
);
registry_table!(
    SD_REGISTRY_T,
    SD_REGISTRY_T_acc,
    HashMap<String, crate::builtins_modules::SdRegistry>,
    "singledispatch registries (builtins_modules.rs thread_local)"
);
registry_table!(
    LRU_PENDING_T,
    LRU_PENDING_T_acc,
    Option<(Option<i64>, bool)>,
    "lru_cache two-stage parking (builtins_modules.rs thread_local)"
);
registry_table!(
    LRU_STATE_T,
    LRU_STATE_T_acc,
    HashMap<String, crate::builtins_modules::LruState>,
    "lru_cache wrapper state (builtins_modules.rs thread_local)"
);
registry_table!(
    DOCS_T,
    DOCS_T_acc,
    crate::lxml::DocRegistry,
    "lxml parsed-tree arena (lxml.rs process global, moved per-interp)"
);
registry_table!(
    XPATH_OBJECTS_T,
    XPATH_OBJECTS_T_acc,
    HashMap<u64, crate::lxml::XPathRow>,
    "compiled XPath registry (lxml.rs process global, moved per-interp)"
);
registry_table!(
    RE_CACHE_T,
    RE_CACHE_T_acc,
    (
        // Issue #59: the key is the pattern's WTF-8 bytes (a lone surrogate
        // is legal in a pattern, so a `String` key cannot carry it).
        HashMap<(Vec<u8>, u32), Gc<ap_obj::PyObject>>,
        Vec<(Vec<u8>, u32)>
    ),
    "module-level re.compile cache + order ledger (sre.rs thread_local)"
);
registry_table!(
    PAT_TABLE_T,
    PAT_TABLE_T_acc,
    (HashMap<usize, crate::sre::PatRc>, Vec<usize>),
    "compiled-pattern address table + ledger (sre.rs thread_local)"
);
registry_table!(
    MATCH_TABLE_T,
    MATCH_TABLE_T_acc,
    (HashMap<usize, Arc<crate::sre::MatchBox>>, Vec<usize>),
    "match-context address table + ledger (sre.rs thread_local)"
);
// T3-S2 (issue #20): liveness pins for MATCH_TABLE — one Weak per minted match
// object; sre_match_evict_dead (rides evict_stale_tables) drops rows whose
// object died. Replaces the old fixed SRE_TABLE_CAP ledger eviction that
// invalidated live Match objects past 1024 mints.
registry_table!(
    SRE_MATCH_PINS_T,
    SRE_MATCH_PINS_T_acc,
    HashMap<usize, std::sync::Weak<ap_obj::PyObject>>,
    "sre match-object address pins for MATCH_TABLE (same key set)"
);
registry_table!(
    CELL_BACKING_T,
    CELL_BACKING_T_acc,
    HashMap<usize, CellSlot>,
    "__closure__ cell storage (interp.rs thread_local DECLARATION MOVED HERE)"
);

registry_table!(
    CELL_BACKING_PINS_T,
    CELL_BACKING_PINS_T_acc,
    HashMap<usize, std::sync::Weak<ap_obj::PyObject>>,
    "E8 address pins for CELL_BACKING (same key set; interp.rs thread_local MOVED HERE)"
);
registry_table!(
    CELL_WRAPPER_CACHE_T,
    CELL_WRAPPER_CACHE_T_acc,
    HashMap<(u64, String), Gc<ap_obj::PyObject>>,
    "G5 __closure__ wrapper cache keyed (closure_slot, cell name) (interp.rs thread_local MOVED HERE)"
);
registry_table!(
    NAMED_BY_ADDR_T,
    NAMED_BY_ADDR_T_acc,
    HashMap<usize, String>,
    "obj-addr -> registered marker name dedupe (builtins_modules.rs fn-local thread_local)"
);
registry_table!(
    SLOT_STORAGE_T,
    SLOT_STORAGE_T_acc,
    HashMap<usize, HashMap<String, Value>>,
    "c018 slot storage: instance-addr -> {slot name -> value} for classes that ALSO \
     have an instance dict (slot members live outside __dict__, CPython semantics)"
);
// c018: keeps slot-carrying instances' registry entries pinned to the object
// lifetime (same pattern as CELL_BACKING_PINS_T).
registry_table!(
    SLOT_STORAGE_PINS_T,
    SLOT_STORAGE_PINS_T_acc,
    HashMap<usize, std::sync::Weak<ap_obj::PyObject>>,
    "c018 address pins for SLOT_STORAGE (same key set)"
);
registry_table!(
    MODULE_FRAME_CELLS_T,
    MODULE_FRAME_CELLS_T_acc,
    HashMap<(u64, String), CellSlot>,
    "module-frame cells (interp.rs thread_local DECLARATION MOVED HERE)"
);
registry_table!(
    CLASS_KWARGS_T,
    CLASS_KWARGS_T_acc,
    Vec<(String, Value)>,
    "class-body keyword staging (classes.rs thread_local)"
);
registry_table!(
    CURRENT_CLASS_NS_T,
    CURRENT_CLASS_NS_T_acc,
    Option<Gc<PyDict>>,
    "exec-in-class namespace (classes.rs thread_local)"
);
registry_table!(
    BRIDGE_SOURCE_T,
    BRIDGE_SOURCE_T_acc,
    String,
    "t-string raw-span source (ast_bridge.rs thread_local)"
);
registry_table!(
    RECURSIVE_REPR_T,
    RECURSIVE_REPR_T_acc,
    std::collections::HashSet<usize>,
    "s013: functools.recursive_repr active-instance ids (interp.rs process table)"
);

// ---------------------------------------------------------------------------
// Active handle (the seed point; replaced per in-process run).
// ---------------------------------------------------------------------------

static ACTIVE_INTERP: OnceLock<Mutex<Option<(InterpKey, Arc<Interpreter>)>>> = OnceLock::new();

fn active_slot() -> &'static Mutex<Option<(InterpKey, Arc<Interpreter>)>> {
    ACTIVE_INTERP.get_or_init(|| Mutex::new(None))
}

/// Seed/replace the active interpreter handle (run_module entry via
/// gcsupport::install). A second in-process run takes the table over —
/// the historical semantics of the thread_locals these tables replace.
pub fn set_active_interp(interp: &Arc<Interpreter>) {
    let key = interp_key(interp);
    let mut slot = active_slot().lock().unwrap();
    *slot = Some((key, interp.clone()));
}

/// The active interpreter key + handle. Panics outside a run (matches the
/// old thread_local `.expect("interpreter set for the run")` behavior).
pub fn active_interp() -> (InterpKey, Arc<Interpreter>) {
    active_slot()
        .lock()
        .unwrap()
        .clone()
        .expect("interpreter set for the run")
}

pub fn active_interp_opt() -> Option<(InterpKey, Arc<Interpreter>)> {
    active_slot().lock().unwrap().clone()
}

/// Explicit-interp variant: the key for a SPECIFIC interpreter (the census's
/// dual-handle fix — call sites that hold &Interpreter never guess).
pub fn interp_state_key(interp: &Arc<Interpreter>) -> InterpKey {
    interp_key(interp)
}

/// Run `f` against the active interpreter's slot value (clone-in/clone-out
/// for Copy-sized state; callers needing mutation use with_* variants).
///
/// No active handle (access before gcsupport::install seeds one — e.g.
/// builtins::install_builtins runs one statement before install): the call
/// lands on the scratch key 0, which every run retires. The old TLS tables
/// answered the same pre-run access with a fresh empty row, so this is the
/// behavior-identical fallback (an ACTIVE run never hits it).
pub fn with_active<T: Default, R>(
    table: &Mutex<HashMap<InterpKey, T>>,
    f: impl FnOnce(&T) -> R,
) -> R {
    let key = active_interp_opt().map(|(k, _)| k).unwrap_or(SCRATCH_KEY);
    let guard = table.lock().unwrap();
    let default_slot: T = T::default();
    f(guard.get(&key).unwrap_or(&default_slot))
}

pub fn with_active_mut<T: Default, R>(
    table: &Mutex<HashMap<InterpKey, T>>,
    f: impl FnOnce(&mut T) -> R,
) -> R {
    let key = active_interp_opt().map(|(k, _)| k).unwrap_or(SCRATCH_KEY);
    let mut guard = table.lock().unwrap();
    f(guard.entry(key).or_default())
}

/// Pre-run access key (see with_active). A real InterpKey is an allocation
/// address — never 0.
const SCRATCH_KEY: InterpKey = 0;

/// Drop the active interpreter's rows in every registry (run teardown —
/// the tables are keyed by payload address, which RECYCLES; leaving rows
/// behind would let a future run inherit this run's sys.modules, the
/// exact cross-run hazard the census named for SYS_PATH). Called from
/// gcsupport::uninstall at run_module exit.
pub fn retire_runtime_state(interp: &Arc<Interpreter>) {
    let key = interp_key(interp);
    let _ = SYS_MODULES_T_acc().lock().unwrap().remove(&key);
    let _ = SYS_PATH_T_acc().lock().unwrap().remove(&key);
    let _ = SYS_PATH_VIEW_T_acc().lock().unwrap().remove(&key);
    let _ = SYS_MODULES_VIEW_T_acc().lock().unwrap().remove(&key);
    let _ = BOOTSTRAP_SEEDED_T_acc().lock().unwrap().remove(&key);
    let _ = MODULE_CACHE_T_acc().lock().unwrap().remove(&key);
    let _ = NAMED_CALLABLES_T_acc().lock().unwrap().remove(&key);
    let _ = ATEXIT_FNS_T_acc().lock().unwrap().remove(&key);
    let _ = INTERNED_T_acc().lock().unwrap().remove(&key);
    let _ = SD_REGISTRY_T_acc().lock().unwrap().remove(&key);
    let _ = LRU_PENDING_T_acc().lock().unwrap().remove(&key);
    // Issue #97: the _abc accelerator rows (registry caches keyed by the
    // same recyclable interp address).
    crate::abc_mod::retire_abc_state(interp);
    let _ = LRU_STATE_T_acc().lock().unwrap().remove(&key);
    let _ = DOCS_T_acc().lock().unwrap().remove(&key);
    let _ = XPATH_OBJECTS_T_acc().lock().unwrap().remove(&key);
    let _ = RE_CACHE_T_acc().lock().unwrap().remove(&key);
    let _ = PAT_TABLE_T_acc().lock().unwrap().remove(&key);
    let _ = MATCH_TABLE_T_acc().lock().unwrap().remove(&key);
    let _ = SRE_MATCH_PINS_T_acc().lock().unwrap().remove(&key);
    let _ = CLASS_KWARGS_T_acc().lock().unwrap().remove(&key);
    let _ = CURRENT_CLASS_NS_T_acc().lock().unwrap().remove(&key);
    let _ = BRIDGE_SOURCE_T_acc().lock().unwrap().remove(&key);
    let _ = RECURSIVE_REPR_T_acc().lock().unwrap().remove(&key);
    let _ = NAMED_BY_ADDR_T_acc().lock().unwrap().remove(&key);
    // c018: slot-storage rows are keyed by OBJECT addresses inside the
    // per-interp row — dropping the interp row retires every instance's
    // entry with it (pins prevent reuse collisions within a run; the run
    // teardown is the bulk drain).
    let _ = SLOT_STORAGE_T_acc().lock().unwrap().remove(&key);
    let _ = SLOT_STORAGE_PINS_T_acc().lock().unwrap().remove(&key);
    // CELL_BACKING / MODULE_FRAME_CELLS / CELL_BACKING_PINS hold CellSlots
    // and Weak pins keyed by OBJECT addresses (not interp keys): dropping a
    // CellSlot can cascade into interpreter code that re-enters these
    // tables, so the detach runs AFTER every other table row is dropped and
    // the drops land OUTSIDE the locks (borrow-free-window discipline).
    let mut detached: Vec<crate::cell_slot::CellSlotHandle> = Vec::new();
    {
        let mut g = CELL_BACKING_T_acc().lock().unwrap();
        // One live interp per process: its whole row detaches at retire
        // (the inner map's keys are object addresses, which recycle —
        // the same cross-run hazard retire_runtime_state exists to clear).
        if let Some(row) = g.remove(&key) {
            for (_, slot) in row {
                detached.push(slot);
            }
        }
    }
    let _ = CELL_BACKING_PINS_T_acc().lock().unwrap().remove(&key);
    let _ = MODULE_FRAME_CELLS_T_acc().lock().unwrap().remove(&key);
    drop(detached);
    let mut slot = active_slot().lock().unwrap();
    if let Some((k, _)) = slot.as_ref() {
        if *k == key {
            *slot = None;
        }
    }
}

// The TlsRefCell import is retained for the accessor shims that still need
// thread-local scratch (LAST_MNF_NAME diagnostics — census class (a), not
// in the P3 list).
#[allow(dead_code)]
fn _tls_type_witness(_: &TlsRefCell<usize>) {}
