//! Plan 10 leaf 10.02 — the antipythony C-API bridge.
//!
//! The Rust dispatcher mapping the S0 C-API surface onto ap-obj values
//! (docs/ce-compat-survey.md §2 S0 ~120-fn core subset; this spike lands
//! the density-measuring subset, not all of S0).
//!
//! Design (locked by the survey):
//! - Refcounts are EMULATION: `CeObject` carries `ob_refcnt: isize` as its
//!   first member (our layout, not CPython's); INCREF/DECREF bump it, real
//!   memory ownership stays with the tracing GC (`Gc<T>` = Arc). PEP 703's
//!   "do not rely on the returned value" legitimizes this.
//! - Handles are opaque pointers to boxed `CeObject` structs; C never sees
//!   a `Value` enum. Every C-visible PyObject* dereferences to `CeObject`,
//!   whose `kind` decides which ap-obj payload it fronts.
//! - Types are heap types ONLY (PyType_FromSpec — the measured PyO3 path).
//!   Slots become `__ap_ce__.<slot>` marker callables registered in a
//!   process-global SLOT table; ap-run's ce_bridge routes dispatch here.
//! - Error state is thread-local (THE thread that runs the module), exact
//!   CPython semantics for the spike surface; ce_bridge converts to
//!   `Flow::Raise`.

pub mod api;
pub mod capsule_ctx;
pub mod chain_gates;
pub mod exports;
pub mod exports_alias;
pub mod exports_buffer;
pub mod exports_capsule;
pub mod exports_containers;
pub mod exports_dlopen;
pub mod exports_errtb;
pub mod exports_long_gc;
pub mod exports_method_mem;
pub mod exports_numpy;
pub mod exports_objproto;
pub mod exports_pydantic;
pub mod exports_pyfunc;
pub mod exports_t5r4;
pub mod exports_t5small;
pub mod exports_typelayout;
pub mod exports_weakdict;
pub mod ffi_types;
pub mod numpy_image;
pub mod payloads;
pub mod r102_descr_faces;
pub mod r103_ab_notes;
pub mod r103_scalarclass;
#[doc(hidden)]
pub mod r86_census_face;
pub mod r87_ftable;
mod r88_census_face;
mod r90_census_face;
mod r90_cfloat_face;
mod r91_note_face;
mod r92_implloop;
mod r98_gptdmirror;
mod r99_castmethod;
pub mod runtime_ctx;
pub mod slots;
pub mod state;
/// gh #600 R114 — the gufunc re-entry census (fp-chain walk at the matmul arm).
pub mod state_r114census;
#[path = "state_r98_gptdmirror.rs"]
mod state_r98_gptdmirror;
pub mod unicode_classify;
pub mod value_conv;
pub mod value_map;
pub mod weakref_ctx;

pub use api::{method_registry, module_registry};
pub use state::slot_registry;
pub use state::{
    ce_newref, ce_xdecref, err_clear, err_is_set, err_set, err_take, from_value, py_false, py_none,
    py_true, CeHandle, CeKind, CeObject, CePayload,
};
pub use value_conv::to_value;
