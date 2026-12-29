//! Issue #42: the PyInit-registration wall for dlopen'd BINARY extensions.
//!
//! Today the importer's `Found::Extension` arm dlopens torch/_C (all static
//! initializers run) and then consults the ce module registry — which only
//! source-shim extensions populate via `apx_register_module_init`. A real
//! wheel's `PyInit_<name>` export is never called, so no module object
//! materializes and the import dies with "loaded but has no registered
//! PyInit surface".
//!
//! CPython 3.14 flow this module mirrors (Python/dynload_shlib.c +
//! import.c `_PyImport_FindExtensionObject`):
//!   dlopen(path, RTLD_NOW|RTLD_LOCAL)
//!   -> dlsym(handle, "PyInit_" + shortname)   [PEP 489: shortname =
//!      everything after the last '.']
//!   -> call it
//!      * returns a PyModuleDef*-shaped object => MULTI-phase init
//!        (PyModuleDef_Init returned the raw def): create via
//!        PyModule_FromDefAndSpec semantics, then walk m_slots and run
//!        Py_mod_create / every Py_mod_exec slot,
//!      * returns a module handle minted by OUR PyModule_Create2 =>
//!        SINGLE-phase init (module_create already registered the ns +
//!        method table; exec is the create itself),
//!   -> the module lands in the ce module registry; ap-run's importer
//!      seam (native_ce_module / finish_module) converts it to the
//!      runtime module Value and inserts sys.modules.
//!
//! THE CONVERSION GAP (the layout hazard this module must characterize):
//! a binary wheel's static PyModuleDef is laid out with CPython's FULL
//! PyModuleDef (Python 3.14, arm64):
//!   offset 0   PyModuleDef_Base m_base (ob_refcnt, ob_type, ob_size,
//!              m_init, m_index, m_copy — 40 bytes)
//!   offset 40  const char* m_name
//!   offset 48  const char* m_doc
//!   offset 56  Py_ssize_t m_size
//!   offset 64  PyMethodDef* m_methods
//!   offset 72  PyModuleDef_Slot* m_slots
//!   offset 80  traverse/clear/free fn pointers
//! while OUR apx header's PyModuleDef is the 4-field struct (m_name at
//! offset 0, m_methods at 24) — extensions compiled against OUR header via
//! `antipythony build-ext` (geom, pydantic_core) use THAT layout, and
//! `api::module_create` reads offsets 0/24. So PyInit returns land in TWO
//! dialects and `module_create` cannot read the CPython-layout def
//! directly (offset 0 is the ob_refcnt word — reading it as a char* would
//! fault on the m_base header).
//!
//! The discriminator is safe on both dialects: OUR minted handles are
//! `CeObject { ob_refcnt: isize, ob_type: CeKind, payload }` — ob_type
//! (CeKind) is a tiny discriminant (0..=17) at offset 8; a CPython def's
//! ob_type word holds a real heap/binary address (> 2^32) and ob_refcnt a
//! small live count (1..=huge but never isize::MAX). We accept the
//! CeObject dialect ONLY when ob_type reads as a valid small CeKind AND
//! the payload borrow succeeds; everything else is treated as a
//! CPython-layout PyModuleDef and converted through the def-walk face.
//!
//! [unsafe-ok: FFI over dlopen'd extension init functions — dlsym-cast to
//! the PyInit C signature per extension convention; all raw derefs are
//! guarded by the documented CeObject/PyModuleDef layout discriminators;
//! per-repo gate this file carries the [unsafe-ok] tag for every FFI line]

use std::ffi::{c_char, c_int, CStr, CString};
use std::sync::Mutex;
use std::sync::OnceLock;

use ap_obj::value::Value;

use crate::ffi_types::PyObjPtr;
use crate::state::{CeHandle, CeKind};

/// PyModuleDef_Base size on CPython 3.14 arm64 (probed: 6 pointers/words).
const CPYTHON_MODULEDEF_BASE_SIZE: usize = 40;
/// offsetof(PyModuleDef, m_name) under the CPython full layout.
const CPYTHON_OFF_M_NAME: usize = CPYTHON_MODULEDEF_BASE_SIZE; // 40
/// offsetof(PyModuleDef, m_methods).
const CPYTHON_OFF_M_METHODS: usize = CPYTHON_OFF_M_NAME + 24; // 64
/// offsetof(PyModuleDef, m_slots).
const CPYTHON_OFF_M_SLOTS: usize = CPYTHON_OFF_M_METHODS + 8; // 72

/// PyModuleDef_Slot layout: { int slot; void *pfunc; } = 16 bytes/row.
const CPY_MOD_CREATE: c_int = 1; // Py_mod_create (moduleobject.h:74)
const CPY_MOD_EXEC: c_int = 2; // Py_mod_exec (moduleobject.h:75)
const CPY_MOD_MULTI_INTERP: c_int = 3; // Py_mod_multiple_interpreters (>=3.12)
const CPY_MOD_GIL: c_int = 4; // Py_mod_gil (>=3.13)
/// `_Py_mod_LAST_SLOT` (moduleobject.h): ids outside 1..=4 are unknown.
const CPY_MOD_LAST_SLOT: c_int = 4;

/// The dlopen'd-image record: module short name -> dl handle, so the
/// importer's post-dlopen face can dlsym the init without reopening.
static DL_INIT_TABLE: OnceLock<Mutex<Vec<DlInitEntry>>> = OnceLock::new();

struct DlInitEntry {
    /// The dlopen'd absolute path (dedupe key).
    path: String,
    /// The raw dlopen handle (kept open for process lifetime — CPython
    /// never dlcloses an extension either).
    _handle: usize,
}

fn dl_init_table() -> &'static Mutex<Vec<DlInitEntry>> {
    DL_INIT_TABLE.get_or_init(|| Mutex::new(Vec::new()))
}

/// Short module name per PEP 489: everything after the last dot
/// (`torch._C` -> `_C`; bare `geom` -> `geom`).
pub fn short_name(full: &str) -> &str {
    full.rsplit('.').next().unwrap_or(full)
}

/// The PyInit_ symbol for a module name (PEP 489 face).
pub fn pyinit_symbol(full: &str) -> String {
    format!("PyInit_{}", short_name(full))
}

// ---------------------------------------------------------------------------
// The two-dialect discriminator
// ---------------------------------------------------------------------------

/// Is `p` a handle minted by OUR state layer (the CeObject dialect)?
fn is_own_handle(p: usize) -> bool {
    if p == 0 {
        return false;
    }
    // The registry route: a single-phase init ran OUR PyModule_Create2,
    // which pushed a ModuleRecord whose handle IS the return value — so
    // membership in the module registry is an exact, deref-free
    // discriminator (no payload read on a possibly-foreign pointer).
    crate::api::module_registry()
        .lock()
        .unwrap_or_else(|p2| p2.into_inner())
        .iter()
        .any(|m| m.handle == p)
}

/// Is `def` a CPython-layout PyModuleDef (m_name at +40, readable)?
// SAFETY: the candidate pointer is the PyInit return; the +40 read is
// guarded by the non-null check, and a NULL m_name fails the gate.
fn is_cpython_layout_def(def: usize) -> bool {
    if def == 0 {
        return false;
    }
    let name_ptr =
        // SAFETY: def is a PyModuleDef pointer from a successfully dlopen'd image
        // (RTLD_NOW — the whole image is mapped); m_name word read at its ABI offset.
        unsafe { std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME) as *const u64) } as usize;
    if name_ptr < 4096 {
        return false;
    }
    // SAFETY: name_ptr passed the non-null page guard; m_name is a static
    // NUL-terminated string per the PyModuleDef contract.
    let name = unsafe { CStr::from_ptr(name_ptr as *const c_char) };
    !name.to_bytes().is_empty()
}

// ---------------------------------------------------------------------------
// The CPython-layout def walk (module-create from a foreign def)
// ---------------------------------------------------------------------------

/// Install the CPython-layout def's method table into the freshly created
/// module handle. Mirrors api::module_create's walk, at the CPython
/// offsets. Returns () best-effort: an unreadable table leaves the module
/// method-free (the conversion gap is reported by the caller's trace).
// SAFETY: def passed is_cpython_layout_def; m_methods is NULL or a
// NULL-terminated PyMethodDef array (the PyModuleDef contract).
unsafe fn install_methods_cpython_layout(h: CeHandle, def: usize) {
    // SAFETY: def passed is_cpython_layout_def — m_methods lies inside the
    // mapped image; NULL handled immediately below.
    let methods = unsafe { std::ptr::read_unaligned((def + CPYTHON_OFF_M_METHODS) as *const u64) }
        as *const crate::api::ApxCMethodDef;
    if methods.is_null() {
        return;
    }
    let mut md = methods;
    // Bounded walk: a corrupt table cannot spin forever (4096-row cap —
    // T5-R42: the old 64-row cap TRUNCATED numpy's _multiarray_umath
    // method table at frompyfunc (idx 63 of 76), leaving _make_extobj
    // through _unique_hash (incl. _get_madvise_hugepage — the import
    // numpy/_core/multiarray.py:20 fails on) unregistered; 64 rows is
    // NOT generous for real CPython extension tables).
    for _ in 0..4096 {
        if (*md).ml_name.is_null() {
            break;
        }
        let mn = CStr::from_ptr((*md).ml_name).to_string_lossy().into_owned();
        if let Some(meth) = (*md).ml_meth {
            // T5-R45: def-row ABI dump under trace (the diagnostic that
            // proved set_typeDict's own parse manufactured the 14-arg text
            // — flags 0x1 METH_VARARGS with meth=Some(...) per row).
            if std::env::var_os("APX_CE_TRACE").is_some() {
                let flags = (*md).ml_flags;
                let special = flags & !1i32 != 0 || flags & 1i32 == 0;
                if special
                    || mn == "set_typeDict"
                    || mn == "array"
                    || mn == "copyto"
                    || mn == "frombuffer"
                {
                    eprintln!(
                        "[r45] def {mn}: flags={flags:#x} meth={:?}",
                        (*md).ml_meth.map(|f| f as usize)
                    );
                }
            }
            crate::api::module_add_function(h, &mn, (*md).ml_flags, meth);
        }
        md = md.add(1);
    }
}

/// Walk the CPython-layout m_slots table with CPython 3.14 semantics
/// (gh #444, truth table probed on /opt/homebrew/bin/python3.14 3.14.7 —
/// see tests/ce-s1/mphase_truth_probe.py):
///
/// PHASE 1 (validate, no calls — CPython validates during
/// PyModule_FromDefAndSpec2 *before* any slot function runs):
///   * slot id < 0 or > 4  -> SystemError "module %s uses unknown slot ID %i"
///   * duplicate create / multiple-interpreters / gil rows -> SystemError
///     "module %s has multiple create slots" /
///     "module %s has more than one 'multiple interpreters' slots" /
///     "module %s has more than one 'gil' slot"
///   (slot *values* are never range-checked: negative multi-interp/gil
///    sentinels import OK — probed, mphasezneg/mphasaneg both succeed.)
/// PHASE 2 (run):
///   * Py_mod_create, when present: CPython calls
///     PyObject *(*create)(PyObject *spec, PyModuleDef *def) and USES the
///     returned object as the module; a NULL return with no exception set is
///     SystemError "creation of module %s failed without setting an
///     exception" (probed: mphasece). We mint our own layout module before
///     the walk (spec is not modeled), so a create that returns NULL with no
///     error reproduces CPython's failure; a create returning an own handle
///     is recorded (trace) and exec continues against the minted module
///     (recorded divergence — the minted handle is the only object our
///     registry can key).
///   * EVERY Py_mod_exec runs, in table order, as
///     `int (*)(PyObject *module)` — EXACTLY ONE ARG (moduleobject.c
///     exec_dynamic; the old seam transmuted a 2-arg fn and passed a dummy
///     0, an ABI lie even though arm64 hides it), against the REAL-layout
///     module block (mint_layout_module — ob_type + md_dict head words are
///     populated so C-internal derefs like PyModule_GetState see a genuine
///     PyModuleObject face).
///     rc != 0 WITH an error state   -> propagate (class, msg) (CPython:
///                                        the slot's exception propagates)
///     rc != 0 WITHOUT an error state -> SystemError "execution of module
///                                        %s failed without setting an
///                                        exception" (probed: mphasefail)
///     rc == 0 with a NEWLY-set error state -> SystemError "execution of
///                                        module %s raised unreported
///                                        exception" (only errors that
///                                        appeared during THIS slot count;
///                                        pre-existing stale state from
///                                        bridge probes is not misreported)
// SAFETY: def passed is_cpython_layout_def; m_slots is NULL or a
// {slot, pfunc} array terminated by slot==0 (the PyModuleDef contract).
unsafe fn run_slots_cpython_layout(h: CeHandle, def: usize) -> Result<(), (String, String)> {
    let slots =
        // SAFETY: def passed is_cpython_layout_def — m_slots lies inside the mapped
        // image; 0 (absent) handled below.
        unsafe { std::ptr::read_unaligned((def + CPYTHON_OFF_M_SLOTS) as *const u64) } as usize;
    if slots == 0 {
        return Ok(());
    }
    let name = {
        // SAFETY: def passed is_cpython_layout_def (m_name readable at +40).
        let name_ptr = unsafe {
            std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME) as *const u64) as *const c_char
        };
        // SAFETY: m_name is a static NUL-terminated string per the contract.
        unsafe { CStr::from_ptr(name_ptr) }
            .to_string_lossy()
            .into_owned()
    };
    // PyModuleDef_Slot = { int slot; void *pfunc; } — 16-byte stride.
    // Bounded row scan (64 rows — real defs carry <= ~10 slot rows).
    let collect = |rows: &mut Vec<(c_int, usize)>| -> Result<(), (String, String)> {
        let mut row = slots;
        for _ in 0..64 {
            // SAFETY: row walks the mapped, NULL-terminated PyModuleDef_Slot array
            // (16-byte stride) with a 64-row bound; the c_int slot word is in bounds.
            let slot_id = unsafe { *((row) as *const c_int) };
            if slot_id == 0 {
                return Ok(());
            }
            // SAFETY: same bounded walk; +8 is the pfunc word of the current slot row.
            let pfunc = unsafe { std::ptr::read_unaligned((row + 8) as *const u64) } as usize;
            rows.push((slot_id, pfunc));
            row += 16;
        }
        // Unterminated table: stop scanning (CPython would fault here; we
        // proceed with what we collected rather than walk off the mapping).
        Ok(())
    };
    // ---- PHASE 1: validation pass (no slot calls) ----
    let mut rows: Vec<(c_int, usize)> = Vec::new();
    collect(&mut rows)?;
    let mut seen_create = false;
    let mut seen_multi = false;
    let mut seen_gil = false;
    for (slot_id, _) in &rows {
        match *slot_id {
            CPY_MOD_CREATE => {
                if seen_create {
                    return Err((
                        "SystemError".to_string(),
                        format!("module {name} has multiple create slots"),
                    ));
                }
                seen_create = true;
            }
            CPY_MOD_EXEC => {}
            CPY_MOD_MULTI_INTERP => {
                if seen_multi {
                    return Err((
                        "SystemError".to_string(),
                        format!("module {name} has more than one 'multiple interpreters' slots"),
                    ));
                }
                seen_multi = true;
            }
            CPY_MOD_GIL => {
                if seen_gil {
                    return Err((
                        "SystemError".to_string(),
                        format!("module {name} has more than one 'gil' slot"),
                    ));
                }
                seen_gil = true;
            }
            // gh #444 gap (c): CPython hard-errors on ids outside
            // 1..=_Py_mod_LAST_SLOT; the old walk's `_ => {}` silently
            // tolerated them, mis-initializing a future-slot wheel.
            other => {
                debug_assert!(other > CPY_MOD_LAST_SLOT || other < 0);
                return Err((
                    "SystemError".to_string(),
                    format!("module {name} uses unknown slot ID {other}"),
                ));
            }
        }
    }
    // ---- PHASE 2: run pass ----
    for (slot_id, pfunc) in rows {
        match slot_id {
            CPY_MOD_CREATE => {
                if pfunc != 0 {
                    // CPython: PyObject *(*create)(PyObject *spec, PyModuleDef *def)
                    let f: unsafe extern "C" fn(usize, usize) -> usize = std::mem::transmute(pfunc);
                    // Stale error state from earlier bridge probes is not
                    // this slot's (t5-scalar R40 lesson).
                    let had_err = crate::state::err_peek().is_some()
                        || crate::exports_errtb::errtb_peek().is_some();
                    // spec is not modeled by this seam (we mint the module
                    // ourselves); CPython passes the real ModuleSpec.
                    let made = f(0, def);
                    if made == 0 {
                        // create returned NULL. Propagate an error the
                        // create ITSELF set; otherwise CPython's
                        // SystemError (probed: mphasece).
                        let own_err = if had_err {
                            None
                        } else {
                            crate::state::err_take().or_else(|| {
                                crate::exports_errtb::errtb_peek().map(|(c, m)| {
                                    crate::exports_errtb::errtb_clear();
                                    (c, m)
                                })
                            })
                        };
                        if had_err {
                            crate::state::err_clear();
                            crate::exports_errtb::errtb_clear();
                        }
                        return match own_err {
                            Some((class, msg)) => Err((class, msg)),
                            None => Err((
                                "SystemError".to_string(),
                                format!(
                                    "creation of module {name} failed without setting an exception"
                                ),
                            )),
                        };
                    }
                    // Recorded divergence (enum §5.1): a create returning its
                    // OWN module object would be THE module in CPython; our
                    // registry keys the minted handle, so exec continues
                    // against the mint (trace-visible).
                    //
                    // gh #600 R57 — THE SELF-IMPORT ANCHOR: numpy's compiled
                    // multi-phase modules (all of them: _multiarray_umath,
                    // _umath_linalg, lapack_lite) run the generated
                    // _import_array() inside the exec slot, which is
                    // PyImport_ImportModule(<this module's own dotted name>)
                    // + GetAttr(_ARRAY_API) + PyCapsule_IsValid. CPython
                    // answers that import from sys.modules — the loader
                    // inserted the partial module BEFORE the def exec. Our
                    // seam inserts sys.modules only AFTER dlopen_and_run_
                    // pyinit returns, so the self-import falls through to
                    // the dotted file finder and returns a FRESH module
                    // whose ns has no _ARRAY_API (or, pre-R56, re-entered
                    // PyInit). Anchor the create slot's return: register it
                    // in the ce module registry under BOTH the full name
                    // and the def name, so the in-exec self-import hits the
                    // registry and PyModule_GetDict sees the exec-time rows.
                    if made != 0 {
                        let def_name_self = registry_name_of_handle(made as CeHandle)
                            .unwrap_or_else(|| name.to_string());
                        {
                            let mut tab = crate::api::module_registry()
                                .lock()
                                .unwrap_or_else(|p| p.into_inner());
                            let mk = |m: &mut Vec<crate::api::ModuleRecord>, n: &str, h: usize| {
                                if !m.iter().any(|r| r.name == n) {
                                    m.push(crate::api::ModuleRecord {
                                        name: n.to_string(),
                                        handle: h,
                                    });
                                }
                            };
                            mk(&mut tab, &name, made as usize);
                            if def_name_self != name {
                                mk(&mut tab, &def_name_self, made as usize);
                            }
                        }
                        if std::env::var_os("APX_CE_TRACE").is_some() {
                            eprintln!(
                                "[r57] create slot: self-import anchor registered {name} (def {def_name_self})"
                            );
                        }
                    }
                    if std::env::var_os("APX_CE_TRACE").is_some() {
                        eprintln!(
                            "[gh444] create slot for {name} returned {made:#x}; exec continues on mint {:x}",
                            h as usize
                        );
                    }
                }
            }
            CPY_MOD_EXEC => {
                if pfunc != 0 {
                    // gh #600 R80 — the exec-slot census: print the per-name
                    // run count at every exec invocation (env-gated). A count
                    // > 1 names a re-exec (the wrong-class descr handoff is
                    // a second set_typeinfo pass).
                    if std::env::var_os("APX_CE_R80_TRACE").is_some() {
                        let c = exec_slot_count(&name);
                        eprintln!("[r80] execslot {name} run={c}");
                    }
                    // gh #444 gap (a): the Py_mod_exec ABI is
                    // `int (*)(PyObject *module)` — ONE argument. The old
                    // seam transmuted `fn(PyObjPtr, c_int)` and passed a
                    // dummy 0: an ABI lie arm64 hides but that silently
                    // mis-reads a real arg on other ABIs and misdocuments
                    // the contract for every future slot consumer.
                    let f: unsafe extern "C" fn(PyObjPtr) -> c_int = std::mem::transmute(pfunc);
                    // gh #189 lesson: read BOTH machines — the rich ERRTB
                    // AND the S0 state (PyErr_SetString writes only S0).
                    // Errors that existed BEFORE this slot are not this
                    // slot's responsibility (bridge-internal probes can
                    // leave stale state — t5-scalar R40 note).
                    let pre_err =
                        || crate::exports_errtb::errtb_peek().or_else(crate::state::err_peek);
                    let pre = pre_err().is_some();
                    // gh #600 R88 — TRANSIENT census: dump BEFORE the exec
                    // slot runs (InitializeCasts executes inside it; the
                    // pre-state of the metas is what the walk READS) +
                    // THE FIX WIRE (the per-meta casting dict must exist
                    // before the first PyDict_GetItemRef/Contains/SetItem
                    // inside InitializeCasts — post-exec is too late for
                    // the importing process itself).
                    if name.contains("multiarray_umath") {
                        crate::r88_census_face::run();
                        crate::state::wire_proto_tnum_seed();
                        // gh #600 R89 — the per-family +0x3b0 seed at the
                        // PRE-EXEC seam (the wrap-mint metas exist by the
                        // time a SECOND exec slot runs; on the first slot
                        // the census shows the shared shell — the face
                        // self-gates on pointer-class words and is inert).
                        // gh #600 R90 A/B VERDICT: the cfloat repair is NOT
                        // at this seam — the pre-exec repair replaced
                        // numpy's PRE-WRAP word (an A/B-proven HARMFUL
                        // store: the failure moved earlier). The repair
                        // runs at the EXEC-FAIL seam only (numpy writes
                        // the odd pointer DURING the exec slot).
                        let seeded_pre = crate::state::wire_meta_tnum_seeds();
                        if std::env::var_os("APX_CE_R89_TRACE").is_some() {
                            eprintln!("[r89] pre-exec tnum seed: {seeded_pre} metas");
                        }
                        let seeded = crate::state::wire_meta_dt_slots_seed();
                        if std::env::var_os("APX_CE_R88_TRACE").is_some() {
                            eprintln!("[r88] pre-exec dt_slots seed: {seeded} metas");
                        }
                        let wired = crate::state::wire_meta_casting_dicts();
                        if std::env::var_os("APX_CE_R88_TRACE").is_some() {
                            eprintln!("[r88] pre-exec casting-dict wire: {wired} metas");
                        }
                        // gh #600 R91 — the WRITER-NAMED CFLOAT FIX at the
                        // PRE-EXEC seam (slot >= 2: the wrap-mint metas
                        // exist by then; the census proves the broken
                        // block presents). Self-gates to one store.
                        if std::env::var_os("APX_CE_R91_CFLOATFIX").is_some() {
                            crate::r91_note_face::repair_cfloat_cell();
                        }
                    }
                    let rc = f(h as PyObjPtr);
                    if rc != 0 {
                        // Consume the error either machine holds (S0
                        // authoritative; the old debug face's peek chain).
                        let taken = crate::state::err_take().or_else(|| {
                            crate::exports_errtb::errtb_peek().map(|(c, m)| {
                                crate::exports_errtb::errtb_clear();
                                (c, m)
                            })
                        });
                        if std::env::var_os("APX_CE_TRACE").is_some() {
                            let peek = taken
                                .as_ref()
                                .map(|(c, m)| format!("{c}: {m}"))
                                .unwrap_or_else(|| "<no error state>".to_string());
                            eprintln!("[gh189] exec slot rc!=0: {peek}");
                        }
                        // CPython (moduleobject.c exec_dynamic): rc != 0
                        // WITH an exception propagates it; WITHOUT, it is
                        // SystemError "execution of module %s failed
                        // without setting an exception" (probed: mphasefail).
                        return match taken {
                            Some((class, msg)) => Err((class, msg)),
                            None => Err((
                                "SystemError".to_string(),
                                format!("execution of module {name} failed without setting an exception"),
                            )),
                        };
                    }
                    // rc == 0 but the slot LEFT a new error pending: CPython
                    // raises SystemError "... raised unreported exception"
                    // (moduleobject.c, _PyErr_FormatFromCause). Only fires
                    // when the state appeared DURING this slot.
                    if !pre && pre_err().is_some() {
                        let (class, msg) = crate::state::err_take()
                            .or_else(crate::exports_errtb::errtb_peek)
                            .unwrap_or_else(|| ("Error".to_string(), String::new()));
                        if std::env::var_os("APX_CE_TRACE").is_some() {
                            eprintln!("[gh444] exec slot rc==0 unreported: {class}: {msg}");
                        }
                        return Err((
                            "SystemError".to_string(),
                            format!("execution of module {name} raised unreported exception"),
                        ));
                    }
                }
            }
            // Py_mod_multiple_interpreters / Py_mod_gil: advisory metadata —
            // CPython records them (validated for duplicates in phase 1,
            // values NOT range-checked: negative sentinels import fine,
            // probed). Single-interpreter hosting makes them inert here.
            _ => {}
        }
    }
    // gh #600 R69 — THE POST-EXEC CONVERTER-BAND WARM (the Stop-A fix).
    // This line runs after EVERY Py_mod_exec slot of this module has
    // completed: numpy's own legacy wrap (the writer whose stores the R63
    // writable per-family copy exists to absorb) has fully run, and every
    // later converter query / IsSubtype gate / descr walk happens AFTER
    // module init returns. Warm the memoized writable per-family descr
    // copies for the whole numeric band HERE so the fresh-process FIRST
    // crossing (`_sanity_check`'s empty(dtype=float32)) finds the memo
    // hot — the cold memo is exactly the named Stop-A author (the dtype
    // slot keeps Py_None, NewFromDescr_int walks NULL+0x50). Idempotent,
    // probe-first (band tag gate), env-gated with the face set.
    if name.contains("multiarray_umath") {
        // gh #600 R86 — TRANSIENT census (stripped before merge): dump the
        // static band descrs' meta type_nums at the post-exec seam.
        crate::r86_census_face::run();
        // gh #600 R87 — TRANSIENT census: dump the f-table chains
        // ([meta+0x3a8], word0, +0x28, +0x30, +0x3c8) for all 24 metas.
        crate::r87_ftable::run();
        // gh #600 R88 — TRANSIENT census: the @0xe9914 per-pair loop's
        // inputs (leg type_nums + the [meta+0x68] dedupe dict word).
        crate::r88_census_face::run();
        // gh #600 R88 — THE FIX: wire the per-meta casting-impl dict at
        // [meta+0x68] (the named NULL source; gated APX_CE_R88_CASTDICT).
        {
            let wired = crate::state::wire_meta_casting_dicts();
            if std::env::var_os("APX_CE_R88_TRACE").is_some() {
                eprintln!("[r88] post-exec casting-dict wire: {wired} metas");
            }
        }
        // gh #600 R91 — THE WRITER-NAMED CFLOAT FIX at the POST-EXEC
        // seam (the seam that runs between the wrap band and the NEXT
        // exec slot's InitializeCasts; the R90 census proves the
        // broken block presents here). The IsSubtype seam does NOT
        // cross in the faces-ON posture (R91 live count: 0).
        if std::env::var_os("APX_CE_R91_CFLOATFIX").is_some() {
            crate::r91_note_face::repair_cfloat_cell();
        }
        crate::state::warm_all_family_descr_copies();
    }
    Ok(())
}

/// gh #600 R80 — the per-name exec-slot counter (the re-exec verdict for
/// the wrong-class descr handoff; the R79 brief's descr-slot-writer probe).
pub fn exec_slot_count(name: &str) -> usize {
    let mut m = EXEC_SLOT_COUNTS
        .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let c = m.entry(name.to_string()).or_insert(0usize);
    *c += 1;
    *c
}

static EXEC_SLOT_COUNTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, usize>>,
> = std::sync::OnceLock::new();

/// Create the module for a CPython-layout def: mint OUR module handle,
/// install __name__/__doc__ from the def fields, register it in the
/// module registry under the DEF's m_name (the registry key the importer
/// seam consults), then install methods + run slots.
/// Returns the handle or Err(class, msg).
pub fn module_from_cpython_def(def: usize) -> Result<CeHandle, (String, String)> {
    if !is_cpython_layout_def(def) {
        return Err((
            "ImportError".to_string(),
            format!("PyInit returned an unreadable module def at {def:#x}"),
        ));
    }
    // SAFETY: the def passed the layout gate; the three reads are the
    // documented CPython PyModuleDef field offsets (arm64 3.14).
    let (name, m_doc) = unsafe {
        let name_ptr =
            std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME) as *const u64) as *const c_char;
        let doc_ptr =
            std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME + 8) as *const u64) as *const c_char;
        let n = CStr::from_ptr(name_ptr).to_string_lossy().into_owned();
        let d = if doc_ptr.is_null() {
            None
        } else {
            Some(CStr::from_ptr(doc_ptr).to_string_lossy().into_owned())
        };
        (n, d)
    };
    // gh #444 gap (c): CPython's PyModule_FromDefAndSpec2 rejects a
    // multiphase def (m_slots != NULL — the caller's precondition to
    // reach this fn) whose m_size is negative:
    // `SystemError: module %s: m_size may not be negative for
    // multi-phase initialization` (probed: mphasemi). The old seam
    // silently tolerated the illegal def and skipped the state alloc.
    // SAFETY: def passed is_cpython_layout_def (m_size at +56 in-bounds).
    let m_size_precheck: isize =
        unsafe { std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME + 16) as *const isize) };
    if m_size_precheck < 0 {
        return Err((
            "SystemError".to_string(),
            format!("module {name}: m_size may not be negative for multi-phase initialization"),
        ));
    }
    let ns = ap_obj::dict::PyDict::new();
    let _ = ns.set(
        ap_obj::value::Value::Str(ap_obj::value::PyString::new("__name__")),
        ap_obj::value::Value::Str(ap_obj::value::PyString::new(name.clone())),
    );
    let _ = ns.set(
        ap_obj::value::Value::Str(ap_obj::value::PyString::new("__doc__")),
        ap_obj::value::Value::Str(ap_obj::value::PyString::new(m_doc.unwrap_or_default())),
    );
    // T5 pyfunc round-2b: the C-face module token IS a PyModuleObject
    // block (pybind's module_ ctor PyModule_Check walks ob_type as a
    // pointer); the CeObject payload rides after the head.
    let h = crate::exports_pyfunc::mint_layout_module(&name, ns);
    crate::api::module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(crate::api::ModuleRecord {
            name: name.clone(),
            handle: h as usize,
        });
    // gh #110 (CE-11): every error path after the registration push must
    // roll the transaction back, or a failed import leaves a half-minted
    // module registered — the retry takes the already-registered fast path
    // and returns it WITHOUT re-running PyInit/exec. Shared rollback for the
    // state-alloc / install / exec error arms below.
    let rollback = |h: usize, name: &str| {
        crate::api::module_registry()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|r| r.handle != h);
        crate::api::module_states()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&h);
        let _ = name;
    };
    // gh #107 (CE-08): PEP 489 multiphase modules with m_size >= 0 own a
    // per-module C state buffer (the exec slot initializes it through
    // PyModule_GetState). The single-phase route (api::module_create)
    // allocates + registers this buffer; the multiphase route silently
    // skipped it, so a standard Py_mod_exec callback dereferencing
    // ((State *)PyModule_GetState(m))->field crashed on NULL while the
    // exported GetState promised the buffer. Mirror module_create's
    // dialect-b shape: m_size at CPython offset +56, zeroed allocation
    // leaked for process lifetime (ce handles are never freed), keyed by
    // the minted module handle so PyModule_GetState resolves exactly.
    // Fail closed: a NULL allocation is a MemoryError, not a module that
    // exec will crash on.
    // SAFETY: def passed is_cpython_layout_def (m_name at +40 is a live
    // static string), so +56 is in-bounds static memory.
    let m_size: isize =
        unsafe { std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME + 16) as *const isize) };
    if m_size >= 0 {
        // m_size == 0 is legal in the def (a zero-length state slot):
        // allocate a minimal 8-byte block — alloc_zeroed(size 0) is UB —
        // while recording the def's declared size for GetState semantics.
        let alloc_len = if m_size == 0 { 8 } else { m_size as usize };
        let buf = unsafe {
            std::alloc::alloc_zeroed(
                std::alloc::Layout::from_size_align(alloc_len, 8)
                    .unwrap_or_else(|_| std::alloc::Layout::from_size_align(8, 8).unwrap()),
            )
        };
        if buf.is_null() {
            rollback(h as usize, &name);
            return Err((
                "MemoryError".to_string(),
                format!("extension '{name}': module state allocation (m_size={m_size}) failed"),
            ));
        }
        crate::api::module_states()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(h as usize, (buf as usize, m_size as usize));
    }
    // SAFETY: the def passed the layout gate (the two fns re-check via
    // the contract offsets).
    unsafe {
        install_methods_cpython_layout(h, def);
    }
    // SAFETY: def passed is_cpython_layout_def above — the callee's precondition
    // (mapped def, NULL-terminated slots) holds.
    if let Err(err) = unsafe { run_slots_cpython_layout(h, def) } {
        // gh #600 R86 — TRANSIENT census (stripped before merge): the exec
        // slot FAILED (this is the numeric_cast TypeError exit) — dump the
        // static band descrs' meta type_nums exactly as InitializeCasts
        // left them.
        crate::r86_census_face::run();
        // gh #600 R87 — TRANSIENT census: the f-table chain dump at the
        // exec-FAIL seam (the numeric_cast wall's exit).
        crate::r87_ftable::run();
        // gh #600 R88 — TRANSIENT census: the same @0xe9914 input dump at
        // the exec-FAIL seam (the numeric_cast wall's exit).
        crate::r88_census_face::run();
        // gh #600 R89 — THE PER-FAMILY +0x3b0 SEED at the exec-FAIL seam:
        // the wrap-mint metas carry pointer-class type_nums HERE (the
        // A/B proof state) — seed them per-family from descr+0x1c before
        // the import machinery retries anything that reads them.
        {
            let seeded = crate::state::wire_meta_tnum_seeds();
            if std::env::var_os("APX_CE_R89_TRACE").is_some() {
                eprintln!("[r89] exec-fail tnum seed: {seeded} metas");
            }
        }
        // gh #600 R88 — the fix wire at the exec-FAIL seam too (the wall's
        // exit dumps the state exactly as InitializeCasts left it).
        {
            let wired = crate::state::wire_meta_casting_dicts();
            if std::env::var_os("APX_CE_R88_TRACE").is_some() {
                eprintln!("[r88] exec-fail casting-dict wire: {wired} metas");
            }
        }
        // gh #600 R90 — THE CFLOAT-WRAP REPAIR at the EXEC-FAIL seam: kept
        // as a diagnostic fallback (the live A/B: the wall persists — the
        // second exec's wrap re-writes the odd pointer before its own
        // InitializeCasts). The live repair moved to the mid-exec
        // PyType_IsSubtype seam (below, R88's own hook pattern).
        {
            let r90 = crate::r90_cfloat_face::repair_cfloat_wrap();
            if std::env::var_os("APX_CE_R90_TRACE").is_some() {
                eprintln!("[r90] exec-fail cfloat repair: {r90} pointers");
            }
        }
        rollback(h as usize, &name);
        // gh #444: propagate the slot's own (class, msg) — CPython raises
        // the exec slot's exception / SystemError verbatim, not a wrapped
        // ImportError ("exec slot failed" was the pre-leaf text).
        return Err(err);
    }
    Ok(h)
}

// ---------------------------------------------------------------------------
// The dlopen+dlsym face (the importer's post-dlopen PyInit registration)
// ---------------------------------------------------------------------------

/// dlopen `path` and run its `PyInit_<shortname>` export, converting the
/// return through BOTH dialects (own-handle single-phase; CPython-layout
/// def multi-phase). The module lands in the ce module registry keyed by
/// the FULL module name when it differs from the def name (nested/dotted
/// imports like `torch._C` register under `_C` from the def; the caller
/// re-keys with `register_module_under`).
/// Returns Ok(()) with the module registered, or Err(class, msg).
pub fn dlopen_and_run_pyinit(path: &str, module_name: &str) -> Result<(), (String, String)> {
    // gh #600 R79 — THE EARLY FAULT CATCHER (env APX_CE_R79_FAULTPC). The
    // R29/R30 catcher installs at the identity-pack seam — AFTER exec — so
    // a wrap-band SIGSEGV inside set_typeinfo dies with NO handler output
    // (the FULL-posture RC=139 produced zero diagnostics this round). This
    // arm installs the same-shaped handler at the LAST SEAM BEFORE PyInit,
    // prints pc/far/x21-class registers, and restores SIG_DFL (the process
    // still dies with its true signal). One run names the faulting descr.
    if module_name.contains("multiarray_umath") && std::env::var_os("APX_CE_R79_FAULTPC").is_some()
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static INSTALLED: AtomicBool = AtomicBool::new(false);
        if !INSTALLED.swap(true, Ordering::SeqCst) {
            unsafe extern "C" fn r79_fault_handler(
                signum: i32,
                _info: *mut libc::siginfo_t,
                uctx: *mut libc::c_void,
            ) {
                // The R30-pinned mcontext64 offsets: far@0x0 esr@0x8
                // x[0]@0x10+i*8 fp@0xF8 lr@0x100 sp@0x108 pc@0x110.
                let mc = unsafe {
                    std::ptr::read_unaligned((uctx as *const u8).add(0x30) as *const u64)
                };
                if mc > 0x1000 {
                    let m = mc as *const u8;
                    let g = |off: u64| unsafe {
                        std::ptr::read_unaligned(m.add(off as usize) as *const u64)
                    };
                    let far = g(0x0);
                    let esr = g(0x8);
                    let x21 = g(0x10 + 21 * 8);
                    let x8 = g(0x10 + 8 * 8);
                    let x0 = g(0x10);
                    let x1 = g(0x10 + 1 * 8);
                    let pc = g(0x110);
                    let lr = g(0x100);
                    // Fault-free word dumps around x21 (the descr arg) and
                    // x8: through the shim's apx_read_words (dlsym).
                    unsafe extern "C" {
                        fn apx_read_words_r79(
                            addr: u64,
                            out: *mut u64,
                            got: *mut u64,
                            ok: *mut i32,
                        );
                    }
                    let sym = unsafe {
                        libc::dlsym(
                            libc::RTLD_DEFAULT,
                            b"apx_read_words\0".as_ptr() as *const libc::c_char,
                        )
                    };
                    let mut words = [0u64; 8];
                    let mut ok: i32 = 0;
                    let mut got: u64 = 0;
                    if !sym.is_null() && x21 > 0x1000 {
                        let rw: unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32) =
                            unsafe { std::mem::transmute(sym) };
                        unsafe { rw(x21, words.as_mut_ptr(), &mut got, &mut ok) };
                    }
                    let head = format!(
                        "[r79] FAULT: signum={signum} pc={pc:#x} far={far:#x} esr={esr:#x} x21={x21:#x} x8={x8:#x} x0={x0:#x} x1={x1:#x} lr={lr:#x}\n"
                    );
                    // gh #600 R81 — dladdr the FAULTING pc itself (the fp chain
                    // names the CALLER frames; the pc's own image+offset was
                    // missing, and the 0x18a17xxxx pc class reads as a system
                    // library without the image name).
                    let mut pcinfo: libc::Dl_info = std::mem::zeroed();
                    let pcimg = if unsafe { libc::dladdr(pc as *const libc::c_void, &mut pcinfo) }
                        != 0
                        && !pcinfo.dli_fname.is_null()
                    {
                        let f: String = unsafe { std::ffi::CStr::from_ptr(pcinfo.dli_fname) }
                            .to_string_lossy()
                            .into_owned();
                        format!(
                            "{}+{:#x}",
                            f.rsplit('/').next().unwrap_or(&f),
                            pc - pcinfo.dli_fbase as u64
                        )
                    } else {
                        "nosym".to_string()
                    };
                    let head2 = format!("[r81] PCIMAGE: {pcimg}\n");
                    let dump = format!(
                        "[r79] X21 words: ok={ok} got={got} {}{:x} {:x} {:x} {:x} {:x} {:x} {:x} {:x}\n",
                        if ok == 1 { "" } else { "UNREADABLE " },
                        words[0], words[1], words[2], words[3],
                        words[4], words[5], words[6], words[7]
                    );
                    // gh #600 R86 — dump the IMPL BLOCK (x0: the casting impl
                    // whose +0x38 get_strided_loop slot the blr @e6700
                    // transferred to) and x1 (the descr-pair out-struct the
                    // get_strided_loop fills). Fault-free via apx_read_words
                    // chained in 32-byte windows to cover 0x80 bytes.
                    let mut words0 = [0u64; 16];
                    let mut ok0: i32 = 0;
                    let mut got0: u64 = 0;
                    if !sym.is_null() && x0 > 0x1000 {
                        let rw: unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32) =
                            unsafe { std::mem::transmute(sym) };
                        for (i, chunk) in words0.chunks_exact_mut(4).enumerate() {
                            let mut cok: i32 = 0;
                            let mut cgot: u64 = 0;
                            unsafe {
                                rw(
                                    x0 + (i * 32) as u64,
                                    chunk.as_mut_ptr(),
                                    &mut cgot,
                                    &mut cok,
                                )
                            };
                            got0 += cgot;
                            if cok == 1 {
                                ok0 = 1;
                            } else {
                                break;
                            }
                        }
                    }
                    let d0 = format!(
                        "[r86] X0 impl words: ok={ok0} got={got0} {}\n",
                        words0
                            .iter()
                            .map(|w| format!("{w:#x}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                    let mut words1 = [0u64; 16];
                    let mut ok1: i32 = 0;
                    let mut got1: u64 = 0;
                    if !sym.is_null() && x1 > 0x1000 {
                        let rw: unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32) =
                            unsafe { std::mem::transmute(sym) };
                        for (i, chunk) in words1.chunks_exact_mut(4).enumerate() {
                            let mut cok: i32 = 0;
                            let mut cgot: u64 = 0;
                            unsafe {
                                rw(
                                    x1 + (i * 32) as u64,
                                    chunk.as_mut_ptr(),
                                    &mut cgot,
                                    &mut cok,
                                )
                            };
                            got1 += cgot;
                            if cok == 1 {
                                ok1 = 1;
                            } else {
                                break;
                            }
                        }
                    }
                    let d1 = format!(
                        "[r86] X1 words: ok={ok1} got={got1} {}\n",
                        words1
                            .iter()
                            .map(|w| format!("{w:#x}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                    // gh #600 R86b — mint-origin identity of the impl block +
                    // the wired-words census at fault time (print-only).
                    let dorigin = {
                        let org = crate::state::mint_origin_of(x0 as usize);
                        format!(
                            "[r86] impl mint-origin: {}\n",
                            org.unwrap_or("<none — numpy's own allocation>")
                        )
                    };
                    // gh #600 R86 — dump the walk_slots band (+0x60..+0x80:
                    // the casting dict word + the +0x70 cast-fn window the
                    // GetCastFunc @e6488 reads). walk_slots comes from
                    // numpy_walk_shells (a Rust-side address, safe to read
                    // fault-free via read_unaligned in the handler guard).
                    let dws = {
                        let mut s = String::from("[r86] walk_slots band:");
                        let (_, ws) = crate::state::numpy_walk_shells();
                        if ws > 0x10000 {
                            for off in [0x60usize, 0x68, 0x70, 0x78, 0x80, 0x88, 0x90] {
                                let w =
                                    unsafe { std::ptr::read_unaligned((ws + off) as *const u64) };
                                s.push_str(&format!(" +{off:#x}={w:#x}"));
                            }
                        } else {
                            s.push_str(" unavailable");
                        }
                        s.push('\n');
                        s
                    };
                    // gh #600 R99 — the in-image same-dtype cast-method statics
                    // ([base+0x32d6a0] object_to_any_cast / [base+0x32d6a8]
                    // any_to_object_cast; InitializeCasts products) + the
                    // fault x0's identity vs the shortcut contract (the
                    // same-meta shortcut hands [ds+0x60] to GCSFC as the
                    // impl; the census: is the static populated on THIS
                    // image, and is x0 a real cast ArrayMethod or the
                    // wrong-shape meta?).
                    let d99 = {
                        let mut s = String::from("[r99] static cast methods:");
                        let b = crate::state::numpy_image_base();
                        for (lbl, off) in
                            [("obj_to_any", 0x32d6a0usize), ("any_to_obj", 0x32d6a8usize)]
                        {
                            if b > 0x10000 {
                                let v =
                                    unsafe { std::ptr::read_unaligned((b + off) as *const usize) };
                                if v > 0x10000 {
                                    let n38 = unsafe {
                                        std::ptr::read_unaligned((v + 0x38) as *const usize)
                                    };
                                    let n40 = unsafe {
                                        std::ptr::read_unaligned((v + 0x40) as *const usize)
                                    };
                                    let iscam = crate::r99_castmethod::is_cast_array_method(v);
                                    s.push_str(&format!(
                                        " {lbl}={v:#x} cast={iscam} +0x38={n38:#x} +0x40={n40:#x}"
                                    ));
                                } else {
                                    s.push_str(&format!(" {lbl}={v:#x}"));
                                }
                            }
                        }
                        if x0 > 0x10000 {
                            let n38 = unsafe {
                                std::ptr::read_unaligned((x0 as usize + 0x38) as *const usize)
                            };
                            let kot = unsafe {
                                std::ptr::read_unaligned((x0 as usize + 0x8) as *const usize)
                            };
                            let ds = unsafe {
                                std::ptr::read_unaligned((x0 as usize + 0x3c8) as *const usize)
                            };
                            let w60 = if ds > 0x10000 {
                                unsafe { std::ptr::read_unaligned((ds + 0x60) as *const usize) }
                            } else {
                                0
                            };
                            s.push_str(&format!(
                                " | x0-meta ob_type={kot:#x} ds={ds:#x} ds+0x60={w60:#x} +0x38={n38:#x}"
                            ));
                        }
                        s.push('\n');
                        s
                    };
                    unsafe {
                        libc::write(2, head.as_ptr() as *const libc::c_void, head.len());
                        libc::write(2, head2.as_ptr() as *const libc::c_void, head2.len());
                        libc::write(2, dump.as_ptr() as *const libc::c_void, dump.len());
                        libc::write(2, d0.as_ptr() as *const libc::c_void, d0.len());
                        libc::write(2, d1.as_ptr() as *const libc::c_void, d1.len());
                        libc::write(2, dorigin.as_ptr() as *const libc::c_void, dorigin.len());
                        libc::write(2, dws.as_ptr() as *const libc::c_void, dws.len());
                        libc::write(2, d99.as_ptr() as *const libc::c_void, d99.len());
                    }
                    // gh #600 R80 — THE FP-CHAIN WALK: name the CALLER of the
                    // wrap instance that received the wrong-class descr arg.
                    // Frame pointer at mcontext fp@0xF8 (the R30-pinned
                    // offsets); AArch64 fp chain: [fp]=caller fp, [fp+8]=lr.
                    // Every frame runs through dladdr (async-signal-safe on
                    // this host's dyld for already-bound addresses) and prints
                    // image+offset so the .so's LOCAL symbols (set_typeinfo,
                    // wrap) resolve via the nm/LC_SYMTAB table offline.
                    let mut fp = g(0xF8);
                    let mut frame = 0usize;
                    let mut chain = String::from("[r80] FPCHAIN:");
                    while fp > 0x1000 && frame < 8 {
                        let cfp = unsafe { std::ptr::read_unaligned(fp as *const u64) };
                        let clr = unsafe { std::ptr::read_unaligned((fp + 8) as *const u64) };
                        if cfp < fp || cfp - fp > 0x100000 {
                            // Non-monotonic or wild frame: stop (guard the
                            // walk; never fault inside the handler).
                            chain.push_str(&format!(" f{frame}:stop(fp={fp:#x} cfp={cfp:#x})"));
                            break;
                        }
                        let mut info: libc::Dl_info = std::mem::zeroed();
                        let okdl = unsafe { libc::dladdr(clr as *const libc::c_void, &mut info) };
                        if okdl != 0 {
                            let base = info.dli_fbase as u64;
                            let fname: String = if info.dli_fname.is_null() {
                                "?".to_string()
                            } else {
                                // SAFETY: dladdr returned a live static image path.
                                unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }
                                    .to_string_lossy()
                                    .into_owned()
                            };
                            // Shorten: keep only the basename of the image.
                            let img = fname.rsplit('/').next().unwrap_or(&fname).to_string();
                            let sname: String = if info.dli_sname.is_null() {
                                String::new()
                            } else {
                                // SAFETY: dladdr returned a live static symbol name.
                                unsafe { std::ffi::CStr::from_ptr(info.dli_sname) }
                                    .to_string_lossy()
                                    .into_owned()
                            };
                            if sname.is_empty() {
                                chain.push_str(&format!(" f{frame}:{img}+{}", clr - base));
                            } else {
                                let soff = clr - info.dli_saddr as u64;
                                chain.push_str(&format!(" f{frame}:{img}!{sname}+{soff:#x}"));
                            }
                        } else {
                            chain.push_str(&format!(" f{frame}:lr={clr:#x}"));
                        }
                        fp = cfp;
                        frame += 1;
                    }
                    unsafe {
                        libc::write(2, chain.as_ptr() as *const libc::c_void, chain.len());
                        let nl = b"\n" as *const u8;
                        libc::write(2, nl as *const libc::c_void, 1);
                    }
                }
                // Restore SIG_DFL and re-raise so the process dies with its
                // true signal (the R29 signal-exit discipline; the
                // sa_sigaction = SIG_DFL + SA_SIGINFO posture ce_bridge
                // uses — libc's sigaction on this host has no
                // __sigaction_u union field).
                unsafe {
                    let mut sa: libc::sigaction = std::mem::zeroed();
                    sa.sa_sigaction = libc::SIG_DFL;
                    sigaction(signum, &sa, std::ptr::null_mut());
                    libc::kill(libc::getpid(), signum);
                }
            }
            unsafe extern "C" {
                fn sigaction(
                    signum: i32,
                    act: *const libc::sigaction,
                    oldact: *mut libc::sigaction,
                ) -> i32;
            }
            unsafe {
                let mut sa: libc::sigaction = std::mem::zeroed();
                sa.sa_sigaction = r79_fault_handler as usize;
                sa.sa_flags = libc::SA_SIGINFO;
                for s in [libc::SIGSEGV, libc::SIGBUS] {
                    sigaction(s, &sa, std::ptr::null_mut());
                }
            }
        }
    }
    let sym = pyinit_symbol(module_name);
    let Ok(cpath) = CString::new(path) else {
        return Err((
            "ImportError".to_string(),
            "extension path is not a valid C string".to_string(),
        ));
    };
    let Ok(csym) = CString::new(sym.clone()) else {
        return Err((
            "ImportError".to_string(),
            format!("module short name cannot form {sym}"),
        ));
    };
    // SAFETY: cpath is a live NUL-terminated CString across dlopen;
    // RTLD_NOW|RTLD_LOCAL are the CPython sys.getdlopenflags defaults;
    // dlerror() is read immediately per the C API; the handle is leaked
    // for process lifetime (CPython never dlcloses extension modules —
    // their statics stay referenced).
    // SAFETY: cpath is a live CString; dlopen/dlsym/dlerror are libc C APIs with
    // documented contracts — dlerror is read immediately after the failing call,
    // the returned handle is deliberately leaked for process lifetime (CPython
    // never dlcloses extensions), and each pointer is null-checked in-block.
    unsafe {
        let h = libc::dlopen(cpath.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if h.is_null() {
            let err = libc::dlerror();
            let msg = if err.is_null() {
                format!("dlopen({path}) failed")
            } else {
                // SAFETY: dlerror() returned a valid C string per the API.
                CStr::from_ptr(err).to_string_lossy().into_owned()
            };
            return Err(("ImportError".to_string(), msg));
        }
        dl_init_table()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(DlInitEntry {
                path: path.to_string(),
                _handle: h as usize,
            });
        let init = libc::dlsym(h, csym.as_ptr());
        if init.is_null() {
            return Err((
                "ImportError".to_string(),
                format!("'{path}' does not export {sym}"),
            ));
        }
        // t5-scalar R13 face (b) — the EARLY __common cache anchor, at
        // EXEC ENTRY (between dlopen and the PyInit call). Ground truth
        // (R12 watchpoint): the `_global_pytype_to_type_dict` cache word
        // (so+0x32c9c8, zero-fill __common) reads junk by the FIRST
        // MapPyTypeToDType INSIDE exec — every later anchor leaves
        // pre-anchor readers on the junk receiver. dladdr(init) answers
        // the just-dlopen'd image's slide base (the C shim face), the
        // base the so+0x32c9c8 offset is relative to. Only numpy's
        // core image (the only consumer of this word) is anchored.
        if module_name.contains("multiarray_umath") {
            unsafe extern "C" {
                fn apx_image_base_of(addr: *const std::ffi::c_void, base_out: *mut usize) -> i32;
            }
            // SAFETY: init is the dlsym-resolved PyInit code address inside
            // the target image; base_out is a live local; the shim's dladdr
            // is fault-free (returns 0 on any failure).
            let mut base: usize = 0;
            let ok = unsafe { apx_image_base_of(init, &mut base) };
            let trace = std::env::var_os("APX_CE_TRACE").is_some();
            if ok == 1 && base > 0x10000 {
                // gh #448 — PER-IMAGE OFFSET RE-DERIVATION (the class-A kill):
                // parse this exact .so's LC_SYMTAB and re-derive every
                // descr-band word offset by symbol name BEFORE any wire face
                // runs (the campaign's live re-derivation discipline; the
                // homebrew numpy 2.4.6 image carries the same symbols at
                // shifted addresses vs the 2.4.3 image the constants came
                // from). Fallback = the 2.4.3 constants on parse failure.
                crate::numpy_image::derive_and_set(&path, trace);
                // t5-scalar R15 — THE WALK-BAND TAIL WIRE, FIRST (it must
                // run BEFORE the LONG-descr wire below: the LONG +0x3c8
                // store of the R14 face lands INSIDE CFLOAT_Descr+0x8 —
                // the 0x78-stride overlap — and CFLOAT's +0x8 is one of
                // the words this walk-band face re-asserts).
                crate::state::set_numpy_image_base(base);
                // t5-scalar R39: prime the immortal singletons BEFORE any
                // numpy code runs (GetDefaultIdentity hands the raw static
                // to BYTE_setitem with no runtime face in between).
                crate::state::prime_immortal_singletons();
                // gh #600 R78 — the descr->typeobj seeding pass MUST run
                // HERE (pre-PyInit): set_typeinfo's
                // dtypemeta_wrap_legacy_descriptor calls inside
                // _multiarray_umath_exec read descr->typeobj (+0x15c) and
                // the static band carries 0 there — an unwired band faults
                // the wrap before any later seam is reached.
                let _r78_early = crate::state::wire_numpy_band_typeobj(trace);
                // gh #600 R79 — the mint-products wire (typeobj + ob_type
                // on every descr-shaped block we pinned, pre-PyInit).
                crate::state::wire_numpy_mint_products(trace);
                crate::state::wire_numpy_walk_band_tails();
                crate::state::wire_numpy_static_descr_tails();
                crate::state::anchor_numpy_common_cache_early(base, trace);
                // gh #600 R80 — THE CELL CENSUS (env APX_CE_R80_TRACE): dump
                // all 24 walk-band cells AFTER our pre-PyInit faces ran. Any
                // cell whose word0 is NOT the descr static's immortal tag
                // (0x50000c0000000) was overwritten by a face — the
                // descr-slot writer, caught at the only seam numpy has not
                // yet consumed (set_typeinfo runs next).
                if std::env::var_os("APX_CE_R80_TRACE").is_some() {
                    let cell_lo = crate::numpy_image::cell_lo();
                    let mut bad = 0usize;
                    for k in 0..24usize {
                        let cellp = base + cell_lo + k * 8;
                        let cw = unsafe { std::ptr::read_unaligned(cellp as *const usize) };
                        // A healthy cell holds a pointer INTO the band (the
                        // descr static); its word0 must be the tag.
                        let ok_cell = cw > base
                            && cw < base + 0x400000
                            && unsafe { std::ptr::read_unaligned(cw as *const u64) }
                                == 0x50000c0000000u64;
                        if !ok_cell {
                            bad += 1;
                            eprintln!("[r80] CELL k={k} @{:#x} = {cw:#x} SUSPECT", cellp);
                        }
                    }
                    eprintln!("[r80] cell census: {bad} suspect of 24");
                }
            } else if trace {
                eprintln!("[descr-wire] EARLY anchor skipped: dladdr base unresolved (ok={ok})");
            }
        }
        // SAFETY: init resolved by name — the PyInit_<name> C signature
        // (fn() -> PyObject*) is the loader contract (PEP 489 / dynload).
        let f: unsafe extern "C" fn() -> usize = std::mem::transmute(init);
        let ret = f();
        // t5-scalar R13 face (a) — THE POST-EXEC STATIC-DESCR TAIL WIRE.
        // History: eager record-time wiring (R11) Bus-errored INSIDE
        // set_typeinfo; deferred-at-identity-pack wiring (R12) Bus-errored
        // in InitOperators' remaining ufunc registrations — both phases
        // still had .so-internal readers of the static descr band AFTER
        // the wire. THE SEAM: right here, the _multiarray_umath exec slot
        // has FULLY completed (PyInit returned) — no further .so-internal
        // walk reads the static descr band; the module dict is fully
        // built; the consumer walks (value_conv) happen later, from Rust.
        // Wire every REGISTERED DTypeMeta's static descr tail exactly as
        // real CPython's dtypemeta_wrap does: [static+0x3a8] = self
        // singleton, [static+0x3c8] = the meta's live dt_slots,
        // [static+0x8] = the meta (Py_SET_TYPE). Idempotent; the
        // plausibility gates in wire_dtypemeta_static_tail skip junk.
        // Also R13 face (b): anchor the __common
        // `_global_pytype_to_type_dict` cache word (so+0x32c9c8) with the
        // identity-stable dict BLOCK at the EARLIEST post-exec point —
        // before any consumer walk can read the pre-anchor junk.
        if ret != 0 && module_name.contains("multiarray_umath") {
            crate::state::wire_numpy_static_descr_tails();
            if std::env::var_os("APX_CE_TRACE").is_some() {
                unsafe extern "C" {
                    fn apx_image_base_of(
                        addr: *const std::ffi::c_void,
                        base_out: *mut usize,
                    ) -> i32;
                }
                let mut base: usize = 0;
                if unsafe { apx_image_base_of(init, &mut base) } == 1 && base > 0x10000 {
                    let ld = base + (crate::numpy_image::long_descr());
                    let a8 = unsafe { std::ptr::read_unaligned((ld + 0x3a8) as *const usize) };
                    let c8 = unsafe { std::ptr::read_unaligned((ld + 0x3c8) as *const usize) };
                    let o8 = unsafe { std::ptr::read_unaligned((ld + 0x8) as *const usize) };
                    eprintln!(
                        "[descr-wire] POST-EXEC LONG_Descr tail: +0x3a8={a8:#x} +0x3c8={c8:#x} +0x8={o8:#x}"
                    );
                }
            }
        }
        // gh #600 R69 — THE POST-EXEC CONVERTER-BAND WARM (the Stop-A fix,
        // second seam). The exec slot has now FULLY completed: numpy's own
        // legacy wrap (the writer whose stores the R63 writable per-family
        // copy exists to absorb) has run to completion, and every later
        // converter query / IsSubtype gate / descr walk happens AFTER this
        // line. Warm the memoized writable per-family descr copies for the
        // whole numeric band HERE so the fresh-process FIRST crossing
        // (`_sanity_check`'s empty(dtype=float32)) finds the memo hot —
        // the cold memo is exactly the named Stop-A author (the dtype slot
        // keeps Py_None, NewFromDescr_int walks NULL+0x50). Idempotent,
        // probe-first (band tag gate), env-gated with the face set.
        if ret != 0 && module_name.contains("multiarray_umath") {
            crate::state::warm_all_family_descr_copies();
            // gh #600 R79 — re-assert the mint-products wire post-exec:
            // every descr the exec minted (the R63 copies warmed above,
            // numpy's own mid-exec mint products) now carries real
            // typeobj/ob_type words before any consumer walk runs.
            crate::state::wire_numpy_mint_products(false);
            // gh #600 R82 — the wire seam census verdict (see the exports_dlopen
            // census comment for the full trail): ALL 17 band family metas read
            // flags=0x9 at the decline (wired=0/already=17 on the live pass).
            // numpy's wrap product never leaves a 0 flags word on OUR metas, and
            // the decline's descr is numpy's own heap-minted RESULT descr meta.
            // R83's face must intercept numpy's OWN descr mint (the dtypemeta_wrap
            // product built mid-call inside the dot ufunc), not the static band.
            crate::state::wire_numpy_static_descr_tails();
        }

        if ret == 0 {
            // Error state may or may not be set; surface what we have.
            return match crate::state::err_take() {
                Some(pair) => Err(pair),
                None => Err((
                    "ImportError".to_string(),
                    format!("{sym} returned NULL without setting an error"),
                )),
            };
        }
        // The two-dialect conversion.
        if is_own_handle(ret) {
            // SINGLE-phase against OUR bridge: the init ran PyModule_Create
            // (our module_create already registered the ns + methods). The
            // registry key is the def's m_name; re-key to the FULL module
            // name when the import is nested (torch._C def name is "_C").
            let def_name = registry_name_of_handle(ret as CeHandle)
                .unwrap_or_else(|| short_name(module_name).to_string());
            rekey_module(&def_name, module_name);
            return Ok(());
        }
        // MULTI-phase (PyModuleDef_Init) or single-phase against CPython
        // headers (PyModule_Create2 from the CPython layout): both land
        // as a CPython-layout def for us.
        let h = module_from_cpython_def(ret)?;
        // Registry key: the def's m_name, re-keyed to the full name.
        // module_from_cpython_def registered under the def name already;
        // re-key when nested.
        let def_name = registry_name_of_handle(h).unwrap_or_else(|| def_name_of(ret));
        rekey_module(&def_name, module_name);
        let _ = h;
        Ok(())
    }
}

/// The registry name behind a minted module handle (payload read).
fn registry_name_of_handle(h: CeHandle) -> Option<String> {
    // T5 pyfunc round-2b: layout-backed module blocks (module_create /
    // module_from_cpython_def mints) ride the block face.
    if crate::exports_pyfunc::is_pymodule_block(h) {
        return crate::exports_pyfunc::module_block_ns(h).map(|(name, _)| name);
    }
    // SAFETY: h is a handle minted by new_handle/module_create in THIS
    // process (gated by is_own_handle upstream); the payload borrow is
    // short with no re-entrant borrow.
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(crate::state::CePayload::Module { name, .. }) => Some(name.clone()),
            _ => None,
        }
    }
}

/// The def's m_name (for error messages after a failed slot run).
fn def_name_of(def: usize) -> String {
    if !is_cpython_layout_def(def) {
        return String::new();
    }
    // SAFETY: the def passed the layout gate.
    unsafe {
        let name_ptr =
            std::ptr::read_unaligned((def + CPYTHON_OFF_M_NAME) as *const u64) as *const c_char;
        CStr::from_ptr(name_ptr).to_string_lossy().into_owned()
    }
}

/// Add an ALIAS registry row so the full dotted module name resolves to
/// the same handle (the importer seam consults by full name; the ce ns
/// was built under the def's m_name).
fn rekey_module(def_name: &str, full_name: &str) {
    if def_name == full_name {
        return;
    }
    let tab = crate::api::module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let Some(rec) = tab.iter().find(|m| m.name == def_name) else {
        return;
    };
    let handle = rec.handle;
    drop(tab);
    crate::api::module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(crate::api::ModuleRecord {
            name: full_name.to_string(),
            handle,
        });
}

// ---------------------------------------------------------------------------
// Unit gates
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_name_pep489() {
        assert_eq!(short_name("torch._C"), "_C");
        assert_eq!(short_name("geom"), "geom");
        assert_eq!(pyinit_symbol("torch._C"), "PyInit__C");
        assert_eq!(pyinit_symbol("geom"), "PyInit_geom");
    }

    #[test]
    fn own_handle_discriminator() {
        let h = crate::state::new_handle(
            CeKind::Module,
            crate::state::CePayload::Module {
                name: "probe".to_string(),
                ns: ap_obj::dict::PyDict::new(),
            },
        );
        // Single-phase semantics: PyModule_Create2 registered the row
        // before PyInit returned — mirror that here.
        crate::api::module_registry()
            .lock()
            .unwrap_or_else(|p2| p2.into_inner())
            .push(crate::api::ModuleRecord {
                name: "probe".to_string(),
                handle: h as usize,
            });
        assert!(is_own_handle(h as usize));
        // A CPython-layout def image: ob_refcnt=1, ob_type=big ptr.
        let mut img = [0u64; 12];
        img[0] = 1;
        img[1] = 0x1_0000_0000; // fake &PyModule_Type
                                // m_name at +40: point at a leaked literal (process-lifetime bytes).
        let name: &'static [u8] = Box::leak(b"_C\0".to_vec().into_boxed_slice());
        img[5] = name.as_ptr() as u64; // offset 40
        assert!(!is_own_handle(img.as_ptr() as usize));
        assert!(is_cpython_layout_def(img.as_ptr() as usize));
        assert_eq!(def_name_of(img.as_ptr() as usize), "_C");
    }

    /// RED-first pin (issue #42) — POST-fix: a real dlopen'd .so whose
    /// PyInit returns a CPython-layout PyModuleDef (multi-phase face,
    /// Py_mod_exec slot) converts through dlopen_and_run_pyinit: the
    /// module registers, the exec slot runs, the method table resolves.
    /// The .so is built from a header-free C snippet (hand-rolled
    /// PyModuleDef/PyMethodDef/PyModuleDef_Slot raw layouts — LP64 ABI,
    /// identical on macOS arm64 and Linux x86_64); skipped when no C
    /// compiler exists (CI has cc).
    #[test]
    fn dlopen_and_run_pyinit_wheel_shaped_so() {
        // 1. source: hand-rolled CPython 3.14 LP64 layouts.
        //    PyMethodDef row: {name*, meth*, flags:i32, pad4, doc*} = 32B.
        //    PyModuleDef: base(40) + name*(40) + doc*(48) + size(56) +
        //    methods*(64) + slots*(72) + 3 fn ptrs (80/88/96) = 104B.
        //    PyModuleDef_Slot: {slot:i32, pad, pfunc*} = 16B.
        let src = r#"
#include <stddef.h>
typedef struct { const char *ml_name; void *ml_meth; int ml_flags;
                 int _pad; const char *ml_doc; } RawMethodDef;
typedef struct { int slot; int _pad; void *pfunc; } RawSlot;
static void *probe_impl(void *self, void *args) {
    (void)self; (void)args;
    return (void *)0; /* replaced below by the string mint via the
                         registry face — the pin only checks dispatch */
}
static RawMethodDef k_methods[] = {
    { "probe", probe_impl, 1, 0, "" },
    { 0, 0, 0, 0, 0 },
};
static int exec_ran = 0;
static int pinmod_exec(void *m) {
    (void)m;
    exec_ran = 1;
    return 0;
}
static RawSlot k_slots[] = { { 2, 0, (void *)pinmod_exec }, { 0, 0, 0 } };
static const char k_name[] = "pinmod";
static char k_def[104];
static void *def_init(void) {
    /* zero + fill the CPython full PyModuleDef layout */
    for (int i = 0; i < 104; i++) k_def[i] = 0;
    unsigned long refcnt = 1;
    __builtin_memcpy(k_def, &refcnt, 8);
    const char *name_ptr = k_name;
    __builtin_memcpy(k_def + 40, &name_ptr, 8);
    static const char k_doc[] = "";
    const char *doc_ptr = k_doc;
    __builtin_memcpy(k_def + 48, &doc_ptr, 8);
    long m_size = 0;
    __builtin_memcpy(k_def + 56, &m_size, 8);
    void *methods_ptr = (void *)k_methods;
    __builtin_memcpy(k_def + 64, &methods_ptr, 8);
    void *slots_ptr = (void *)k_slots;
    __builtin_memcpy(k_def + 72, &slots_ptr, 8);
    return (void *)k_def; /* PyModuleDef_Init analog: the raw def */
}
void *PyInit_pinmod(void) { return def_init(); }
int pinmod_exec_ran(void) { return exec_ran; }
"#;
        let dir = std::env::temp_dir().join(format!("apx_pin_pyinit_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = dir.join("pinmod.c");
        std::fs::write(&c, src).unwrap();
        let so = dir.join("pinmod.so");
        let cc = find_cc();
        let Some(cc) = cc else {
            eprintln!("no C compiler: dlopen pin skipped");
            return;
        };
        let st = std::process::Command::new(&cc)
            .args(["-shared", "-fPIC", "-o"])
            .arg(&so)
            .arg(&c)
            .output()
            .expect("cc spawn");
        assert!(
            st.status.success(),
            "cc failed: {}",
            String::from_utf8_lossy(&st.stderr)
        );
        // 2. run the face.
        let r = dlopen_and_run_pyinit(so.to_str().unwrap(), "pkg.pinmod");
        assert!(r.is_ok(), "dlopen_and_run_pyinit failed: {:?}", r.err());
        // 3. module registered under the def m_name AND rekeyed to full.
        assert!(
            crate::api::module_ns("pinmod").is_some(),
            "registry row 'pinmod' missing"
        );
        assert!(
            crate::api::module_ns("pkg.pinmod").is_some(),
            "rekey row missing"
        );
        // 4. exec slot ran (the .so's own counter, read via dlsym).
        let cso = std::ffi::CString::new(so.to_str().unwrap().to_string()).unwrap();
        // SAFETY: the handle is the same live image dlopen_and_run_pyinit
        // registered (dlopen refcounts — this returns the same handle).
        unsafe {
            let h = libc::dlopen(cso.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD);
            assert!(!h.is_null(), "re-open of the pinned .so failed");
            let csym = std::ffi::CString::new("pinmod_exec_ran").unwrap();
            let f = libc::dlsym(h, csym.as_ptr());
            assert!(!f.is_null(), "exec_ran symbol missing");
            let g: unsafe extern "C" fn() -> i32 = std::mem::transmute(f);
            assert_eq!(g(), 1, "Py_mod_exec slot did not run");
        }
        // 5. method-table marker installed in the ns.
        let ns = crate::api::module_ns("pinmod").unwrap();
        assert!(
            ns.items()
                .iter()
                .any(|(k, _)| matches!(k, Value::Str(n) if n.as_str() == "probe")),
            "method table not installed in the module ns"
        );
        // 5. method-table marker installed in the ns.
        let ns = crate::api::module_ns("pinmod").unwrap();
        assert!(
            ns.items()
                .iter()
                .any(|(k, _)| matches!(k, Value::Str(n) if n.as_str() == "probe")),
            "method table not installed in the module ns"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn find_cc() -> Option<String> {
        for c in ["cc", "clang", "gcc"] {
            if std::process::Command::new(c)
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
            {
                return Some(c.to_string());
            }
        }
        None
    }

    #[test]
    fn module_from_cpython_def_creates_and_registers() {
        let name: &'static [u8] = Box::leak(b"probe_mod\0".to_vec().into_boxed_slice());
        let mut img = [0u64; 12];
        img[0] = 1;
        img[1] = 0x1_0000_0000;
        img[5] = name.as_ptr() as u64;
        let def = img.as_ptr() as usize;
        let h = module_from_cpython_def(def).expect("def must convert");
        let ns = crate::api::module_ns("probe_mod").expect("registry row must exist");
        let items: Vec<(String,)> = ns
            .items()
            .iter()
            .filter_map(|(k, _)| match k {
                ap_obj::value::Value::Str(s) => Some((s.as_str().to_string(),)),
                _ => None,
            })
            .collect();
        assert!(items.iter().any(|(k,)| k == "__name__"));
        let n = registry_name_of_handle(h).unwrap();
        assert_eq!(n, "probe_mod");
        rekey_module("probe_mod", "pkg.probe_mod");
        assert!(crate::api::module_ns("pkg.probe_mod").is_some());
    }

    // ---------------------------------------------------------------------
    // gh #444 pins — the CPython 3.14 multiphase-init semantics of the slot
    // walk. Truth table probed against /opt/homebrew/bin/python3.14 3.14.7
    // with tests/ce-s1/mphase.c (see mphase_truth_probe.py); these pins
    // reproduce the same outcomes in-process via hand-laid CPython-layout
    // defs (the wheel_shaped_so precedent) — no dlopen needed.
    // ---------------------------------------------------------------------

    thread_local! {
        /// Per-thread pin state (the slot walk runs on the calling thread;
        /// cargo runs tests concurrently — process-global counters cross-talk).
        static PIN: std::cell::Cell<PinState> = const { std::cell::Cell::new(PinState::FRESH) };
    }

    #[derive(Clone, Copy)]
    struct PinState {
        arg_words: i32,
        order: i32,
        ran_n: i32,
        create_n: i32,
        seen_module: usize,
    }
    impl PinState {
        const FRESH: PinState = PinState {
            arg_words: -1,
            order: 0,
            ran_n: 0,
            create_n: 0,
            seen_module: 0,
        };
    }

    fn pin_set(f: impl FnOnce(&mut PinState)) {
        PIN.with(|c| {
            let mut s = c.get();
            f(&mut s);
            c.set(s);
        });
    }
    fn pin_get<T>(f: impl FnOnce(&PinState) -> T) -> T {
        PIN.with(|c| f(&c.get()))
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawSlot {
        slot: c_int,
        _pad: c_int,
        pfunc: usize,
    }

    /// Leak a CPython 3.14 layout PyModuleDef (104B): refcnt@0, fake
    /// type@8, m_index@32, m_name@40, m_size@56, m_slots@72.
    fn leaked_cpython_def(name: &'static str, m_size: i64, slots: &[RawSlot]) -> usize {
        let name_bytes: &'static [u8] =
            Box::leak(format!("{name}\0").into_bytes().into_boxed_slice());
        let slots_box: &'static mut [RawSlot] = Box::leak(slots.to_vec().into_boxed_slice());
        let img: &'static mut [u64; 13] = Box::leak(Box::new([0u64; 13]));
        img[0] = 1; // ob_refcnt
        img[1] = 0x1_0000_0000; // fake &PyModuleDef_Type (dressed shape)
        img[4] = 0; // m_index = 0 (HEAD_INIT — PyModuleDef_Init interning case)
        img[5] = name_bytes.as_ptr() as u64; // m_name @40
        img[7] = m_size as u64; // m_size @56
        img[9] = slots_box.as_ptr() as u64; // m_slots @72
        img.as_mut_ptr() as usize
    }

    extern "C" fn pin_exec_a(module: PyObjPtr) -> c_int {
        // SAFETY: module is the seam's minted layout-module block (the
        // one-arg ABI under test — reading +8 (ob_type) / +0x10 (md_dict)
        // is exactly what a real CPython exec slot does with its
        // PyModuleObject* internals).
        let ok = unsafe {
            (std::ptr::read_unaligned(module as *const u64) != 0)
                && (std::ptr::read_unaligned((module as usize + 8) as *const u64) != 0)
                && (std::ptr::read_unaligned((module as usize + 0x10) as *const u64) != 0)
        };
        pin_set(|s| {
            s.order |= 1;
            s.ran_n += 1;
            s.arg_words = ok as i32;
            s.seen_module = module as usize;
        });
        0
    }
    extern "C" fn pin_exec_b(_module: PyObjPtr) -> c_int {
        pin_set(|s| {
            s.order |= 2;
            s.ran_n += 1;
        });
        0
    }
    extern "C" fn pin_exec_rc_fail(_module: PyObjPtr) -> c_int {
        pin_set(|s| s.ran_n += 1);
        -1
    }
    extern "C" fn pin_exec_rc_fail_with_err(module: PyObjPtr) -> c_int {
        let _ = module;
        pin_set(|s| s.ran_n += 1);
        crate::state::err_set("ValueError", "pin slot error");
        -1
    }
    extern "C" fn pin_exec_unreported_err(module: PyObjPtr) -> c_int {
        let _ = module;
        pin_set(|s| s.ran_n += 1);
        crate::state::err_set("RuntimeError", "pin unreported");
        0
    }
    extern "C" fn pin_create_null(_spec: usize, _def: usize) -> usize {
        pin_set(|s| s.create_n += 1);
        0
    }

    fn reset_pins() {
        pin_set(|s| *s = PinState::FRESH);
        crate::state::err_clear();
    }

    /// Gap (a): the exec slot receives ONE argument — the real-layout
    /// module block (ob_type + md_dict head words populated) — and the
    /// handle equals the minted module handle in the registry.
    #[test]
    fn gh444_exec_slot_receives_one_arg_real_layout_module() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let def = leaked_cpython_def("gh444_exec1", 0, &slots);
        let h = module_from_cpython_def(def).expect("exec-only def must convert");
        assert_eq!(pin_get(|s| s.ran_n), 1, "exec slot ran");
        // The arg the slot got IS the registry handle (one arg, real
        // module object — not a wrapper, not the def).
        assert_eq!(
            pin_get(|s| s.seen_module),
            h as usize,
            "exec slot must receive the minted module handle itself"
        );
        // Layout face: ob_type(+8) and md_dict(+0x10) words are non-null.
        assert_eq!(
            pin_get(|s| s.arg_words),
            1,
            "slot saw non-null head words — real PyModuleObject face at +8 (ob_type) and +0x10 (md_dict)"
        );
        assert!(crate::exports_pyfunc::is_pymodule_block(h));
    }

    /// CPython: EVERY Py_mod_exec row runs, in table order.
    #[test]
    fn gh444_every_exec_slot_runs_in_table_order() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_b as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let def = leaked_cpython_def("gh444_twoexec", 0, &slots);
        module_from_cpython_def(def).expect("two-exec def must convert");
        assert_eq!(pin_get(|s| s.ran_n), 2);
        assert_eq!(pin_get(|s| s.order), 3, "both A and B ran");
    }

    /// Gap (c): unknown slot id -> SystemError BEFORE any slot runs
    /// (CPython validates during FromDefAndSpec2, probed: mphasebad).
    #[test]
    fn gh444_unknown_slot_id_system_error_before_exec() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: 9,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let def = leaked_cpython_def("gh444_badslot", 0, &slots);
        let r = module_from_cpython_def(def);
        let (class, msg) = r.expect_err("unknown slot must fail");
        assert_eq!(class, "SystemError");
        assert_eq!(msg, "module gh444_badslot uses unknown slot ID 9");
        assert_eq!(pin_get(|s| s.ran_n), 0, "validation precedes any slot call");
        // rollback: no half-minted registration (gh #110 contract).
        assert!(crate::api::module_ns("gh444_badslot").is_none());
    }

    /// Gap (c): duplicate create / gil / multiple-interpreters rows.
    #[test]
    fn gh444_duplicate_slot_system_errors() {
        reset_pins();
        let dup_create = [
            RawSlot {
                slot: CPY_MOD_CREATE,
                _pad: 0,
                pfunc: pin_create_null as usize,
            },
            RawSlot {
                slot: CPY_MOD_CREATE,
                _pad: 0,
                pfunc: pin_create_null as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_dupc", 0, &dup_create))
            .expect_err("dup create must fail");
        assert_eq!(
            (c.as_str(), m.as_str()),
            ("SystemError", "module gh444_dupc has multiple create slots")
        );

        reset_pins();
        let dup_gil = [
            RawSlot {
                slot: CPY_MOD_GIL,
                _pad: 0,
                pfunc: 1,
            },
            RawSlot {
                slot: CPY_MOD_GIL,
                _pad: 0,
                pfunc: 1,
            },
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_dupg", 0, &dup_gil))
            .expect_err("dup gil must fail");
        assert_eq!(
            (c.as_str(), m.as_str()),
            (
                "SystemError",
                "module gh444_dupg has more than one 'gil' slot"
            )
        );
        assert_eq!(pin_get(|s| s.ran_n), 0, "no exec ran");

        reset_pins();
        let dup_mi = [
            RawSlot {
                slot: CPY_MOD_MULTI_INTERP,
                _pad: 0,
                pfunc: 0,
            },
            RawSlot {
                slot: CPY_MOD_MULTI_INTERP,
                _pad: 0,
                pfunc: 1,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_dupmi", 0, &dup_mi))
            .expect_err("dup multi-interp must fail");
        assert_eq!(
            (c.as_str(), m.as_str()),
            (
                "SystemError",
                "module gh444_dupmi has more than one 'multiple interpreters' slots"
            )
        );
    }

    /// Probed truth: multi-interpreters=0 (NOT_SUPPORTED) is ALLOWED under
    /// a normal interpreter (numpy's real def uses it); negative sentinel
    /// VALUES import fine — CPython never range-checks slot values.
    #[test]
    fn gh444_multi_interp_zero_and_negative_values_import_ok() {
        reset_pins();
        let mi0 = [
            RawSlot {
                slot: CPY_MOD_MULTI_INTERP,
                _pad: 0,
                pfunc: 0,
            },
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        module_from_cpython_def(leaked_cpython_def("gh444_mi0", 0, &mi0))
            .expect("multi-interp=0 (numpy's real value) must import");
        assert_eq!(pin_get(|s| s.ran_n), 1);

        reset_pins();
        let mineg = [
            RawSlot {
                slot: CPY_MOD_MULTI_INTERP,
                _pad: 0,
                pfunc: (-1isize) as usize,
            },
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        module_from_cpython_def(leaked_cpython_def("gh444_mineg", 0, &mineg))
            .expect("negative multi-interp sentinel must import (probed: mphasezneg OK)");
    }

    /// Gap (c): m_size < 0 with m_slots -> SystemError (probed: mphasemi).
    #[test]
    fn gh444_negative_m_size_with_slots_system_error() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_negsize", -1, &slots))
            .expect_err("m_size=-1 multiphase must fail");
        assert_eq!(c, "SystemError");
        assert_eq!(
            m,
            "module gh444_negsize: m_size may not be negative for multi-phase initialization"
        );
        assert_eq!(pin_get(|s| s.ran_n), 0);
    }

    /// Create slot returning NULL without an exception -> SystemError
    /// (probed: mphasece "creation of module mphasece failed without
    /// setting an exception"); the old seam ignored the NULL and exec'd.
    #[test]
    fn gh444_create_returning_null_without_error_system_error() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_CREATE,
                _pad: 0,
                pfunc: pin_create_null as usize,
            },
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_createnull", 0, &slots))
            .expect_err("NULL create must fail like CPython");
        assert_eq!(c, "SystemError");
        assert_eq!(
            m,
            "creation of module gh444_createnull failed without setting an exception"
        );
        assert_eq!(pin_get(|s| s.create_n), 1, "create ran");
        assert_eq!(pin_get(|s| s.ran_n), 0, "exec skipped after create failure");
        assert!(
            crate::api::module_ns("gh444_createnull").is_none(),
            "rolled back"
        );
    }

    /// Gap (a)/(b): exec rc != 0 WITHOUT an error -> SystemError verbatim
    /// (probed: mphasefail); the old seam wrapped it as ImportError
    /// "exec slot failed: exec slot failed".
    #[test]
    fn gh444_exec_rc_fail_without_error_is_system_error() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_rc_fail as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_rcfail", 0, &slots))
            .expect_err("failing exec must fail the import");
        assert_eq!(c, "SystemError");
        assert_eq!(
            m,
            "execution of module gh444_rcfail failed without setting an exception"
        );
        assert!(crate::api::module_ns("gh444_rcfail").is_none());
    }

    /// exec rc != 0 WITH an error -> the slot's exception propagates
    /// verbatim (class + msg), not the old ImportError wrapper.
    #[test]
    fn gh444_exec_rc_fail_with_error_propagates_class() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_rc_fail_with_err as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_prop", 0, &slots))
            .expect_err("failing exec must fail the import");
        assert_eq!(c, "ValueError", "the slot's class propagates");
        assert_eq!(m, "pin slot error");
    }

    /// exec rc == 0 leaving a NEW error -> SystemError "...raised
    /// unreported exception" (moduleobject.c _PyErr_FormatFromCause arm).
    #[test]
    fn gh444_exec_rc_zero_unreported_error_system_error() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_unreported_err as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let (c, m) = module_from_cpython_def(leaked_cpython_def("gh444_unrep", 0, &slots))
            .expect_err("unreported pending error must surface");
        assert_eq!(c, "SystemError");
        assert_eq!(
            m,
            "execution of module gh444_unrep raised unreported exception"
        );
    }

    /// PyModuleDef_Init interning: m_index 0 -> dressed + assigned; the
    /// m_index==0 guard makes the second call idempotent (no re-assign),
    /// and two different defs get two different indices.
    #[test]
    fn gh444_pymoduledef_init_interning_idempotent() {
        let mut img1 = [0u64; 13];
        img1[0] = 7; // stale refcnt — Init must overwrite to 1
        let p1 = img1.as_mut_ptr() as usize;
        let mut img2 = [0u64; 13];
        let p2 = img2.as_mut_ptr() as usize;
        // SAFETY: both are live 104-byte buffers owned by this test.
        unsafe {
            crate::exports_pydantic::PyModuleDef_Init(p1 as *mut std::ffi::c_void);
            let (rc1, idx1) = (
                std::ptr::read_unaligned(p1 as *const i64),
                std::ptr::read_unaligned((p1 + 32) as *const i64),
            );
            assert_eq!(rc1, 1, "refcnt dressed to 1");
            assert_ne!(idx1, 0, "m_index interned non-zero");
            crate::exports_pydantic::PyModuleDef_Init(p1 as *mut std::ffi::c_void);
            let idx1b = std::ptr::read_unaligned((p1 + 32) as *const i64);
            assert_eq!(idx1b, idx1, "second Init must NOT re-assign (idempotent)");
            crate::exports_pydantic::PyModuleDef_Init(p2 as *mut std::ffi::c_void);
            let idx2 = std::ptr::read_unaligned((p2 + 32) as *const i64);
            assert_ne!(idx2, idx1, "two defs must not share one index");
        }
    }

    /// Reload-skip: a second import of the SAME name must not re-run
    /// exec — the already-registered fast path short-circuits BEFORE the
    /// dlopen/slot walk (enum §5.8; the native_ce_module/module_registered
    /// seam — this pin locks the registry-side invariant the seam reads).
    #[test]
    fn gh444_registered_module_short_circuits_slot_rerun() {
        reset_pins();
        let slots = [
            RawSlot {
                slot: CPY_MOD_EXEC,
                _pad: 0,
                pfunc: pin_exec_a as usize,
            },
            RawSlot {
                slot: 0,
                _pad: 0,
                pfunc: 0,
            },
        ];
        let def = leaked_cpython_def("gh444_reload", 0, &slots);
        let h1 = module_from_cpython_def(def).expect("first convert");
        assert_eq!(pin_get(|s| s.ran_n), 1);
        // The seam's fast-path predicate (ce_bridge::native_ce_module ->
        // ap_ce::api::module_registered): a registered name never takes
        // the dlopen route again.
        assert!(crate::api::module_registered("gh444_reload"));
        // Re-converting the same def would double-exec; CPython avoids it
        // via md_state — our equivalent guard is the registry fast path.
        // (Structural pin: the registry row survives the first import.)
        let h2 = registry_name_of_handle(h1).expect("row present");
        assert_eq!(h2, "gh444_reload");
    }
}
