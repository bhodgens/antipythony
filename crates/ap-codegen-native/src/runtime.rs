//! Runtime context + helper functions the baseline JIT calls into.
//!
//! Every Python-visible behavior here goes through the ap-obj public
//! surface ONLY (cross-crate rule 2): `ap_obj::ops`, `Value`,
//! `PyException`. Interpreter-owned behavior (calling arbitrary Python
//! callables, attribute resolution against the runtime object model)
//! arrives as callbacks registered on [`ExecCtx`] by ap-run's entry hook
//! (leaf T1) — ap-codegen-native cannot depend on ap-run (ap-run depends
//! on US), so the seam is function pointers on the context.
//!
//! ABI: the JIT'd function is `extern "C" fn(*mut ExecCtx) -> i32`
//! (0 = returned, 1 = exception in flight). All boxed values live in one
//! flat slot array on the context (locals are the first entries, then
//! temps — indices are CLIF immediates); helpers read/write slots
//! directly. This is the boxed-Value baseline: no unboxing anywhere —
//! tier-1 typed regions are the only place unboxed values will exist.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_obj::value::Value;
use ap_obj::PyException;

use crate::feedback::{FeedbackCell, TypeTag};

/// Host callbacks the JIT'd code needs but ap-run owns (entry-hook seam).
/// 02.05b: every specializable site passes its feedback SLOT ID as the
/// first argument after `ctx` — the host cache and the feedback cell for
/// a site are keyed by the same id the CLIF embedded.
/// 02.05b (clippy type_complexity): the Call callback's signature is
/// factored out once.
pub type CallCallback = fn(
    ctx: &mut ExecCtx,
    slot: u32,
    callee_slot: u32,
    arg_start: u32,
    argc: u32,
    dst_slot: u32,
) -> Result<(), PyException>;

pub struct HostCallbacks {
    /// Resolve a global name (module globals → builtins chain, S-02-1).
    pub load_global:
        fn(ctx: &mut ExecCtx, slot: u32, name_idx: u32, dst_slot: u32) -> Result<(), PyException>,
    /// gh #359: store a value into a global-DECLARED name (`global x; x = v`)
    /// — runs the tree-walker's exact store_name chain so the store lands
    /// in the globals dict at the store point (nested in-body calls see it
    /// immediately; the exit-slot sync alone left them the stale value).
    pub store_global: fn(ctx: &mut ExecCtx, name_idx: u32, v_slot: u32) -> Result<(), PyException>,
    /// Call a Python-visible callable (ap-run's frame machinery).
    pub call: CallCallback,
    /// Attribute load (S-03-9 getattribute/MRO/descriptor protocol).
    pub load_attr: fn(
        ctx: &mut ExecCtx,
        slot: u32,
        obj_slot: u32,
        name_idx: u32,
        dst_slot: u32,
    ) -> Result<(), PyException>,
    /// Attribute store (S-03-10 setattr).
    pub store_attr:
        fn(ctx: &mut ExecCtx, obj_slot: u32, name_idx: u32, v_slot: u32) -> Result<(), PyException>,
}

/// The execution context one JIT'd function runs against.
pub struct ExecCtx {
    /// Flat slot array: locals first (params occupy 0..n_params), then
    /// temps. clif.rs fixes the layout before entry.
    pub slots: Vec<Value>,
    /// PERF-R1 ghoist: per-site globals-epoch records (index == ghoist site
    /// id; grown lazily by the arm helper). 0 = un-armed (the check treats
    /// it as first-pass and re-resolves). Fresh per ExecCtx — no cross-call
    /// staleness by construction.
    pub ghoist_epochs: Vec<u64>,
    /// Interned name table (idx → name) for LoadGlobal/LoadAttr sites.
    pub names: Vec<String>,
    /// Argument staging area for Call sites (host reads [arg_start..]).
    pub args: Vec<Value>,
    /// Parked return value (Return terminator writes it).
    pub ret: Value,
    /// In-flight exception (helper failure parks it here).
    pub pending_exc: Option<PyException>,
    /// Open exception-region stack (PushExcInfo/PopExcInfo discipline).
    pub exc_stack: Vec<u32>,
    /// #166: the in-flight-exception snapshot captured when each protected
    /// region was ENTERED (parallel to `exc_stack`; pushed by `h_push_exc`,
    /// popped by `h_pop_exc`). A handler entry pops its region's record,
    /// and the snapshot that region entered with is the "previous
    /// exception" CPython's POP_EXCEPT restores when the handler completes
    /// — instead of clearing an OUTER in-flight exception.
    pub saved_exc_stack: Vec<Option<PyException>>,
    /// #166: the entry snapshot of the region record most recently popped
    /// (`h_pop_exc`). `h_clear_exc` restores `pending_exc` from it, so a
    /// nested handler completion cannot destroy an enclosing handler's
    /// (helper-represented) in-flight exception.
    pub saved_pending_exc: Option<PyException>,
    /// The exception object bound by MatchExc (host reads for `as n`).
    pub matched_exc: Option<PyException>,
    /// gh #428: the slot id h_stage_exc staged the in-flight exception
    /// instance into (the region dispatch's exc_slot). The explicit-raise
    /// converter chains __context__ from it — CPython holds the in-flight
    /// exception current through the handler body / finally, and on the
    /// JIT route the STAGED RECORD is that exception (the region
    /// bookkeeping pops the record before the dispatch runs, so there is
    /// no surviving region record to read at raise time). Cleared by
    /// h_clear_exc (a completing handler pops the exception state).
    pub staged_exc_slot: Option<u32>,
    /// stdout accumulator (h_print writes; the host drains).
    pub out: Vec<u8>,
    /// Host callbacks (see [`HostCallbacks`]).
    pub host: HostCallbacks,
    /// Host-owned state pointer (02.05a entry-hook seam): ap-run parks
    /// its per-frame HostState (interpreter + frame + name table) here;
    /// the helpers transmute it back. The runtime itself never derefs it.
    pub host_data: *mut u8,
    /// 02.05b: the compiled function's feedback cells (one per SlotPlan
    /// site, slot id == index), owned by the JitFunc and parked here for
    /// the recording helpers. Null/0 when ICs are not wired (tests).
    pub ic_base: *mut FeedbackCell,
    pub ic_len: u32,
    /// 02.05c cold-twin seam: the CFG block id the twin should START at
    /// (region-exit continuation). 0 = from the top. Set by the fast path
    /// before a hand-off; cleared by the host after each call.
    pub twin_start: u32,
    /// gh #250 part A: the source line of the block the compiled body is
    /// currently executing (gh-#250 traceback linenos). The baseline /
    /// twin / prefix emitters bake one `h_line_note(ctx, line)` call at
    /// each block start (cfg `Block::line` — the ap-ir `Stmt::Line`
    /// marker); the host boundary (jit_call_body / aot_runtime) syncs it
    /// into `frame.last_line` after the call, so a raise leaving the
    /// compiled body attributes its traceback entry to the RAISE line —
    /// identical with the tree-walker and CPython — instead of falling
    /// back to the def line. AOT bodies write it too (harmless: the AOT
    /// boundary currently ignores it). Plain u32: written and read on the
    /// calling thread within one jit_call_body activation.
    pub jit_line: u32,
}

impl ExecCtx {
    pub fn new(num_slots: usize, host: HostCallbacks) -> Self {
        ExecCtx {
            slots: (0..num_slots).map(|_| Value::None).collect(),
            ghoist_epochs: Vec::new(),
            names: Vec::new(),
            args: Vec::new(),
            ret: Value::None,
            pending_exc: None,
            exc_stack: Vec::new(),
            saved_exc_stack: Vec::new(),
            saved_pending_exc: None,
            matched_exc: None,
            staged_exc_slot: None,
            out: Vec::new(),
            host,
            host_data: std::ptr::null_mut(),
            ic_base: std::ptr::null_mut(),
            ic_len: 0,
            twin_start: 0,
            jit_line: 0,
        }
    }

    #[inline]
    pub fn slot(&mut self, i: usize) -> &mut Value {
        &mut self.slots[i]
    }

    /// 02.05b: the feedback cell for a slot id (None when ICs are not
    /// wired or the id is out of range — callers then skip recording;
    /// never a wrong-answer path).
    #[inline]
    pub fn ic_cell(&self, slot: u32) -> Option<&FeedbackCell> {
        if slot < self.ic_len && !self.ic_base.is_null() {
            // SAFETY: ic_base points at ic_len FeedbackCells installed by
            // the caller before the JIT call (jit_hook parks the JitFunc-owned
            // cells; aot_runtime points it at the AOT module's IC data, which
            // link.rs allocates as slot_count * IC_CELL_PITCH bytes with
            // 8-byte alignment). slot < ic_len keeps the add() in bounds,
            // so the reference is valid for the ctx borrow's lifetime.
            Some(unsafe { &*self.ic_base.add(slot as usize) })
        } else {
            None
        }
    }
}

/// Helper return convention: 0 = ok, 1 = exception parked in
/// `ctx.pending_exc` (the JIT'd code branches to the raise edge).
pub type HelperStatus = i32;

/// PERF-R4: the OPEN helper's refusal code. `GUARD_FAIL_SENTINEL as
/// HelperStatus` truncates i64::MIN to 0 — the bridge's `rv != 0 → face`
/// check would read a refusal as SUCCESS and fall into the fast head
/// with never-written homes (bus error; R4-exercised: the snapshot
/// refusal arm is new — R3's open refused only on non-SharedList shapes
/// the admission had already excluded). Any nonzero i32 works; keep the
/// sentinel's "impossible status" flavor.
pub const OPEN_FAIL: HelperStatus = i32::MIN;

#[inline]
fn park_exc(ctx: &mut ExecCtx, e: PyException) -> HelperStatus {
    ctx.pending_exc = Some(e);
    1
}

// ---------------------------------------------------------------------------
// Opcode encodings (stable i64 ABI values the CLIF embeds as immediates)
// ---------------------------------------------------------------------------

/// BinOp encodings (mirrors ap_ir::expr::BinOp order).
pub const OP_ADD: i64 = 0;
pub const OP_SUB: i64 = 1;
pub const OP_MUL: i64 = 2;
pub const OP_MATMUL: i64 = 3;
pub const OP_DIV: i64 = 4;
pub const OP_FLOORDIV: i64 = 5;
pub const OP_MOD: i64 = 6;
pub const OP_POW: i64 = 7;
pub const OP_LSHIFT: i64 = 8;
pub const OP_RSHIFT: i64 = 9;
pub const OP_BOR: i64 = 10;
pub const OP_BXOR: i64 = 11;
pub const OP_BAND: i64 = 12;

fn decode_binop(op: i64) -> ap_obj::ops::BinOp {
    use ap_obj::ops::BinOp::*;
    match op {
        OP_ADD => Add,
        OP_SUB => Sub,
        OP_MUL => Mul,
        // MatMul has no ap-obj arm (S-01 spec 05: TypeError outside
        // numpy-likes) — unreachable via the encoder (cfg stage rejects
        // it before lowering; encoder keeps the ABI slot reserved).
        OP_MATMUL => Add,
        OP_DIV => TrueDiv,
        OP_FLOORDIV => FloorDiv,
        OP_MOD => Mod,
        OP_POW => Pow,
        OP_LSHIFT => LShift,
        OP_RSHIFT => RShift,
        OP_BOR => BitOr,
        OP_BXOR => BitXor,
        OP_BAND => BitAnd,
        _ => unreachable!("CLIF embeds only encoder constants"),
    }
}

/// CmpOp encodings (mirrors ap_ir::expr::CmpOp order).
pub const CMP_EQ: i64 = 0;
pub const CMP_NOTEQ: i64 = 1;
pub const CMP_LT: i64 = 2;
pub const CMP_LTE: i64 = 3;
pub const CMP_GT: i64 = 4;
pub const CMP_GTE: i64 = 5;
pub const CMP_IS: i64 = 6;
pub const CMP_ISNOT: i64 = 7;
pub const CMP_IN: i64 = 8;
pub const CMP_NOTIN: i64 = 9;

/// UnaryOp encodings.
pub const UOP_PLUS: i64 = 0;
pub const UOP_MINUS: i64 = 1;
pub const UOP_INVERT: i64 = 2;
pub const UOP_NOT: i64 = 3;

// ---------------------------------------------------------------------------
// Helpers — one public symbol per cfg::Inst that needs runtime work
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 02.05b IC recording: one shared helper (feedback.rs `record` — the same
// state machine the boxed binop sites already feed).
// ---------------------------------------------------------------------------

/// Record an operand tag (and, for binop sites, a second tag) into a site's
/// feedback cell. Allocation-free; skipped silently when ICs are unwired.
#[inline]
fn ic_record_tag(ctx: &ExecCtx, slot: u32, a: &Value, b: Option<&Value>) {
    if let Some(cell) = ctx.ic_cell(slot) {
        let ta = TypeTag::of(a);
        let tb = b.map(TypeTag::of);
        cell.record(ta, tb);
    }
}

/// D5: record an explicit tag PAIR where the second tag is a MARKER
/// (IterVal) not derivable from a Value. Same cell state machine.
#[inline]
fn ic_record_tag2(ctx: &ExecCtx, slot: u32, a: &Value, b: TypeTag) {
    if let Some(cell) = ctx.ic_cell(slot) {
        let ta = TypeTag::of(a);
        cell.record(ta, Some(b));
    }
}

/// BinOp through ap_obj::ops::binop (clauses S-01-3..S-03-25 preserved by
/// that surface — the JIT adds no semantics of its own). 02.05b: `slot`
/// carries the feedback slot id; both operand tags feed the cell.
#[export_name = "apjit_h_binop"]
pub extern "C" fn h_binop(
    ctx: &mut ExecCtx,
    slot: u32,
    op: i64,
    a: u32,
    b: u32,
    dst: u32,
) -> HelperStatus {
    let a = ctx.slots[a as usize].clone();
    let b = ctx.slots[b as usize].clone();
    match ap_obj::ops::binop(&a, decode_binop(op), &b) {
        Ok(v) => {
            ic_record_tag(ctx, slot, &a, Some(&b));
            ctx.slots[dst as usize] = v;
            0
        }
        Err(e) => park_exc(ctx, e),
    }
}

/// UnaryOp through the ap-obj surface.
#[export_name = "apjit_h_unaryop"]
pub extern "C" fn h_unaryop(ctx: &mut ExecCtx, op: i64, a: u32, dst: u32) -> HelperStatus {
    let v = ctx.slots[a as usize].clone();
    let r = match op {
        UOP_PLUS => Ok(v.clone()),
        UOP_MINUS => ap_obj::ops::neg(&v),
        UOP_INVERT => ap_obj::ops::invert(&v),
        UOP_NOT => {
            // S-01-27: `not x` is exactly True/False by truthiness.
            Ok(Value::Bool(!v.is_truthy()))
        }
        _ => unreachable!("CLIF embeds only encoder constants"),
    };
    match r {
        Ok(v) => {
            ctx.slots[dst as usize] = v;
            0
        }
        Err(e) => park_exc(ctx, e),
    }
}

/// Compare through the ap-obj surface.
/// Host membership reader (`a in b`), the same inverted-seam pattern as
/// SUBSCRIPT_GET_FN: ap-run owns the protocol surface (interp::contains),
/// the codegen seam reconstructs (bool, error-text) from it. Installed at
/// JIT init; None = unwired (tests) → fail-closed TypeError-free park.
type HostContains = fn(&ap_obj::value::Value, &ap_obj::value::Value) -> Result<bool, String>;

static CONTAINS_FN: std::sync::RwLock<Option<HostContains>> = std::sync::RwLock::new(None);

/// gh #428: the tier-1/adaptive explicit-raise converter (host-installed,
/// ap-run owns the impl — the chain semantics live with the interpreter's
/// exception machinery). The helper hands the host BOTH the raised VALUE
/// and the JIT ctx's in-flight candidate (the staged exception instance
/// from the region dispatch, or the helper-represented pending record
/// rebuilt as a Value is impossible here — so pending_exc rides the
/// second argument as None and the host reads nothing for it; the staged
/// slot covers the explicit-raise class of the bug). None = the baseline
/// h_raise semantics (the pre-#428 behavior; tests and host binaries
/// installed before the seam keep compiling unchanged).
static RAISE_CTX_FN: std::sync::RwLock<
    Option<fn(&ap_obj::value::Value, Option<ap_obj::value::Value>) -> ap_obj::value::Value>,
> = std::sync::RwLock::new(None);

/// gh #432: host reader for the INTERPRETER's in-flight exception (the
/// `current_exception` latch ap-run owns). A HELPER failure (IndexError
/// from h_subscript, KeyError from dict.get, ...) parks a PyException on
/// ctx.pending_exc and has NO Value form in this crate (cross-crate rule
/// 2), so the staged-slot in-flight candidate is None exactly when the
/// finally-raise needs the latch most. The host (ap-run's
/// install_inflight_chain) materializes the latch's instance Value at
/// install time; this side consults it after the staged slot misses.
/// None = unwired (unit tests / AOT pre-init): the staged-slot path
/// covers the explicit-raise class exactly as gh #428 shipped it.
static IN_FLIGHT_FN: std::sync::RwLock<Option<fn() -> Option<ap_obj::value::Value>>> =
    std::sync::RwLock::new(None);

/// gh #432: install the interpreter in-flight reader (ap-run calls once at
/// JIT init, next to set_raise_with_context).
pub fn set_in_flight_exc_reader(f: Option<fn() -> Option<ap_obj::value::Value>>) {
    *IN_FLIGHT_FN.write().unwrap() = f;
}

/// gh #432: host converter for the PENDING helper-failure record. A helper
/// failure parks a PyException on ctx.pending_exc; only ap-run can turn it
/// into a Value (cross-crate rule 2). Installed next to the reader above.
static PENDING_VALUE_FN: std::sync::RwLock<
    Option<fn(&ap_obj::exc::PyException) -> Option<ap_obj::value::Value>>,
> = std::sync::RwLock::new(None);

/// gh #432: install the pending-record converter (ap-run calls once at JIT
/// init). The fn must be TOTAL (any PyException -> an exception instance
/// Value); it never runs on unit-test/AOT pre-init paths (unwired = None).
pub fn set_pending_exc_value_reader(
    f: Option<fn(&ap_obj::exc::PyException) -> Option<ap_obj::value::Value>>,
) {
    *PENDING_VALUE_FN.write().unwrap() = f;
}

/// gh #428: install the raise-chaining converter. `f` receives the raised
/// VALUE the terminator parks plus the in-flight candidate VALUE (the
/// staged exception instance, when one is being handled), and returns the
/// chained instance VALUE to park instead; it must preserve the
/// `CallOutcome::Raised` exit contract (ret = instance, status 1).
pub fn set_raise_with_context(
    f: Option<fn(&ap_obj::value::Value, Option<ap_obj::value::Value>) -> ap_obj::value::Value>,
) {
    *RAISE_CTX_FN.write().unwrap() = f;
}

/// Install the host membership reader (ap-run calls once at entry).
pub fn set_host_contains(f: HostContains) {
    if let Ok(mut g) = CONTAINS_FN.write() {
        *g = Some(f);
    }
}

/// Static ordering arms (the pre-seam h_compare body) — the unwired
/// (unit-test) fallback; production routes via COMPARE_FULL_FN.
fn static_compare(
    a: &ap_obj::value::Value,
    op: i64,
    b: &ap_obj::value::Value,
) -> Result<ap_obj::value::Value, PyException> {
    let r = match op {
        CMP_LT => ap_obj::ops::lt(a, b),
        CMP_LTE => ap_obj::ops::lt(b, a).map(|gt| !gt),
        CMP_GT => ap_obj::ops::lt(b, a),
        CMP_GTE => ap_obj::ops::lt(a, b).map(|lt| !lt),
        _ => unreachable!("static_compare: non-ordering op"),
    };
    r.map(|v| ap_obj::value::Value::Bool(v))
}
#[export_name = "apjit_h_compare"]
pub extern "C" fn h_compare(ctx: &mut ExecCtx, op: i64, a: u32, b: u32, dst: u32) -> HelperStatus {
    use ap_obj::value::Value;
    let a = ctx.slots[a as usize].clone();
    let b = ctx.slots[b as usize].clone();
    // pp2-tier1 (s023 finding): Eq/NotEq are fine via ops::eq, but the
    // ORDERING ops need the FULL protocol (user_compare → __lt__/__gt__)
    // which lives in ap-run, not ap_obj::ops. Route ordering ops through
    // the host seam when wired; values_cmp stays the unwired fallback.
    let ordering_via_host = |op: i64| -> Option<Result<bool, String>> {
        if !matches!(op, CMP_LT | CMP_LTE | CMP_GT | CMP_GTE) {
            return None;
        }
        let f = COMPARE_FULL_FN.read().ok().and_then(|g| *g)?;
        Some(f(&a, op, &b))
    };
    let r = match op {
        CMP_EQ => Ok(Value::Bool(ap_obj::ops::eq(&a, &b))),
        CMP_NOTEQ => Ok(Value::Bool(!ap_obj::ops::eq(&a, &b))),
        CMP_LT | CMP_LTE | CMP_GT | CMP_GTE => match ordering_via_host(op) {
            Some(Ok(v)) => Ok(Value::Bool(v)),
            Some(Err(class_msg)) => {
                let (class, msg) = match class_msg.split_once(": ") {
                    Some((c, m)) => (c.to_string(), m.to_string()),
                    None => ("TypeError".to_string(), class_msg),
                };
                let class: &'static str = {
                    thread_local! {
                        static INTERNED: std::cell::RefCell<
                            std::collections::HashMap<String, &'static str>,
                        > = std::cell::RefCell::new(std::collections::HashMap::new());
                    }
                    INTERNED.with(|m| {
                        let mut m = m.borrow_mut();
                        if let Some(s) = m.get(&class) {
                            return *s;
                        }
                        let leaked: &'static str = Box::leak(class.clone().into_boxed_str());
                        m.insert(class.clone(), leaked);
                        leaked
                    })
                };
                let exc = PyException::new(class, msg);
                return park_exc(ctx, exc);
            }
            // Unwired (tests): fall through to the static values_cmp arms.
            None => static_compare(&a, op, &b),
        },
        CMP_IS | CMP_ISNOT => {
            // Identity: same object or same singleton value.
            let same = a_ptr_eq(&a, &b);
            Ok(Value::Bool(if op == CMP_IS { same } else { !same }))
        }
        CMP_IN | CMP_NOTIN => {
            // `a in b` — membership via the host seam (interp::contains;
            // iteration protocol over b). Unwired (tests) → fail-closed.
            let f = CONTAINS_FN.read().ok().and_then(|g| *g);
            match f {
                Some(f) => match f(&a, &b) {
                    Ok(has) => Ok(Value::Bool(if op == CMP_IN { has } else { !has })),
                    Err(class_msg) => {
                        let (class, msg) = match class_msg.split_once(": ") {
                            Some((c, m)) => (c.to_string(), m.to_string()),
                            None => ("TypeError".to_string(), class_msg),
                        };
                        let class: &'static str = {
                            // Same leak-intern pattern as h_subscript.
                            thread_local! {
                                static INTERNED: std::cell::RefCell<
                                    std::collections::HashMap<String, &'static str>,
                                > = std::cell::RefCell::new(std::collections::HashMap::new());
                            }
                            INTERNED.with(|m| {
                                let mut m = m.borrow_mut();
                                if let Some(s) = m.get(&class) {
                                    return *s;
                                }
                                let leaked: &'static str =
                                    Box::leak(class.clone().into_boxed_str());
                                m.insert(class.clone(), leaked);
                                leaked
                            })
                        };
                        Err(PyException::new(class, msg))
                    }
                },
                None => Err(PyException::new(
                    "TypeError",
                    "membership (in) not supported by baseline JIT yet",
                )),
            }
        }
        _ => unreachable!("CLIF embeds only encoder constants"),
    };
    match r {
        Ok(v) => {
            ctx.slots[dst as usize] = v;
            0
        }
        Err(e) => park_exc(ctx, e),
    }
}

fn a_ptr_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::None, Value::None) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Ellipsis, Value::Ellipsis) => true,
        // hp-forloop (s031 gate): NotImplemented is a runtime SINGLETON
        // semantically (`ok is not NotImplemented` in _py_abc's
        // __subclasscheck__), but each creation site mints a fresh marker
        // object — identify by name, exactly as the tree-walker's
        // value_is does (interp.rs value_is, 02.03b-fix). The JIT'd
        // h_compare CMP_IS/CMP_NOTEQ arm was missing this, so the
        // `ok is not NotImplemented` gate in any JIT'd body inverted.
        (Value::Obj(x), Value::Obj(y))
            if x.name == "NotImplemented"
                && y.name == "NotImplemented"
                && x.kind == ap_obj::ObjKind::Opaque
                && y.kind == ap_obj::ObjKind::Opaque =>
        {
            true
        }
        // Gc-backed arms (Gc<T> = Arc<T>): same allocation ⇒ same object.
        (Value::Str(x), Value::Str(y)) => std::sync::Arc::ptr_eq(x, y),
        // gh#184 pin finding: the CONTAINER arms were missing here, so any
        // `x is y` over list/tuple/dict/set/bytes inside a JIT'd body was
        // unconditionally false (the tree-walker's value_is keeps all of
        // them). The list-`+=`-aliasing probe (`l1 += [2]; l2 is l1`) is
        // the observable face: the aug mutates in place, the identity test
        // must answer True exactly as tier-0 does. Same rule as interp.rs
        // value_is — every Gc-backed variant is Arc-ptr-equality.
        (Value::List(x), Value::List(y)) => std::sync::Arc::ptr_eq(x, y),
        (Value::Tuple(x), Value::Tuple(y)) => std::sync::Arc::ptr_eq(x, y),
        (Value::Dict(x), Value::Dict(y)) => std::sync::Arc::ptr_eq(x, y),
        (Value::Set(x), Value::Set(y)) => std::sync::Arc::ptr_eq(x, y),
        (Value::Frozen(x), Value::Frozen(y)) => std::sync::Arc::ptr_eq(x, y),
        (Value::Bytes(x), Value::Bytes(y)) => std::sync::Arc::ptr_eq(x, y),
        // 02.05c gate fix (latent 02.05a bug exposed when the h_call
        // arity fix first let class bodies reach the baseline JIT): the
        // Obj arm (classes, instances, functions, modules) — `cls is A`
        // was unconditionally false, so every `is` over objects diverged
        // from the tree-walker. Same allocation ⇒ same object (the same
        // rule interp.rs's `is` uses).
        (Value::Obj(x), Value::Obj(y)) => std::sync::Arc::ptr_eq(x, y),
        _ => false,
    }
}

/// Truthiness test (S-01-27 falsy set) — result is a boxed bool.
#[export_name = "apjit_h_truthy"]
pub extern "C" fn h_truthy(ctx: &mut ExecCtx, a: u32, dst: u32) -> HelperStatus {
    let t = ctx.slots[a as usize].is_truthy();
    ctx.slots[dst as usize] = Value::Bool(t);
    0
}

/// Load a local slot into another slot (NULL-if-unbound modeled as None).
#[export_name = "apjit_h_load_local"]
pub extern "C" fn h_load_local(ctx: &mut ExecCtx, src: u32, dst: u32) -> HelperStatus {
    let v = ctx.slots[src as usize].clone();
    ctx.slots[dst as usize] = v;
    0
}

/// Store a value into a local slot.
#[export_name = "apjit_h_store_local"]
pub extern "C" fn h_store_local(ctx: &mut ExecCtx, src: u32, dst: u32) -> HelperStatus {
    let v = ctx.slots[src as usize].clone();
    ctx.slots[dst as usize] = v;
    0
}

/// Global load through the host seam (NameError on unbound — S-02-1).
/// 02.05b: `slot` keys the GlobalIC (host cache + feedback cell).
#[export_name = "apjit_h_load_global"]
pub extern "C" fn h_load_global(
    ctx: &mut ExecCtx,
    slot: u32,
    name_idx: u32,
    dst: u32,
) -> HelperStatus {
    match (ctx.host.load_global)(ctx, slot, name_idx, dst) {
        Ok(()) => 0,
        Err(e) => park_exc(ctx, e),
    }
}

// ---------------------------------------------------------------------------
// PERF-R1 ghoist: loop-invariant global hoist runtime pair.
//
// The epoch source is the executing frame's globals dict — the SAME dict
// jit_lookup_global resolves names against (lookup_name_pub → Frame::lookup
// → self.globals). The frame pointer rides ExecCtx as a host fn (the
// ITER_NEW_FN precedent): ap-run installs the getter once at tier init /
// AOT registration; the helpers below degrade conservatively when it is
// absent (unwired → the check ALWAYS re-resolves: byte-identical with the
// unhoisted route, zero hoist win — fail-closed, never wrong).
// ---------------------------------------------------------------------------

/// Host callback type: the mutation epoch of the EXECUTING frame's globals
/// dict (None → unknown/conservative). The ExecCtx param reaches the
/// frame through jit_hook's HostState (host_data) — both the JIT route and
/// the AOT route box a HostState carrying `frame: Arc<Frame>`.
pub type GlobalsEpochFn = fn(&mut ExecCtx) -> Option<u64>;

static GLOBALS_EPOCH_FN: std::sync::RwLock<Option<GlobalsEpochFn>> = std::sync::RwLock::new(None);

/// Init seam (ap-run jit_hook tier init + aot_set_manifest registration).
pub fn set_globals_epoch_fn(f: Option<GlobalsEpochFn>) {
    if let Ok(mut g) = GLOBALS_EPOCH_FN.write() {
        *g = f;
    }
}

fn globals_epoch(ctx: &mut ExecCtx) -> Option<u64> {
    let f = GLOBALS_EPOCH_FN.read().ok().and_then(|g| *g);
    f.and_then(|f| f(ctx))
}

/// The un-armed sentinel for a ghoist site (a real epoch can never be
/// this value in practice; 0 is a LEGAL dict epoch, so the sentinel must
/// not be 0).
const GHOIST_UNARMED: u64 = u64::MAX;

/// PERF-R1 ghoist: the PURE per-iteration freshness probe. Writes a boxed
/// Bool into `bit_dst`: true = the site is armed AND the globals epoch is
/// unchanged since the last resolve (the hoist temp holds a fresh value —
/// the fast edge continues in-loop); false = first iteration, unwired
/// epoch fn, or a rebind since the last resolve (the slow edge resolves).
/// Never raises. Boxing cost per iteration: one Bool value write; the
/// compare itself is one Acquire atomic load.
#[export_name = "apjit_h_ghoist_probe"]
pub extern "C" fn h_ghoist_probe(ctx: &mut ExecCtx, site: u32, bit_dst: u32) -> HelperStatus {
    let fresh = match globals_epoch(ctx) {
        Some(e) => {
            let armed = ctx.ghoist_epochs.get(site as usize).copied();
            armed == Some(e) && armed != Some(GHOIST_UNARMED)
        }
        None => false, // unwired: always resolve (conservative)
    };
    ctx.slots[bit_dst as usize] = Value::Bool(fresh);
    0
}

/// PERF-R1 ghoist: resolve — run the EXACT host chain the unhoisted
/// `apjit_h_load_global` would run (ctx.host.load_global → lookup_name_pub)
/// into the hoist temp `ht`, then arm the site with the CURRENT epoch.
/// Raiseable (NameError on unbound — identical class/message/time-window
/// semantics to the unhoisted load; the slow-path block carries the
/// preheader's raise edge).
#[export_name = "apjit_h_ghoist_resolve"]
pub extern "C" fn h_ghoist_resolve(
    ctx: &mut ExecCtx,
    site: u32,
    name_idx: u32,
    ht: u32,
) -> HelperStatus {
    match (ctx.host.load_global)(ctx, 0, name_idx, ht) {
        Ok(()) => {
            // Arm AFTER a successful resolve (slot 0 is a harmless IC key —
            // the hoisted site has no feedback slot of its own by design).
            let epoch = globals_epoch(ctx).unwrap_or(GHOIST_UNARMED);
            let idx = site as usize;
            if ctx.ghoist_epochs.len() <= idx {
                ctx.ghoist_epochs.resize(idx + 1, GHOIST_UNARMED);
            }
            ctx.ghoist_epochs[idx] = epoch;
            0
        }
        Err(e) => park_exc(ctx, e),
    }
}

/// Attribute load through the host seam (S-03-9). 02.05b: `slot` keys the
/// AttrIC (host cache + feedback cell).
#[export_name = "apjit_h_load_attr"]
pub extern "C" fn h_load_attr(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    name_idx: u32,
    dst: u32,
) -> HelperStatus {
    match (ctx.host.load_attr)(ctx, slot, obj, name_idx, dst) {
        Ok(()) => 0,
        Err(e) => park_exc(ctx, e),
    }
}

/// Attribute store through the host seam (S-03-10).
#[export_name = "apjit_h_store_attr"]
pub extern "C" fn h_store_attr(ctx: &mut ExecCtx, obj: u32, name_idx: u32, v: u32) -> HelperStatus {
    match (ctx.host.store_attr)(ctx, obj, name_idx, v) {
        Ok(()) => 0,
        Err(e) => park_exc(ctx, e),
    }
}

/// gh #359: global-declared store — (ctx, name_idx, v_slot). The host
/// callback runs the tree-walker's store_name chain (declared-global →
/// the frame's globals dict) at the STORE POINT.
#[export_name = "apjit_h_store_global"]
pub extern "C" fn h_store_global(ctx: &mut ExecCtx, name_idx: u32, v: u32) -> HelperStatus {
    match (ctx.host.store_global)(ctx, name_idx, v) {
        Ok(()) => 0,
        Err(e) => park_exc(ctx, e),
    }
}

/// Call through the host seam (S-02-7..S-02-10, S-03-28). Args are staged
/// in ctx.args[arg_start..arg_start+argc] by the JIT'd code before the call.
/// 02.05b: `slot` keys the CallIC (host cache + feedback cell; the callee
/// tag feeds the cell).
#[export_name = "apjit_h_call"]
pub extern "C" fn h_call(
    ctx: &mut ExecCtx,
    slot: u32,
    callee: u32,
    arg_start: u32,
    argc: u32,
    dst: u32,
) -> HelperStatus {
    match (ctx.host.call)(ctx, slot, callee, arg_start, argc, dst) {
        Ok(()) => 0,
        Err(e) => {
            // gh #428: jit_call's Raise arm kept the raised exception's
            // INSTANCE in ctx.ret (the PyException channel cannot carry
            // the chain dunders). park_exc only touches pending_exc, so
            // the instance stays parked in ret — h_stage_exc stages it
            // (preference arm) and the staged-slot trace names it.
            park_exc(ctx, e)
        }
    }
}

// ---------------------------------------------------------------------------
// fused-loop leaf 18: the MONO-CALL fast lane.
//
// The host seam type ap-run installs at JIT init (the AUGOP_FN precedent:
// codegen cannot depend on ap-run, so the lane rides a fn-pointer seam).
// The lane receives the SAME operands h_call's host body (jit_call) gets,
// PLUS the feedback slot so it can read/record the CallIC cell. Contract:
//   * the lane serves ONLY def-shaped callees it can dispatch through its
//     cached per-fn_id plan; ANY other callee value (or an unwired plan
//     edge) must be served by the lane's own bail arm, which routes the
//     EXACT jit_call body — byte-identical to the plain h_call face;
//   * exceptions park through the same pending_exc discipline h_call uses.
// The UNWIRED default (unit tests, AOT pre-init) delegates to h_call
// verbatim — byte-identical to the pre-leaf-18 behavior by construction.
// ---------------------------------------------------------------------------
/// Host mono-call lane (ap-run's jit_call_mono route).
pub type HostCallMono = fn(
    ctx: &mut ExecCtx,
    slot: u32,
    callee_slot: u32,
    arg_start: u32,
    argc: u32,
    dst_slot: u32,
) -> Result<(), ap_obj::PyException>;

static CALL_MONO_FN: std::sync::RwLock<Option<HostCallMono>> = std::sync::RwLock::new(None);

/// Install the host mono-call lane (ap-run calls once at JIT init).
pub fn set_host_call_mono(f: Option<HostCallMono>) {
    if let Ok(mut g) = CALL_MONO_FN.write() {
        *g = f;
    }
}

/// The extended-route mono-call face. Same operand shape as `h_call`
/// (the emitter arm is a pure face swap). Unwired → the exact `h_call`
/// body (byte-identical twin).
#[export_name = "apjit_h_call_mono"]
pub extern "C" fn h_call_mono(
    ctx: &mut ExecCtx,
    slot: u32,
    callee: u32,
    arg_start: u32,
    argc: u32,
    dst: u32,
) -> HelperStatus {
    let lane = CALL_MONO_FN.read().ok().and_then(|g| *g);
    match lane {
        Some(f) => match f(ctx, slot, callee, arg_start, argc, dst) {
            Ok(()) => 0,
            Err(e) => park_exc(ctx, e),
        },
        // Unwired (unit tests / AOT pre-init): the exact h_call route.
        None => h_call(ctx, slot, callee, arg_start, argc, dst),
    }
}

/// print() fast path used by the hello-world parity probe: str() the value
/// (ap_obj::ops::to_str — C-18 rendering through the ap-obj surface) and
/// append to ctx.out; the host flushes.
#[export_name = "apjit_h_print"]
pub extern "C" fn h_print(ctx: &mut ExecCtx, v: u32) -> HelperStatus {
    let v = ctx.slots[v as usize].clone();
    match ap_obj::ops::to_str(&v) {
        Ok(s) => {
            ctx.out.extend_from_slice(s.as_bytes());
            ctx.out.push(b'\n');
            0
        }
        Err(e) => park_exc(ctx, e),
    }
}

/// PushExcInfo: open a protected region.
#[export_name = "apjit_h_push_exc"]
pub extern "C" fn h_push_exc(ctx: &mut ExecCtx, region: u32) -> HelperStatus {
    // #166: capture the exception state this region ENTERS with (the
    // enclosing handler's in-flight exception, or None) — the "previous
    // exception" CPython's PUSH_EXC_INFO/POP_EXCEPT pair saves and
    // restores, so a nested handler completion cannot destroy it.
    ctx.saved_exc_stack.push(ctx.pending_exc.clone());
    ctx.exc_stack.push(region);
    0
}

/// PopExcInfo: close a protected region (VERIFIER RULE companion — the
/// cfg verifier guarantees every exit edge emits this call).
#[export_name = "apjit_h_pop_exc"]
pub extern "C" fn h_pop_exc(ctx: &mut ExecCtx, region: u32) -> HelperStatus {
    // Pop down to (and including) `region`; mismatch = internal bug, but
    // fail-closed: report as a runtime error, never continue silently.
    let saved = ctx.saved_exc_stack.pop().flatten();
    match ctx.exc_stack.pop() {
        Some(r) if r == region => {
            // #166: the record is gone; surface the snapshot it entered
            // with so a completing handler can restore it (POP_EXCEPT).
            ctx.saved_pending_exc = saved;
            0
        }
        other => {
            ctx.exc_stack = Vec::new();
            ctx.saved_exc_stack = Vec::new();
            ctx.saved_pending_exc = None;
            park_exc(
                ctx,
                PyException::new(
                    "SystemError",
                    format!(
                        " PopExcInfo region mismatch: expected {region}, got {:?}",
                        other
                    ),
                ),
            )
        }
    }
}

/// StageExc: the exception-table dispatch entry — normalize the in-flight
/// exception into the staged value slot `dst` ONCE, so the handler binding
/// and every bare `raise` reached from that dispatch re-raise the same
/// exception (CPython's PUSH_EXC_INFO record analogue).
///
/// Two representations exist at a dispatch entry:
///
/// * a value raise — `h_raise` parked the exception INSTANCE in `ctx.ret`
///   (`pending_exc` empty); stage it into `dst` and clear `ret` so a later
///   bare `raise` outside any handler cannot mistake a stale raise value
///   for an in-flight exception;
/// * a helper failure — the exception is host-represented in
///   `ctx.pending_exc` and has NO `Value` form in this crate (cross-crate
///   rule 2: `PyException` ⇄ `Value` conversion belongs to ap-run), so the
///   slot stages `None` and the record stays in `pending_exc`, which is
///   what a bare `raise` (and the frame boundary) then propagates.
#[export_name = "apjit_h_stage_exc"]
pub extern "C" fn h_stage_exc(ctx: &mut ExecCtx, dst: u32) -> HelperStatus {
    // gh #428: a non-None ret is the raised exception INSTANCE the host
    // boundary kept alive across a JIT frame boundary (jit_call's Raise
    // arm) — it carries the chain dunders, so it stages in preference to
    // the empty placeholder the helper-record form stages.
    let staged = if !matches!(ctx.ret, Value::None) {
        std::mem::replace(&mut ctx.ret, Value::None)
    } else if ctx.pending_exc.is_some() {
        Value::None
    } else {
        std::mem::replace(&mut ctx.ret, Value::None)
    };
    ctx.ret = Value::None;
    ctx.slots[dst as usize] = staged;
    // gh #428: record WHERE the in-flight exception instance lives — the
    // explicit-raise converter chains __context__ from it (CPython holds
    // the in-flight exception current through the handler body / finally;
    // the region bookkeeping pops the record before the dispatch runs, so
    // the staged slot is the only surviving trace of it).
    ctx.staged_exc_slot = Some(dst);
    0
}

/// ClearExc: a handler completed normally — nothing is in flight any more.
/// CPython pops the exception state at the end of an `except` body
/// (POP_EXCEPT); without this the handler's exception would stay parked and
/// a LATER bare `raise` (or a later try's dispatch) would re-raise it.
#[export_name = "apjit_h_clear_exc"]
pub extern "C" fn h_clear_exc(ctx: &mut ExecCtx) -> HelperStatus {
    // #166: CPython's POP_EXCEPT RESTORES the exception state that was in
    // effect before this handler (the enclosing handler's in-flight
    // exception, or None) rather than wiping all state. The region's entry
    // snapshot was captured by `h_push_exc` and surfaced by `h_pop_exc` at
    // the handler entry (`saved_pending_exc`). Restoring it keeps an OUTER
    // helper-represented exception alive across a nested inner try/except
    // — a bare `raise` after the inner handler must still re-raise the
    // outer exception — while a top-level handler still clears to `None`
    // (its region entered with nothing in flight), so a later bare `raise`
    // is still `RuntimeError`.
    ctx.pending_exc = ctx.saved_pending_exc.take();
    ctx.ret = Value::None;
    ctx.matched_exc = None;
    // gh #428: a completing handler pops the exception state — nothing is
    // in flight any more, so the staged-slot trace clears with it.
    ctx.staged_exc_slot = None;
    0
}

/// MatchExc: bind the staged in-flight exception for the region's handler
/// chain. A bare `except:` matches ANY in-flight exception unconditionally
/// (S-02-31); typed handlers still fail closed at cfg lowering, so the
/// matcher half of this helper stays host-owned (ap-run classes.rs).
///
/// `_region` stays in the ABI because clif.rs's helper signature table
/// declares the region immediate; `bind` is the `as n` local slot (-1 when
/// the handler binds no name) and `exc_slot` is the StageExc slot. Binding
/// copies the staged INSTANCE, never `None`: a re-raised or bound exception
/// must be the same object the body raised (identity is observable through
/// `except ValueError as e` + a later `raise e`).
#[export_name = "apjit_h_match_exc"]
pub extern "C" fn h_match_exc(
    ctx: &mut ExecCtx,
    _region: u32,
    bind: i64,
    exc_slot: u32,
) -> HelperStatus {
    if bind >= 0 {
        ctx.slots[bind as usize] = ctx.slots[exc_slot as usize].clone();
    }
    0
}

/// Reraise: propagate the in-flight exception outward (host reads
/// `pending_exc` / `ret` at the function boundary).
///
/// This is the bare `raise` reached with NO handler active in this frame —
/// the cfg stage lowers that shape to this helper + an unreachable block.
/// CPython raises `RuntimeError("No active exception to reraise")` there
/// (verified against CPython 3.14.7); the same branch is reached when a
/// bare `raise` runs in a `finally` that is not on an exception path.
/// With something genuinely in flight (an unmatched handler dispatch, a
/// finally running on the unwind path) the record is forwarded untouched.
#[export_name = "apjit_h_reraise"]
pub extern "C" fn h_reraise(ctx: &mut ExecCtx) -> HelperStatus {
    if ctx.pending_exc.is_some() || !matches!(ctx.ret, Value::None) {
        return 1;
    }
    park_exc(
        ctx,
        PyException::new("RuntimeError", "No active exception to reraise"),
    )
}

// ---------------------------------------------------------------------------
// Const materialization helpers (clif.rs Const lowering)
// ---------------------------------------------------------------------------

#[export_name = "apjit_h_const_none"]
pub extern "C" fn h_const_none(ctx: &mut ExecCtx, dst: u32) -> HelperStatus {
    ctx.slots[dst as usize] = Value::None;
    0
}

#[export_name = "apjit_h_const_bool"]
pub extern "C" fn h_const_bool(ctx: &mut ExecCtx, dst: u32, v: i64) -> HelperStatus {
    ctx.slots[dst as usize] = Value::Bool(v != 0);
    0
}

#[export_name = "apjit_h_const_int"]
pub extern "C" fn h_const_int(ctx: &mut ExecCtx, dst: u32, v: i64) -> HelperStatus {
    ctx.slots[dst as usize] = Value::Int(ap_obj::Int::from_i64(v));
    0
}

#[export_name = "apjit_h_const_float"]
pub extern "C" fn h_const_float(ctx: &mut ExecCtx, dst: u32, bits: i64) -> HelperStatus {
    let f = f64::from_bits(bits as u64);
    ctx.slots[dst as usize] = Value::Float(f);
    0
}

/// `ptr` points at a static byte payload in the JIT data section (alive
/// for the module's lifetime — the JitFunc owns the blob).
#[export_name = "apjit_h_const_str"]
pub extern "C" fn h_const_str(ctx: &mut ExecCtx, dst: u32, ptr: i64, len: i64) -> HelperStatus {
    // SAFETY: ptr/len are the JIT-emitted const-str operand pair: ptr
    // targets a static byte payload in the JIT data section owned by
    // the JitFunc (alive for the module's lifetime) and len is the
    // emitter-recorded byte length of that same constant, so the
    // [ptr, ptr+len) range is valid, initialized, and never mutated.
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    match std::str::from_utf8(bytes) {
        Ok(s) => {
            ctx.slots[dst as usize] = Value::Str(ap_obj::PyString::new(s));
            0
        }
        Err(_) => park_exc(
            ctx,
            PyException::new("SystemError", "non-UTF8 string constant"),
        ),
    }
}

/// B2/F1: a string constant that may carry a lone surrogate, as WTF-8
/// bytes. Same operand shape as `apjit_h_const_str`; the difference is
/// that the payload is materialized with `PyString::from_wtf8` — it never
/// becomes a Rust `str`, so a `"\ud800"` literal compiles instead of
/// parking `SystemError: non-UTF8 string constant`.
#[export_name = "apjit_h_const_wtf8"]
pub extern "C" fn h_const_wtf8(ctx: &mut ExecCtx, dst: u32, ptr: i64, len: i64) -> HelperStatus {
    // SAFETY: identical contract to h_const_str — ptr/len are the
    // JIT-emitted const-wtf8 operand pair, ptr targets a static byte
    // payload in the JIT data section owned by the JitFunc (alive for the
    // module's lifetime) and len is that constant's emitter-recorded byte
    // length, so [ptr, ptr+len) is valid, initialized, and never mutated.
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    ctx.slots[dst as usize] = Value::Str(ap_obj::PyString::from_wtf8(bytes));
    0
}

// ---------------------------------------------------------------------------
// 02.05c — tier-1 typed-region helpers + stats.
//
// The typed fast path keeps unboxed i64s in CLIF registers; ALL boxed state
// still lives in ctx.slots (write-through stores), so no pointer-typed CLIF
// value exists even in tier-1 (the gc_value_declarations set stays empty —
// see PROGRESS-0205c). Guards are VALUE-level (type + smi range), re-checked
// on every region load: a guard never caches across executions, so nothing
// here consumes the 02.05b version counters (those remain for the future
// IC-consuming codegen; a type flip degrades the path to the cold twin,
// which recomputes with baseline semantics).
// ---------------------------------------------------------------------------

/// Guard-load failure sentinel: `i64::MIN`, OUTSIDE the smi domain
/// ([-2^59, 2^59)) so it can never collide with a real fast-path value.
/// Guard helpers return it on any non-`Int::Smi` operand; the JIT'd caller
/// compares and branches to the cold-twin hand-off.
pub const GUARD_FAIL_SENTINEL: i64 = i64::MIN;

/// Guard-load: read ctx slot `idx`; `Value::Int(Int::Smi(v))` → `v`, ANY
/// other boxed shape (Bool, bigint Int, Float, Str, …) → the sentinel.
/// Bool never enters the fast path as a loaded local (bool ⊂ int for
/// arithmetic, but the BOXED shape must round-trip — `return flag` must
/// return `True`, not `1` — so bools deopt to the twin, which boxes
/// exactly).
#[export_name = "apjit_h_slot_smi_v"]
pub extern "C" fn h_slot_smi_v(ctx: &mut ExecCtx, idx: u32) -> i64 {
    match &ctx.slots[idx as usize] {
        Value::Int(ap_obj::Int::Smi(s)) => *s,
        _ => {
            if seamdbg() {
                eprintln!(
                    "[SEAMDBG] slot_smi_v FAIL slot{idx} val={:?}",
                    ctx.slots[idx as usize]
                );
            }
            GUARD_FAIL_SENTINEL
        }
    }
}

/// A-4 perf-mode widened slot load: accepts Smi AND any Int whose
/// magnitude fits i64 (`Int::to_i64` — the Big-fits-i64 variant too).
/// The strict smi gate (`h_slot_smi_v`) is DELIBERATELY narrower; this
/// helper is the P1 relaxation surface (machine-word domain = full i64).
/// Sentinel convention unchanged (GUARD_FAIL_SENTINEL → twin, exact).
#[export_name = "apjit_h_slot_i64_v"]
pub extern "C" fn h_slot_i64_v(ctx: &mut ExecCtx, idx: u32) -> i64 {
    match &ctx.slots[idx as usize] {
        Value::Int(i) => match i.to_i64() {
            Some(v) => v,
            None => GUARD_FAIL_SENTINEL,
        },
        _ => GUARD_FAIL_SENTINEL,
    }
}

/// Typed multiply with exact-overflow detection (the one typed op whose
/// i64 result can leave i64). Exact: `checked_mul`, `None` → the sentinel
/// (the caller side-exits; the cold twin recomputes with bigint promotion
/// — same value, exact).
#[export_name = "apjit_h_mul_smi"]
pub extern "C" fn h_mul_smi(a: i64, b: i64) -> i64 {
    match a.checked_mul(b) {
        Some(v) => v,
        None => GUARD_FAIL_SENTINEL,
    }
}

/// Typed store (write-through): box the i64 into a ctx slot. By the typed
/// invariant every fast-path value is in the smi domain (each BinOp result
/// is range-checked), so this never allocates.
#[export_name = "apjit_h_store_smi"]
pub extern "C" fn h_store_smi(ctx: &mut ExecCtx, slot: u32, v: i64) -> HelperStatus {
    ctx.slots[slot as usize] = Value::Int(ap_obj::Int::from_i64(v));
    0
}

// ---------------------------------------------------------------------------
// PERF-R3 — the AOT RAW-LIST CURSOR loop (Lane 1) + unboxed loop-carried
// counter store (Lane 2's exit face).
//
// The AOT object lane has NO feedback snapshots and NO tier-1 driver, so no
// typed region ever forms there: `for k in some_list` pays the FULL boxed
// protocol per element — IterNew mints a PyIterator + table entry, each
// IterNext clones the iterator handle, takes the iterator-table RwLock,
// locks the state Mutex, pulls a boxed Value, mints a Big per 2^62-band
// element, and writes BOTH slots. Measured (R2C decomposition): 80.9
// ns/iter on the empty-loop control vs CPython 12.2. The raw D7 seam
// CANNOT serve the p09 shape (elements outside the positive-smi band are
// refused per pull), so the entire 80 ns is the AOT dispatch floor.
//
// The fix mirrors the tier-1 For-head chain at the AOT emit level: when a
// function's block shape is EXACTLY the hp-forloop desugar over a list
// (admission below — static, fail-closed), the emitter rewrites the
// (IterNew, head: [OsrPoll, IterNext], Branch, body..., Goto head) chain
// into a REGISTER loop:
//
//   entry (once): resolve the list handle from the iterable slot
//                 (apjit_h_list_cursor_open — a raw len + raw element
//                 pointer pair parked in two dedicated stack homes).
//   head (per iter): icmp cursor < len; brif → body / else edge.
//   body fast edge: apjit_h_list_cursor_elem — loads element i as a raw
//                 i64 when the storage is Smi and the element is in the
//                 i64 band (the D2-era widened domain), writes the dst
//                 slot write-through, and stores the raw into the value's
//                 SSA home. ANY other element class → the boxed twin
//                 face for this pull (the body block re-runs through
//                 h_iter_next_aot at the SAME cursor position — the
//                 slow edge advances nothing).
//   latch: cursor += 1 (register only), jump head.
//
// Exactness contract (byte-identical semantics vs the boxed chain):
//   * The admission (aot_rawiter_admissible) is a pure static predicate
//     over the CFG: no calls, no list writes, no global stores, no
//     exception machinery anywhere in the loop body (the box-free body
//     cannot raise), the iterable is a LOCAL slot whose ONLY reads are
//     this loop's IterNew (no aliasing writes exist to observe), and the
//     cursor/value homes are emitter-private stack slots (no GC pressure,
//     no slot-space collision).
//   * Mutation safety: the body cannot write any list (no Call /
//     StoreSubscript / StoreAttr admitted) and the fast element load
//     re-checks the LIVE len per pull — an externally mutated list is
//     caught by the cursor < len icmp (grow = extra iterations vs the
//     boxed arm's snapshot cursor? NO: the boxed SharedList arm also
//     reads the LIVE len per pull — next_list_raw calls l.get(cur) and
//     answers Exhausted on the OOB index; the raw icmp compares against
//     the same live len. Shrink: the boxed arm's .get() returns None →
//     Exhausted; the raw arm's cursor >= len icmp routes to the SAME
//     exhaustion edge. Byte-identical terminal behavior for both
//     mutation directions in the admitted no-writer body).
//   * Kill switch APX_NO_RAWITER=1 (read ONCE, OnceLock — the
//     APX_NO_AOT_DICT_FAST precedent): the admission returns false for
//     every loop, the emitted code is byte-identical to the pre-R3
//     artifact, and the A/B leg proves the delta.
//
// Lane 2 rides the SAME body rewrite: `hit += 1` (an AugOp over an
// unboxable local + smi const) lowers to a register iadd + resident-home
// store — no Big mint per iteration. The body admission already admits
// AugOp/BinOp/Compare/StoreLocal over unboxable temps (the region.rs
// whitelist classes), so the counter stays unboxed through the region and
// the EXIT edge re-boxes it ONCE through h_store_smi (apjit_h_store_smi:
// Int::from_i64 — the 2^62-band counter is an i64-band Big, and
// from_i64 produces the value-identical canonical handle). This is
// exactly the D5 residency contract, transplanted to the AOT lane.
// ---------------------------------------------------------------------------

/// PERF-R3: the kill switch (read once).
pub fn aot_rawiter_disabled() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("APX_NO_RAWITER").as_deref() == Ok("1"))
}

/// PERF-R3 Lane 1: the host CLAIM seam — resolve a registered iterator id
/// to its live SharedList container (ap-run installs at JIT init; the same
/// inverted-seam pattern as ITER_NEXT_SMI_FN — ap-codegen-native cannot
/// depend on ap-run). The claim answers the list Gc pointer; the cursor is
/// the EMITTER'S loop-private stack home (the raw loop and any interleaved
/// boxed pull interleave only between full iterations in the admitted
/// no-call body, so the two cursors cannot tear within an iteration).
type HostListCursorClaim = fn(id: u64) -> Option<u64>;

static LIST_CURSOR_CLAIM_FN: std::sync::RwLock<Option<HostListCursorClaim>> =
    std::sync::RwLock::new(None);

/// Install the host list-cursor claim (ap-run calls once at JIT init).
pub fn set_list_cursor_claim_fn(f: Option<HostListCursorClaim>) {
    if let Ok(mut g) = LIST_CURSOR_CLAIM_FN.write() {
        *g = f;
    }
}

#[inline]
fn list_cursor_claim_fast() -> Option<HostListCursorClaim> {
    LIST_CURSOR_CLAIM_FN.read().ok().and_then(|g| *g)
}

/// PERF-R3 Lane 1: the RAW LIST CURSOR — open. ABI:
/// `apjit_h_list_cursor_open(ctx, it_slot, out_list_ptr) -> status`
/// Reads the iterator handle's slot (the boxed `iter(list)` result the
/// desugar's IterNew already minted), claims the SharedList arm, and parks
/// the list Gc pointer in the caller's stack home. Returns
/// GUARD_FAIL_SENTINEL on ANY non-SharedList state / unwired claim (the
/// emitter routes the whole loop to the boxed chain — fail-closed), 0 on
/// a claim. [unsafe-ok: raw-pointer write to the emitter-owned stack
/// home — the only unsafe class in this lane.]
/// PERF-R3 Lane 1: the pull verdict codes (the emitter's classification).
pub const ELEM_EXHAUSTED: i64 = i64::MIN;
pub const ELEM_REFUSED: i64 = i64::MIN + 1;

/// PERF-R4: the BUFFER CURSOR — the R3 per-pull Mutex read replaced by a
/// loop-entry SNAPSHOT. `open` claims the SharedList arm AND snapshots the
/// whole servable payload under ONE lock acquisition (`snapshot_i64`,
/// landed-but-unused since R3), handing the loop a raw triple:
///   buf_ptr (leaked Vec<i64> backing store), len, cur=0.
/// The raw loop then loads buf_ptr/len/cur from its own stack homes and
/// serves EVERY element with zero helper calls (the ~26 ns/call floor's
/// Mutex-lock arm + the call boundary itself leave the per-iter path).
/// Soundness: the process's only mutator (the interpreter) is suspended
/// inside the native loop for the loop's WHOLE dynamic extent (the
/// admission forbids calls, list writers, any observable edge), so a
/// mid-loop mutation cannot interleave — the SAME argument R3's report
/// documents for snapshot_i64. A refusal mid-snapshot leaves the homes
/// untouched (the face restarts from the untouched slots). [unsafe-ok:
/// raw-pointer writes to the emitter-owned stack homes + a leaked Vec
/// backing store reclaimed through the process-exit free list.]
///
/// The snapshot leak: copying a Vec across the ABI boundary would need a
/// heap header read per element (the fat pointer is two words — fine) but
/// the FACE-restart story needs the buffer to outlive the claim frame and
/// the emitter cannot run Drop. Buffers join a process-lifetime free list
/// (Mutex<VecDeque<Vec<i64>>>): `open` reuses a popped buffer when one is
/// large enough (capacity, not leak growth), else allocates; the list is
/// bounded by the max CONCURRENT raw loops per process (a handful) — the
/// same bounded-leak posture the AOT artifact lane already runs.
///
/// PERF-R4 ABI (both helpers keep their R3 symbol names — the CRT keep
/// table and the emitter's helper_symbols() map stay untouched):
///   apjit_h_list_cursor_open(ctx, it_slot, out_list_ptr, out_len) -> status
///     0 = claimed: *out_list_ptr = leaked buffer's first-pointer,
///     *out_len = servable element count. GUARD_FAIL_SENTINEL = refuse
///     (unwired seam, non-list iterator, generator, snapshot refusal —
///     ANY refusal leaves the homes unwritten).
///   apjit_h_list_cursor_elem(list_ptr, state_ptr(cur), out_raw) -> i64
///     0 = *out_raw = buf[cur], cur advanced; ELEM_EXHAUSTED = cur >= len
///     (cursor NOT advanced — the face/exhaustion edge's exact contract).
///     The buf is NO LONGER dereferenced here (the elem arm reads only
///     the emitter homes + the buffer payload the OPEN call minted).

#[export_name = "apjit_h_list_cursor_open"]
pub extern "C" fn h_list_cursor_open(
    ctx: &mut ExecCtx,
    it_slot: u32,
    out_list_ptr: *mut u64,
    out_len: *mut u64,
) -> HelperStatus {
    let Some(claim) = list_cursor_claim_fast() else {
        return OPEN_FAIL;
    };
    let Some(id) = (match &ctx.slots[it_slot as usize] {
        Value::Obj(o) => *o.gen_id.lock().unwrap_or_else(|p| p.into_inner()),
        _ => None,
    }) else {
        return OPEN_FAIL;
    };
    if id % 2 != 0 {
        return OPEN_FAIL; // generator — boxed only
    }
    match claim(id) {
        Some(list_ptr) => {
            // SAFETY: the claim answers a live Gc<PyList> payload pointer
            // (h_list_cursor_claim's addr_of mint — alive for the loop's
            // extent: the ITERATOR TABLE keeps the entry and the emitter's
            // admission forbids any writer of the `it` temp mid-loop).
            let list = unsafe { &*(list_ptr as *const ap_obj::value::PyList) };
            let Some(buf) = list.snapshot_i64() else {
                return OPEN_FAIL;
            };
            let len = buf.len();
            let ptr = rawiter_buf_pool_put(buf);
            // SAFETY: caller contract — valid writable 8-byte homes.
            unsafe {
                out_list_ptr.write(ptr as u64);
                out_len.write(len as u64);
            }
            0
        }
        None => OPEN_FAIL,
    }
}

/// PERF-R4: the process-lifetime buffer pool (see h_list_cursor_open).
/// Pop returns the SMALLEST buffer with capacity >= need (a first-fit over
/// a sorted pop would be exact; linear scan over a usually-1-element deque
/// is the same thing without the sort). This keeps the leak bounded at the
/// max concurrent-need footprint instead of one allocation per loop entry.
fn rawiter_buf_pool_put(buf: Vec<i64>) -> *mut i64 {
    use std::sync::Mutex;
    static POOL: std::sync::OnceLock<Mutex<Vec<Vec<i64>>>> = std::sync::OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(Vec::new()));
    let mut g = pool.lock().unwrap_or_else(|p| p.into_inner());
    // First-fit reuse: a buffer that fits is drained in place.
    if let Some(slot) = g.iter_mut().find(|b| b.capacity() >= buf.len()) {
        let reused_cap = slot.capacity();
        let ptr = slot.as_mut_ptr();
        let n = buf.len();
        // SAFETY: reused_cap >= n — the write cannot exceed the allocation;
        // the buffer stays owned by the pool the whole time (no double-owner
        // window; set_len after the copy completes).
        unsafe {
            std::ptr::copy_nonoverlapping(buf.as_ptr(), ptr, n);
            slot.set_len(n);
        }
        let _ = reused_cap;
        return ptr;
    }
    // No fit: leak THIS buffer (it owns its allocation; the pool never
    // takes it back — bounded by the max concurrent need across runs).
    let mut b = buf;
    let ptr = b.as_mut_ptr();
    std::mem::forget(b);
    ptr
}

/// PERF-R4: the RAW LIST CURSOR — element pull + advance over the SNAPSHOT
/// buffer (NOT the live list). ABI unchanged from R3:
/// `apjit_h_list_cursor_elem(list_ptr, state_ptr, out_raw) -> i64`
///   * 0: raw i64 element written to *out_raw, cursor advanced.
///   * ELEM_EXHAUSTED (i64::MIN): exhausted (cursor >= snapshot len). The
///     cursor is NOT advanced (the face re-pulls this exact element).
/// `list_ptr` now names the SNAPSHOT buffer's first element (R3 named the
/// PyList payload) — the Mutex read and its ~1/2 of the per-pull floor are
/// GONE. [unsafe-ok: raw-pointer reads/writes of the emitter-owned homes
/// + the pool-owned buffer payload.]
#[export_name = "apjit_h_list_cursor_elem"]
pub extern "C" fn h_list_cursor_elem(list_ptr: u64, state_ptr: u64, out_raw: *mut u64) -> i64 {
    // SAFETY: the homes are the emitter's loop-private stack slots; the
    // buffer pointer was minted by h_list_cursor_open (pool-owned, alive
    // for the process — no free ever runs).
    let buf_ptr = list_ptr as *const i64;
    let cur = unsafe { *(state_ptr as *const u64) as usize };
    // Bounds: cur < len (the len home the OPEN call wrote) MUST hold — the
    // emitted head checks cur >= len BEFORE the pull (call-free exhaustion
    // edge), so a defensive re-check here would be dead weight; the check
    // stays in the helper contract (the R3 sentinel protocol kept for the
    // face-restart path — a REFUSED pull can never reach this arm because
    // a refused element refuses AT OPEN (snapshot_i64 answered None)).
    // SAFETY (bound): cur < len <= buffer capacity — see h_list_cursor_open.
    if cur >= unsafe { *(state_ptr.wrapping_add(8) as *const u64) } as usize {
        return ELEM_EXHAUSTED;
    }
    let raw = unsafe { *buf_ptr.add(cur) };
    // SAFETY: caller contract — a valid writable 8-byte home.
    unsafe { out_raw.write(raw as u64) };
    // Advance the loop-private cursor home.
    unsafe {
        let p = state_ptr as *mut u64;
        p.write(p.read().wrapping_add(1));
    }
    0
}

#[export_name = "apjit_h_rawiter_store"]
pub extern "C" fn h_rawiter_store(ctx: &mut ExecCtx, slot: u32, v: i64) -> HelperStatus {
    ctx.slots[slot as usize] = Value::Int(ap_obj::Int::from_i64(v));
    0
}

// ---------------------------------------------------------------------------
// PERF-R5 — the DICT DESCRIPTOR PROBE rawiter seam (the p09 getitem shape).
//
// The R4 loop's BODY still lowered `D[k]` + `is not None` through the boxed
// face (~4 helper calls/iter at the ~26 ns floor). When the body is exactly
// the Subscript+IsNone/store traffic over the cursor element, the emitter
// now snapshots the dict's published D2 descriptor (the smi-key flat-array
// mirror) at loop entry — ONE host call (`h_dict_desc_open`) parking the
// (gen, mask, slots, keys, vals) words in emitter stack homes — and emits
// the probe INLINE (a transliteration of `DescPub::probe_hashed`, the
// R2A-measured ~1.79 ns face): zero host calls per iteration on the hit
// path, the probe runs as ~10 emitted instructions over raw pointers.
//
// Exactness: a Hit serves the raw value (i64-domain Int — the register
// convention). A definitive Miss means the dict LACKED the key at entry;
// the live subscript would raise KeyError, so the probe face-jumps the
// BOXED FACE (which re-runs the whole loop from untouched state and lets
// h_subscript_aot raise the exact KeyError). Unknown (tombstone walk-off,
// live-bit flip, corruption valve) → the same face jump. The pin on those
// edges (`h_dict_desc_pin`) holds the generation for the face's re-read.
// ---------------------------------------------------------------------------

/// PERF-R5: the rawiter dict-descriptor OPEN. ABI:
/// `apjit_h_dict_desc_open(ctx, obj_slot, out_gen, out_mask, out_slots,
///  out_keys, out_vals) -> HelperStatus`
/// Resolves the DICT slot, snapshots its published D2 descriptor's raw
/// parts, and parks the five words in the caller's stack homes. Returns
/// OPEN_FAIL on ANY refusal (non-dict slot, kill switch, no published
/// mirror — fail-closed: the emitter routes the loop to the R4 shape).
/// [unsafe-ok: raw-pointer writes to the emitter-owned stack homes — the
/// lane's only unsafe class, same posture as h_list_cursor_open.]
#[export_name = "apjit_h_dict_desc_open"]
pub extern "C" fn h_dict_desc_open(
    ctx: &mut ExecCtx,
    obj_slot: u32,
    out_gen: *mut u64,
    out_mask: *mut u64,
    out_slots: *mut u64,
    out_keys: *mut u64,
    out_vals: *mut u64,
) -> HelperStatus {
    let dict = match &ctx.slots[obj_slot as usize] {
        Value::Dict(d) => d,
        _ => return OPEN_FAIL,
    };
    let Ok((gen, mask, slots, keys, vals)) = dict.smi_desc_raw_parts() else {
        return OPEN_FAIL;
    };
    // SAFETY: caller contract — five valid writable 8-byte homes.
    unsafe {
        out_gen.write(gen);
        out_mask.write(mask);
        out_slots.write(slots);
        out_keys.write(keys);
        out_vals.write(vals);
    }
    0
}

/// PERF-R5: the loop-extent generation pin (one atomic refcount bump per
/// LOOP, on the probe's Unknown/Miss edges + exhaustion — never the hot
/// hit path). ABI: `apjit_h_dict_desc_pin(ctx, obj_slot) -> HelperStatus`.
/// Failure = nothing published (a no-op for the caller's story).
#[export_name = "apjit_h_dict_desc_pin"]
pub extern "C" fn h_dict_desc_pin(ctx: &mut ExecCtx, obj_slot: u32) -> HelperStatus {
    match &ctx.slots[obj_slot as usize] {
        Value::Dict(d) => match d.smi_desc_pin() {
            Ok(()) => 0,
            Err(()) => OPEN_FAIL,
        },
        _ => OPEN_FAIL,
    }
}

/// PERF-R3 Lane 1: the exhaustion-edge slot writers — the exact boxed
/// values the boxed face's Ok(None) exit leaves (val=None, st=True) and
/// the produced edge leaves (st=False). Kept as separate symbols so the
/// rawiter emitter can name them without overloading the generic const
/// faces' site-counter plumbing.
#[export_name = "apjit_h_store_none"]
pub extern "C" fn h_store_none(ctx: &mut ExecCtx, slot: u32) -> HelperStatus {
    ctx.slots[slot as usize] = Value::None;
    0
}

#[export_name = "apjit_h_store_bool_true"]
pub extern "C" fn h_store_bool_true(ctx: &mut ExecCtx, slot: u32) -> HelperStatus {
    ctx.slots[slot as usize] = Value::Bool(true);
    0
}

#[export_name = "apjit_h_store_bool_false"]
pub extern "C" fn h_store_bool_false(ctx: &mut ExecCtx, slot: u32) -> HelperStatus {
    ctx.slots[slot as usize] = Value::Bool(false);
    0
}

/// Typed return: park the boxed result and complete.
#[export_name = "apjit_h_return_smi"]
pub extern "C" fn h_return_smi(ctx: &mut ExecCtx, v: i64) -> HelperStatus {
    ctx.ret = Value::Int(ap_obj::Int::from_i64(v));
    0
}

/// Cold-twin entry selector (the 02.05c region-exit seam): the fast path
/// parks the twin's start block via [`h_set_twin_start`] before handing
/// off (status 2), and the twin reads it here (0 = from the top). The
/// BASELINE clears the field after each call (jit_hook's exit path) so a
/// stale start can never leak into an independent later call.
#[export_name = "apjit_h_twin_start"]
pub extern "C" fn h_twin_start(ctx: &mut ExecCtx) -> i32 {
    ctx.twin_start as i32
}

/// Park the twin start block (fast-path region-exit seam; see
/// [`h_twin_start`]).
#[export_name = "apjit_h_set_twin_start"]
pub extern "C" fn h_set_twin_start(ctx: &mut ExecCtx, block: i64) -> HelperStatus {
    ctx.twin_start = block.max(0) as u32;
    0
}

/// Side-exit note (the 02.05d thrash backoff entry): called on every
/// fast-path guard-failure edge, just before the hand-off. `fn_key` is
/// the executing function's stable identity (the same def-pointer key
/// jit_hook's cache uses — see [`deopt_hook_id`]), so the epoch/thrash
/// state machine in [`crate::deopt`] is PER FUNCTION, not process-wide.
/// The process-wide side-exit total (read through [`tier1_stats`]) is
/// kept as a coarse counter for the stats line.
#[export_name = "apjit_h_deopt_note"]
pub extern "C" fn h_deopt_note(_ctx: &mut ExecCtx, fn_key: i64) -> HelperStatus {
    TIER1_SIDE_EXITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // The per-function epoch/thrash machine (fail-open: the returned
    // state is advisory — the twin already owns this call, and the
    // jit_hook consults the state before the NEXT tier-up dispatch).
    let _ = crate::deopt::record_side_exit(fn_key.max(0) as u64);
    0
}

// ---------------------------------------------------------------------------
// 02.05f — boxed OSR: the back-edge poll helper + the entry's buffer-load
// helper. Transfer is OSR-BY-CALL (osr.rs module docs): the poll returns
// the OSR-entry pointer or NULL; the tier-0 emitter builds an
// OsrTransferBuffer in a stack slot and calls the entry with it; the OSR
// body runs to completion and returns the function's final boxed result.
// ---------------------------------------------------------------------------

/// The boxed OSR back-edge poll (`Inst::OsrPoll` lowering, tier-0).
/// `fn_key` is the executing function's stable identity (the same
/// def-pointer key the JIT cache and the tier-up driver use); `header`
/// is the raw cfg BlockId of this poll's loop header (an immediate from
/// the lowering — one poll per header, so the pair (fn_key, header) is
/// the OSR registry's key).
///
/// Returns the OSR-entry function pointer as an i64 (0 = NULL: no entry
/// compiled yet — the tier-0 loop simply continues; this is the POLL
/// fast path: one atomic map probe per back-edge crossing). The registry
/// lives in ap-run (jit_hook.rs installs it — ap-codegen-native cannot
/// depend on ap-run), arrived via the same inverted seam pattern as
/// SUBSCRIPT_GET_FN/CONTAINS_FN: a host-installed fn pointer, absent in
/// unit tests (returns NULL = never OSR).
type HostOsrPoll = fn(fn_key: u64, header: u32) -> *const u8;

static OSR_POLL_FN: std::sync::RwLock<Option<HostOsrPoll>> = std::sync::RwLock::new(None);

/// gh #415 (fix/415-reosr-dict): the host-installed transfer recorder. The
/// poll helper (below) calls it on every non-NULL poll answer (a transfer
/// about to fire); ap-run records the (fn_key, header) pair in its
/// OSR_TRANSFERRED set, which osr_registry_lookup consults to refuse a
/// SECOND transfer of the same loop (the leaf-19 re-OSR Class-S break).
/// Unwired (unit tests): a no-op — the gate simply never fires there.
pub type HostOsrTransferred = fn(fn_key: u64, header: u32);

static OSR_TRANSFERRED_FN: std::sync::RwLock<Option<HostOsrTransferred>> =
    std::sync::RwLock::new(None);

/// Install the host transfer recorder (ap-run calls once at JIT init).
pub fn set_host_osr_transferred(f: Option<HostOsrTransferred>) {
    if let Ok(mut g) = OSR_TRANSFERRED_FN.write() {
        *g = f;
    }
}

/// Record one about-to-fire transfer (called from h_osr_poll on a hit).
pub fn note_osr_transferred(fn_key: u64, header: u32) {
    if let Ok(g) = OSR_TRANSFERRED_FN.read() {
        if let Some(f) = *g {
            f(fn_key, header);
        }
    }
}

/// Install the host OSR-registry reader (ap-run calls once at JIT init).
pub fn set_host_osr_poll(f: HostOsrPoll) {
    if let Ok(mut g) = OSR_POLL_FN.write() {
        *g = Some(f);
    }
}

/// The OSR-entry pointer for (fn_key, header), or null (never OSR).
pub fn osr_entry_for(fn_key: u64, header: u32) -> *const u8 {
    let f = OSR_POLL_FN.read().ok().and_then(|g| *g);
    match f {
        Some(f) => f(fn_key, header),
        None => std::ptr::null(),
    }
}

#[inline]
fn usize_to_i64(p: *const u8) -> i64 {
    // usize == i64 on every supported target (asserted at compile time in
    // osr.rs's buffer-layout check); the CLIF ABI moves the pointer as an
    // i64 and the caller transmutes it back.
    p as usize as i64
}

/// The APX_OSRDBG flag, resolved once (no per-call env::var allocation —
/// the 02.05e pipe-buffer lesson: per-call diagnostics must not allocate
/// on hot paths).
fn osr_dbg() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| std::env::var("APX_OSRDBG").is_ok())
}

#[export_name = "apjit_h_osr_poll"]
pub extern "C" fn h_osr_poll(_ctx: &mut ExecCtx, fn_key: i64, header: i64) -> i64 {
    let entry = osr_entry_for(fn_key.max(0) as u64, header.max(0) as u32);
    if osr_dbg() {
        eprintln!(
            "[OSRPOLL] fn_key={fn_key} header={header} hit={}",
            !entry.is_null()
        );
    }
    // gh #415 (fix/415-reosr-dict): a NON-NULL poll answer is a transfer
    // about to happen. Record the (fn_key, header) pair so the registry's
    // re-OSR gate (jit_hook::osr_registry_lookup) can refuse any SECOND
    // transfer of the same loop — the leaf-19 re-OSR path loses one
    // dict-store iteration per re-transfer (the '3000 2999' repro). The
    // first transfer is untouched; the loop's later re-entries stay tier-0.
    // The record rides the poll (not the registry) so the count reflects
    // transfers that ACTUALLY fired, not entries merely installed.
    if !entry.is_null() && std::env::var("APX_OSR_REENTRY").as_deref() != Ok("1") {
        note_osr_transferred(fn_key.max(0) as u64, header.max(0) as u32);
    }
    usize_to_i64(entry)
}

/// The OSR ENTRY's boxed-load helper: read buffer slot `idx` as a boxed
/// Value clone into the entry's ctx. The buffer is `repr(C)` with usize
/// slots (osr.rs); the entry's host side (jit_hook) built the matching
/// `OsrTransferBuffer` before the call, and tier-0 forwarded its pointer.
/// SAFETY (enforced by the two sides' shared constant table — osr.rs
/// OsrPlan): idx < live_count <= OSR_MAX_LIVE, and the pointer is a live
/// stack address for the whole OSR call (tier-0's frame — the buffer's
/// home — is parked for the entry's duration by the OSR-by-call
/// discipline).
///
/// # Safety
///
/// `buf` must point at a populated `OsrTransferBuffer` with at least
/// `idx + 1` populated slots (the shared-table contract above).
#[export_name = "apjit_h_osr_load"]
pub extern "C" fn h_osr_load(ctx: &mut ExecCtx, buf: *const u8, idx: i64, dst: u32) {
    if osr_dbg() {
        eprintln!("[OSRLOAD] idx={idx} dst={dst}");
    }
    // idx == 0 marks an OSR entry PROLOGUE start (one per transfer — the
    // loads run once, in order, at the head of the entry). Counting here
    // makes the [OSR-STATS] transfers= counter prove the OSR path RAN
    // (the gate suite's exercise proof); the entry always runs to the
    // function's end (baseline lowering — it cannot side-exit).
    if idx == 0 {
        note_osr_transfer();
    }
    // Audit 2026-11-28 (NEEDS-PROOF h_osr_load): this helper runs in RELEASE
    // too (export_name symbol, called from compiled code). The bounds check
    // was debug_assert-only; a shared-table drift (emitter vs eligibility)
    // would read OOB slots in release. Fail-closed instead: an out-of-range
    // idx parks a SystemError (the OSR entry's "anything else" arm turns it
    // into the helper-failure exit) and leaves the slot untouched. One
    // predictable branch — the hot path (idx in range) pays nothing extra.
    if idx < 0 || idx as usize >= crate::osr::OSR_MAX_LIVE || dst as usize >= ctx.slots.len() {
        ctx.pending_exc = Some(ap_obj::PyException::new(
            "SystemError",
            "OSR transfer slot out of range (shared-table contract violated)",
        ));
        return;
    }
    let b = buf as *const crate::osr::OsrTransferBuffer;
    // SAFETY: the shared-table contract above (idx in bounds — now ALSO
    // checked at runtime above; buffer live for the whole OSR call per the
    // OSR-BY-CALL frame-parking discipline).
    let v = unsafe { &(*b).slots[idx as usize] };
    ctx.slots[dst as usize] = v.clone();
}

/// The OSR ENTRY's header reader (diagnostics: which header/count the
/// transfer carried).
pub fn osr_buffer_header(buf: *const u8) -> (u32, u32) {
    let b = buf as *const crate::osr::OsrTransferBuffer;
    // SAFETY: repr(C) header, pointer from a populated buffer (call sites).
    unsafe { ((*b).loop_header, (*b).live_count) }
}

/// 02.05f exercise counter: completed OSR transfers (the entry returned
/// 0 = the loop's remainder ran inside the OSR body). Process-global;
/// printed as `[OSR-STATS] transfers=N` by the report seam so the gate
/// suite can prove the OSR path actually FIRED (byte-identity alone
/// could pass with OSR silently never firing).
static OSR_TRANSFERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Record one completed OSR transfer (called from ap-run's dispatch arm
/// when call_osr_status returned 0).
pub fn note_osr_transfer() {
    OSR_TRANSFERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The `[OSR-STATS]` line (None when APX_OSR_STATS is unset — the
/// conformance output channels stay untouched).
pub fn osr_stats_line() -> Option<String> {
    let on = std::env::var("APX_OSR_STATS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if !on {
        return None;
    }
    Some(format!(
        "[OSR-STATS] transfers={}",
        OSR_TRANSFERS.load(std::sync::atomic::Ordering::Relaxed)
    ))
}

/// Tier-0's buffer FILL: clone ctx.slots[src] into buf.slots[idx] (the
/// 16-byte boxed Value moves Rust-side; the CLIF only passes indices).
/// SAFETY: idx < OSR_MAX_LIVE (enforced by the eligibility gate that
/// compiled this poll — an out-of-range idx is an emitter bug and
/// panics loudly rather than corrupting the transfer).
#[export_name = "apjit_h_osr_fill"]
pub extern "C" fn h_osr_fill(ctx: &mut ExecCtx, buf: *mut u8, src: i64, idx: i64) {
    if osr_dbg() {
        eprintln!("[OSRFILL] src={src} idx={idx}");
    }
    debug_assert!(idx >= 0 && (idx as usize) < crate::osr::OSR_MAX_LIVE);
    let b = buf as *mut crate::osr::OsrTransferBuffer;
    // SAFETY: buf is a live Explicit stack slot of the caller's frame
    // (the OSR-BY-CALL discipline parks that frame for the whole entry
    // call), idx is in range per the gate.
    let v = ctx.slots[src as usize].clone();
    // SAFETY: buf is the caller's live OsrTransferBuffer (the OSR-BY-CALL
    // discipline parks the caller's frame for the whole entry call, so
    // the buffer is not concurrently written) and idx is in range per
    // the eligibility gate that compiled this poll (debug_assert above
    // pins the invariant; an out-of-range idx is an emitter bug).
    unsafe { (*b).slots[idx as usize] = v };
}

/// Tier-1 counters (process-global; probe/stats surface only).
static TIER1_INSTALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TIER1_REGIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TIER1_SIDE_EXITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// P09 tier-1 Stage A: subscript helper-dispatch counters (probe surface
// for the before/after report; Relaxed — never read in the hot path).
static SUBSCRIPT_DICT_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SUBSCRIPT_GENERIC: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Snapshot of the subscript dispatch counters `(dict_hits, generic)` for
/// probes/tests (APX_TIER1_STATS reads these via [`tier1_stats_line`]).
pub fn subscript_dispatch_stats() -> (u64, u64) {
    use std::sync::atomic::Ordering;
    (
        SUBSCRIPT_DICT_HITS.load(Ordering::Relaxed),
        SUBSCRIPT_GENERIC.load(Ordering::Relaxed),
    )
}

/// Snapshot of the tier-1 counters `(installs, regions, side_exits)` for
/// tests and probes. Installs/regions are compile-time counts (one install
/// per Tier1Func with a non-empty typed region); side_exits is the runtime
/// guard/arith-failure count.
pub fn tier1_stats() -> (u64, u64, u64) {
    use std::sync::atomic::Ordering;
    (
        TIER1_INSTALLS.load(Ordering::Relaxed),
        TIER1_REGIONS.load(Ordering::Relaxed),
        TIER1_SIDE_EXITS.load(Ordering::Relaxed),
    )
}

/// Record one successful tier-1 install of `regions` typed regions (called
/// by the compile path; prints the probe line under APX_TIER1_STATS=1).
pub fn note_tier1_install(regions: usize, fn_name: &str) {
    use std::sync::atomic::Ordering;
    TIER1_INSTALLS.fetch_add(1, Ordering::Relaxed);
    TIER1_REGIONS.fetch_add(regions as u64, Ordering::Relaxed);
    if tier1_stats_enabled() {
        eprintln!(
            "[TIER1-STATS] install fn={fn_name} regions={regions} \
             installs={} side_exits={}",
            TIER1_INSTALLS.load(Ordering::Relaxed),
            TIER1_SIDE_EXITS.load(Ordering::Relaxed),
        );
    }
}

/// Whether the [TIER1-STATS] probe line is enabled.
pub fn tier1_stats_enabled() -> bool {
    std::env::var("APX_TIER1_STATS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Flattened host subscript-reader signature: `Err` carries the rendered
/// "Class: message" text (the Flow::Raise rendering flattened — the
/// codegen seam reconstructs the Python exception from it).
pub type HostSubscriptGet =
    fn(&ap_obj::value::Value, &ap_obj::value::Value) -> Result<ap_obj::value::Value, String>;

/// Subscript read (S-01-15) — routed through the host seam via the ctx
/// slot carry (t1_016-family fix, landed with leaf 02.05g's gate run):
/// the JIT has no host borrow here, so the helper implements the read
/// through ap-run's `methods::subscript_get` surface the tree-walker
/// uses — lists/strings/tuples/bytes/dict-string reads all work; the
/// errors flow back as Python exceptions, not SystemErrors. The ap-run
/// dependency for this one surface is taken through a process-global
/// function pointer installed at JIT init (same inverted-seam pattern
/// as weakbridge — ap-codegen-native cannot depend on ap-run).
static SUBSCRIPT_GET_FN: std::sync::RwLock<Option<HostSubscriptGet>> = std::sync::RwLock::new(None);

/// Install the host subscript reader (ap-run calls once at entry).
pub fn set_host_subscript_get(f: HostSubscriptGet) {
    if let Ok(mut g) = SUBSCRIPT_GET_FN.write() {
        *g = Some(f);
    }
}

/// pp2-tier1: host subscript WRITER (`obj[key] = v`), the same
/// inverted-seam pattern — ap-run owns methods::subscript_set; the JIT
/// seam calls through this pointer. None = unwired (tests) → fail-closed
/// HelperStatus error (never a silent dropped store).
type HostSubscriptSet =
    fn(&ap_obj::value::Value, &ap_obj::value::Value, &ap_obj::value::Value) -> Result<(), String>;

static SUBSCRIPT_SET_FN: std::sync::RwLock<Option<HostSubscriptSet>> = std::sync::RwLock::new(None);

/// pp2-tier1 (s023 finding): host FULL compare protocol — the JIT'd
/// h_compare used ap_obj::ops::lt (values_cmp), which has NO user-Obj
/// richcompare dispatch: any `a < b` over user-class instances or IntEnum
/// members inside a JIT'd body raised "TypeError: '<' not supported
/// between instances of 'object' and 'object'" where tier-0 (which routes
/// interp::compare_values_pub → user_compare → __lt__) succeeded — a
/// SILENT adaptive-mode divergence (found via the s023 ast.unparse corpus
/// case). The seam hands the compare to ap-run, which owns the protocol.
type HostCompare = fn(&ap_obj::value::Value, i64, &ap_obj::value::Value) -> Result<bool, String>;

static COMPARE_FULL_FN: std::sync::RwLock<Option<HostCompare>> = std::sync::RwLock::new(None);

/// Install the host compare (ap-run calls once at JIT init).
pub fn set_compare_full_fn(f: Option<HostCompare>) {
    if let Ok(mut g) = COMPARE_FULL_FN.write() {
        *g = f;
    }
}

/// Install the host subscript writer (ap-run calls once at JIT init).
pub fn set_subscript_set_fn(f: Option<HostSubscriptSet>) {
    if let Ok(mut g) = SUBSCRIPT_SET_FN.write() {
        *g = f;
    }
}

/// `obj[key] = v` — boxed protocol store (dict.build loop shape).
#[export_name = "apjit_h_set_subscript"]
pub extern "C" fn h_set_subscript(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    idx: u32,
    v: u32,
) -> HelperStatus {
    let o = ctx.slots[obj as usize].clone();
    let k = ctx.slots[idx as usize].clone();
    let val = ctx.slots[v as usize].clone();
    let f = SUBSCRIPT_SET_FN.read().ok().and_then(|g| *g);
    match f {
        Some(f) => match f(&o, &k, &val) {
            Ok(()) => {
                // P09 tier-1 Stage B: record the (obj_tag, key_tag) pair
                // on success — the same feedback the read site feeds
                // (Stage C consumes store-site cells).
                ic_record_tag(ctx, slot, &o, Some(&k));
                0
            }
            Err(class_msg) => {
                // class_msg is "Class: message" (the Flow::Raise rendering
                // convention — same as h_subscript's reader). Class-name
                // interning: the same leak-intern pattern jit_hook uses.
                fn intern_class(class: &str) -> &'static str {
                    thread_local! {
                        static INTERNED: std::cell::RefCell<
                            std::collections::HashMap<String, &'static str>,
                        > = std::cell::RefCell::new(std::collections::HashMap::new());
                    }
                    INTERNED.with(|m| {
                        let mut m = m.borrow_mut();
                        if let Some(s) = m.get(class) {
                            return *s;
                        }
                        let leaked: &'static str = Box::leak(class.to_string().into_boxed_str());
                        m.insert(class.to_string(), leaked);
                        leaked
                    })
                }
                let (class, message) = match class_msg.split_once(": ") {
                    Some((c, m)) => (c, m.to_string()),
                    None => ("TypeError", class_msg),
                };
                let exc = PyException::new(intern_class(class), message);
                park_exc(ctx, exc)
            }
        },
        None => {
            let exc = PyException::new("SystemError", "set_subscript: host fn not installed");
            park_exc(ctx, exc)
        }
    }
}

// ---------------------------------------------------------------------------
// P09 tier-1 Stage A — dict-specialized subscript read.
//
// The Subscript site now owns a feedback slot (SiteKind::Subscript) that
// records the (obj_tag, key_tag) pair on the SUCCESS path of the generic
// helper. Dispatch is snapshot-keyed, same shape as the BinOp site: the
// recorded pair is (TypeTag, u8) packed into the fn-pointer key —
// (Dict, IntI64) | (Dict, Str) → the specialized helper; anything else →
// the generic host seam. The specialized helper reads the Gc<PyDict>
// DIRECTLY (no fn-pointer RwLock per call, no Key enum mint, no
// unhashable scan), reusing the dict.rs get_hashed probe and the exact
// Flow::Raise KeyError rendering so error text stays byte-identical with
// methods::subscript_get.
// ---------------------------------------------------------------------------

/// Specialized-helper fn-pointer key: obj tag (8 bits) | key tag (8 bits).
/// (TypeTag::Dict, TypeTag::IntI64) = 6 | (2<<8); (Dict, Str) = 6 | (5<<8).
const SUBSCRIPT_DICT_INT_KEY: u64 = TypeTag::Dict as u64 | ((TypeTag::IntI64 as u64) << 8);
const SUBSCRIPT_DICT_STR_KEY: u64 = TypeTag::Dict as u64 | ((TypeTag::Str as u64) << 8);

/// Specialized dict subscript read: `Err` carries "Class: message".
type HostSubscriptDict =
    fn(&ap_obj::value::Value, &ap_obj::value::Value) -> Result<ap_obj::value::Value, String>;

static SUBSCRIPT_DICT_FN: std::sync::RwLock<Option<HostSubscriptDict>> =
    std::sync::RwLock::new(None);

/// Lock-free mirror of SUBSCRIPT_DICT_FN for the hot path: the fn pointer
/// is written ONCE at JIT init (before any JIT'd body runs), so a relaxed
/// AtomicPtr load replaces the RwLock read the dispatch would otherwise
/// pay per call (Stage A spec: no fn-pointer RwLock in the helper path).
/// 0 = unwired (dispatch falls back to the generic seam).
static SUBSCRIPT_DICT_PTR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Install the dict-specialized subscript reader (ap-run calls once at
/// JIT init; None = unwired → the generic seam handles every site).
pub fn set_host_subscript_dict(f: Option<HostSubscriptDict>) {
    if let Ok(mut g) = SUBSCRIPT_DICT_FN.write() {
        *g = f;
        let raw = match f {
            // Keep the Option value alive forever once installed (the
            // RwLock owns it; the AtomicU64 only mirrors the address).
            Some(func) => func as usize as u64,
            None => 0,
        };
        SUBSCRIPT_DICT_PTR.store(raw, std::sync::atomic::Ordering::Release);
    }
}

/// The wired specialized reader, read lock-free (None while unwired or
/// before init — both route to the generic seam).
#[inline]
fn subscript_dict_fn() -> Option<HostSubscriptDict> {
    let raw = SUBSCRIPT_DICT_PTR.load(std::sync::atomic::Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    // SAFETY: raw was minted from a `fn` pointer stored by
    // set_host_subscript_dict and never uninstalled (fn pointers are
    // plain addresses; transmuting the same usize back is identity).
    Some(unsafe { std::mem::transmute::<u64, HostSubscriptDict>(raw) })
}

/// Snapshot-keyed dispatch probe: does the recorded (obj_tag, key_tag)
/// pair at this site admit the dict-specialized helper? (Wiring is
/// checked by the caller against the SAME lock-free pointer load —
/// one Acquire load per dispatch, no locks.)
#[inline]
fn subscript_dict_key_hot(cell: Option<&FeedbackCell>) -> bool {
    let Some(cell) = cell else {
        return false;
    };
    let Some((state, a, Some(b))) = cell.read() else {
        return false;
    };
    if state != crate::feedback::FeedbackState::Mono {
        return false;
    }
    let key = a as u64 | ((b as u64) << 8);
    key == SUBSCRIPT_DICT_INT_KEY || key == SUBSCRIPT_DICT_STR_KEY
}

/// The dict-specialized read itself lives in ap-run (methods.rs dict arm);
/// ap-run installs it via [`set_host_subscript_dict`]. This helper is the
/// boxed entry the dispatch target points at; it exists as a symbol so the
/// helper table stays complete (nothing emits a direct call to it).
#[export_name = "apjit_h_subscript_dict"]
pub extern "C" fn h_subscript_dict(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    idx: u32,
    dst: u32,
) -> HelperStatus {
    let Some(f) = subscript_dict_fn() else {
        // Unwired (unit tests): fail over to the generic seam rather than
        // parking — the generic path IS the correct semantics.
        return h_subscript(ctx, slot, obj, idx, dst);
    };
    let o = ctx.slots[obj as usize].clone();
    let k = ctx.slots[idx as usize].clone();
    match f(&o, &k) {
        Ok(v) => {
            SUBSCRIPT_DICT_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ctx.slots[dst as usize] = v;
            0
        }
        Err(class_msg) => {
            SUBSCRIPT_DICT_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // Same (class, msg) split as the generic seam: class_msg is
            // the Flow::Raise rendering "Class: message" flattened.
            let (class, msg) = match class_msg.split_once(": ") {
                Some((c, m)) => (c.to_string(), m.to_string()),
                None => ("KeyError".to_string(), class_msg),
            };
            park_exc(ctx, PyException::new(intern_class_name(&class), msg))
        }
    }
}

/// Class-name interning for the subscript helpers (the same leak-intern
/// pattern jit_hook::intern_class uses — the error class vocabulary is
/// small and closed). Lifted from inside h_subscript so BOTH arms share
/// one table.
fn intern_class_name(class: &str) -> &'static str {
    thread_local! {
        static INTERNED: std::cell::RefCell<std::collections::HashMap<String, &'static str>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    INTERNED.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(s) = m.get(class) {
            return *s;
        }
        let leaked: &'static str = Box::leak(class.to_string().into_boxed_str());
        m.insert(class.to_string(), leaked);
        leaked
    })
}

#[export_name = "apjit_h_subscript"]
pub extern "C" fn h_subscript(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    idx: u32,
    dst: u32,
) -> HelperStatus {
    // Class-name interning: PyException::new takes a &'static str (the
    // same leak-intern pattern jit_hook::intern_class uses — the error
    // class vocabulary is small and closed).
    let o = ctx.slots[obj as usize].clone();
    let k = ctx.slots[idx as usize].clone();
    // P09 tier-1 Stage A: snapshot-keyed dispatch — a MONO (Dict, Int|Str)
    // cell routes to the specialized helper (which also records); any
    // other state runs the generic host seam (which records too). First
    // execution of a site is always generic (cell EMPTY → not hot). The
    // wiring check is the SAME lock-free pointer load the helper body
    // uses (one Acquire load per dispatch, no locks).
    if subscript_dict_key_hot(ctx.ic_cell(slot)) && subscript_dict_fn().is_some() {
        return h_subscript_dict(ctx, slot, obj, idx, dst);
    }
    let f = SUBSCRIPT_GET_FN.read().ok().and_then(|g| *g);
    SUBSCRIPT_GENERIC.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    match f {
        Some(f) => match f(&o, &k) {
            Ok(v) => {
                // Stage-A feedback: record (obj_tag, key_tag) on success —
                // the pair the dispatch probe keys on.
                ic_record_tag(ctx, slot, &o, Some(&k));
                ctx.slots[dst as usize] = v;
                0
            }
            Err(class_msg) => {
                // class_msg is "Class: message" (the Flow::Raise rendering
                // the host seam flattens); split on the first colon.
                let (class, msg) = match class_msg.split_once(": ") {
                    Some((c, m)) => (c.to_string(), m.to_string()),
                    None => ("KeyError".to_string(), class_msg),
                };
                park_exc(ctx, PyException::new(intern_class_name(&class), msg))
            }
        },
        None => park_exc(
            ctx,
            PyException::new(
                "SystemError",
                format!(
                    "Subscript read not supported by baseline JIT yet (got {})",
                    o.type_name()
                ),
            ),
        ),
    }
}

// ---------------------------------------------------------------------------
// P09 tier-1 Stage B — AugOp (augmented-assignment value op) + the guarded
// dict-subscript family for region-eligible Subscript sites.
//
// AUGOP: the boxed helper routes through the SAME shared aug body the
// tree-walker's AugAssign arm calls (ap-run's `aug_binop_value` — the
// S-03-26 in-place protocol, __iX__ first), installed via the inverted
// host seam (`set_host_augop`). Unwired (unit tests) → the plain binop
// surface is used, which is the exact value for every operand pair whose
// aug semantics do not differ (the typed fast path's guard admits only
// those pairs; a list target's aliasing behavior lives only on the twin,
// which takes the wired seam).
//
// GUARDED DICT FAMILY (region-member Subscript): four ctx-less or
// slot-scoped helpers with the GUARD_FAIL_SENTINEL convention so the
// typed emitter folds them into the guard_or_tail edges:
//   - h_slot_dict_v: entry guard — a ctx slot must HOLD a dict.
//   - h_global_dict_guard: entry guard for a global-name dict operand.
//   - h_subscript_dict_t: the guarded get — obj slot must be a Dict AND
//     the key is the unboxed i64 register (Stage B': the FULL i64 domain,
//     not just the smi range — the hash-identity fast case lives in the
//     host body); on a hit the boxed value is cloned into the dst slot
//     (write-through, the GC floor is preserved);
//     miss/unhashable/tag-flip → sentinel → twin (exact KeyError there).
//   - h_set_subscript_dict_t: the guarded set over the same gate (gh
//     #268 wall 1: the key domain is the FULL i64 register — the smi
//     range gate is gone, mirroring h_subscript_dict_t's Stage B'
//     widening; the boxed value is stored verbatim, no classification).
//   - h_dict_get_bit_t (gh #196 Stage B-prime sibling): the FUSED
//     `d.get(k[, dv]) is not None` seam over the RAW i64 key register —
//     the widening that removes the boxed-key slot round-trip from the
//     older h_dict_get_isnone_t seam. A get MISS is not a deopt (get
//     semantics serve the default in-path); only a non-dict receiver /
//     unwired seam sentinels to the twin. h_dict_get_isnone_t itself is
//     UNCHANGED (the twin's own fused fast path; cf6ccef6 shape).
// #172 discipline: the seam bodies take NO dict lock across a lockable-eq
// pair — probe_safe's abstention replay (dict.rs) owns the lock story.
// ---------------------------------------------------------------------------

/// Host augmented-binop VALUE body (ap-run's shared `aug_binop_value`).
type HostAugOp = fn(
    op: i64,
    cur: &ap_obj::value::Value,
    rhs: &ap_obj::value::Value,
) -> Result<ap_obj::value::Value, String>;

static AUGOP_FN: std::sync::RwLock<Option<HostAugOp>> = std::sync::RwLock::new(None);

/// Install the host aug body (ap-run calls once at JIT init).
pub fn set_host_augop(f: Option<HostAugOp>) {
    if let Ok(mut g) = AUGOP_FN.write() {
        *g = f;
    }
}

/// The augmented assignment VALUE op (`x op= e` lowering, P09 Stage B).
/// `op` is a BinOp encoding ([`OP_ADD`] family). Success stores the result
/// in `dst`; failure parks the exact tree-walker exception.
/// fused-loop leaf 9: `slot` carries the feedback slot id; both operand
/// tags feed the cell on the success path (the same 02.05b discipline as
/// h_binop — the has_int_hotness gate reads the (cur_tag, rhs_tag) pair,
/// which is the ONLY hotness signal an augop-only loop body carries).
#[export_name = "apjit_h_augop"]
pub extern "C" fn h_augop(
    ctx: &mut ExecCtx,
    slot: u32,
    op: i64,
    a: u32,
    b: u32,
    dst: u32,
) -> HelperStatus {
    let cur = ctx.slots[a as usize].clone();
    let rhs = ctx.slots[b as usize].clone();
    let f = AUGOP_FN.read().ok().and_then(|g| *g);
    let result = match f {
        Some(f) => f(op, &cur, &rhs),
        // Unwired (unit tests / AOT pre-init): the plain binop surface.
        // Value-exact for every pair whose aug == plain (the only pairs
        // the typed path admits); the twin owns the wired seam.
        None => ap_obj::ops::binop(&cur, decode_binop(op), &rhs)
            .map_err(|e| format!("{}: {}", e.class, e.message)),
    };
    match result {
        Ok(v) => {
            ic_record_tag(ctx, slot, &cur, Some(&rhs));
            ctx.slots[dst as usize] = v;
            0
        }
        Err(class_msg) => {
            let (class, msg) = match class_msg.split_once(": ") {
                Some((c, m)) => (c.to_string(), m.to_string()),
                None => ("TypeError".to_string(), class_msg),
            };
            park_exc(ctx, PyException::new(intern_class_name(&class), msg))
        }
    }
}

/// Guard: ctx slot `idx` must HOLD a boxed dict (region-entry check for
/// a subscript site whose obj operand is a local OR a global pre-loaded
/// into the slot by the ordinary boxed `h_load_global` — the emitter
/// emits that load first; a failed/absent global leaves `None` here, so
/// the guard fails and the twin raises the exact NameError/TypeError).
#[export_name = "apjit_h_slot_dict_v"]
pub extern "C" fn h_slot_dict_v(ctx: &mut ExecCtx, idx: u32) -> i64 {
    match &ctx.slots[idx as usize] {
        Value::Dict(_) => 1,
        _ => GUARD_FAIL_SENTINEL,
    }
}

/// Host GUARDED dict get: obj (already re-checked Dict by the caller's tag
/// load — the seam re-checks defensively), an UNBOXED smi key, boxed value
/// out. `Err(msg)` → sentinel path. #172-safe: the dict reader body is
/// probe_safe + replay (dict.rs owns the lock discipline).
type HostDictGetI64 = fn(&ap_obj::value::Value, i64) -> Result<ap_obj::value::Value, String>;

static DICT_GET_I64_FN: std::sync::RwLock<Option<HostDictGetI64>> = std::sync::RwLock::new(None);

/// gh #358 W1 (F-B): atomic CACHE of the installed seam pointer (same
/// discipline as ITER_NEXT_FAST / ITER_NEXT_SMI_FAST from D7 — one
/// Acquire load per access, no RwLock guard). The seam fires once per
/// loop element on the p09 getitem shape; the per-access RwLock read
/// (~5-8 ns) was pure overhead. The RwLock stays as the install-side
/// storage; the Release store pairs with the Acquire load below.
static DICT_GET_I64_FAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Install the guarded smi-key dict reader (ap-run at JIT init).
pub fn set_host_dict_get_i64(f: Option<HostDictGetI64>) {
    if let Ok(mut g) = DICT_GET_I64_FN.write() {
        *g = f;
        let raw = f.map(|f| f as *const () as usize).unwrap_or(0);
        DICT_GET_I64_FAST.store(raw, std::sync::atomic::Ordering::Release);
    }
}

/// gh #358 W1: the cached seam pointer (None when unwired).
#[inline]
fn dict_get_i64_fast() -> Option<HostDictGetI64> {
    let raw = DICT_GET_I64_FAST.load(std::sync::atomic::Ordering::Acquire);
    if raw == 0 {
        None
    } else {
        // SAFETY: raw was written from a live `HostDictGetI64` fn pointer
        // by set_host_dict_get_i64; fn pointers are Copy, process-lifetime.
        Some(unsafe { std::mem::transmute::<usize, HostDictGetI64>(raw) })
    }
}

/// PC stage 2 (DISCOUNT-TIER-PLAN §3.2, sub-c): the UNBOXED SMI-ROW probe
/// (typed-region member). Answers the read from the reader-private unboxed
/// mono-Smi probe-cache row (dict.rs PROBE_ROW_SMI) WITHOUT any lock, any
/// probe walk, and any boxed intermediate:
///
///   1 = validated hit — `row.value_raw` copied into `*out_raw`; the
///       caller ALSO writes `Value::Int(Int::Smi(value_raw))` through
///       `dst_slot` (the boxed handle mint is the SAME canonical Smi mint
///       every other dict-read lane produces — byte-identical write-through).
///   0 = DEFINITIVE miss — the identity-hash theorem (see the probe-cache
///       row's module docs and the commit comment): a canonical identity-
///       band smi key `k >= 0` hashes to itself (`h == k`), so a committed
///       row for (dict_stamp, epoch, key k) PROVES the dict's index chain
///       for k was walked to a live `Int(Smi(k))` entry at commit time;
///       while (epoch, mask) stay unchanged there is exactly one probe
///       chain for the (key, hash) pair (open addressing, fixed recurrence,
///       no rehash) and it still terminates at k — the key is PRESENT with
///       its committed value.
///   GUARD_FAIL_SENTINEL = abstain — the row is not for this
///       (dict, epoch, key) (a Smi KEY read that has no committed row
///       yet: first access, another dict, or post-mutation) OR the box is
///       not a Dict. The caller falls through to `h_subscript_dict_t`
///       verbatim, which owns the full exact machinery (try_lock probe
///       walk, boxed ladder replay, commit side effect). NEVER a wrong
///       answer: every non-hit answer is a replay of the exact lane the
///       pre-stage-2 seam ran.
///
/// GUARD DISCIPLINE (must reproduce or abstain — #172/#175, #176):
/// - #172/#175: the row protocol is the LOCK-FREE committed-row contract
///   the probe cache has run since Stage C (reader-private row, epoch
///   Release/Acquire validation, stale rows fail validation) — no lock is
///   taken and no blocking equality is evaluated (Smi == Smi payload
///   arithmetic only, same structural argument as the D2 terminal).
/// - #176 hash band: the row only commits for canonical smi-band keys
///   (`probe_cache_get_hashed`'s mono stamp admits `Value::Int(Int::Smi)`
///   keys hashed with their canonical `hash_i64` value; in the identity
///   band that is the key itself with -1 -> -2). This helper verifies
///   `0 <= key && (key as u64) == h` (canonical identity form, key == -1
///   impossible under key >= 0) and abstains otherwise — an out-of-band
///   or negative key can never match a committed row stamp.
/// - smi-residency: the row holds NO Gc handle (02.09c fence posture) —
///   the boxed write-through below MINTS a fresh canonical Smi (inline
///   payload, no heap, no GC-visible pointer traffic), and the value
///   the mint carries is the dict-storage-owned answer validated at
///   commit time.
/// - Kill-switch: rides the dict-side smi_terminal_enabled OnceLock via
///   the ap-run-installed getter (the row only ever exists when the
///   terminal is on; an off-switch process never commits a row, so every
///   call abstains — the boxed ladder runs verbatim, the pre-stage-2
///   behavior).
///
/// Counter contract: claims ONE [TIER1-SUBSCRIPT-STEPS] step per served
/// access, exactly like h_subscript_dict_t — the A/B step totals stay
/// comparable (a hit here REPLACES the host-call seam's claim for that
/// access; an abstain here hands the claim to the seam below).
#[export_name = "apjit_h_subscript_smirow_t"]
pub extern "C" fn h_subscript_smirow_t(
    ctx: &mut ExecCtx,
    obj: u32,
    key: i64,
    dst: u32,
    out_raw: *mut i64,
) -> i64 {
    let Some(f) = dict_smirow_probe() else {
        return GUARD_FAIL_SENTINEL;
    };
    let _ = f; // wiring gate: the surface must be installed (see below)
    let Value::Dict(d) = &ctx.slots[obj as usize] else {
        return GUARD_FAIL_SENTINEL;
    };
    // #176 identity-band gate (see the helper docs): the canonical smi
    // hash of a non-negative in-band key is the key itself. Anything
    // else abstains (the row could not have committed for it).
    let Some(stamp) = ap_obj::dict::smi_row_stamp_key(key) else {
        return GUARD_FAIL_SENTINEL;
    };
    if stamp != key {
        return GUARD_FAIL_SENTINEL;
    }
    match ap_obj::dict::smi_row_probe_pub(d, key) {
        Some(raw) => {
            // SAFETY (caller contract, clif.rs emit): out_raw points at a
            // live i64 backing store the emitter allocated for THIS
            // result (an alloca in the current function frame — written
            // before any side-exit flush can observe it).
            unsafe { *out_raw = raw };
            ctx.slots[dst as usize] = Value::Int(ap_obj::Int::Smi(raw));
            TIER1_SUBSCRIPT_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            1
        }
        None => GUARD_FAIL_SENTINEL,
    }
}

/// PC stage 2 sub-c wiring: the row-probe surface ap-run installs at JIT
/// init. Kept as an inverted seam (the same pattern as DICT_GET_I64_FN)
/// because ap-codegen-native cannot depend on ap-obj's thread-local
/// probe-cache state through anything but function pointers.
pub struct SmiRowProbe {
    /// The row probe: Some(raw) = validated hit (kill-switch included —
    /// the dict-side terminal's own OnceLock gates it), None = abstain
    /// (the caller's seam replay owns every None — see the helper docs).
    /// The identity-band guard does NOT ride this struct: the helper
    /// re-derives it over dict.rs's own `smi_row_stamp_key` (one
    /// definition, two callers) so the vocabulary can never drift.
    pub probe: fn(&ap_obj::dict::PyDict, i64) -> Option<i64>,
}

static SMIROW_PROBE_FN: std::sync::RwLock<Option<std::sync::Arc<SmiRowProbe>>> =
    std::sync::RwLock::new(None);
static SMIROW_PROBE_FAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Install the smi-row probe surface (ap-run calls once at JIT init).
pub fn set_host_smirow_probe(p: Option<std::sync::Arc<SmiRowProbe>>) {
    if let Ok(mut g) = SMIROW_PROBE_FN.write() {
        *g = p;
        let raw = g
            .as_ref()
            .map(|arc| std::sync::Arc::as_ptr(arc) as *const () as usize)
            .unwrap_or(0);
        SMIROW_PROBE_FAST.store(raw, std::sync::atomic::Ordering::Release);
    }
}

/// gh #358 W1 discipline: one Acquire load per access, no RwLock guard
/// read on the hot path (the cached-pointer cache — DICT_GET_I64_FAST
/// precedent). The Arc handle is retained by SMIROW_PROBE_FN for the
/// process lifetime; the raw pointer stays valid while the install
/// holds it (uninstall nulls the fast word first... via the same write
/// critical section, so a reader either sees both or neither).
#[inline]
fn dict_smirow_probe() -> Option<&'static SmiRowProbe> {
    let raw = SMIROW_PROBE_FAST.load(std::sync::atomic::Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    // SAFETY: raw was written from a live Arc<SmiRowProbe> retained by
    // SMIROW_PROBE_FN (set_host_smirow_probe never shrinks the Arc while
    // the fast word is nonzero — uninstall writes both under the same
    // RwLock write guard, and readers take Acquire before every use).
    Some(unsafe { &*(raw as *const SmiRowProbe) })
}

/// The GUARDED dict read (typed-region member): obj slot must be a Dict
/// (re-checked HERE — the value-level guard convention: nothing is cached
/// across executions), key is the FULL i64 domain (Stage B': the smi-only
/// range check is gone — the p09 getitem row feeds keys up to 2^62, which
/// the old `SMI_MIN..=SMI_MAX` gate sentinel-led into a per-access deopt
/// thrash and a Disabled pin). HIT + i64-magnitude int value: returns the
/// RAW i64 (the caller's SSA register — `total += d[i]` reads it directly)
/// AND writes the boxed value into `dst` (write-through — the GC floor and
/// the twin's recompute both see the same slot state); the write-through
/// box is `Int::from_i64(v)`, which reproduces the STORED variant for every
/// canonical dict value (the int.rs normalization invariant: a Big never
/// holds an smi-range magnitude — see the variant-match note below).
/// MISS / non-i64-magnitude value (incl. None — the IsNone sentinel-fold
/// still relies on None never serving) / unhashable / non-dict →
/// GUARD_FAIL_SENTINEL → the twin re-executes the block with exact
/// semantics (exact KeyError text there).
///
/// Stage B' key-domain note: `|key| < 2^61-1` is the int-hash identity band
/// (the host body implements it inline); beyond it the host falls back to
/// the exact `hash_i64` modular reduction — any i64 key hashes exactly.
/// gh #172 discipline UNCHANGED: the probe runs through the same
/// `probe_cache_get_hashed` body (dict.rs owns the lock story); Obj/tuple
/// keys CANNOT reach this seam (they are boxed Values — the unboxed i64
/// register never carries them; a non-int-key site fails the Mono(Dict,
/// IntI64) probe at plan time) and any unexpected host answer deopts.
///
/// Value classification is VARIANT-MATCH + magnitude, not a re-box of a
/// value the seam never saw as a variant: `Int::Smi(v)` → raw `v`;
/// `Int::Big(b)` → `b.to_i64()` (the IntI64 tag domain — dict values hold
/// i64-magnitude Bigs for the priced shapes). A non-canonical smi-range
/// Big cannot exist (int.rs normalizes every mint through `from_i64` /
/// `from_big`), but even if one did, matching the variant FIRST and taking
/// the payload verbatim would keep the returned raw i64 exact — the
/// write-through box below is the only place a variant could change, and
/// it reproduces the canonical form the rest of the runtime would mint.
#[export_name = "apjit_h_subscript_dict_t"]
pub extern "C" fn h_subscript_dict_t(ctx: &mut ExecCtx, obj: u32, key: i64, dst: u32) -> i64 {
    if seamdbg() {
        eprintln!("[SEAMDBG] subscript_t obj={obj} key={key} dst={dst}");
    }
    let Value::Dict(d) = &ctx.slots[obj as usize] else {
        if seamdbg() {
            eprintln!("[SEAMDBG] subscript_t NONDICT slot{obj}");
        }
        return GUARD_FAIL_SENTINEL;
    };
    // Stage B': the key domain is the FULL i64 register — no range gate.
    // (The register physically cannot hold a non-i64 key: producers are
    // the typed loads; Obj/tuple/str keys never occupy it by construction.)
    // gh #358 W1 (F-B): the cached fn pointer (D7 ITER_NEXT_SMI_FAST
    // discipline) — one Acquire load per access, no RwLock guard read.
    let Some(f) = dict_get_i64_fast() else {
        return GUARD_FAIL_SENTINEL;
    };
    // PC stage 1 (DISCOUNT-TIER-PLAN §3.3, unboxed dict lane): the seam
    // chain above minted a receiver Value::Dict clone + `Arc<PyDict>`
    // bumps PER ACCESS and the closure's answer came back BOXED
    // (Result<Value, String>) — a variant match + `to_i64` re-derivation
    // the SSA register then re-consumed. The unboxed lane: the hash is
    // computed HERE (the closure's identical hash_i64 discipline — one
    // pure-arithmetic call), and the probe runs the UNBOXED terminal
    // (dict.rs RawI64Get): the hit answer IS the raw payload + the
    // write-through handle, no boxed intermediate is ever minted or
    // matched. The seam counter advances exactly as before (the A/B
    // contract: nkeys per getitem loop, flat under APX_NO_RAW_GETITEM).
    let h = ap_obj::hash::hash_i64(key) as u64;
    match d.get_i64_raw_unboxed(key, h) {
        ap_obj::dict::RawI64Get::Hit(iv, boxed) => {
            // gh #358 W1 (F-B): verbatim write-through of the STORED boxed
            // value — the variant the dict actually holds (the handle the
            // unboxed terminal cloned under the state guard; raw/box stay
            // one consistent pair by construction — the same invariant the
            // old variant-match documented). No is-identity pin exists on
            // dict values (value_is: int identity is the -256..=256
            // value-cache arm, variant-blind).
            ctx.slots[dst as usize] = boxed;
            TIER1_SUBSCRIPT_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            iv
        }
        ap_obj::dict::RawI64Get::Miss => {
            // Definitive miss: the twin owns the exact KeyError text.
            if seamdbg() {
                eprintln!("[SEAMDBG] subscript miss");
            }
            GUARD_FAIL_SENTINEL
        }
        ap_obj::dict::RawI64Get::Abstain => {
            // Undecidable entry class (#172/#175) / contended try_lock /
            // kill-switch off / non-i64 VALUE class (None/Str/Float/Obj/
            // Big-beyond-i64): replay the EXACT boxed ladder the pre-lane
            // seam ran — the closure's verdicts (probe-cache ladder for
            // the smi band, the raw-arm/locked path for the Big band) are
            // reproduced verbatim, so every byte-exact boundary (KeyError
            // text, IsNone None-value contract, #175 replay) is unchanged.
            match f(&Value::Dict(d.clone()), key) {
                // Int values whose magnitude fits i64 stay on the fast path: the
                // Smi arm (payload verbatim) and the IntI64-domain Big arm
                // (`to_i64`). Anything else (None — the IsNone sentinel-fold's
                // invariant still requires it, Str, Float, Obj, IntBig-beyond-i64)
                // → twin (exact).
                Ok(v @ (Value::Int(ap_obj::Int::Smi(_)) | Value::Int(ap_obj::Int::Big(_)))) => {
                    // Variant-match classification: take the payload of whichever
                    // variant the dict holds, magnitude-checked against i64 (an
                    // IntBig-beyond-i64 value answers None → sentinel → twin).
                    let int = match &v {
                        Value::Int(i) => i,
                        _ => unreachable!("arm matched Int only"),
                    };
                    let Some(iv) = int.to_i64() else {
                        return GUARD_FAIL_SENTINEL;
                    };
                    // gh #358 W1 (F-B): verbatim write-through of the STORED
                    // boxed value — the variant the dict actually holds (the
                    // old `Int::from_i64(iv)` re-canonicalization allocated a
                    // fresh Big heap int per out-of-band access on the p09
                    // 2^62-key shape, and produced the same canonical variant
                    // the stored mint already had, per the int.rs normalization
                    // invariant). No is-identity pin exists on dict values
                    // (value_is: int identity is the -256..=256 value-cache arm,
                    // variant-blind), and the raw i64 returned below is taken
                    // from the SAME Int the box carries, so raw/box stay one
                    // consistent pair by construction.
                    ctx.slots[dst as usize] = v;
                    TIER1_SUBSCRIPT_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    iv
                }
                _ => {
                    if seamdbg() {
                        eprintln!("[SEAMDBG] subscript sentinel");
                    }
                    GUARD_FAIL_SENTINEL
                }
            }
        }
    }
}

/// gh #358 W1: the APX_SEAMDBG knob read ONCE (the old inline
/// `std::env::var` allocation ran on every sentinel arm — p09-scale
/// loops hit it per sentinel; env::var allocates on each miss).
fn seamdbg() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("APX_SEAMDBG").is_ok())
}

/// Tier-1 loop-body leaf: the FUSED `d.get(k) is not None` typed seam.
/// ONE probe: miss → bit 0; hit whose value is the None singleton → bit 0
/// (`is not None` is False — exact); hit with any other value → bit 1.
/// Non-dict receiver / unhashable key / seam unwired → GUARD_FAIL_SENTINEL
/// (the cold twin recomputes the block with exact semantics). The result
/// NEVER boxes: the bit feeds the region's Branch directly (the typed fast
/// path's DictGet+IsNone pair folds to this call; see region.rs admission).
#[export_name = "apjit_h_dict_get_isnone_t"]
pub extern "C" fn h_dict_get_isnone_t(ctx: &mut ExecCtx, obj: u32, k: u32, dst: u32) -> i64 {
    let Value::Dict(d) = &ctx.slots[obj as usize] else {
        return GUARD_FAIL_SENTINEL;
    };
    let key = ctx.slots[k as usize].clone();
    let f = DICT_GET_METHOD_FN.read().ok().and_then(|g| *g);
    let Some(f) = f else {
        return GUARD_FAIL_SENTINEL;
    };
    // The composed route's exact terminal with default=None:
    // d.get(&k).unwrap_or(None). The enter/exit_call recursion accounting
    // pair rides the seam body (the tree fused arm runs the same pair).
    match f(&Value::Dict(d.clone()), &key, &Value::None) {
        Ok(v) => {
            // Identity against the None singleton — a stored None IS the
            // singleton (Value::None is a unit repr), so a discriminant
            // check is the exact a_ptr_eq this shape needs.
            let bit = if matches!(v, Value::None) { 0 } else { 1 };
            // Write-through: the twin's recompute and the GC floor see the
            // same slot state (the boxed d.get result the block produced).
            ctx.slots[dst as usize] = v;
            bit
        }
        Err(_) => GUARD_FAIL_SENTINEL,
    }
}

/// gh #196 Stage B-prime sibling: the WIDENED fused `d.get(k[, dv]) is
/// not None` typed seam over the RAW i64 key register (the exact shape
/// h_subscript_dict_t takes — the boxed-key slot round-trip the older
/// h_dict_get_isnone_t pays is what this seam removes). Returns the
/// fused BIT (0/1) on the fast path; GUARD_FAIL_SENTINEL on a non-dict
/// receiver / seam unwired (the twin recomputes the block — its non-dict
/// route runs the composed fallback, exact for os.environ-style
/// receivers). A get MISS is NOT a deopt: get semantics serve the
/// default in-path. #172-safe by construction: an int key can never be a
/// lockable-eq pair, and the probe runs the SAME probe_cache_get_hashed
/// reader the subscript seam uses (lock story owned by dict.rs).
///
/// Result classification (the fast path advances TIER1_GET_STEPS — one
/// increment per fast-path-served get; the sentinel does NOT advance):
///   hit, None value       → bit 0, write-through the value
///   hit, any other value  → bit 1, write-through
///   miss, no default      → bit 0, write-through None
///   miss, default present → bit = (default is not None) via the same
///                           a_ptr_eq surface h_is_none uses;
///                           write-through the default VERBATIM from its
///                           slot (a handle clone — object defaults keep
///                           `is`-identity, the exact unwrap_or(dv) clone
///                           semantics methods.rs:2917 documents)
///
/// No enter_call/exit_call pair: an int key cannot dispatch a user
/// `__hash__`, so no user code can run inside the probe — the recursion
/// accounting the boxed seam keeps exists only because that seam shares
/// its closure with arbitrary keys (spec §1.3).
#[export_name = "apjit_h_dict_get_bit_t"]
pub extern "C" fn h_dict_get_bit_t(
    ctx: &mut ExecCtx,
    obj: u32,
    key: i64,
    dv: u32,
    has_dv: i64,
    dst: u32,
) -> i64 {
    let Value::Dict(d) = &ctx.slots[obj as usize] else {
        return GUARD_FAIL_SENTINEL;
    };
    let f = DICT_GET_BIT_FN.read().ok().and_then(|g| *g);
    let Some(f) = f else {
        return GUARD_FAIL_SENTINEL;
    };
    match f(&Value::Dict(d.clone()), key, dv, has_dv, dst, ctx) {
        Ok(bit) => {
            TIER1_GET_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            bit
        }
        Err(()) => GUARD_FAIL_SENTINEL,
    }
}

/// The BARE `v = d.get(k[, dv])` VALUE typed seam (leaf 03-b): ONE probe
/// over the RAW i64 key register answering the VALUE (not the IsNone bit).
/// HIT with an i64-magnitude int value → the raw i64 (the SSA register)
/// + write-through boxing; TIER1_GET_STEPS advances. Every other answer —
/// miss (get semantics: the default/None is a legal VALUE the unboxed
/// register cannot carry), None-valued entry, non-dict receiver, seam
/// unwired — returns GUARD_FAIL_SENTINEL → the twin recomputes the block
/// boxed-exact and the None/default flows exactly. #172-safe by
/// construction (the raw i64 terminal is the same reader the subscript
/// seam uses; int keys cannot dispatch user __hash__).
#[export_name = "apjit_h_dict_get_val_t"]
pub extern "C" fn h_dict_get_val_t(ctx: &mut ExecCtx, obj: u32, key: i64, dst: u32) -> i64 {
    let Value::Dict(d) = &ctx.slots[obj as usize] else {
        return GUARD_FAIL_SENTINEL;
    };
    let f = DICT_GET_VAL_FN.read().ok().and_then(|g| *g);
    let Some(f) = f else {
        return GUARD_FAIL_SENTINEL;
    };
    match f(&Value::Dict(d.clone()), key, dst, ctx) {
        Ok(v) => {
            TIER1_GET_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            v
        }
        Err(()) => GUARD_FAIL_SENTINEL,
    }
}

/// Host bare-get VALUE body (ap-run's raw terminal, leaf 03-b). Hit with
/// an i64-magnitude int value → Ok(raw) + write-through the stored boxed
/// handle. Everything else (miss/None/non-int value/non-dict) → Err(())
/// → the caller's sentinel → twin (exact).
pub type HostDictGetVal =
    fn(o: &ap_obj::value::Value, key: i64, dst_slot: u32, ctx: &mut ExecCtx) -> Result<i64, ()>;

static DICT_GET_VAL_FN: std::sync::RwLock<Option<HostDictGetVal>> = std::sync::RwLock::new(None);

/// Install the bare-get VALUE body (ap-run at JIT init; gated by
/// APX_NO_RAW_GET — the same switch that gates the bit body's install).
pub fn set_host_dict_get_val(f: Option<HostDictGetVal>) {
    if let Ok(mut g) = DICT_GET_VAL_FN.write() {
        *g = f;
    }
}

/// `x is None` / `x is not None` (tier-1 loop-body leaf): the boxed
/// baseline arm. The SAME identity surface h_compare's CMP_IS/CMP_ISNOT
/// arm uses (`a_ptr_eq`), negated for `is not` — byte-identical with the
/// pre-existing Compare route for this exact shape (which compared against
/// the boxed None singleton through the same function). The typed fast
/// path never reaches here (its IsNone arm is a register compare; see
/// clif.rs emit_fastpath_body).
#[export_name = "apjit_h_is_none"]
pub extern "C" fn h_is_none(ctx: &mut ExecCtx, a: u32, dst: u32, neg: i64) -> HelperStatus {
    let v = ctx.slots[a as usize].clone();
    let same = a_ptr_eq(&v, &Value::None);
    ctx.slots[dst as usize] = Value::Bool(if neg != 0 { !same } else { same });
    0
}

/// Host fused d.get body (ap-run's methods::call_method (Dict, "get")
/// arm — `d.get(&k).unwrap_or(dv)`, the composed route's exact terminal).
type HostDictGetMethod = fn(
    &ap_obj::value::Value,
    &ap_obj::value::Value,
    &ap_obj::value::Value,
) -> Result<ap_obj::value::Value, String>;

static DICT_GET_METHOD_FN: std::sync::RwLock<Option<HostDictGetMethod>> =
    std::sync::RwLock::new(None);

/// Host fused d.get FALLBACK: a receiver whose runtime value is NOT a
/// dict (os.environ etc. carry real .get methods) runs the composed
/// route (attr mint + call) with the EXECUTING frame — byte-identical
/// with the tree generic path. ctx rides in so the fallback reads the
/// executing body's frame/interp from the HostState.
pub type HostDictGetFallback = fn(
    ctx: &mut ExecCtx,
    obj: &ap_obj::value::Value,
    k: &ap_obj::value::Value,
    dv: &ap_obj::value::Value,
    dst_slot: u32,
) -> Result<(), PyException>;

static DICT_GET_FALLBACK_FN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Install the non-dict fallback (ap-run calls once at JIT init; None =
/// unwired → non-dict receivers park a fail-closed SystemError).
pub fn set_host_dict_get_fallback(f: Option<HostDictGetFallback>) {
    let raw = match f {
        Some(func) => func as usize as u64,
        None => 0,
    };
    DICT_GET_FALLBACK_FN.store(raw, std::sync::atomic::Ordering::Release);
}

/// The wired fallback, read lock-free (same minted-once discipline as
/// SUBSCRIPT_DICT_PTR — never uninstalled).
#[inline]
fn dict_get_fallback_fn() -> Option<HostDictGetFallback> {
    let raw = DICT_GET_FALLBACK_FN.load(std::sync::atomic::Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    // SAFETY: raw was minted from a `fn` pointer by
    // set_host_dict_get_fallback and never uninstalled (transmuting the
    // same usize back is identity).
    Some(unsafe { std::mem::transmute::<u64, HostDictGetFallback>(raw) })
}

/// Install the fused d.get body (ap-run calls once at JIT init).
pub fn set_host_dict_get_method(f: Option<HostDictGetMethod>) {
    if let Ok(mut g) = DICT_GET_METHOD_FN.write() {
        *g = f;
    }
}

/// gh #196 Stage B-prime sibling: the WIDENED fused d.get host body for
/// the raw-key typed seam (`h_dict_get_bit_t`'s callee). Takes the
/// receiver (already re-checked Dict by the caller — the value-level
/// guard convention re-checks here too), the UNBOXED i64 key, the
/// default's ctx slot + presence flag, the write-through dst slot, and
/// ctx (the body writes the boxed result itself). `Err(())` → the
/// caller's GUARD_FAIL_SENTINEL path (non-dict receiver / unhashable —
/// the latter unreachable for int keys, kept for totality).
/// The #172-safe probe discipline is inherited from dict.rs's
/// probe_cache_get_hashed, NOT reimplemented here.
pub type HostDictGetBit = fn(
    o: &ap_obj::value::Value,
    key: i64,
    dv_slot: u32,
    has_dv: i64,
    dst_slot: u32,
    ctx: &mut ExecCtx,
) -> Result<i64, ()>;

static DICT_GET_BIT_FN: std::sync::RwLock<Option<HostDictGetBit>> = std::sync::RwLock::new(None);

/// Install the raw-key fused d.get bit body (ap-run at JIT init; gated
/// by APX_NO_RAW_GET — the kill-switch gates ONLY this install, never
/// set_host_dict_get_method: the boxed twin must keep serving so the
/// switch leaves a guaranteed-boxed-but-otherwise-identical binary).
pub fn set_host_dict_get_bit(f: Option<HostDictGetBit>) {
    if let Ok(mut g) = DICT_GET_BIT_FN.write() {
        *g = f;
    }
}

/// The FUSED `d.get(k[, dv])` (cfg `Inst::DictGet` lowering, P09 Stage B).
/// (obj, key, dv, dst). Unwired (unit tests) → `d.get(k)` via the PyDict
/// surface with the None default — the value-exact fast case; the wired
/// seam (ap-run) replicates the tree fused arm's recursion accounting.
#[export_name = "apjit_h_dict_get"]
pub extern "C" fn h_dict_get(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    k: u32,
    dv: u32,
    has_dv: i64,
    dst: u32,
) -> HelperStatus {
    let o = ctx.slots[obj as usize].clone();
    let key = ctx.slots[k as usize].clone();
    // Tier-1 loop-body leaf: the 1-arg shape carries no default slot — the
    // None default is materialized HERE (the CFG used to mint Const(None)
    // into the loop body, which poisoned the typed-region finder).
    let default = if has_dv != 0 {
        ctx.slots[dv as usize].clone()
    } else {
        Value::None
    };
    let f = DICT_GET_METHOD_FN.read().ok().and_then(|g| *g);
    let result = match f {
        Some(f) => f(&o, &key, &default),
        // Unwired: the direct PyDict::get probe. Byte-exact for the
        // (Dict, hashable-key) shapes; an unhashable key must raise the
        // dict TypeError — route those through the seam-only path by
        // probing hashability first (mirrors hash_of's error text via
        // the same PyException the tree raises).
        None => match &o {
            Value::Dict(d) => match ap_obj::ops::hash(&key) {
                Ok(_) => Ok(d.get(&key).unwrap_or_else(|| default.clone())),
                Err(e) => Err(format!("{}: {}", e.class, e.message)),
            },
            // Non-dict receiver at the fused inst (a Name receiver whose
            // runtime value is a list/str/… — the bind-list shapes): the
            // composed route's surface; unwired unit tests fail-closed.
            _ => Err("SystemError: dict_get seam unwired for non-dict".to_string()),
        },
    };
    // P09 Stage B: the "\0FALLBACK" marker — the wired seam found a
    // non-dict receiver (os.environ etc.): run the composed route
    // (attr mint + call) through the host fallback with the executing
    // frame. Byte-identical with the tree generic path.
    if matches!(&result, Err(m) if m == "\u{0}FALLBACK") {
        return match dict_get_fallback_fn() {
            Some(fb) => match fb(ctx, &o, &key, &default, dst) {
                Ok(()) => 0,
                Err(e) => park_exc(ctx, e),
            },
            None => park_exc(
                ctx,
                PyException::new(
                    "SystemError",
                    "dict_get fallback unwired for non-dict receiver",
                ),
            ),
        };
    }
    match result {
        Ok(v) => {
            // PC stage 3 leaf 03-b: record the (obj_tag, key_tag) pair on
            // success — the value feedback site the bare-get typing arm
            // probes (same discipline as h_subscript's Stage-A record).
            ic_record_tag(ctx, slot, &o, Some(&key));
            ctx.slots[dst as usize] = v;
            0
        }
        Err(class_msg) => {
            let (class, msg) = match class_msg.split_once(": ") {
                Some((c, m)) => (c.to_string(), m.to_string()),
                None => ("TypeError".to_string(), class_msg),
            };
            park_exc(ctx, PyException::new(intern_class_name(&class), msg))
        }
    }
}

/// Host GUARDED dict set: same gate shape as the get.
type HostDictSetI64 = fn(&ap_obj::value::Value, i64, &ap_obj::value::Value) -> Result<(), String>;

static DICT_SET_I64_FN: std::sync::RwLock<Option<HostDictSetI64>> = std::sync::RwLock::new(None);

/// Install the guarded smi-key dict writer (ap-run at JIT init).
pub fn set_host_dict_set_i64(f: Option<HostDictSetI64>) {
    if let Ok(mut g) = DICT_SET_I64_FN.write() {
        *g = f;
    }
}

/// The GUARDED dict store (typed-region member): identical gate; the
/// boxed value comes from `v` slot. Watcher events fire on the twin ONLY —
/// the fast path stores through the seam that fires them (parity with
/// subscript_set's dict arm), so behavior is identical.
/// gh #268 wall 1: the key domain is the FULL i64 register (Stage B'
/// symmetry — the smi-only `SMI_MIN..=SMI_MAX` range gate is GONE). The
/// p09 dict.build row feeds keys `i * 2654435761 % 2^62`, ~7/8 outside
/// the smi domain: the old range gate sentinel-led every such store into
/// a per-store side exit, the deopt backoff drove the region to a
/// Disabled pin, and the row stayed stuck at 0.21x. The host body
/// (`set_host_dict_set_i64`, jit_hook.rs) already hashes ANY i64 key
/// exactly (identity band |x| < 2^61-1 with −1→−2, ops::hash fallback)
/// and stores through `PyDict::set_hashed` — the VALUE is the boxed
/// `ctx.slots[v]` stored VERBATIM via set_hashed (no classification, no
/// re-box — unlike the get seam, nothing here inspects the value's
/// variant or magnitude). Every failure class still funnels to
/// GUARD_FAIL_SENTINEL → twin (non-dict receiver, unwired seam, host
/// Err incl. unhashable keys — the twin owns the exact TypeError);
/// the fast path never raises.
#[export_name = "apjit_h_set_subscript_dict_t"]
pub extern "C" fn h_set_subscript_dict_t(ctx: &mut ExecCtx, obj: u32, key: i64, v: u32) -> i64 {
    let Value::Dict(d) = &ctx.slots[obj as usize] else {
        return GUARD_FAIL_SENTINEL;
    };
    let f = DICT_SET_I64_FN.read().ok().and_then(|g| *g);
    let Some(f) = f else {
        return GUARD_FAIL_SENTINEL;
    };
    match f(&Value::Dict(d.clone()), key, &ctx.slots[v as usize]) {
        Ok(()) => {
            TIER1_SET_SUBSCRIPT_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            1
        }
        Err(_) => GUARD_FAIL_SENTINEL,
    }
}

// ---------------------------------------------------------------------------
// hp-forloop: the iterator-protocol seams (S-02-17). Same inverted-seam
// pattern as SUBSCRIPT_SET_FN / COMPARE_FULL_FN: ap-run owns the iterator
// table + protocol surfaces (iterable_of / pull-iterator / gen_pull); the
// JIT'd for-loop desugaring routes through ONE host fn pointer per side.
// Unwired (unit tests) → fail-closed park, never a silent dropped step.
// ---------------------------------------------------------------------------

/// Host ITER builder: `Err` carries the rendered "Class: message" text
/// (TypeError 'object is not iterable' family, the Flow::Raise rendering
/// flattened — same convention as the subscript seams).
type HostIterNew = fn(&ap_obj::value::Value) -> Result<ap_obj::value::Value, String>;

static ITER_NEW_FN: std::sync::RwLock<Option<HostIterNew>> = std::sync::RwLock::new(None);

/// Install the host iterator builder (ap-run calls once at JIT init).
pub fn set_iter_new_fn(f: Option<HostIterNew>) {
    if let Ok(mut g) = ITER_NEW_FN.write() {
        *g = f;
    }
}

/// Host NEXT step: Ok(Some(v)) = value produced; Ok(None) =
/// StopIteration (exhaustion — the loop's exit edge, NOT an error);
/// Err("Class: msg") = a real Python exception in flight.
type HostIterNext = fn(&ap_obj::value::Value) -> Result<Option<ap_obj::value::Value>, String>;

static ITER_NEXT_FN: std::sync::RwLock<Option<HostIterNext>> = std::sync::RwLock::new(None);

/// D5: atomic CACHE of the installed [`ITER_NEXT_FN`] pointer — the typed
/// loop hot path reads this (one relaxed load) instead of taking the
/// RwLock read guard per ELEMENT. Written under the RwLock write guard at
/// install/retire; a stale-cache race is impossible in practice (the seam
/// installs once at JIT init, before any typed region can execute) and
/// benign regardless: the cached pointer is a process-lifetime item fn.
static ITER_NEXT_FAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Install the host iterator stepper (ap-run calls once at JIT init).
pub fn set_iter_next_fn(f: Option<HostIterNext>) {
    if let Ok(mut g) = ITER_NEXT_FN.write() {
        *g = f;
        let raw = f.map(|f| f as *const () as usize).unwrap_or(0);
        ITER_NEXT_FAST.store(raw, std::sync::atomic::Ordering::Release);
    }
}

// --- D7 (raw-smi dict-cursor pull): the RAW first-try seam ---------------
//
// The boxed stepper's per-element cost is ONE boxed Value mint (Gc
// allocation + write-through) that h_iter_next_t immediately unboxes.
// The raw seam answers the same classification WITHOUT the box: ap-run's
// closure claims the shape (a live dict-cursor iterator) and pulls the
// key as a raw i64 through dict.next_key_raw. The encoding is the SAME
// one h_iter_next_t already consumes (raw smi in bits 0..60, ITER_EXH on
// exhaustion, GUARD_FAIL_SENTINEL on a non-smi, ITER_EXC + parked exc on
// a real exception) — the emitter is untouched (clif.rs stays byte-stable).
// gh #268 wall 2: a NonSmiKey answer (an i64-Big-keyed dict's cursor goes
// boxed here BY DESIGN — the raw seam's smi claim is unchanged) hands the
// pull to the boxed stepper. The wall-2 widening of that boxed arm's
// classification to the i64 domain was investigated and BLOCKED: the raw
// return channel cannot carry i64-domain values (bits 61/62 are the EXC/
// EXH status bits; >= 2^60 yields collide — a 1<<62 key returned raw read
// as ITER_EXH → phantom exhaustion), and even in-band values violate the
// smi-residency contracts the region machinery relies on (see the long
// comment at the boxed arm below). The encoding is unchanged.
//
// gh #268 wall 4 (OQ-1 RESOLVED HERE — the i64::MIN encoding collision):
// GUARD_FAIL_SENTINEL == i64::MIN (the guard-load failure sentinel) and
// the emitter's slow-classification treats EVERY negative raw return as
// slow (sign bit → sentinel branch), so i64::MIN — and indeed any
// negative value — can never ride the raw return as a VALUE without the
// fast path misreading it. The resolution is OPTION (a-lazy), the plan-
// recommended shape: an iterator whose yield domain can contain
// i64::MIN must never claim raw —
//   * range: the claim is REFUSED AT CAPTURE TIME if the range window
//     can produce a non-encodable yield (any bound outside the smi band,
//     which subsumes i64::MIN AND the >= 2^60 status-bit collision —
//     both are the same "yield must survive the emitter's return-channel
//     classification" invariant);
//   * list/tuple/set: a LAZY PER-PULL check — an element == i64::MIN
//     refuses the claim (invalidate cache + Boxed), the exact
//     RawPull::NonSmiKey precedent at jit_hook.rs (keys arm).
// The return protocol (i64 return + out-of-band status bits) is
// UNCHANGED — option (b), a (value, status) pair return, is priced out.
// NEGATIVE smis in general: the pre-D7 dict keys/values claims and these
// new families share one deliberate refinement — the raw claim answers
// only values in (0, SMI_MAX] (strictly positive smis). A negative smi
// (or zero) IS legal in the yield domain but its two's-complement
// pattern collides with the emitter's sign-bit slow-classification
// channel, so per-pull refusal hands those elements to the boxed stepper
// (byte-exact; the i64::MIN rule above is the |v| == 2^63 extreme of the
// same rule). The boxed pull re-delivers the element exactly; after a
// refusal the loop continues boxed (the NonSmiKey thrash precedent).

/// D7: ap-run's raw-pull classification (the closure's answer type).
pub enum RawSmiStep {
    /// A raw smi was pulled (the loop body's unboxed value).
    Smi(i64),
    /// gh #196: a raw smi VALUE was pulled — the claimed DictValuesCursor
    /// shape (`for v in d.values()`). The consumer's encoding is identical
    /// to `Smi` (the loop body's unboxed value), but the VALUES-path
    /// selection counter advances instead of the keys counter — the A/B
    /// proof distinguishes the columns.
    SmiVal(i64),
    /// gh #268 wall 4: a raw smi pulled from a LIST iteration (the claimed
    /// SharedList shape). Encoding identical to `Smi`; the LIST-family
    /// selection counter advances (the RAW/RAWVAL split generalized to
    /// one counter per claimed family — pick pinned: four per-family
    /// counters, not one combined, so the bench can attribute wins per
    /// shape and a refusal in one family can't mask another's traffic).
    SmiList(i64),
    /// gh #268 wall 4: the claimed SharedTuple shape (TUPLE counter).
    SmiTuple(i64),
    /// gh #268 wall 4: the claimed IterState::Range shape (RANGE counter).
    SmiRange(i64),
    /// gh #268 wall 4: the claimed SetCursor shape (SET counter; the
    /// snapshot is taken at first pull exactly like the boxed arm).
    SmiSet(i64),
    /// Exhausted (the loop's exit edge; st==True semantics).
    Exhausted,
    /// A real exception, already flattened "Class: msg" (parked by the
    /// consumer exactly like the boxed Err arm).
    Exc(String),
    /// NOT the raw-claimed shape — the consumer must fall back to the
    /// boxed stepper for this pull (which owns all bookkeeping).
    Boxed,
}

/// D7: the raw pull closure type (same handle borrow contract as
/// HostIterNext — `&Value` iterator handle, no clone).
type HostIterNextSmi = fn(&ap_obj::value::Value) -> RawSmiStep;

static ITER_NEXT_SMI_FN: std::sync::RwLock<Option<HostIterNextSmi>> = std::sync::RwLock::new(None);

/// D7: atomic CACHE of the installed raw-seam pointer (same discipline
/// as ITER_NEXT_FAST — one relaxed load per element, no RwLock guard).
static ITER_NEXT_SMI_FAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Install the raw iterator stepper (ap-run calls once at JIT init).
pub fn set_iter_next_smi_fn(f: Option<HostIterNextSmi>) {
    if let Ok(mut g) = ITER_NEXT_SMI_FN.write() {
        *g = f;
        let raw = f.map(|f| f as *const () as usize).unwrap_or(0);
        ITER_NEXT_SMI_FAST.store(raw, std::sync::atomic::Ordering::Release);
    }
}

/// D7: the cached raw-seam pointer (None when unwired).
#[inline]
fn iter_next_smi_fast() -> Option<HostIterNextSmi> {
    let raw = ITER_NEXT_SMI_FAST.load(std::sync::atomic::Ordering::Acquire);
    if raw == 0 {
        None
    } else {
        // SAFETY: raw was written from a live `HostIterNextSmi` fn pointer
        // by set_iter_next_smi_fn; fn pointers are Copy, process-lifetime.
        Some(unsafe { std::mem::transmute::<usize, HostIterNextSmi>(raw) })
    }
}

/// D5: the cached seam pointer (None when unwired).
#[inline]
fn iter_next_fast() -> Option<HostIterNext> {
    let raw = ITER_NEXT_FAST.load(std::sync::atomic::Ordering::Acquire);
    if raw == 0 {
        None
    } else {
        // SAFETY: raw was written from a live `HostIterNext` fn pointer by
        // set_iter_next_fn; fn pointers are Copy and process-lifetime.
        Some(unsafe { std::mem::transmute::<usize, HostIterNext>(raw) })
    }
}

/// Split a flattened "Class: message" seam error into the boxed PyException
/// (the class-name leak-intern pattern — shared by the h_subscript family).
fn intern_class_exc(class_msg: &str, default_class: &'static str) -> PyException {
    fn intern_class(class: &str) -> &'static str {
        thread_local! {
            static INTERNED: std::cell::RefCell<
                std::collections::HashMap<String, &'static str>,
            > = std::cell::RefCell::new(std::collections::HashMap::new());
        }
        INTERNED.with(|m| {
            let mut m = m.borrow_mut();
            if let Some(s) = m.get(class) {
                return *s;
            }
            let leaked: &'static str = Box::leak(class.to_string().into_boxed_str());
            m.insert(class.to_string(), leaked);
            leaked
        })
    }
    let (class, message) = match class_msg.split_once(": ") {
        Some((c, m)) => (c, m.to_string()),
        None => (default_class, class_msg.to_string()),
    };
    PyException::new(intern_class(class), message)
}

/// `iter(obj)` — boxed protocol build (for-loop entry, S-02-17).
#[export_name = "apjit_h_iter_new"]
pub extern "C" fn h_iter_new(ctx: &mut ExecCtx, obj: u32, dst: u32) -> HelperStatus {
    let o = ctx.slots[obj as usize].clone();
    let f = ITER_NEW_FN.read().ok().and_then(|g| *g);
    match f {
        Some(f) => match f(&o) {
            Ok(v) => {
                ctx.slots[dst as usize] = v;
                0
            }
            Err(class_msg) => park_exc(ctx, intern_class_exc(&class_msg, "TypeError")),
        },
        None => park_exc(
            ctx,
            PyException::new("SystemError", "iter: host fn not installed"),
        ),
    }
}

// ---------------------------------------------------------------------------
// gh #579 — the AOT dict fast-path family (object-file lane only).
//
// The built binary's `d[k]` / `d.get(k)` / `for k in d` used to pay the
// BOXED seam chain per access: three slot Value clones, an RwLock'd host
// seam read, dispatch into the tree-walker's methods, then (on error) a
// String re-parse — measured 2.5x the tree interpreter on the p09 dict
// rows (aot_p09.json). These seams run the IDENTICAL boxed-twin ABI (the
// emit arms are pure face swaps — clif.rs, aot_object_emit) but answer
// the typed dict shape from the UNBOXED raw terminals first:
//
//   h_subscript_aot   : dict receiver + int key → hash_i64 +
//                       get_i64_raw (PERF-R2C: the D2 flat-array
//                       descriptor probe — no Mutex, no two-level walk,
//                       epoch-validated) + canonical boxed write-through;
//                       every other shape → the boxed body VERBATIM.
//   h_dict_get_aot    : the same read + the get semantics (miss → the
//                       default/None answer; the composed \0FALLBACK
//                       route preserved through the boxed body).
//   h_iter_next_aot   : the D7 raw pull first (RawSmiStep — zero boxed
//                       Value mints per element on the claimed smi
//                       cursor); RawSmiStep::Boxed → the boxed body
//                       VERBATIM.
//
// Byte-exactness rests on the fallback discipline, not on re-derived
// semantics: every non-claimed shape re-runs the exact boxed body the
// binary ran before this change (same clones, same seam read, same
// error rendering). The kill switch APX_NO_AOT_DICT_FAST=1 (read ONCE,
// OnceLock, the seamdbg precedent) disables the fast path entirely for
// the A/B — the seam then delegates every call to the boxed body, and
// the binary is byte-identical to the pre-#579 artifact's behavior.
// ---------------------------------------------------------------------------

/// gh #579: the kill switch, read ONCE (the seamdbg/APX-knob precedent —
/// no per-access env read). true = APX_NO_AOT_DICT_FAST=1 → every seam in
/// this family delegates to its boxed twin.
fn aot_dict_fast_disabled() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("APX_NO_AOT_DICT_FAST").as_deref() == Ok("1"))
}

/// gh #579: the AOT dict subscript fast path. ABI identical to h_subscript
/// (ctx, slot, obj, idx, dst → HelperStatus). Fast shape: a dict receiver
/// holding an i64-magnitude int key → the PERF-R2C descriptor probe
/// (get_i64_raw — the D2 lock-free face) + a canonical boxed write-through
/// (Int::from_i64 — value-identical to the stored handle by the
/// admission/normalization invariant). Everything else (non-dict receiver,
/// non-int key, miss, probe Unknown, kill switch, unwired) re-runs the
/// boxed body verbatim.
#[export_name = "apjit_h_subscript_aot"]
pub extern "C" fn h_subscript_aot(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    idx: u32,
    dst: u32,
) -> HelperStatus {
    if !aot_dict_fast_disabled() {
        let o = &ctx.slots[obj as usize];
        let k = &ctx.slots[idx as usize];
        // Receiver + key shape gate (structural — no user code can run in
        // either test, so no recursion/hotness accounting drift vs the
        // boxed body is observable on the fast path).
        if let (Value::Dict(d), key) = (o, k) {
            if let Value::Int(i) = key {
                if let Some(key) = i.to_i64() {
                    let h = ap_obj::hash::hash_i64(key) as u64;
                    // PERF-R2C: route the probe through the D2 flat-array
                    // descriptor (`get_i64_raw`) — NO Mutex try_lock, NO
                    // two-level `Vec<Option<Entry>>` walk, NO boxed
                    // intermediate. Epoch-validated lock-free read:
                    // `Hit(raw)` carries the raw i64 payload straight from
                    // the published mirror; the boxed handle is re-pinned
                    // canonically (`Int::from_i64`) — canonical because
                    // every admission is an i64-magnitude Int and
                    // int.rs normalization IS `from_i64` — so the
                    // write-through box is value-identical to the stored
                    // handle it replaces (same constructor, same variant;
                    // a Big handle re-clones its ORIGINAL Gc payload, so
                    // even identity-carrying faces keep the stored
                    // object). `Miss`/`Unknown` (unpopulated mirror,
                    // epoch race, undecidable content, kill switch) fall
                    // back to the general path verbatim — fail-closed.
                    match d.get_i64_raw(key, h) {
                        ap_obj::smi_desc::SmiProbe::Hit(raw) => {
                            ctx.slots[dst as usize] = Value::Int(ap_obj::Int::from_i64(raw));
                            return 0;
                        }
                        // Definitive miss → the exact KeyError rendering
                        // from the boxed body. Unknown (#172/#175
                        // undecidable entry class / epoch race /
                        // kill-switch / mirror refused) → the boxed
                        // ladder verdict.
                        _ => {}
                    }
                }
            }
        }
    }
    h_subscript(ctx, slot, obj, idx, dst)
}

/// gh #579: the AOT d.get fast path. ABI identical to h_dict_get
/// (ctx, slot, obj, k, dv, has_dv, dst → HelperStatus). Fast shape: a
/// dict receiver + int key whose i64-magnitude hit value is an
/// i64-magnitude int → the raw terminal + write-through. Misses and
/// abstains are get-LEGAL answers (the default/None value class the
/// register conventions cannot carry) → the boxed body verbatim (it owns
/// the exact default flow + the composed \0FALLBACK route).
#[export_name = "apjit_h_dict_get_aot"]
pub extern "C" fn h_dict_get_aot(
    ctx: &mut ExecCtx,
    slot: u32,
    obj: u32,
    k: u32,
    dv: u32,
    has_dv: i64,
    dst: u32,
) -> HelperStatus {
    if !aot_dict_fast_disabled() {
        let o = &ctx.slots[obj as usize];
        let key = &ctx.slots[k as usize];
        if let (Value::Dict(d), Value::Int(i)) = (o, key) {
            if let Some(key) = i.to_i64() {
                let h = ap_obj::hash::hash_i64(key) as u64;
                // PERF-R2C: the same D2 descriptor probe as the subscript
                // seam (lock-free, epoch-validated — see h_subscript_aot).
                // The get seam's write-through convention is identical;
                // Miss/Unknown (incl. get-legal abstain classes) ride the
                // boxed body's default/None flow verbatim.
                if let ap_obj::smi_desc::SmiProbe::Hit(raw) = d.get_i64_raw(key, h) {
                    ctx.slots[dst as usize] = Value::Int(ap_obj::Int::from_i64(raw));
                    return 0;
                }
            }
        }
    }
    h_dict_get(ctx, slot, obj, k, dv, has_dv, dst)
}

/// gh #579: the AOT dict iter fast path. ABI identical to h_iter_next
/// (ctx, slot, it, dst, st → HelperStatus). Fast shape: the D7 raw pull
/// claims the iterator (a live dict/list/tuple/range/set cursor over a
/// smi run) → the element rides the RawSmiStep answer with ZERO boxed
/// Value mints; produced/exhausted/exc write exactly what the boxed body
/// writes (st=False+value / st=True / parked exception), minus the
/// ic_record_tag2 hotness record (a counters-only delta — the tier-0
/// feedback cell is a JIT-lane instrument; an AOT binary never tiers up).
/// RawSmiStep::Boxed → the boxed body verbatim.
#[export_name = "apjit_h_iter_next_aot"]
pub extern "C" fn h_iter_next_aot(
    ctx: &mut ExecCtx,
    slot: u32,
    it: u32,
    dst: u32,
    st: u32,
) -> HelperStatus {
    if !aot_dict_fast_disabled() {
        if let Some(raw_f) = iter_next_smi_fast() {
            match raw_f(&ctx.slots[it as usize]) {
                // EVERY non-Boxed variant is a CONSUMED pull (the raw seam
                // advanced the shared cursor and owns this element): write
                // the value exactly like the boxed produced arm and return.
                // Falling through to the boxed body on the family variants
                // would RE-PULL and skip elements (the build row exposed it:
                // the dictcomp's list iteration double-advanced). Only
                // RawSmiStep::Boxed means "not consumed — the boxed stepper
                // takes this pull" (the fall-back contract).
                RawSmiStep::Smi(k)
                | RawSmiStep::SmiVal(k)
                | RawSmiStep::SmiList(k)
                | RawSmiStep::SmiTuple(k)
                | RawSmiStep::SmiRange(k)
                | RawSmiStep::SmiSet(k) => {
                    ctx.slots[dst as usize] = Value::Int(ap_obj::Int::from_i64(k));
                    ctx.slots[st as usize] = Value::Bool(false);
                    return 0;
                }
                RawSmiStep::Exhausted => {
                    ctx.slots[st as usize] = Value::Bool(true);
                    return 0;
                }
                RawSmiStep::Exc(class_msg) => {
                    ctx.slots[st as usize] = Value::Bool(false);
                    return park_exc(ctx, intern_class_exc(&class_msg, "StopIteration"));
                }
                RawSmiStep::Boxed => {
                    // Not a raw-claimed shape (or the cache refused
                    // WITHOUT advancing): the boxed body owns the
                    // iterator (fall-back contract — the safe re-pull).
                }
            }
        }
    }
    h_iter_next(ctx, slot, it, dst, st)
}

/// `next(it)` — one protocol step. Writes the VALUE into `dst` and the
/// exhausted flag into `st` (boxed bool: True = StopIteration, False =
/// value produced). The st convention makes the loop's exit edge an
/// ordinary Branch — StopIteration never enters the exception machinery
/// here (CPython bytecode: FOR_ITER jumps on the stack-empty condition).
/// Returns 0 on both produced and exhausted; 1 = real exception parked.
#[export_name = "apjit_h_iter_next"]
pub extern "C" fn h_iter_next(
    ctx: &mut ExecCtx,
    slot: u32,
    it: u32,
    dst: u32,
    st: u32,
) -> HelperStatus {
    let h = ctx.slots[it as usize].clone();
    let f = ITER_NEXT_FN.read().ok().and_then(|g| *g);
    match f {
        Some(f) => match f(&h) {
            Ok(Some(v)) => {
                // D5: the loop-step hotness record (val_tag, IterVal) —
                // the ONLY writer of the IterVal marker tag, so the
                // (IntI64, IterVal) Mono pair unambiguously means "a
                // loop yielding smi values ran here" (see
                // has_int_hotness). Recording only on PRODUCED steps
                // (not exhaustion) keeps the Mono state value-shape.
                ic_record_tag2(ctx, slot, &v, TypeTag::IterVal);
                ctx.slots[dst as usize] = v;
                ctx.slots[st as usize] = Value::Bool(false);
                0
            }
            Ok(None) => {
                ctx.slots[st as usize] = Value::Bool(true);
                0
            }
            Err(class_msg) => {
                ctx.slots[st as usize] = Value::Bool(false);
                park_exc(ctx, intern_class_exc(&class_msg, "StopIteration"))
            }
        },
        None => park_exc(
            ctx,
            PyException::new("SystemError", "iter-next: host fn not installed"),
        ),
    }
}

// --- Boxed-prefix lever: the TYPED IterNext seam ---------------------------
//
// One protocol step for a region's For-head. The helper runs the SAME host
// stepper body h_iter_next runs (byte-exact protocol behavior) and ALWAYS
// writes the boxed value into `dst` and the boxed exhausted bool into `st`
// (write-through — the twin continuation and the GC floor see the same
// slot state). The RETURN VALUE classifies the step for the typed emitter:
//
//   bits 61/62/63 all clear  -> a RAW smi was produced (value in bits 0..60;
//                               smis live in [-2^59, 2^59) so bits 61+ are
//                               structurally free)
//   bit 62 (ITER_EXH)        -> exhausted (no value; st == True written)
//   bit 63 (the i64::MIN
//   GUARD_FAIL_SENTINEL)     -> a NON-smi value was produced (str-key
//                               loops etc. — slots written; the emitter
//                               branches boxed on truthy(st) and hands the
//                               BODY to the twin at the next block, never
//                               re-iterating)
//   bit 61 (ITER_EXC)        -> a REAL exception is parked in
//                               ctx.pending_exc (the emitter returns
//                               status 1 — exact propagation, no twin
//                               re-run: the iterator is already advanced)
//
pub const ITER_EXC_BIT: i64 = 1 << 61;
pub const ITER_EXH_BIT: i64 = 1 << 62;

/// D5 (unboxed-slot region body): the PER-ELEMENT execution counter.
/// TIER1_FAST_EXECS counts fast-path INVOCATIONS (a single dict-loop call
/// is one exec covering 32k elements — useless for a per-element proof);
/// this counter advances once per IterNext step that returned a raw smi
/// (i.e. per loop element actually executed on the typed fast path).
/// The D5 pin: ELEM_STEPS advances by exactly nkeys while the
/// helper-call count drops (see the D5 report).
pub static TIER1_ELEM_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// D7: the RAW-path selection counter — advances once per element the
/// raw seam CLAIMED (RawSmiStep::Smi returned to h_iter_next_t). The
/// A/B proof pin: with the raw seam wired, TIER1_RAW_STEPS advances
/// by exactly nkeys per dict.iter loop (the elements went through
/// next_key_raw, zero boxed Values); with APX_NO_RAW_ITER=1 it stays
/// flat while TIER1_ELEM_STEPS still advances (the boxed fast path
/// served them). Read by the [TIER1-RAW-STEPS] stats line.
pub static TIER1_RAW_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// gh #196: the RAW VALUES-path selection counter — advances once per
/// element the raw seam claimed on the DictValuesCursor shape
/// (`for v in d.values()`). The A/B proof pin pairs with
/// TIER1_ELEM_STEPS exactly like TIER1_RAW_STEPS does for keys
/// ([TIER1-RAWVAL-STEPS] stats line; APX_NO_RAW_ITER=1 keeps it flat
/// while ELEM-STEPS advances — pure path-selection delta).
pub static TIER1_RAW_VAL_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// D7: `(raw_steps,)` — read by the stats line + the bench pins.
pub fn tier1_raw_steps() -> u64 {
    TIER1_RAW_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// gh #196: `(raw_val_steps,)` — the [TIER1-RAWVAL-STEPS] stats line.
pub fn tier1_raw_val_steps() -> u64 {
    TIER1_RAW_VAL_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

// --- gh #268 wall 4: per-family raw-pull selection counters ---------------
// The RAW vs RAWVAL split convention generalized: ONE counter per claimed
// non-dict family (list / tuple / range / set). Same A/B contract as
// TIER1_RAW_STEPS: advances once per element the raw seam CLAIMED on that
// family's shape; flat under APX_NO_RAW_ITER=1 while TIER1_ELEM_STEPS
// still advances (pure path-selection delta). Stats lines are nonzero-only
// ([TIER1-RAWLIST-STEPS] etc.) so the line set stays stable for existing
// parsers. PICK PINNED: four per-family counters (not one combined
// NONDICT counter) — per-shape bench attribution + refusal isolation.

/// The claimed SharedList shape (`for x in some_list`).
pub static TIER1_RAW_LIST_STEPS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
/// The claimed SharedTuple shape (`for x in some_tuple`).
pub static TIER1_RAW_TUPLE_STEPS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
/// The claimed IterState::Range shape (`for i in range(...)`).
pub static TIER1_RAW_RANGE_STEPS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
/// The claimed SetCursor shape (`for x in some_set`; snapshot-at-first-pull).
pub static TIER1_RAW_SET_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// gh #268 wall 4: `(list_steps,)` — the [TIER1-RAWLIST-STEPS] stats line.
pub fn tier1_raw_list_steps() -> u64 {
    TIER1_RAW_LIST_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// gh #268 wall 4: `(tuple_steps,)` — the [TIER1-RAWTUPLE-STEPS] stats line.
pub fn tier1_raw_tuple_steps() -> u64 {
    TIER1_RAW_TUPLE_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// gh #268 wall 4: `(range_steps,)` — the [TIER1-RAWRANGE-STEPS] stats line.
pub fn tier1_raw_range_steps() -> u64 {
    TIER1_RAW_RANGE_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// gh #268 wall 4: `(set_steps,)` — the [TIER1-RAWSET-STEPS] stats line.
pub fn tier1_raw_set_steps() -> u64 {
    TIER1_RAW_SET_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Stage B' (gh #196): the RAW GETITEM path-selection counter — advances
/// once per subscript the typed dict seam CLAIMED (h_subscript_dict_t's
/// fast-path return: an i64-domain hit with an i64-magnitude value). The
/// A/B proof pairs with TIER1_ELEM_STEPS exactly like TIER1_RAW_STEPS:
/// with the i64 seam wired, SUBSCRIPT-STEPS advances by exactly nkeys per
/// getitem loop (the accesses went through the widened seam, zero deopts);
/// with APX_NO_RAW_GETITEM=1 it stays flat while the boxed twin serves the
/// elements ([TIER1-SUBSCRIPT-STEPS] stats line, nonzero-only).
pub static TIER1_SUBSCRIPT_STEPS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Stage B': `(subscript_steps,)` — the [TIER1-SUBSCRIPT-STEPS] stats line.
pub fn tier1_subscript_steps() -> u64 {
    TIER1_SUBSCRIPT_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// gh #268 wall 1: the WIDENED guarded dict STORE seam selection counter —
/// advances once per store `h_set_subscript_dict_t` CLAIMED (full i64 key
/// domain after the smi range gate came off). The A/B contract is
/// TIER1_SUBSCRIPT_STEPS' exact shape: nkeys per build loop under adaptive
/// (the stores went through the widened seam, zero deopts), flat under
/// APX_NO_RAW_SETITEM=1 while the boxed twin serves
/// ([TIER1-SET-SUBSCRIPT-STEPS] stats line, nonzero-only).
pub static TIER1_SET_SUBSCRIPT_STEPS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// gh #268 wall 1: `(set_subscript_steps,)` — the
/// [TIER1-SET-SUBSCRIPT-STEPS] stats line.
pub fn tier1_set_subscript_steps() -> u64 {
    TIER1_SET_SUBSCRIPT_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// gh #196 Stage B-prime sibling: the fused d.get TYPED-seam selection
/// counter — advances once per get the raw-key seam (`h_dict_get_bit_t`)
/// served. The A/B contract is the RAWVAL pair's: nkeys per loop under
/// adaptive; flat under APX_NO_RAW_GET=1 while the boxed twin keeps
/// serving ([TIER1-STATS] / [SUBSCRIPT-DISPATCH] prove the routing).
pub static TIER1_GET_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// gh #196 Stage B-prime sibling: `(get_steps,)` — the
/// [TIER1-GET-STEPS] stats line + the bench pins.
pub fn tier1_get_steps() -> u64 {
    TIER1_GET_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

#[export_name = "apjit_h_iter_next_t"]
pub extern "C" fn h_iter_next_t(ctx: &mut ExecCtx, it: u32, dst: u32, st: u32) -> i64 {
    // D5: the cached pointer read (one atomic load) — no RwLock guard
    // per element.
    // D7: the RAW first-try. When the raw seam is wired AND claims this
    // pull (a live dict-cursor iterator over a smi run of keys), the
    // answer comes back as a classification with NO boxed Value mint —
    // the boxed pull below (whose Gc allocation per element is the cost
    // this lever kills) never runs on the claimed shape. The exhausted
    // arm here writes st and returns ITER_EXH_BIT exactly like the boxed
    // Ok(None) arm below (st semantics byte-identical); the Exc arm
    // parks the identical interned-class exception and returns
    // ITER_EXC_BIT exactly like the boxed Err arm; the Boxed answer
    // falls through to the unchanged boxed body (fall-back contract).
    if let Some(raw_f) = iter_next_smi_fast() {
        match raw_f(&ctx.slots[it as usize]) {
            RawSmiStep::Smi(k) => {
                // One step = one element on the raw path. No boxed Value
                // is minted at all: the raw smi goes straight to the SSA
                // home (bits 0..60, the emitter's fast-edge contract) and
                // the st slot write stays dropped on the produced path
                // (the same D5 contract the boxed fast arm keeps).
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                TIER1_RAW_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return k;
            }
            RawSmiStep::SmiVal(k) => {
                // gh #196: the claimed VALUES shape — identical encoding,
                // the values-path counter advances (keys counter stays).
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                TIER1_RAW_VAL_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return k;
            }
            // gh #268 wall 4: the non-dict family claims — encoding
            // identical to Smi (the value rides bits 0..60; the claim
            // gates guarantee the value is a positive smi, so it can
            // never collide with the status bits / the sign-bit
            // sentinel classification), but the FAMILY counter advances.
            // The four raw semantics (advance+ELEM_STEPS / Exhausted /
            // Exc / Boxed) are byte-identical to the dict arms.
            RawSmiStep::SmiList(k) => {
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                TIER1_RAW_LIST_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return k;
            }
            RawSmiStep::SmiTuple(k) => {
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                TIER1_RAW_TUPLE_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return k;
            }
            RawSmiStep::SmiRange(k) => {
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                TIER1_RAW_RANGE_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return k;
            }
            RawSmiStep::SmiSet(k) => {
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                TIER1_RAW_SET_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return k;
            }
            RawSmiStep::Exhausted => {
                ctx.slots[st as usize] = Value::Bool(true);
                return ITER_EXH_BIT;
            }
            RawSmiStep::Exc(class_msg) => {
                ctx.slots[st as usize] = Value::Bool(false);
                park_exc(ctx, intern_class_exc(&class_msg, "StopIteration"));
                return ITER_EXC_BIT;
            }
            RawSmiStep::Boxed => {
                // Not the raw-claimed shape: fall through to the boxed
                // stepper (which owns every protocol behavior and all
                // bookkeeping — the fall-back contract).
            }
        }
    }
    let Some(f) = iter_next_fast() else {
        // Unwired seam (unit tests): behave exactly like the boxed helper's
        // failure — park and signal the exception bit.
        park_exc(
            ctx,
            PyException::new("SystemError", "iter-next: host fn not installed"),
        );
        return ITER_EXC_BIT;
    };
    // D5 hot-path form: BORROW the iterator handle (no Rc clone) and pull
    // through it; the borrow ends before the slot writes (the pulled value
    // is owned by the match arms below, so the aliasing is gone).
    let step = f(&ctx.slots[it as usize]);
    match step {
        Ok(Some(v)) => {
            // D5: MOVE the pulled value into the slot (the old `v.clone()`
            // double-counted an Rc bump per element); classify on the
            // borrowed tag first.
            // gh #268 wall 2: the classification widening TO THE I64 DOMAIN
            // was spec'd here (C3: `Value::Int(Big(b)) to_i64()=Some(v)` →
            // raw v, the Stage B' get-seam precedent). IMPLEMENTATION
            // FALSIFIED THE PREMISE — the widening is UNSOUND against the
            // current emitter and stays sentinel-gated until the finder/
            // emitter gain i64-band residency support. The two live
            // failures (both reproduced differentially vs BASE @ b04bce0c,
            // deterministic from the first tier1 execution):
            //
            // 1. ENCODING COLLISION: the typed emitter's return channel has
            //    ONLY bits 61/62 free ("raw smi in bits 0..60" — the block
            //    comment above). A Big yield >= 2^60 returned raw collides
            //    with ITER_EXC_BIT/ITER_EXH_BIT: a 1<<62 key returned raw
            //    was read by the emitter as ITER_EXH_BIT → phantom
            //    exhaustion → the twin re-materialized the loop var →
            //    KeyError with a stringified key. (master.md Open Question
            //    1's i64::MIN == GUARD_FAIL_SENTINEL collision is the same
            //    wall-4 encoding fork.)
            //
            // 2. SMI-RESIDENCY CONTRACT: even INSIDE the encodable band
            //    (2^59 <= |v| < 2^60), a Big yield returned raw makes the
            //    region hold an out-of-smi i64 in a resident register —
            //    violating "every flushable register value is in the smi
            //    domain by construction" (guard_or_cont's flush comment,
            //    clif.rs) and h_slot_smi_v's smi entry guards. Repro: a
            //    function with TWO typed loops over 2^59-band keys (build
            //    `d[k] = k-1` then read `v = d[k]`) corrupts from the first
            //    tier1 execution — work() returns None from the 3rd call,
            //    deterministic, byte-different vs CPython (iter_i64
            //    differential's compose shapes). Single-region shapes stay
            //    byte-exact, but the composed proof shape the wall exists
            //    for is exactly the multi-region one.
            //
            // The sound widening therefore lands as THIS sentinel arm plus
            // the pins/differential documenting both contracts (tier1_iter_
            // i64.rs): Big yields — i64-domain, gate-band, beyond-i64, and
            // i64::MIN alike — keep the exact existing sentinel continuation
            // (twin serves the element boxed; the slot write-through below
            // already delivered the value). The IsNone-fold's soundness
            // carries unchanged (Stage B' §2.2 precedent note). When wall 4
            // lands the out-of-band return register (master.md OQ-1) and
            // the finder widens residency admission to i64-band registers,
            // this arm's match is the exact place the raw return goes.
            let raw_iv = match &v {
                Value::Int(ap_obj::Int::Smi(s)) => Some(*s),
                // gh #268 wall 2 (blocked): the i64-domain Big arm per C3 —
                // see the soundness analysis above. `Int::to_i64` remains
                // the classification primitive for when the emitter
                // contracts are widened (the same call h_subscript_dict_t's
                // widened arm makes at runtime.rs:1602-1617).
                Value::Int(i @ ap_obj::Int::Big(_)) => {
                    let _ = i.to_i64();
                    None
                }
                _ => None,
            };
            ctx.slots[dst as usize] = v;
            // The st slot write on the PRODUCED path is dropped (D5 hot
            // path): every st reader either (a) runs after a LATER helper
            // call that writes st itself (the slow-class truthy(st) read
            // follows the sentinel/exhaustion write in the SAME call), or
            // (b) is the fast-path emitter's register store (no slot
            // read), or (c) is the twin — whose temps are block-local
            // and recompute st at its own head. The exhaustion and
            // exception paths below still write st (their contract).
            if let Some(iv) = raw_iv {
                // D5: one step = one element proven on the typed path
                // (advances for BOTH classification arms — smi and the
                // widened i64 domain; the counter contract is unchanged).
                TIER1_ELEM_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                iv
            } else {
                GUARD_FAIL_SENTINEL // boxed value; branch on truthy(st)
            }
        }
        Ok(None) => {
            ctx.slots[st as usize] = Value::Bool(true);
            ITER_EXH_BIT
        }
        Err(class_msg) => {
            ctx.slots[st as usize] = Value::Bool(false);
            park_exc(ctx, intern_class_exc(&class_msg, "StopIteration"));
            ITER_EXC_BIT
        }
    }
}

/// Fast-path EXEC counter (the boxed-prefix lever's attribution pin): one
/// increment per fast-path function invocation that EXECUTED at least the
/// prefix/guard chain (the emitter's entry calls it; the host's stats line
/// prints it under APX_TIER_STATS). execs == 0 on a bench row means the
/// row measured noise, not a fast-path win.
pub static TIER1_FAST_EXECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[export_name = "apjit_h_fastpath_exec_note"]
pub extern "C" fn h_fastpath_exec_note(_ctx: &mut ExecCtx) -> HelperStatus {
    TIER1_FAST_EXECS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    0
}

/// `(installs, regions, side_exits, fast_execs)` snapshot for tests and
/// the bench attribution pins.
pub fn tier1_stats_with_execs() -> (u64, u64, u64, u64) {
    let (i, r, s) = tier1_stats();
    (
        i,
        r,
        s,
        TIER1_FAST_EXECS.load(std::sync::atomic::Ordering::Relaxed),
    )
}

/// D5: `(elem_steps,)` — the per-element typed-loop execution counter
/// (see [`TIER1_ELEM_STEPS`]). Read directly by the D5 pin.
pub fn tier1_elem_steps() -> u64 {
    TIER1_ELEM_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Stage one call argument into ctx.args[k] (clif.rs Call lowering).
#[export_name = "apjit_h_stage_arg"]
pub extern "C" fn h_stage_arg(ctx: &mut ExecCtx, k: u32, src: u32) -> HelperStatus {
    let k = k as usize;
    if ctx.args.len() <= k {
        ctx.args.resize(k + 1, Value::None);
    }
    ctx.args[k] = ctx.slots[src as usize].clone();
    0
}

/// Branch-side truthiness: unboxed 0/1 for CLIF brif (no allocation).
#[export_name = "apjit_h_truthy_bit"]
pub extern "C" fn h_truthy_bit(ctx: &mut ExecCtx, a: u32) -> i32 {
    ctx.slots[a as usize].is_truthy() as i32
}

/// gh #250 part A: per-block source-line note. The baseline / twin /
/// prefix emitters bake one call at each block start carrying the block's
/// `Block::line` (the ap-ir `Stmt::Line` marker's line); the host boundary
/// syncs `ctx.jit_line` into `frame.last_line` after the call so tracebacks
/// of raises leaving the compiled body carry the raise line (tree-tier /
/// CPython-exact). Infallible, no side effects beyond the field write.
#[export_name = "apjit_h_line_note"]
pub extern "C" fn h_line_note(ctx: &mut ExecCtx, line: i64) -> HelperStatus {
    ctx.jit_line = line.max(0) as u32;
    0
}

/// Return terminator: park the value and complete.
#[export_name = "apjit_h_return"]
pub extern "C" fn h_return(ctx: &mut ExecCtx, v: u32) -> HelperStatus {
    ctx.ret = ctx.slots[v as usize].clone();
    0
}

/// Raise terminator: park the exception object and take the raise edge.
/// The boxed exception value converts to the payload layer here; the host
/// re-materializes the traceback-wrapped exception at the boundary.
#[export_name = "apjit_h_raise"]
pub extern "C" fn h_raise(ctx: &mut ExecCtx, v: u32) -> HelperStatus {
    // 0206-embed en-route fix: the raised value is the exception INSTANCE
    // the body constructed via a Call inst (ValueError("kaboom") lowers to
    // LoadGlobal + Call + Terminator::Raise(call_t)) — the call SUCCEEDS,
    // so h_call never parks pending_exc, and this terminator used to drop
    // the value entirely (call_body then failed with the generic
    // "AOT body failed without parking an exception" SystemError). Park
    // the instance in ret (a free temp-shaped slot the raise edge never
    // reads as a return value) for the host boundary to convert.
    ctx.ret = ctx.slots[v as usize].clone();
    1
}

/// gh #428: the tier-1/adaptive boundary for explicit user raises. The
/// baseline's h_raise parks the INSTANCE; jit_call_body converts through
/// `exception_value_of_instance` (which reads the RAISED instance's OWN
/// attrs, never the interpreter's in-flight latch), so the implicit
/// `__context__` chain the tree Raise arm wires at raise time was lost on
/// every JIT-routed raise — a finally-raise printed `__context__ = None`
/// where CPython 3.14 chains the unwound exception. The host installs this
/// converter (jit_hook::install_inflight_chain); codegen cannot reach the
/// latch itself (cross-crate rule: Interpreter lives in ap-run).
#[export_name = "apjit_raise_with_context"]
pub extern "C" fn raise_with_context(ctx: &mut ExecCtx, v: u32) -> HelperStatus {
    let raw = ctx.slots[v as usize].clone();
    // gh #428: the in-flight candidate — the exception instance a region
    // dispatch staged (the handler body / finally is running "while
    // handling" it). Read BEFORE the converter (the slot read needs the
    // ctx borrow; the converter gets an owned clone).
    // gh #432: a HELPER failure (IndexError from h_subscript, a dict.get
    // KeyError, an attr protocol error, ...) parks a PyException on
    // ctx.pending_exc and stages NO instance slot, so the staged-slot
    // candidate is None exactly when the finally-raise needs the chain
    // most. CPython's finally-raise REPLACES the in-flight exception and
    // chains it as __context__; a stale pending record must not win the
    // boundary rebuild (call_status prefers pending_exc on a status-1
    // exit). So: take the pending record, convert it through the host
    // seam, chain it, and CLEAR it — the explicit raise is the exception
    // that leaves this body. Fallback chain: staged slot > pending record
    // > the interpreter latch (an OUTER tree handler's in-flight exception
    // stays current across a JIT'd callee, gh #99).
    let staged = ctx
        .staged_exc_slot
        .and_then(|s| ctx.slots.get(s as usize))
        .filter(|c| !matches!(c, Value::None))
        .cloned();
    let pending = ctx.pending_exc.take();
    let pending_v = pending.as_ref().and_then(|py| {
        PENDING_VALUE_FN
            .read()
            .ok()
            .and_then(|g| (*g).and_then(|f| f(py)))
    });
    let in_flight = staged.or(pending_v).or_else(|| {
        IN_FLIGHT_FN
            .read()
            .ok()
            .and_then(|g| (*g).and_then(|f| f()))
    });
    // gh #432 (the UNWOUND-FINALLY residual): `raw` can be None on a
    // legitimate edge — a try/finally whose finally body does NOT raise
    // ends in `raise_to_enclosing(exc_slot)`, and the dispatch's StageExc
    // staged None for a HELPER-parked record (a PyException has no Value
    // form in this crate). That terminator is CPython's implicit
    // `RERAISE`: the in-flight exception continues outward. With the
    // pending record already taken above, a None raw must NOT fall
    // through as the raised value (ret=None + empty pending = the
    // boundary's fail-closed Malformed SystemError — the exact
    // uncaught-SystemError this issue names). The converted in-flight
    // instance IS the exception that leaves the body; chaining None
    // context onto itself is meaningless, so hand the converted record
    // straight through. No pending + no staged + raw None = a cfg bug
    // (Raise with an unset slot): keep the old behavior (the boundary
    // reports Malformed) — fail-closed, never a silent continue.
    let chained = if matches!(raw, Value::None) {
        match in_flight {
            Some(v) => v,
            None => RAISE_CTX_FN
                .read()
                .unwrap()
                .map(|f| f(&raw, in_flight.clone()))
                .unwrap_or_else(|| {
                    // Unwired host (unit tests): restore the pending record
                    // so the baseline boundary contract is unchanged.
                    ctx.pending_exc = pending;
                    raw.clone()
                }),
        }
    } else {
        RAISE_CTX_FN
            .read()
            .unwrap()
            .map(|f| f(&raw, in_flight))
            .unwrap_or_else(|| {
                // Unwired host (unit tests): restore the pending record so
                // the baseline boundary contract is unchanged.
                ctx.pending_exc = pending;
                raw.clone()
            })
    };
    // gh #432: with the converter wired the explicit raise replaced the
    // pending record (taken above); the staged-slot trace clears with the
    // raise too (nothing is in flight after the raise leaves the body).
    ctx.staged_exc_slot = None;
    ctx.ret = chained;
    1
}

/// Generator suspend: record state, park the yielded value.
#[export_name = "apjit_h_suspend"]
pub extern "C" fn h_suspend(ctx: &mut ExecCtx, state: u32, v: u32) -> HelperStatus {
    ctx.ret = ctx.slots[v as usize].clone();
    let _ = state; // consumed by the generator state machine (phase 5)
    1
}
