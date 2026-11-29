//! Closure-cell handles: `Arc<Mutex<Option<Value>>>`.
//!
//! Audit 2026-11-28 (weak-type fix): was `Arc<RefCell<Option<Value>>>` with
//! a staged Send+Sync marker claiming "the owning table's lock serializes
//! mutation" — but the frame.rs borrow sites hold no such table lock (the
//! cells travel inside `Loc` values inside frames shared cross-thread).
//! The Mutex IS the serialization now (compiler-enforced); both staged
//! markers are DELETED — auto Send+Sync. Hot-path note: an uncontended
//! lock/unlock is ~15ns on the supported targets vs ~1ns for a RefCell
//! flag; cell traffic is per-lookup (not per-bytecode) so the delta stays
//! inside interpreter-dispatch noise.

use std::ops::Deref;
use std::sync::Arc;

use ap_obj::Value;

pub struct CellSlotHandle(pub Arc<std::sync::Mutex<Option<Value>>>);

impl Deref for CellSlotHandle {
    type Target = std::sync::Mutex<Option<Value>>;
    fn deref(&self) -> &std::sync::Mutex<Option<Value>> {
        &self.0
    }
}

impl Clone for CellSlotHandle {
    fn clone(&self) -> Self {
        CellSlotHandle(self.0.clone())
    }
}

impl CellSlotHandle {
    pub fn new(v: Option<Value>) -> Self {
        CellSlotHandle(Arc::new(std::sync::Mutex::new(v)))
    }
}
