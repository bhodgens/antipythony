// Plan 10 S2 third slice: the weakref + dict-watcher runtime seam. Same
// registered-fn-pointer discipline as CapsuleFn: ap-run's ce_bridge
// installs one WeakrefFn at import; the exported PyWeakref_* /
// PyObject_ClearWeakRefs / PyDict_Watch* symbols dispatch through it.
// Every op is total (Option semantics).

use crate::runtime_ctx::ErrTbOut;
use ap_obj::value::Value;
use std::ffi::c_int;
use std::sync::OnceLock;

/// One weakref/dictwatch-domain op. Values cross by clone (the ErrTb model).
#[derive(Debug, Clone)]
pub enum WeakrefOp {
    /// (target, callback-or-None) -> Option<Value>: mint the runtime
    /// `_weakref_token` (weakref.ref semantics — the TypeError dialect for
    /// non-weakrefable targets crosses as the Err string).
    NewRef(Value, Option<Value>),
    /// (token) -> Option<Value>: weakref_call — Some(target) while alive,
    /// None dead.
    RefCall(Value),
    /// (target) -> Result<(), String>: clear the target's weakrefs WITHOUT
    /// firing callbacks (PyObject_ClearWeakRefs). Err = the exception CLASS
    /// for the SystemError dialect.
    ClearRefs(Value),
    /// (watcher_id, dict) -> (): mark the dict watched by that id.
    DictWatch(c_int, Value),
    /// (watcher_id, dict) -> (): clear the watch mark.
    DictUnwatch(c_int, Value),
    /// (watcher_id) -> (): note the table (the runtime keeps its own
    /// watched-dict bit per id).
    WatcherAdded(c_int),
}

/// The entry ABI: (op-by-move, out) -> 0 success / -1 no-answer.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — installed once by ap-run ce_bridge for the weakref op table.
pub type WeakrefFn = unsafe extern "C" fn(op: *const WeakrefOp, out: *mut ErrTbOut) -> c_int;

static WEAKREF_FN: OnceLock<WeakrefFn> = OnceLock::new();

/// Install the weakref-domain entry (idempotent, first wins).
pub fn install_weakref(f: WeakrefFn) -> bool {
    WEAKREF_FN.set(f).is_ok()
}

fn weakref_fn() -> Option<WeakrefFn> {
    WEAKREF_FN.get().copied()
}

/// Force the seam install from the ce side (the exported PyWeakref_*
/// symbols may fire before any PyObject_Call — the ce bridge cannot
/// depend on ap-run, so the install point is declared as an extern C ABI
/// fn the runtime binary exports; a missing symbol degrades to the
/// no-answer path exactly like an uninstalled seam).
pub fn ensure_installed() {
    extern "C" {
        fn apx_ensure_ce_seams();
    }
    // SAFETY: apx_ensure_ce_seams is the runtime's seam installer (see
    // ap-run ce_bridge's #[no_mangle] export); it is idempotent
    // (OnceLock first-wins) and takes no arguments.
    unsafe {
        apx_ensure_ce_seams();
    }
}

fn op_wr(op: WeakrefOp) -> Option<ErrTbOut> {
    let f = weakref_fn()?;
    let mut out = ErrTbOut::None_;
    // SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock
    // seam (first-wins, never uninstalled), called with pointers of the exact
    // ABI types, valid for the call's duration; the callee treats op as total.
    let rc = unsafe { (f)(&op, &mut out) };
    if rc != 0 {
        return None;
    }
    Some(out)
}

/// Mint a runtime weakref token over `target` (the weakref.ref shape).
/// None = the runtime refused (non-weakrefable; the TypeError dialect is
/// set on the ce error state by the dispatch — errors cross as the
/// Idx(1) sentinel so an ErrTbOut::Value is always a real token).
pub fn weakref_new_ref(target: &Value, callback: Option<Value>) -> Option<Value> {
    match op_wr(WeakrefOp::NewRef(target.clone(), callback)) {
        Some(ErrTbOut::Value(v)) => Some(v),
        Some(ErrTbOut::ErrText(cls, msg)) => {
            crate::state::err_set(&cls, msg);
            None
        }
        _ => None,
    }
}

/// weakref_call over a token value: Some(target) alive / None dead.
pub fn weakref_ref_call(token: &Value) -> Option<Value> {
    match op_wr(WeakrefOp::RefCall(token.clone()))? {
        ErrTbOut::Value(v) if !matches!(v, Value::None) => Some(v),
        _ => None,
    }
}

/// Clear `target`'s weakrefs without callbacks. Err = the exception class.
pub fn weakref_clear(target: &Value) -> Result<(), String> {
    match op_wr(WeakrefOp::ClearRefs(target.clone())) {
        Some(ErrTbOut::Unit) => Ok(()),
        Some(ErrTbOut::Value(Value::Str(s))) => Err(s.as_str().to_string()),
        _ => Err("SystemError".to_string()),
    }
}
/// Mark a dict watched by a watcher id (runtime-side bit).
pub fn dict_watch(watcher_id: c_int, dict: &Value) {
    if let Some(ErrTbOut::Unit) = op_wr(WeakrefOp::DictWatch(watcher_id, dict.clone())) {}
}

/// Clear a dict's watch mark.
pub fn dict_unwatch(watcher_id: c_int, dict: &Value) {
    if let Some(ErrTbOut::Unit) = op_wr(WeakrefOp::DictUnwatch(watcher_id, dict.clone())) {}
}

/// Note a watcher id in the runtime's table.
pub fn dict_watcher_added(watcher_id: c_int) {
    if let Some(ErrTbOut::Unit) = op_wr(WeakrefOp::WatcherAdded(watcher_id)) {}
}
