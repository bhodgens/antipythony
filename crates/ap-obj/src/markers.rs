//! Send/Sync marker ledger for the ap-obj object graph (audit 2026-11-28).
//!
//! HISTORICAL: this module once carried staged Send/Sync markers
//! markers for every payload type `Value` can hold, sound only under the
//! GIL-era worker-serialization protocol. The 02.09b flip converted every
//! interior to Mutex/RwLock/atomics, and the 2026-11-28 audit wave converted
//! the last two stragglers (PyList.allocated `Cell` -> AtomicUsize;
//! PyObject's RefCell set had already gone Mutex in 02.09b P7). As of that
//! wave there are NO unsafeness markers left in this crate: every type
//! below is auto `Send + Sync` (compiler-proven):
//!
//! - PyString: two atomic idempotent caches (cached_len, cached_hash with
//!   the -1 => -2 CPython-parity normalization; same-value races benign).
//! - Tuple: immutable `Vec<Value>` fixed at construction.
//! - PyObject: all-Mutex/RwLock fields (object.rs has no Cell/RefCell).
//! - PyDict: `state: Mutex` + `epoch: AtomicU64`.
//! - PySet: `state: Mutex`.
//! - PyList: `items: Mutex` + `allocated: AtomicUsize`.
//! - TypeObject: mro Mutex (write-once frozen per 02.09a P4) + RwLocks +
//!   atomic version counters.
//! - Int/Big: plain data behind `Gc = Arc`.
//!
//! If you re-add a `Cell`/`RefCell` field to any of these types, the
//! compile now FAILS at the cross-thread use site (a shared `Gc<T>` handle
//! in a `Value` crossing a thread bound stops being `Send`). That failure
//! is the gate: write a NEW reviewed marker with the serialization story
//! named, never re-introduce a blanket claim.
//!
//! (The module stays as this ledger so the audit trail and the failure-mode
//! note survive; an empty file would invite someone to "re-stage" markers
//! without reading why they were deleted.)
