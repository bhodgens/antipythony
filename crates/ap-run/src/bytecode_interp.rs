//! BytecodeInterp — the flat-bytecode dispatch loop (fast-path leaf
//! 00-infra/02, plans/fast-path/00-infra/02-frame-and-entry.md).
//!
//! LOCATION NOTE (documented deviation): the leaf spec allows "ap-bytecode
//! or ap-run — your call, document it". This lives in AP-RUN because every
//! opcode's semantics route through the tree-walker's shared helper
//! surfaces (eval_binop / eval_compare / eval_unary / lookup_name /
//! call_value / methods::subscript_get) — all ap-run items, and ap-bytecode
//! is a PURE TRANSLATION layer (no ap-run dep, by design). Moving the loop
//! into ap-bytecode would either invert that dependency or fork the
//! semantics, both forbidden by master.md ("semantics live in shared
//! helpers; no semantic duplication").
//!
//! SHAPE:
//! - One explicit `pc` over `Vec<Instr>`; locals in a fixed slot-indexed
//!   `Vec<Value>`; operand stack `Vec<Value>`. NO recursion for
//!   straight-line code — nested `CallFunction` opcodes recurse through
//!   `call_value` (which re-enters the dispatch arm for bytecode callees),
//!   exactly like the tree-walker. Jump targets are instruction indices
//!   (lowerer-resolved); `CodeObject::validate` bounds are trusted
//!   (buffer-bounds proven at lowering time), with a defensive
//!   pc>=len bail.
//! - LINE BOOKKEEPING (the perf point of the leaf): the CURRENT line is
//!   kept in a thread-local `Cell<u32>` written PER INSTRUCTION (one TLS
//!   store — no lock, no frame write). `frame.last_line` /
//!   `frame.line_track` are synced only at points where user code /
//!   warning machinery can OBSERVE the frame: the instrument ops (BinOp /
//!   UnaryOp / Compare / Subscript / LoadAttr / CallFunction — the ops
//!   whose helpers dispatch user dunders, i.e. where warning emission can
//!   walk py_frames and read the caller's line, s016/s016b/s016c
//!   contract) and on the error exit (exception construction: the frame
//!   exit traceback reads frame.last_line). Per-instruction line source
//!   is the sparse `LineTable` expanded ONCE per CodeObject into a dense
//!   `Vec<u32>` (cached with the compiled body).
//! - SEMANTICS: 100% shared helpers. BinOp -> interp::eval_binop (the
//!   same fn the walker calls). Compare -> interp::eval_compare. Unary ->
//!   interp::eval_unary_pub (extracted verbatim from the walker's arm so
//!   both walkers share one body). Name loads -> lookup_name_pub (the
//!   full locals -> free-cells -> parent-chain -> class-ns -> globals ->
//!   builtins chain — closure reads of enclosing locals resolve through
//!   the same free-cell wiring the walker uses). Calls -> call_value
//!   (correct-but-slow; call-path optimization is 01-core/02).
//! - ENTRY TOGGLE: TierMode::Bytecode (`--tier bytecode` /
//!   APX_TIER=bytecode), default OFF. Off = this module is never
//!   entered (bit-identical to main). On: a function whose body lowers
//!   executes here; lowerer-rejected shapes return Ok(None) and the
//!   dispatch arm falls back to the tree-walker.
//! - COVERAGE: constants, names/locals/globals, arithmetic, comparisons,
//!   attribute/subscript reads, positional calls, tuple/list/dict/set
//!   displays, If/While/For/BoolOp/Break/Continue jumps + loops + aug ops
//!   (leaf 01-core/01): ForNext peeks CPython-style (handle stays on the
//!   stack), AugOp routes the in-place protocol through the shared
//!   aug_binop_value helper, GetIter registers frame-iter ids pruned at
//!   frame exit (G1 discipline). Try/With/Match bodies still fall back
//!   wholesale (01-core/03 owns exceptions).
//!
//! GC SAFETY: the locals vec / operand stack hold `Value` clones on this
//! Rust stack for the frame's life. ap-gc's conservative floor
//! (ap-gc/src/rootscan.rs head note) makes ANY external strong holder a
//! root — same contract every tree-walker Rust local already relies on.
//! This module contains no unsafe Rust.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use ap_bytecode::caches::{AttrPlan, CallPlan, IC_MAGIC};
use ap_bytecode::code::CodeObject;
use ap_bytecode::instr::{BinKind, CompareOp, Instr, UnaryKind};
use ap_bytecode::pool::Const;
use ap_ir::expr::{BinOp, CmpOp, UnaryOp};

#[allow(unused_imports)]
use ap_ir;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

use crate::exc_hier::ExceptionValue;
use crate::frame::{FnEntry, Frame, Interpreter, Loc};
use crate::ic::IcTable;
use crate::interp::FnRegistry;
use crate::iter::IterState;
use crate::Flow;

// ===========================================================================
// Compile cache (per-thread, keyed by the def Arc pointer — same lifetime
// discipline as jit_hook::JIT_CACHE: the registry pins the def Arc for the
// process, so the key is stable and the compiled body never dangles).
// ===========================================================================

/// One lowered+prepared function body.
struct Compiled {
    code: Arc<CodeObject>,
    /// Sparse LineTable expanded to one line per instruction (built once at
    /// cache-insert; the dispatch loop indexes it directly — no per-step
    /// binary search).
    dense_lines: Arc<Vec<u32>>,
    /// gh #578 (module lane ONLY): the tree statement slice + the
    /// (instr_idx -> stmt idx) sites the ExecTree opcode dispatches through.
    /// None for function bodies (call_body_bytecode never emits ExecTree).
    module_tree: Option<Arc<ModuleTree>>,
}

/// gh #578: a module body's tree-walker escape hatches. The stmts Arc keeps
/// the module IR alive as long as the compiled body lives in BC_CACHE (the
/// cache key is the module frame pointer; the frame pins the run's IR for
/// the process, so the slice never dangles).
struct ModuleTree {
    stmts: Vec<ap_ir::Stmt>,
    /// instr_idx -> statement index (only ExecTree instructions appear).
    sites: Vec<(u32, usize)>,
    /// The registry the tree arms resolve through (exec_stmt's `reg`).
    reg: Arc<FnRegistry>,
}

impl ModuleTree {
    /// gh #658 it22 residual: the line marker governing tree statement
    /// `stmt_i` — the nearest preceding `Stmt::Line` marker, mirroring the
    /// tree tier's touch_line discipline (a marker precedes every lowered
    /// statement, so a scan back to the first marker terminates at the
    /// module head; missing marker -> None and the pre-existing cur_line
    /// sync stands). The lowerer's OWN `cur_line` already follows this
    /// exact marker (lower_module_body's Stmt::Line arm), so this is the
    /// dispatch loop's cheap re-derivation of the same line for the
    /// frame's line cells.
    fn prev_marker_line(&self, stmt_i: usize) -> Option<usize> {
        let mut i = stmt_i;
        while i > 0 {
            i -= 1;
            if let ap_ir::Stmt::Line(n) = &self.stmts[i] {
                return (*n >= 1).then_some(*n);
            }
        }
        None
    }
}

thread_local! {
    /// gh #366 (J3): const-str memo — compiled-body Arc ptr -> per-idx
    /// Option<Value> slots (Str consts only). Same key/lifetime discipline
    /// as BC_IC: the BC_CACHE pin keeps the pointer stable for the process;
    /// entries die with the thread.
    static CONST_STR_MEMO: RefCell<HashMap<usize, RefCell<Vec<Option<(String, Value)>>>>> =
        RefCell::new(HashMap::new());
    /// def-ptr -> compiled body (None = lowerer fallback — decided ONCE per
    /// function, never re-attempted per call).
    static BC_CACHE: RefCell<HashMap<usize, Option<Arc<Compiled>>>> =
        RefCell::new(HashMap::new());
    /// THE hot-path line cell (leaf spec: thread-local Cell<u32> written per
    /// instruction; frame atomics touched only at instrument/error points).
    static BC_LINE: Cell<u32> = const { Cell::new(0) };
    /// Leaf fp-inlinecache: per-(thread, code-ptr) inline-cache tables (see
    /// crate::ic header for the no-GIL shape). The compiled-body Arc pin
    /// guarantees the code-ptr key never aliases (the registry holds the
    /// def Arc for the process); tables die with the thread.
    static BC_IC: RefCell<HashMap<usize, std::rc::Rc<IcTable>>> = RefCell::new(HashMap::new());
    /// gh #441 (band, b4): the bytecode tier stamps the frame-exit tb entry
    /// INSIDE run_frame (before the shared call_function exit runs), so the
    /// exit's own insert would double-count this frame. Set after the in-loop
    /// insert; the call_function bc arm clears it unconditionally.
    static BC_EXIT_TB_STAMPED: Cell<bool> = const { Cell::new(false) };
}

/// IC hit/fill counters (APX_TIER_STATS=1 -> bc_stats_line). Relaxed.
static IC_GLOBAL_HITS: AtomicU64 = AtomicU64::new(0);
static IC_GLOBAL_FILL: AtomicU64 = AtomicU64::new(0);
static IC_ATTR_HITS: AtomicU64 = AtomicU64::new(0);
static IC_ATTR_FILL: AtomicU64 = AtomicU64::new(0);
static IC_CALL_HITS: AtomicU64 = AtomicU64::new(0);

/// This thread's cache table for one compiled body (sized once from the
/// code object's site census).
fn ic_table_for(code: &Arc<CodeObject>) -> std::rc::Rc<IcTable> {
    let key = Arc::as_ptr(code) as usize;
    BC_IC.with(|c| {
        let mut map = c.borrow_mut();
        map.entry(key)
            .or_insert_with(|| {
                let n = code.sites.len();
                std::rc::Rc::new(IcTable::sized(n))
            })
            .clone()
    })
}

/// The site id an instruction at `pc` carries (None = no site on that
/// instruction). Dense SiteTable::by_instr lookup — O(1).
#[inline]
fn ic_site_of(code: &CodeObject, pc: usize) -> Option<u32> {
    code.sites.site_at(pc as u32)
}

/// The receiver's class payload for cacheable attr sites: user instances
/// (their type payload) and user classes (themselves). Primitive receivers
/// (dict/list/str/..) have no class counter to stamp — None (their reads
/// ride the value-family fast arms; classes.rs's interned-Type payload
/// syntheses answer via full walks and stay uncached).
fn receiver_class_ref(obj: &Value) -> Option<Arc<ap_obj::classes::TypeRef>> {
    match obj {
        Value::Obj(o) => match o.kind {
            ap_obj::ObjKind::UserInstance => o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade()),
            ap_obj::ObjKind::UserClass => o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            _ => None,
        },
        _ => None,
    }
}

/// Fill an AttrLoad site from a slow-path answer. Mirrors instance_attr /
/// class_attr_get's resolution ORDER (classes.rs) to classify the plan;
/// anything the classifier can't pin to a stamp-guarded surface records
/// NOTHING (the site stays empty — every read re-walks, exact semantics).
///
/// Classification (must match classes.rs instance_attr order):
/// 1. data descriptor on the class -> NOT cacheable (_descr_get dispatch).
/// 2. instance dict hit + NOT a class member shadow -> InstDict.
/// 3. class member: plain Function + not a slot -> BindFunc (func + owner).
///    Plain non-function member (int/str/obj read off the class or via the
///    class receiver) -> ClassValue. Any descriptor kind -> NOT cacheable.
fn ic_attr_fill(ic: &IcTable, site: u32, obj: &Value, name: &str, v: &Value) {
    // try_borrow_mut fill (None = a nested frame of this same body is
    // mid-dispatch on this thread — skip; the site re-fills on a later
    // non-nested miss).
    let Some(t) = receiver_class_ref(obj) else {
        return;
    };
    let stamps = crate::ic::class_stamps(&t);
    // Descriptor check FIRST (data descriptor wins over the instance dict —
    // instance_attr step 1): a property/descriptor answer is dynamic.
    if let Some((entry, _)) = t.lookup_with_owner(name) {
        if crate::classes::is_data_descriptor_scratch(&entry) {
            return;
        }
    }
    let is_inst = matches!(obj, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance);
    let is_cls = matches!(obj, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass);
    // gh #319: the TYPE-SLOT names (`__name__`/`__qualname__`) are NOT
    // class-dict-member reads on a class receiver — class_attr_get's
    // special slot arms answer them (gh #486 dict-rename seam, then the
    // gh #526 live slot; classes.rs "__name__" => eff_name) and NEVER the
    // raw MRO row. Any interned type whose dict CARRIES a `__name__` row
    // (the s016 `function` Type seeds a BuiltinFn marker named
    // `__function_name__` there — builtins.rs's interned_type "function"
    // arm) exposes that marker through this fill: iteration 0 walks
    // (correct str), the ClassValue record caches the marker row, and every
    // warm hit serves it as the ANSWER (`type(f).__name__` flips to
    // <built-in function __function_name__> on loop iteration 2+ — the
    // linux facenames divergence face). CPython's own type slots are
    // getset descriptors anyway (never plain dict members), so a
    // record-nothing here is the conservative exact subset.
    if is_cls && matches!(name, "__name__" | "__qualname__") {
        return;
    }
    // gh #663 t26: `__module__` on a class receiver is answered by the
    // class_attr_get slot table (typing.TypeVar-like mints stamp the live
    // attrs AFTER a fill can record the pre-stamp dict row) — record
    // nothing, every read re-walks the live slot table.
    if is_cls && name == "__module__" {
        return;
    }
    // Instance dict probe ONCE (step 2 below + the shadow guard for the
    // class-member plans). A ClassValue/BindFunc plan asserts the class
    // supplies the name AND the instance dict does NOT shadow it: an
    // instance write adds no class stamp, so without this guard a later
    // `c.x = ..` / `c.m = ..` would hit the cached class answer (reproduced
    // at ahit>0: warm c.x==1, write c.x=42, read still 1). When shadowed,
    // record NOTHING and re-walk (same sound subset as the InstDict arm).
    let in_inst = instance_dict_has(obj, name);
    if is_inst {
        // Instance receiver: step 2 — instance dict supplies it?
        if in_inst && !t.is_slot(name) {
            // BUT only recordable when the class does NOT supply a member
            // of this name at all (a class member UNDER an instance-dict
            // name is shadowed today, but a later C.x = .. would need the
            // stamps to catch it — they do: names_epoch bumps; still, the
            // dunder/getattribute surfaces make the classification risky,
            // so require NO class member for the record — simplest sound
            // subset, covers the `self.x = ..; read x` loop shape).
            if t.lookup_with_owner(name).is_none() {
                let recorded = ic.with_attrs_mut(|attrs| {
                    let e = &mut attrs[site as usize];
                    e.magic = IC_MAGIC;
                    e.plan = AttrPlan::InstDict as u8;
                    e.type_ptr = stamps.0;
                    e.type_version = stamps.1;
                    e.chain_version = stamps.2;
                    e.names_epoch = stamps.3;
                    e.owner_ptr = 0;
                    // InstDict: the VALUE is never cached (the hit
                    // re-probes the live attrs dict) — leave v = None.
                    let _ = v;
                });
                if recorded.is_some() {
                    IC_ATTR_FILL.fetch_add(1, Ordering::Relaxed);
                }
            }
            return;
        }
    }
    // Class-member resolution (instance step 3 / class step 2). Only PLAIN
    // members record: functions (BindFunc for instances; the class
    // receiver reads the function itself — ClassValue) and non-descriptor
    // values (ClassValue).
    if is_inst && in_inst && !t.is_slot(name) {
        // The slow walk answered from a shadowed class member only because
        // this site still holds an entry from BEFORE the instance write (or
        // a __getattr__/slot race). Clear it so the site stays uncached
        // while the instance dict shadows the name; NEVER record the stale
        // class answer here.
        let _ = ic.with_attrs_mut(|attrs| {
            attrs[site as usize] = Default::default();
        });
        return;
    }
    if let Some((entry, owner)) = t.lookup_with_owner(name) {
        let descr = crate::classes::descriptor_kind_pub(&entry);
        if descr.is_some() {
            return; // dynamic surface
        }
        let is_plain_fn = matches!(&entry, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function);
        let plan = if is_inst && is_plain_fn && !t.is_slot(name) {
            AttrPlan::BindFunc
        } else if is_cls || is_inst {
            // Class receiver reading its member (the value IS the answer)
            // or an instance reading a non-function plain member.
            AttrPlan::ClassValue
        } else {
            return;
        };
        let recorded = ic.with_attrs_mut(|attrs| {
            let e = &mut attrs[site as usize];
            e.magic = IC_MAGIC;
            e.plan = plan as u8;
            e.type_ptr = stamps.0;
            e.type_version = stamps.1;
            e.chain_version = stamps.2;
            e.names_epoch = stamps.3;
            e.owner_ptr = Arc::as_ptr(&owner) as usize as u64;
            e.v = entry.clone();
        });
        if recorded.is_some() {
            IC_ATTR_FILL.fetch_add(1, Ordering::Relaxed);
        }
    }
    // No class member, no instance-dict hit: the answer came from a
    // dynamic surface (object virtuals, __getattr__, ...) — record nothing.
}

/// The value-family tag of a primitive receiver (the LoadAttrCall dispatch
/// key — same mapping as the arm's inline match; a fn so the fill helper
/// shares it).
fn tag_of(recv: &Value) -> Option<&'static str> {
    match recv {
        Value::Str(_) => Some("pystr"),
        Value::Dict(_) => Some("pydict"),
        Value::List(_) => Some("pylist"),
        Value::Bytes(_) => Some("pybytes"),
        Value::Int(_) | Value::Bool(_) => Some("pyint"),
        Value::Set(_) | Value::Frozen(_) => Some("pyset"),
        Value::Tuple(_) => Some("pytuple"),
        Value::Float(_) => Some("pyfloat"),
        _ => None,
    }
}

/// True when an instance receiver's live dict holds `name`. The class
/// stamps do NOT cover instance-dict writes, so every ClassValue/BindFunc
/// hit must re-probe this before serving the cached class answer.
#[inline]
fn instance_dict_has(obj: &Value, name: &str) -> bool {
    match obj {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_str(name),
        _ => false,
    }
}

/// A borrowed attr-entry view for the consult arms (the fields the plan
/// dispatch reads after the stamps validated).
struct AttrHitView {
    plan: u8,
    owner_ptr: u64,
    v: Value,
}

/// Record a fused-call dispatcher decision (leaf fp-inlinecache). Only the
/// routing memoizes — the decision is a pure function of (tag, name, argc),
/// all re-derived at each hit, so there is no invalidation surface.
fn ic_call_fill(ic: &IcTable, site: u32, argc: u16, plan: CallPlan) {
    // Same try_borrow_mut discipline as ic_attr_fill (nested fills skip).
    let _ = ic.with_calls_mut(|calls| {
        debug_assert!((site as usize) < calls.len(), "ic call site OOB");
        let e = &mut calls[site as usize];
        e.magic = IC_MAGIC;
        e.plan = plan as u8;
        e.argc = argc;
    });
}

/// Exercise counters (APX_TIER_STATS=1 -> bc_stats_line). Transparency
/// discipline (02.05a-residual): a toggle that silently tree-walks
/// everything would pass every output gate — these counters make the route
/// observable, and fix_bytecode.py asserts execs > 0 on the bytecode leg.
static BC_COMPILES: AtomicU64 = AtomicU64::new(0);
static BC_FALLBACKS: AtomicU64 = AtomicU64::new(0);
static BC_EXECS: AtomicU64 = AtomicU64::new(0);

// === fp-superinstructions: opt-in opcode histogram ==========================
// APX_BP_STATS=1 turns on per-dispatch opcode/pair/triple counting. One env
// read at process start; the dispatch loop's `if bp_on` check is a single
// predicted branch when the knob is off (zero atomics/locks/allocations).
static BP_HIST: OnceLock<ap_bytecode::stats::OpHistogram> = OnceLock::new();

/// Read once at the dispatch-loop seam (profile-only knob).
///
/// gh #366 (J4): was a PER-FRAME `std::env::var` — every bytecode frame
/// entry took the process environment lock to re-read a diagnostic knob
/// (~150-400ns/call; a noop bytecode def call measured 1.17us fixed vs
/// CPython 0.04us, and this lock was a chunk of it). Read ONCE per process
/// (the APX_SORT_FASTPATH / APX_DICT_BULK_FACE precedent): the knob is a
/// launch-time toggle, never mutated mid-run.
#[inline]
fn bp_stats_on() -> bool {
    static BP_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BP_ON.get_or_init(|| {
        std::env::var("APX_BP_STATS")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    })
}

/// Emit the top-20 pair/triple histogram table to stderr (called from the
/// process-exit stats hook, only when APX_BP_STATS=1). Returns None when no
/// dispatch was ever recorded (toggle-off / tree-walk-only runs).
pub fn bp_hist_line() -> Option<String> {
    if !bp_stats_on() {
        return None;
    }
    let h = BP_HIST.get()?;
    if h.report(20).starts_with("[BP-HIST] total_dispatches=0\n") {
        return None;
    }
    Some(h.report(20))
}

/// One-line stats report (called from jit_hook::report_line under
/// APX_TIER_STATS=1). Empty when nothing was ever compiled (toggle-off runs
/// print nothing — zero output-channel footprint by default).
pub fn bc_stats_line() -> Option<String> {
    let compiles = BC_COMPILES.load(Ordering::Relaxed);
    let fallbacks = BC_FALLBACKS.load(Ordering::Relaxed);
    let execs = BC_EXECS.load(Ordering::Relaxed);
    let gh = IC_GLOBAL_HITS.load(Ordering::Relaxed);
    let gf = IC_GLOBAL_FILL.load(Ordering::Relaxed);
    let ah = IC_ATTR_HITS.load(Ordering::Relaxed);
    let af = IC_ATTR_FILL.load(Ordering::Relaxed);
    let ch = IC_CALL_HITS.load(Ordering::Relaxed);
    if compiles == 0 && fallbacks == 0 && execs == 0 {
        return None;
    }
    Some(format!(
        "[BC-STATS] compiles={compiles} fallbacks={fallbacks} execs={execs} \
         ic: ghit={gh} gfill={gf} ahit={ah} afill={af} chit={ch}"
    ))
}

// ===========================================================================
// Entry (the dispatch arm's callee — mirrors jit_hook::jit_call_body's
// Ok(None)-means-fallback contract).
// ===========================================================================

/// Route one function body through the BytecodeInterp.
///
/// Ok(None) = fallback (lowerer rejected / generator / aug-assign body) —
/// the caller runs the tree-walker, byte-identical. Some(v) = the body's
/// return value. Err(Flow::Raise(..)) = the body raised.
pub fn call_body_bytecode(
    interp: &Arc<Interpreter>,
    entry: &FnEntry,
    frame: &Arc<Frame>,
) -> Result<Option<Value>, Flow> {
    // Generators own fiber machinery (parked frames + resume) — the flat
    // frame here cannot suspend. yield is lowerer-rejected anyway
    // (belt-and-suspenders at the cheaper site).
    if entry.def.is_generator {
        return Ok(None);
    }
    let fn_id = Arc::as_ptr(&entry.def) as usize;
    let compiled = BC_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache
            .entry(fn_id)
            .or_insert_with(|| compile_for(entry))
            .clone()
    });
    let Some(c) = compiled else {
        return Ok(None); // fallback table
    };
    BC_EXECS.fetch_add(1, Ordering::Relaxed);
    run_frame(interp, entry, frame, &c)
}

// ---------------------------------------------------------------------------
// gh #578: the module-level compilation entry.
// ---------------------------------------------------------------------------

/// gh #578 kill-switch: APX_NO_MODULE_BC=1 disables the module bytecode
/// path entirely — the module body tree-walks verbatim (byte-identical A/B
/// for the gh #578 merge gate). Read once per process (the APX_NO_FUSED_
/// FORLOOP OnceLock precedent — env reads are not free on the hot path and
/// the knob is an A/B gate, not a runtime control).
///
/// gh #639: `APX_AUTO_PROMOTE=0` ALSO disables the lane. The gh358
/// zero-footprint contract ("kill-switch OFF routes NO bytecode — no
/// [BC-STATS] line at all") predates the module lane; the lane's
/// unconditional default-on left `compiles=1 execs=1` on a run the pin
/// promises is bytecode-silent. Sensitivity note: this was NOT a hash-VALUE
/// effect — the gh #635 user_hash_pub change never feeds the module lane;
/// the pin simply never re-armed after gh #578 landed (both the branch and
/// its parent reproduce identically). One env read, cached in the same
/// OnceLock — the hot path pays nothing when the switch is unset.
pub(crate) fn module_bc_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        if std::env::var("APX_NO_MODULE_BC")
            .map(|v| v == "1")
            .unwrap_or(false)
        {
            return false;
        }
        // APX_AUTO_PROMOTE=0 => zero bytecode footprint (gh #639). A loud
        // tier1 rejection cannot happen here in practice (init_tier aborted
        // the run before the module body), but an embedder that drives
        // exec_module without the init seam must not crash on a probe —
        // treat Err as ON (historical behavior, matches PROMO_PROC unset).
        match crate::jit_hook::auto_promote_killswitch_value() {
            Ok(on) => on,
            Err(_) => true,
        }
    })
}

/// Route one module statement block through the BytecodeInterp.
///
/// gh #578: the bytecode/JIT lanes were reachable only from call_function,
/// so module-level statements always tree-walked — the same dict.get body
/// measured 4.1x slower at module level than inside a compiled function.
/// This entry mirrors the function path's contract exactly:
///
/// Ok(None) = fallback (lowerer rejected / kill-switch engaged) — the
/// caller runs the tree-walker's exec_block, byte-identical.
/// Ok(Some(_)) = the block completed (Value::None; a module body never
/// returns). Err(Flow::Raise(..)) = the block raised.
///
/// The compiled body runs against the MODULE frame itself (is_module=true),
/// so StoreGlobal/LoadGlobal/lookup_name_pub — the opcodes a null-slot-table
/// lowering emits — resolve through the same globals/builtins chain the
/// tree-walker's store_name/lookup_name use for module scope. n_locals is
/// 0 (module bodies have no compile-time locals), so run_frame's param
/// prefill loop is empty by construction.
pub fn call_module_body_bytecode(
    interp: &Arc<Interpreter>,
    frame: &Arc<Frame>,
    stmts: &[ap_ir::Stmt],
) -> Result<Option<Value>, Flow> {
    debug_assert!(
        frame.is_module,
        "module bytecode entry needs a module frame"
    );
    if !module_bc_enabled() {
        return Ok(None);
    }
    // Cache identity: the module FRAME pointer. A run's module frame is
    // created once (exec_module); embedded re-execs mint fresh frames, each
    // with their own compiled body (the statement block is per-run IR).
    let key = Arc::as_ptr(frame) as usize;
    let compiled = BC_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache
            .entry(key)
            .or_insert_with(|| match ap_bytecode::lower_module_body(stmts) {
                Ok((code, tree_sites)) => {
                    debug_assert!(
                        code.validate().is_ok(),
                        "module lowerer emitted an invalid CodeObject"
                    );
                    let dense = dense_lines_of(&code);
                    BC_COMPILES.fetch_add(1, Ordering::Relaxed);
                    Some(Arc::new(Compiled {
                        code: Arc::new(code),
                        dense_lines: Arc::new(dense),
                        module_tree: Some(Arc::new(ModuleTree {
                            stmts: stmts.to_vec(),
                            sites: tree_sites,
                            reg: crate::interp::current_registry_for(interp),
                        })),
                    }))
                }
                Err(_) => {
                    BC_FALLBACKS.fetch_add(1, Ordering::Relaxed);
                    None
                }
            })
            .clone()
    });
    let Some(c) = compiled else {
        return Ok(None); // fallback table
    };
    // The dispatch loop consults entry only for traceback attribution
    // (qualname) and file resolution; a module entry IS `<module>` with the
    // run's script file. Build the synthetic entry mirroring exec_module's
    // frame posture (plain-name scope root, module globals).
    let entry = module_entry_for(interp, frame);
    BC_EXECS.fetch_add(1, Ordering::Relaxed);
    run_frame(interp, &entry, frame, &c)
}

/// The synthetic `<module>` FnEntry (gh #578): a zero-param, empty-body def
/// carrying the module frame's identity for traceback attribution. The
/// dispatch loop never executes entry.def.body — every statement rides the
/// lowered CodeObject — and no registry row is created (the module body is
/// not a callable Python object).
fn module_entry_for(interp: &Arc<Interpreter>, frame: &Arc<Frame>) -> FnEntry {
    let def = ap_ir::item::FnDef {
        name: "<module>".to_string(),
        params: Vec::new(),
        return_ann: None,
        decorators: Vec::new(),
        body: ap_ir::item::FnBody { blocks: Vec::new() },
        is_generator: false,
        is_async: false,
        ret_ty: ap_ir::types::TypeLattice::Unknown,
        def_line: 1,
    };
    FnEntry {
        def: Arc::new(def),
        scope_path: String::new(),
        qualname: "<module>".to_string(),
        globals: frame.globals.clone(),
        scope: None,
        scope_table: frame.scope_table.get(),
        declared_globals: crate::frame::empty_declared(),
        declared_nonlocals: crate::frame::empty_declared(),
    }
}

/// Lower + prepare once per function. None = tree-walker fallback.
fn compile_for(entry: &FnEntry) -> Option<Arc<Compiled>> {
    if entry.def.is_generator {
        return None;
    }
    // AugAssign lowers to the dedicated AugOp opcode since leaf 01-core/01
    // (in-place protocol inside the shared aug_binop_value helper) — no
    // refusal needed anymore. Everything else the runtime semantics need is
    // either lowered faithfully or lowerer-rejected at function granularity.
    let code = match ap_bytecode::lower_fn(&entry.def) {
        ap_bytecode::lower::LowerOutcome::Code(code) => code,
        ap_bytecode::lower::LowerOutcome::Fallback(_) => {
            BC_FALLBACKS.fetch_add(1, Ordering::Relaxed);
            return None;
        }
    };
    debug_assert!(
        code.validate().is_ok(),
        "lowerer emitted an invalid CodeObject for {}",
        entry.def.name
    );
    let dense = dense_lines_of(&code);
    BC_COMPILES.fetch_add(1, Ordering::Relaxed);
    Some(Arc::new(Compiled {
        code: Arc::new(code),
        dense_lines: Arc::new(dense),
        module_tree: None,
    }))
}

/// Expand the sparse table: one line per instruction. The lowerer always
/// records instr 0 (the def line), so the table is non-empty for any
/// lowered body; a (defensive) empty table maps everything to the def line.
fn dense_lines_of(code: &CodeObject) -> Vec<u32> {
    let mut dense = vec![code.def_line as u32; code.instrs.len()];
    let mut cur = code.def_line as u32;
    let mut it = code.lines.iter();
    // Entries are sorted by instr_idx (LineTable invariant) — fill forward.
    let mut next = it.next();
    for (i, slot) in dense.iter_mut().enumerate() {
        while let Some(e) = next {
            if e.instr_idx as usize <= i {
                cur = e.line;
                next = it.next();
            } else {
                break;
            }
        }
        *slot = cur;
    }
    dense
}

// ===========================================================================
// The dispatch loop
// ===========================================================================

/// Sync the frame's observable line cells (instrument points + error exit).
/// Two Cell writes, no locks — the walker's per-instrument discipline
/// (s016b/c) minus the per-statement ordinal machinery.
fn sync_frame_line(frame: &Frame, line: u32) {
    let l = line.max(1) as usize;
    frame.last_line.set(l);
    frame.line_track.set(l);
}

/// gh #358 dict-floor A1 kill-switch: APX_DICT_BC_I64=0 disables the
/// bytecode (Dict, i64-band Int) inline read arm AND the B1 fast arm in
/// `methods::dict_get_terminal` — every generic path runs verbatim
/// (byte-identical A/B). Read once per process (smi-terminal OnceLock
/// precedent — env reads are not free on the hot path and the knob is
/// an A/B gate, not a runtime control).
pub(crate) fn bc_i64_arm_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("APX_DICT_BC_I64")
            .map(|v| v != "0")
            .unwrap_or(true)
    })
}

/// gh #358/#359 TIER-ROUTE R1: RETIRED. The (Dict, Str) terminal route was
/// built (get_str_decidable, then probe_cache_get_hashed) and measured —
/// both terminals REGRESSED the lane (0.886-0.902x vs the generic body,
/// 12+ interleaved A/B legs, every str shape incl. the mono-cache's served
/// shape). The knob was removed with the arm; the verdict note lives in
/// methods::subscript_get's Dict arm.
///
/// gh #358/#359 TIER-ROUTE R2 kill-switch: APX_DICT_ROUTE_BULKBUILD=0
/// disables the BuildDict display-buffer bulk-face flush — the opcode
/// reverts to the verbatim per-pair `set` loop (byte-identical A/B).
/// Read once per process (same OnceLock precedent).
pub(crate) fn bc_route_bulkbuild_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("APX_DICT_ROUTE_BULKBUILD")
            .map(|v| v != "0")
            .unwrap_or(true)
    })
}

fn raise_flow(class: &str, msg: impl Into<String>) -> Flow {
    Flow::Raise(ExceptionValue::msg(class, msg))
}

/// gh #635: the dict-display build routes (BuildDict bulk face here and the
/// tree-tier Expr::Dict mint in interp.rs) must hash keys through the SAME
/// face every lookup route uses. gh #569 family 7 routed get/set/contains
/// for a UserInstance key through the product __hash__ consult
/// (`user_hash_pub`) but left the DISPLAY builds on `PyDict::hash_key`
/// (py_hash) — a stored key whose product hash differs from its py_hash
/// (the object-identity fallback: a user __hash__ override, or a
/// builtin-base instance whose virtual-hash marker answers the wrapped
/// payload hash) landed in a probe slot no lookup could ever reach, so even
/// `d.get(k)` with the SAME object missed. The consult mirrors
/// subscript_set's Dict arm verbatim: product hash first, native unhashable
/// falls to py_hash with the V043 wording owned by the caller.
pub(crate) fn bc_display_key_hash(
    interp: &std::sync::Arc<Interpreter>,
    key: &Value,
) -> Result<i64, ExceptionValue> {
    if matches!(key, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance) {
        if let Some(h) = crate::interp::user_hash_pub(interp, key) {
            return h.map_err(|f| match f {
                Flow::Raise(e) => e,
                _ => ExceptionValue::msg("SystemError", "hash control flow out of __hash__"),
            });
        }
    }
    ap_obj::ops::hash(key).map_err(ExceptionValue::from_py)
}

// ===========================================================================
// fp-exceptions: the in-flight exception machinery (bytecode-mode mirror of
// exec_try's handler protocol). ONE parked-exception slot per thread — the
// CheckExcept/PopExc/Raise ops consult it; no cost on non-exception paths.
// ===========================================================================

thread_local! {
    /// The parked exception between the unwind and the handler's
    /// CheckExcept (None whenever no bytecode try is mid-catch). The
    /// PRE-handler current_exception rides alongside (the handler body's
    /// raises chain against it — exec_try's exact current_exception
    /// save/restore protocol), plus the tb_frames snapshot base for the
    /// handled-path truncate (exec_try's tb_snapshot discipline).
    static BC_PARKED_EXC: RefCell<Option<(ExceptionValue, Option<ExceptionValue>, usize)>> =
        const { RefCell::new(None) };
}

/// Park an arriving exception at the handler boundary (arc unwind).
/// Mirrors exec_try's catch-entry tb work: the interpreter-wide tb_frames
/// is first truncated back to THIS frame's entry base (`tb_base` —
/// dropping the callee frame-exit pushes the raising unwind accumulated;
/// exec_try's tb_snapshot discipline — callee frames die with the
/// exception), then the CATCHING frame's entry is prepended (raise_line
/// when the tb is empty — the W112 raise-line pin — else this frame's
/// current line), deduped; the snapshot rides the park for the
/// handled-path truncate (PopExc).
fn exc_enter(interp: &Arc<Interpreter>, frame: &Arc<Frame>, exc: ExceptionValue, tb_base: usize) {
    let prev = interp
        .current_exception
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .map(|a| (*a).clone());
    // exec_try's tb_snapshot: the frame's entry base (callee pushes die).
    {
        // gh #441 (3) mirror: push_front deque — callee pushes since frame
        // entry live at the FRONT; drain them (the old split_off(tb_base)
        // kept the newest and dropped the outer tail).
        let mut d = interp.tb_frames.lock().unwrap_or_else(|p| p.into_inner());
        let pushed = d.len().saturating_sub(tb_base.min(d.len()));
        d.drain(0..pushed);
    }
    let tb_snapshot = tb_base;
    BC_PARKED_EXC.with(|c| {
        *c.borrow_mut() = Some((exc.clone(), prev, tb_snapshot));
    });
    *interp
        .current_exception
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(exc.clone()));
    // exec_try's catch-entry insert (W112 block): the catching frame's
    // traceback entry, outermost-first.
    let line = if exc.tb.is_empty() && exc.raise_line > 0 {
        exc.raise_line.max(1)
    } else {
        frame.last_line.get().max(1)
    };
    let file = frame
        .globals
        .get(&Value::Str(PyString::new("__file__")))
        .and_then(|fv| match fv {
            Value::Str(s) => Some(s.as_str().to_string()),
            _ => None,
        })
        .unwrap_or_else(|| interp.script_path.clone());
    // gh #441 (band, b6-rec): the dedupe must not collapse a NEW frame
    // instance's catch stamp with an inner frame's stamp — same (qual,
    // line, file), DIFFERENT frame instance (the rec ladder: the inner f's
    // stamp is f@5; the outer f's stamp is ALSO f@5 — the oracle walks
    // BOTH). An EV marked by a bare re-raise (raise_line == 0) arriving at
    // a NEW catch is a NEW frame visit — always stamp.
    let already = exc.raise_line != 0
        && exc
            .tb
            .first()
            .is_some_and(|(q, l, f)| q == &frame.qualname && *l == line && f == &file);
    if !already {
        // exc is already parked/current — mutate the parked copy too.
        let mut exc2 = exc;
        exc2.tb
            .insert(0, (frame.qualname.clone(), line, file.clone()));
        interp
            .tb_frames
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_front((frame.qualname.clone(), line, file));
        *interp
            .current_exception
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(exc2.clone()));
        BC_PARKED_EXC.with(|c| {
            if let Some(slot) = &mut *c.borrow_mut() {
                slot.0 = exc2;
            }
        });
    }
}

/// CheckExcept (typed matcher): peek the parked exception, evaluate
/// `matches` via the shared exc_matches route (the same MRO/tuple/bare
/// semantics the walker's exec_try uses), pop the type expr, push the
/// instance (or None filler) on match. Err(raise) = the type-expr
/// evaluation raised (catch-time TypeError etc.).
fn check_except(interp: &Arc<Interpreter>, frame: &Frame, ty: &Value) -> Result<Value, Flow> {
    let parked = BC_PARKED_EXC.with(|c| c.borrow().as_ref().map(|(e, _, _)| e.clone()));
    let Some(exc) = parked else {
        return Err(raise_flow(
            "SystemError",
            "CheckExcept with no parked exception",
        ));
    };
    let matches = crate::interp::exc_matches_pub(interp, ty, &exc)?;
    if matches {
        // gh #441 (band, b6-rec): the bc-tier catch stamp — mirror the tree
        // exec_try catch arm: prepend THIS frame's catch entry to the parked
        // EV's tb (unless deduped by an identical head), so a bare re-raise
        // inside the handler carries the frame-instance stamp (the oracle
        // walks [f@5(outer), f@5(inner), f@3] on the rec ladder).
        {
            let already = exc.tb.first().is_some_and(|(q, _, _)| q == &frame.qualname);
            if !already {
                // park slot mutation happens below via the same TLS cell;
                // stamp a local copy then re-park.
                let mut stamped = exc.clone();
                stamped.tb.insert(
                    0,
                    (
                        frame.qualname.clone(),
                        frame.last_line.get().max(1),
                        frame
                            .globals
                            .get(&Value::Str(PyString::new("__file__")))
                            .and_then(|fv| match fv {
                                Value::Str(s) => Some(s.as_str().to_string()),
                                _ => None,
                            })
                            .unwrap_or_else(|| interp.script_path.clone()),
                    ),
                );
                stamped.instance = exc.instance.clone();
                BC_PARKED_EXC.with(|c| {
                    if let Some(slot) = &mut *c.borrow_mut() {
                        slot.0 = stamped.clone();
                    }
                });
                let cur = interp
                    .current_exception
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if let Some(cur) = cur {
                    let mut cur = (*cur).clone();
                    cur.tb = stamped.tb.clone();
                    *interp
                        .current_exception
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some(std::sync::Arc::new(cur));
                }
            }
        }
        let bound = exception_instance_value(&exc);
        // gh #466: the handler binds THIS instance — point the parked EV
        // (and the current latch) at it so a bare `raise` in the handler
        // re-propagates the SAME attrs the user mutates (add_note writes
        // __notes__ into the bound object's attrs; the render reads them
        // off ev.instance). Identity no-op when the EV already carried an
        // instance (Python-level raises).
        if let Value::Obj(_) = &bound {
            BC_PARKED_EXC.with(|c| {
                if let Some(slot) = &mut *c.borrow_mut() {
                    slot.0.instance = Some(bound.clone());
                }
            });
            let prev = interp
                .current_exception
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(cur) = prev {
                let mut cur = (*cur).clone();
                cur.instance = Some(bound.clone());
                *interp
                    .current_exception
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = Some(std::sync::Arc::new(cur));
            }
        }
        Ok(bound)
    } else {
        Ok(Value::None) // filler: the dispatch arm discards it (no-match arc)
    }
}

/// CheckExceptBare: always matches; pushes the instance.
fn check_except_bare() -> Value {
    let parked = BC_PARKED_EXC.with(|c| c.borrow().as_ref().map(|(e, _, _)| e.clone()));
    match parked {
        Some(exc) => {
            let bound = exception_instance_value(&exc);
            // gh #466: same bind write-back as check_except (the bare
            // handler mutates the bound object; a later bare raise must
            // re-propagate those attrs).
            if let Value::Obj(_) = &bound {
                BC_PARKED_EXC.with(|c| {
                    if let Some(slot) = &mut *c.borrow_mut() {
                        slot.0.instance = Some(bound.clone());
                    }
                });
            }
            bound
        }
        None => Value::None,
    }
}

/// PopExc { unbind_slot }: pop the park (restoring the pre-try
/// current_exception + truncating tb_frames to the snapshot — the handled
/// path's raising frames die with the handled exception) and unbind the
/// except-as name.
fn pop_exc(
    interp: &Arc<Interpreter>,
    frame: &Frame,
    unbind_slot: u16,
    locals: &mut [Option<Value>],
    code: &CodeObject,
) {
    let saved = BC_PARKED_EXC.with(|c| c.borrow_mut().take());
    if let Some((_, prev, tb_snapshot)) = saved {
        {
            // gh #441 (3) mirror (pop_exc handled path): drain the FRONT
            // entries the try pushed, keep the older outer tail.
            let mut d = interp.tb_frames.lock().unwrap_or_else(|p| p.into_inner());
            let pushed = d.len().saturating_sub(tb_snapshot.min(d.len()));
            d.drain(0..pushed);
        }
        *interp
            .current_exception
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = prev.map(Arc::new);
    }
    if unbind_slot != u16::MAX {
        if let Some(name) = code.local_names.get(unbind_slot as usize) {
            let _ = frame.delete_name(name);
            if (unbind_slot as usize) < locals.len() {
                locals[unbind_slot as usize] = None;
            }
        }
    }
}

/// Raise { mode }: the tree-walker's Stmt::Raise arm semantics — bare
/// re-raise (in-flight/current), value raise, or `raise X from Y`
/// chaining. raise_line = the frame's synced last_line.
fn raise_op(
    interp: &Arc<Interpreter>,
    frame: &Frame,
    mode: u8,
    exc_val: Option<Value>,
    cause_val: Option<Value>,
) -> Result<Flow, Flow> {
    // Bare raise (mode 2): re-raise current/in-flight.
    let Some(v) = exc_val else {
        let inflight = interp
            .current_exception
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .map(|a| (*a).clone());
        let mut e = match inflight {
            Some(prev) => prev,
            None => {
                return Err(raise_flow(
                    "RuntimeError",
                    // CPython 3.14.7: `raise` with no active exception is
                    // "No active exception to reraise" (no hyphen). The
                    // JIT helper (ap-codegen-native h_reraise) and the wasm
                    // backend (EXW011) already use this exact text.
                    "No active exception to reraise",
                ));
            }
        };
        e.raise_line = frame.last_line.get();
        // gh #441 (band, b6): the same dedupe marker the tree Raise arm
        // sets (head entry already = this frame from the catch stamp —
        // the QUAL match only; the line differs by design: CPython keeps
        // the catch-time entry for a hop re-raise).
        if e.tb.first().is_some_and(|(q, _, _)| q == &frame.qualname) {
            e.raise_line = 0;
        }
        return Ok(Flow::Raise(e));
    };
    let mut e = crate::interp::raise_from_value_pub(&v)?;
    if mode == 1 {
        if let Some(cv) = cause_val {
            let cause = if matches!(cv, Value::None) {
                None // raise X from None suppresses context (S-06-8)
            } else {
                Some(Box::new(crate::interp::raise_from_value_pub(&cv)?))
            };
            e.cause = cause;
            // CPython pin: `from Y` does NOT clear __context__ — the
            // implicit chain stays; __suppress_context__=True hides it
            // from the render. from None chains too.
            if e.context.is_none() {
                if let Some(prev) = interp
                    .current_exception
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    let prev = (*prev).clone();
                    if prev.class != "StopIteration" || !prev.args.is_empty() {
                        e.context = Some(Box::new(prev));
                    }
                }
            }
            if let Some(Value::Obj(io)) = &e.instance {
                let mut a = io.attrs.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(ctx) = &e.context {
                    let _ = a.set(
                        Value::Str(PyString::new("__context__")),
                        crate::interp::exception_instance_pub(ctx),
                    );
                }
                if let Some(cause) = &e.cause {
                    let _ = a.set(
                        Value::Str(PyString::new("__cause__")),
                        crate::interp::exception_instance_pub(cause),
                    );
                }
                let _ = a.set(
                    Value::Str(PyString::new("__suppress_context__")),
                    Value::Bool(true), // any explicit `from` suppresses
                );
            }
            e.raise_line = frame.last_line.get();
            return Ok(Flow::Raise(e));
        }
    }
    // Implicit __context__ chaining AT RAISE TIME (mode 0/2) — the walker
    // Raise arm's exact fp-exceptions block (single-sourced semantics).
    if e.context.is_none() && e.cause.is_none() {
        if let Some(prev) = interp
            .current_exception
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
        {
            let prev = (*prev).clone();
            // Self-chain guard (re-raise must not chain itself — infinite
            // render recursion); identical to the walker Raise arm.
            let same_inst = e
                .instance
                .as_ref()
                .zip(prev.instance.as_ref())
                .map(|(a, b)| match (a, b) {
                    (Value::Obj(x), Value::Obj(y)) => std::sync::Arc::ptr_eq(x, y),
                    _ => false,
                })
                .unwrap_or(false);
            let is_same = same_inst
                || (e.instance.is_none()
                    && prev.instance.is_none()
                    && e.class == prev.class
                    && e.raise_line == prev.raise_line
                    && e.args.len() == prev.args.len());
            if !is_same && (prev.class != "StopIteration" || !prev.args.is_empty()) {
                e.context = Some(Box::new(prev));
            }
        }
    }
    if e.context.is_some() || e.cause.is_some() {
        if let Some(Value::Obj(io)) = &e.instance {
            let mut a = io.attrs.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(ctx) = &e.context {
                let _ = a.set(
                    Value::Str(PyString::new("__context__")),
                    crate::interp::exception_instance_pub(ctx),
                );
            }
            if let Some(cause) = &e.cause {
                let _ = a.set(
                    Value::Str(PyString::new("__cause__")),
                    crate::interp::exception_instance_pub(cause),
                );
            }
            let _ = a.set(
                Value::Str(PyString::new("__suppress_context__")),
                Value::Bool(e.cause.is_some()),
            );
        }
    }
    e.raise_line = frame.last_line.get();
    Ok(Flow::Raise(e))
}

/// Materialize the handler-bound exception instance (exception_instance's
/// route — the same Value the walker binds to `except E as e`).
fn exception_instance_value(exc: &ExceptionValue) -> Value {
    crate::interp::exception_instance_pub(exc)
}

// ===========================================================================
// Smi fast paths (leaf 01-core/01 perf targets). The shared helpers'
// generality (user-dunder walks, exc machinery, bool allocs) costs
// ~200ns/step; the loop targets need ~20ns. These arms run ONLY when the
// operand SHAPES guarantee identical semantics (raw smi ints; for floor
// mod, positive operands); any other shape falls to the shared helper —
// semantics live in the shared helpers, this is a guarded entry into
// them, not a fork.
// ===========================================================================

/// Raw smi x op y for the pure-int arith ops whose ap_obj::ops::binop int
/// path is exactly this (Int::add/sub/mul are checked and Smi-or-bigint
/// promote identically — an overflow here means the slow path would
/// return a Big; None = take the slow path). Never handles Mod (floor-mod
/// sign rules) — that stays on the shared helper.
#[inline]
fn fast_smi_binop(a: &Value, op: ap_ir::BinOp, b: &Value) -> Option<Value> {
    let (Value::Int(x), Value::Int(y)) = (a, b) else {
        return None;
    };
    let (Int::Smi(xi), Int::Smi(yi)) = (x, y) else {
        return None; // bigint arm: full machinery
    };
    let v = match op {
        ap_ir::BinOp::Add => xi.checked_add(*yi)?,
        ap_ir::BinOp::Sub => xi.checked_sub(*yi)?,
        ap_ir::BinOp::Mul => xi.checked_mul(*yi)?,
        _ => return None,
    };
    Some(Value::Int(Int::Smi(v)))
}

/// P09 dispatch floor: raw smi x CMP y for the ORDERING comparisons whose
/// compare_values_pub answer is exactly the machine comparison. The guard is
/// the semantics: (Int::Smi, Int::Smi) operands can never dispatch user
/// slots, int-subclass payloads, or bound-method identity in the shared walk
/// — those branches all match on Obj/Float/Bool shapes. Eq/NotEq are
/// EXCLUDED: values_eq's (Int,Int) arm is the same eq_int here, but the
/// shared Eq path also serves the T1-d tuple-derived-instance normalization
/// upstream of values_eq for Obj operands only — excluded anyway by the
/// guard — so keeping Eq/NotEq on the shared helper costs nothing hot (the
/// `is not None`/`==` rows ride Identity/Bool arms) and keeps one canonical
/// equality route. None answer = take the shared helper.
#[inline]
fn fast_smi_compare(a: &Value, op: CmpOp, b: &Value) -> Option<bool> {
    let (Value::Int(x), Value::Int(y)) = (a, b) else {
        return None;
    };
    let (Int::Smi(xi), Int::Smi(yi)) = (x, y) else {
        return None; // bigint arm: full machinery
    };
    // Value::Bool is a distinct variant — a matched Value::Int is never a
    // bool, so no Bool-vs-Int cross-type shape reaches here.
    let r = match op {
        CmpOp::Lt => xi < yi,
        CmpOp::LtE => xi <= yi,
        CmpOp::Gt => xi > yi,
        CmpOp::GtE => xi >= yi,
        _ => return None,
    };
    Some(r)
}

/// P09 dispatch floor: guarded Is/IsNot for the IMMEDIATE-operand shapes
/// whose value_is answer is total (no Obj payload shapes — those keep the
/// shared walk). The mirror is interp.rs's value_is, verbatim for these
/// variants:
/// - (None, None) = true; (Bool, Bool) = value equality;
/// - (Int, Int) = the small-int identity rule: BOTH i64-representable AND
///   -256..=256 (matches CPython's small-int cache semantics the corpus
///   pins); anything else on ints = false;
/// - any OTHER shape pair (Str/Obj/containers/...) = None -> shared walk
///   (its NotImplemented singleton rule and ptr-eq arms stay single-sourced).
/// The shared walk for these shapes costs ~20ns of prologue (TypeError
/// re-spell wrapper + Eq/NotEq-gated blocks evaluated before the Is match);
/// the guard is exactly value_is's total answer, so no semantics fork.
#[inline]
fn fast_identity_compare(a: &Value, op: CmpOp, b: &Value) -> Option<bool> {
    if !matches!(op, CmpOp::Is | CmpOp::IsNot) {
        return None;
    }
    let same = match (a, b) {
        (Value::None, Value::None) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => match (x.to_i64(), y.to_i64()) {
            (Some(xi), Some(yi)) => (-256..=256).contains(&xi) && xi == yi,
            _ => false,
        },
        // Mixed IMMEDIATE pairs (Int/Bool/None/Float in any combination not
        // matched above): value_is's fall-through arm is `false` — different
        // immediate types are never identical (Float has no identity: two
        // floats are `is`-false; Int/None, Bool/None, Float/None, Int/Bool
        // likewise). Match value_is's `_ => false` verbatim.
        (
            Value::Int(_) | Value::Bool(_) | Value::None | Value::Float(_),
            Value::Int(_) | Value::Bool(_) | Value::None | Value::Float(_),
        ) => false,
        // NOT covered here (shared walk owns them): Str, Obj (incl. the
        // NotImplemented singleton rule), List/Tuple/Dict/Set/Bytes ptr-eq,
        // Ellipsis.
        _ => return None,
    };
    Some(if op == CmpOp::Is { same } else { !same })
}

/// The attr_get fast_eligible arm's exact (receiver, name) -> fresh
/// BoundMethod mint, without the deep walk. Mirrors its family gates:
/// native_attr claims pylist/pydict/pyset method tables FIRST (those
/// receivers' surfaces ride the native dispatcher — dotted marker mints,
/// NOT bare names), so a native_attr hit here would be wrong; the walk's
/// arm only answers when native_attr returns None. For the four primitive
/// receivers + these names native_attr provably returns None (the tables
/// claim dotted names like "pylist.sort", not bare "append") — verified
/// against builtins_modules::native_attr's match shapes.
#[inline]
fn fast_bound_mint(obj: &Value, name: &str) -> Option<Value> {
    let family_ok = match obj {
        Value::List(_) => {
            matches!(
                name,
                "append" | "insert" | "sort" | "reverse" | "extend" | "remove"
            )
        }
        Value::Dict(_) => matches!(
            name,
            "keys"
                | "values"
                | "items"
                | "update"
                | "setdefault"
                | "popitem"
                | "get"
                | "fromkeys"
                | "pop"
        ),
        Value::Set(_) | Value::Frozen(_) => matches!(
            name,
            "difference"
                | "difference_update"
                | "intersection"
                | "intersection_update"
                | "union"
                | "update"
                | "copy"
                | "clear"
                | "discard"
                | "remove"
                | "pop"
                | "issubset"
                | "issuperset"
                | "symmetric_difference"
                | "symmetric_difference_update"
                | "add"
        ),
        // Leaf fp-calls: str/bytes/int/float/tuple surfaces — the same
        // (tag, name) table native_attr's mint arm consults. A hit means
        // the deep walk would answer with the dotted-marker mint below;
        // answering HERE skips ~1.2k lines of sequential checks.
        Value::Str(_) => crate::builtins_modules::builtin_value_method_exists_pub("pystr", name),
        Value::Bytes(_) => {
            crate::builtins_modules::builtin_value_method_exists_pub("pybytes", name)
        }
        Value::Int(_) | Value::Bool(_) => {
            crate::builtins_modules::builtin_value_method_exists_pub("pyint", name)
        }
        Value::Float(_) => {
            crate::builtins_modules::builtin_value_method_exists_pub("pyfloat", name)
        }
        Value::Tuple(_) => {
            crate::builtins_modules::builtin_value_method_exists_pub("pytuple", name)
        }
        _ => false,
    };
    if !family_ok {
        return None;
    }
    // gh #358 PA-lite follow-on (found by promotion on the DEFAULT path;
    // the same divergence exists on `APX_TIER=bytecode` since fp-calls):
    // the numbers-tower GETSET members answer VALUES in the tree route's
    // value layer (builtins_modules.rs — CPython numerator/denominator/
    // real/imag are getset descriptors, not methods), and that value arm
    // runs BEFORE the mint-gate table. A fast-mint here would preempt it
    // and hand back a BoundMethod marker — a WRONG VALUE, not a wrong
    // route. Skip the getsets entirely; the full attr_get below owns them
    // and returns the tree-exact int/float.
    if matches!(
        (obj, name),
        (
            Value::Int(_) | Value::Bool(_),
            "real" | "imag" | "numerator" | "denominator"
        ) | (Value::Float(_), "real" | "imag")
    ) {
        return None;
    }
    // CPython identity pin: a fresh BoundMethod per read (d.get is d.get
    // is False) — never memoize. Same mint site as the walk's arm.
    // Mint name: the walk's arm answers ALL the value-table families with
    // the DOTTED marker ("pystr.startswith" AND "pydict.update" —
    // native_attr's exact mint at builtins_modules type_tag arm; the
    // BoundMethod call route dispatches dotted markers through
    // call_named_kw -> call_builtin_values with the receiver riding
    // args[0] AND the kwargs slice intact). gh #391: list/dict/set used
    // to keep the BARE name on the theory that methods::call_method's own
    // arms answer them — true for POSITIONAL calls only. A kwarg'd call
    // (d.update(x=1), vars(self).update(...) in vendored
    // importlib.metadata EntryPoint.__init__) hit call_method_kw, which
    // has no "update"/"setdefault" arm, fell past the dotted dispatch
    // (bare name), and landed on the user-method path with func=None ->
    // 'NoneType' object is not callable on every call AFTER the
    // auto-promote threshold moved the body to bytecode dispatch (the
    // entry_points(group=...) empty-list shape). Mint the same dotted
    // marker the tree tier mints — one dispatch shape, kwargs included.
    let dotted = matches!(
        obj,
        Value::Str(_)
            | Value::Bytes(_)
            | Value::Int(_)
            | Value::Bool(_)
            | Value::Float(_)
            | Value::Tuple(_)
            | Value::Dict(_)
            | Value::List(_)
            | Value::Set(_)
            | Value::Frozen(_)
    );
    let mint_name = match obj {
        Value::Str(_) => format!("pystr.{name}"),
        Value::Bytes(_) => format!("pybytes.{name}"),
        Value::Int(_) | Value::Bool(_) => format!("pyint.{name}"),
        Value::Float(_) => format!("pyfloat.{name}"),
        Value::Tuple(_) => format!("pytuple.{name}"),
        Value::Dict(_) => format!("pydict.{name}"),
        Value::List(_) => format!("pylist.{name}"),
        Value::Set(_) | Value::Frozen(_) => format!("pyset.{name}"),
        _ => name.to_string(),
    };
    let m = if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::Nursery) {
        // hp-nursery round 2 (APX_NURSERY=1): the List/Dict/Set families
        // mint with the BARE name (a static table key — see
        // interp::static_method_name); route those through the proxy
        // mint, which skips the two empty payload dicts + heap name the
        // full mint allocates. The str/bytes/int/float/tuple families
        // mint DOTTED marker names (runtime format!) — those keep the
        // byte-exact full mint. Identity pin preserved either way: a
        // FRESH object per read, never memoized.
        match obj {
            Value::List(_) | Value::Dict(_) | Value::Set(_) | Value::Frozen(_) => {
                match crate::interp::static_method_name(name) {
                    Some(sn) => ap_obj::PyObject::with_self_proxy(
                        ap_obj::ObjKind::BoundMethod,
                        sn,
                        obj.clone(),
                    ),
                    None => ap_obj::PyObject::with_self(
                        ap_obj::ObjKind::BoundMethod,
                        mint_name,
                        obj.clone(),
                    ),
                }
            }
            _ => ap_obj::PyObject::with_self(ap_obj::ObjKind::BoundMethod, mint_name, obj.clone()),
        }
    } else {
        ap_obj::PyObject::with_self(ap_obj::ObjKind::BoundMethod, mint_name, obj.clone())
    };
    // gh #389: the dotted families MUST carry the dispatch marker in func —
    // the tree tier's native_attr mint (builtins_modules.rs pystr/pybytes/
    // pyint/pyfloat/pytuple arm) wires func = Some(marker(name)) and the
    // BoundMethod call route then dispatches via the user-method arm with
    // the receiver PREPENDED ([self]+args). A func-less dotted mint enters
    // the v0 route instead: call_named_kw(&o.name, args, kwargs) hands the
    // kwargs'd call to call_builtin_values WITHOUT the receiver — args[0]
    // is a kwarg VALUE (or absent entirely), the (tag, fname) arms decline,
    // and the marker surfaces as `NameError: name 'pystr.format' is not
    // defined` (timeit.Timer.__init__ line 130, template.format(stmt=...,
    // setup=..., init=...)). Hoisted first-class reads diverged too: the
    // v0 positional route rendered f("a","b") on the WRONG receiver ("a"
    // not "a-b"). Same marker the walk mint stores — one dispatch shape.
    // (Applies to the proxy mint too: the proxy resolves the marker at
    // call time from the same static table, so the two dispatch shapes stay
    // identical under APX_NURSERY.)
    if dotted {
        *m.func.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(crate::builtins_modules::marker_pub(&m.name));
    }
    Some(Value::Obj(m))
}

/// fp-superinstructions: fused BinOp semantics. ONE dispatch boundary
/// replaces `(load a, load b, BinOp)`. The guard IS the semantics —
/// `fast_smi_binop` only answers for two Smi Ints; every other operand
/// shape (bigint, str, list, user dunder, ...) falls through to the SAME
/// `eval_binop` the unfused BinOp arm calls. No specialization is trusted
/// without its guard, so there is no miscompile surface.
#[inline]
fn fused_binop(a: Value, b: Value, kind: BinKind) -> Result<Value, Flow> {
    let op = bin_ir(kind);
    if let Some(v) = fast_smi_binop(&a, op, &b) {
        return Ok(v);
    }
    crate::interp::eval_binop(&a, op, &b)
}

/// Truthiness for the hot shapes with the EXACT semantics of
/// interp::truthy_public (Int: != 0; Bool: itself; None: false). Every
/// other shape (str/list/tuple/dict/user) falls to the shared helper.
#[inline]
fn fast_truthy(v: &Value) -> Option<bool> {
    match v {
        Value::Int(Int::Smi(n)) => Some(*n != 0),
        Value::Bool(b) => Some(*b),
        Value::None => Some(false),
        _ => None,
    }
}

/// Outcome of the frame: its return value, or (line-at-failure, flow).
type FrameOutcome = Result<Value, (u32, Flow)>;

/// gh #441 (band, b4): take-and-clear the bc frame-exit stamp (the shared
/// call_function exit consults it to skip its own insert for a frame the bc
/// loop already stamped). Unset for tree-tier frames — the shared insert
/// behaves exactly as before.
pub fn bc_exit_tb_stamped_take() -> bool {
    BC_EXIT_TB_STAMPED.with(|s| s.replace(false))
}

fn run_frame(
    interp: &Arc<Interpreter>,
    entry: &FnEntry,
    frame: &Arc<Frame>,
    c: &Compiled,
) -> Result<Option<Value>, Flow> {
    let code = &c.code;
    // gh #366 (J3): const-str memo key — the Arc pointer BC_CACHE pins for
    // the process (stable, never aliases; see const_value_memoized).
    let code_key = std::sync::Arc::as_ptr(&c.code) as usize;
    let n_instr = code.instrs.len();

    // Fixed locals vec, slot-indexed. `None` = UNBOUND (the
    // never-assigned sentinel); `Some(Value::None)` is a real `x = None`
    // store — the two must stay distinct (a stored None reads fine; an
    // unbound slot raises the tree-walker's exact UnboundLocalError text).
    // Params prefill from the frame the call boundary built (Loc::Slot or
    // a cell-bound param).
    let mut locals: Vec<Option<Value>> = vec![None; code.n_locals];
    {
        let fl = frame.locals.borrow();
        for (i, p) in entry.def.params.iter().enumerate() {
            if (i as usize) >= locals.len() {
                break;
            }
            let v = match fl.get(&p.name) {
                Some(Loc::Slot(s)) => s.borrow().clone(),
                Some(Loc::CellSlot(cell)) => cell.lock().unwrap_or_else(|p| p.into_inner()).clone(),
                None => None,
            };
            locals[i] = v;
        }
    }
    // Defaults / kw-only / *args / **kwargs: the call boundary's binder
    // filled EVERY param name into the frame's locals map (defaults via
    // eval_default, VarArg as a tuple, KwArg as a dict) BEFORE dispatch.
    // The loop above only prefills the first N slots (source order); bind
    // any param that landed at a later slot or under a different name
    // position by NAME — the compile-time slot table is authoritative.
    {
        let fl = frame.locals.borrow();
        for p in &entry.def.params {
            if let (Some(slot), Some(v)) = (code.visible_slot_of(&p.name), fl.get(&p.name)) {
                if locals.len() > slot as usize && locals[slot as usize].is_none() {
                    let lv = match v {
                        Loc::Slot(s) => s.borrow().clone(),
                        Loc::CellSlot(cell) => {
                            cell.lock().unwrap_or_else(|p| p.into_inner()).clone()
                        }
                    };
                    if lv.is_some() {
                        locals[slot as usize] = lv;
                    }
                }
            }
        }
    }

    let mut stack: Vec<Value> = Vec::with_capacity(8);
    let mut pc: usize = 0;
    // gh #441 (band, b9): the frame's unwind-site line — the first
    // instruction line where an exception ARRIVED at this frame's handler
    // chain (the `b()` call site). An inner HANDLED catch syncs last_line
    // to the handled-body tail; a later propagate-out must still stamp the
    // unwind site (the tree tier's exec_try unwind-line restore mirror).
    let mut unwind_site_line: u32 = 0;
    // fp-superinstructions profile: one env read per FRAME (cheap; the
    // stats path is diagnostic-only). When off, the per-dispatch `if bp_on`
    // below is a single predicted branch — no atomics, locks or allocation.
    let bp_on = bp_stats_on();
    if bp_on {
        BP_HIST.get_or_init(ap_bytecode::stats::OpHistogram::default);
    }
    let mut bp_prev1: u16 = ap_bytecode::stats::NO_OP;
    let mut bp_prev2: u16 = ap_bytecode::stats::NO_OP;
    let mut cur_line: u32 = c.dense_lines.first().copied().unwrap_or(1);
    // fp-exceptions: the interpreter-wide tb_frames length at frame ENTRY —
    // exc_enter truncates back to this before snapshotting (the callee
    // frame-exit pushes of the raising unwind die with the exception).
    let tb_base = interp
        .tb_frames
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .len();
    // Registered even-id iterators this frame created (GetIter) — pruned at
    // frame exit (break/unwind AND exhaustion both drop their entries inside
    // pull_iter; this covers the BREAK/mid-stream exits, the G1 discipline).
    let mut frame_iter_ids: Vec<u64> = Vec::new();
    // ForNext handle cache (leaf 01-core/01): the most recent GetIter'd
    // iterator Arc, matched against the peeked stack handle by pointer
    // identity — skips the iterators-table Mutex on every loop step.
    let mut cached_it: Option<std::sync::Arc<crate::iter::PyIterator>> = None;
    // P09 dispatch-floor: the ADDRESS of the handle PyObject this cache was
    // seeded from. GetIter pushes a fresh wrapper whose payload is kept
    // alive by the operand stack for the whole For..Next loop, so its
    // payload address is a stable, unique-among-live-handles identity —
    // one pointer compare validates the cache and the gen_id Mutex is
    // never taken on the loop's hot steps (ids are never reassigned on a
    // live handle: every write site is a mint site).
    let mut cached_handle_addr: usize = 0;
    // Leaf fp-inlinecache: this thread's per-code cache table (shared Rc
    // across frames of the same body on this thread; filled on miss). The
    // local binding must stay MUTABLE and unique for fills — `ic` is the
    // only Rc handle on this thread's stack during dispatch (the map holds
    // its own clone).
    let ic = ic_table_for(code);

    // Macro: propagate a helper failure as (current line, flow) so the exit
    // path can sync the frame line before the traceback is built. The macro
    // BODIES live inside the dispatch loop below (hygiene: `break 'dispatch`
    // resolves against the label in scope at the macro definition site).

    let mut outcome: FrameOutcome = 'dispatch: loop {
        // Macros defined INSIDE the labeled loop: `break 'dispatch` in a
        // macro body only resolves against labels in scope where the macro
        // was DEFINED (hygiene), so these must sit after the loop label.
        macro_rules! hop {
            ($r:expr) => {
                match $r {
                    Ok(v) => v,
                    Err(f) => {
                        // fp-exceptions: a RAISE in flight routes through
                        // this frame's exception table (zero-cost until
                        // raised). No arc -> propagate (frame Err exit).
                        // gh #451 (F1): sync the frame line FIRST — the
                        // catch-seam insert in exc_enter reads
                        // frame.last_line when the EV carries no
                        // raise_line, and without the sync the catching
                        // frame records the STALE line of the last
                        // instrumented op (the def line on a cold frame)
                        // instead of the raising line.
                        if let Flow::Raise(ref exc) = f {
                            if let Some(entry) = code.excs.find_handler(pc as u32) {
                                sync_frame_line(frame, cur_line);
                                if unwind_site_line == 0 {
                                    unwind_site_line = cur_line;
                                }
                                stack.truncate(entry.stack_depth as usize);
                                exc_enter(interp, frame, exc.clone(), tb_base);
                                pc = entry.handler as usize;
                                continue 'dispatch;
                            }
                        }
                        break 'dispatch Err((cur_line, f));
                    }
                }
            };
        }
        // fp-exceptions: route an INLINE-CONSTRUCTED raise through the
        // exception table (same arc lookup hop! does) — LoadAttr's
        // AttributeError, the unbound-load NameError family, GetIter's
        // TypeError, the fast LoadAttrCall arms all construct their errors
        // inline and must reach the handler like helper raises do.
        macro_rules! raise_or_propagate {
            ($f:expr) => {{
                let f = $f;
                if let Flow::Raise(ref exc) = f {
                    if let Some(entry) = code.excs.find_handler(pc as u32) {
                        // gh #451 (F1): sync before the catch-seam insert
                        // (hop! same fix) — stale last_line = def line.
                        sync_frame_line(frame, cur_line);
                        if unwind_site_line == 0 {
                            unwind_site_line = cur_line;
                        }
                        stack.truncate(entry.stack_depth as usize);
                        exc_enter(interp, frame, exc.clone(), tb_base);
                        pc = entry.handler as usize;
                        continue 'dispatch;
                    }
                }
                break 'dispatch Err((cur_line, f));
            }};
        }
        macro_rules! pop {
            () => {
                match stack.pop() {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode operand stack underflow"),
                        ))
                    }
                }
            };
        }
        if pc >= n_instr {
            // Defensive: the lowerer appends Return{Value,None}, so control
            // never runs off the end. Bail loudly rather than wrap.
            break Err((
                cur_line,
                raise_flow("SystemError", "bytecode pc ran off the instruction stream"),
            ));
        }
        let ins = code.instrs[pc];
        // fp-superinstructions profile (APX_BP_STATS=1 only). Record the
        // dynamic predecessor chain at the dispatch boundary. A jump BREAKS
        // adjacency (the next dispatch's predecessor is unrelated), which
        // is exactly what a peephole may rewrite: only fall-through pairs
        // are fusable. `continue` skips a frame, so preds live in locals.
        if bp_on {
            let h = BP_HIST.get().expect("bp hist initialized");
            let cur = ins.opcode_index() as u16;
            h.record(cur, bp_prev1, bp_prev2);
            if ins.is_jump() {
                bp_prev1 = ap_bytecode::stats::NO_OP;
                bp_prev2 = ap_bytecode::stats::NO_OP;
            } else {
                bp_prev2 = bp_prev1;
                bp_prev1 = cur;
            }
        }
        // Line bookkeeping: the LOCAL cur_line drives every error/exit sync
        // (sync_frame_line). Leaf fp-calls FIX: cur_line now follows the
        // dense line table (one Vec index per instruction, ~1ns) — the
        // pre-leaf code initialized it once at frame start and NEVER
        // advanced it, so every error exit / instrument sync reported the
        // def-line region (exposed by the leaf's unbound-probe: a NameError
        // at `return x + missing` reported the `x = 1` line). s016
        // attribution reads frame.last_line (synced at instrument ops +
        // error exit) — now with the CORRECT per-instruction line.

        cur_line = *c
            .dense_lines
            .get(pc)
            .unwrap_or_else(|| c.dense_lines.first().unwrap_or(&1));
        match ins {
            // ---- constants -------------------------------------------------
            Instr::LoadConst(idx) => {
                let v = match const_value_memoized(code_key, code, idx) {
                    Ok(v) => v,
                    Err(f) => break Err((cur_line, f)),
                };
                stack.push(v);
                pc += 1;
            }
            Instr::LoadConstNone => {
                stack.push(Value::None);
                pc += 1;
            }
            Instr::LoadConstTrue => {
                stack.push(Value::Bool(true));
                pc += 1;
            }
            Instr::LoadConstFalse => {
                stack.push(Value::Bool(false));
                pc += 1;
            }
            Instr::LoadConstEmptyTuple => {
                stack.push(Value::Tuple(Gc::new(Tuple(Vec::new()))));
                pc += 1;
            }

            // ---- names ------------------------------------------------------
            Instr::LoadFast(slot) => {
                let s = slot as usize;
                // Hot path first: bound slot -> one clone. The bounds check
                // rides the same branch (slots are lowerer-proven < n_locals,
                // this is belt-and-braces).
                match locals.get(s) {
                    Some(Some(v)) => stack.push(v.clone()),
                    Some(None) => {
                        // Unbound local: the tree-walker's exact error shape.
                        // (Some(Value::None) is a real `x = None` store and
                        // reads fine — the Option IS the unbound marker.)
                        let name = code
                            .local_names
                            .get(s)
                            .map(|n| n.as_str())
                            .unwrap_or("<slot>");
                        raise_or_propagate!(raise_flow(
                            "UnboundLocalError",
                            format!(
                                "cannot access local variable '{name}' where it is not \
                                 associated with a value"
                            ),
                        ));
                    }
                    None => {
                        break Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode local slot out of range"),
                        ));
                    }
                }
                pc += 1;
            }
            Instr::StoreFast(slot) => {
                let s = slot as usize;
                if s >= locals.len() {
                    break Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode local slot out of range"),
                    ));
                }
                let n = stack.len();
                if n == 0 {
                    break 'dispatch Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode operand stack underflow"),
                    ));
                }
                // Swap the value out of the stack slot in place (no clone).
                let v = std::mem::replace(&mut stack[n - 1], Value::None);
                stack.truncate(n - 1);
                locals[s] = Some(v);
                pc += 1;
            }
            Instr::LoadGlobal(idx) => {
                // NOT a raw globals-dict read: resolve through the
                // tree-walker's full chain (locals -> free cells -> parent
                // chain -> class ns -> globals -> builtins). The lowerer
                // emits LoadGlobal only for names with no slot — closure
                // reads of enclosing locals resolve through the free-cell
                // wiring exactly as the walker does.
                //
                // INLINE CACHE (leaf fp-inlinecache): module/builtin reads
                // resolve from the (globals, builtins) dict pair; the cache
                // stamps that pair's epochs + identity, so a warm hit is
                // two epoch loads + two ptr compares + a direct unpack.
                // LookupName chain shapes (closure cells, class-ns frames,
                // the T1-d module-globals/exc-class fallbacks) are NOT
                // cacheable — they record nothing and stay fully dynamic.
                let name = code
                    .names
                    .get(idx as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("<name>");
                // gh #578: the module lane's loop-carried stores (every
                // module-level `for k in keys:` body rebinds k/v/h in
                // GLOBALS) bump the globals epoch every iteration, so a
                // module-frame IC row can never survive a loop pass — the
                // cache is fill-only overhead there (measured: +80ns/iter
                // of fill cost with ghit=0). Function bodies keep the IC:
                // their globals are call-stable. A module body takes the
                // same lookup_name_pub chain the tree-walker walks (one
                // contains_str probe less than the IC fill path).
                if frame.is_module {
                    let v = hop!(crate::interp::lookup_name_pub(interp, frame, name));
                    stack.push(v);
                    pc += 1;
                } else if let Some(site) = ic_site_of(code, pc) {
                    let g_epoch = frame.globals.mutation_epoch();
                    let b_epoch = interp.builtins.mutation_epoch();
                    let g_ptr = crate::ic::gc_ptr(&frame.globals);
                    let b_ptr = crate::ic::gc_ptr(&interp.builtins);
                    let hit = ic.with_globals(|g| {
                        debug_assert!((site as usize) < g.len(), "ic global site OOB");
                        g[site as usize].is_hit(g_epoch, b_epoch, g_ptr, b_ptr)
                    });
                    if let Some(v) = hit {
                        IC_GLOBAL_HITS.fetch_add(1, Ordering::Relaxed);
                        stack.push(v);
                        pc += 1;
                        continue;
                    }
                    match crate::interp::lookup_name_pub(interp, frame, name) {
                        Ok(v) => {
                            // Recordable = answered from the dict pair. The
                            // cheap probe: the name present in globals OR
                            // builtins right now — that's exactly where the
                            // chain found it (locals/cells/class-ns would
                            // have made it unbound in the FRAME map the
                            // lowerer proves absent; module-globals/exc
                            // fallbacks answer when BOTH dict probes miss,
                            // so a present-check mirrors the provenance).
                            let recordable = frame.globals.contains_str(name)
                                || interp.builtins.contains_str(name);
                            if recordable {
                                let recorded = ic.with_globals_mut(|g| {
                                    let e = &mut g[site as usize];
                                    e.magic = IC_MAGIC;
                                    e.kind = ap_bytecode::caches::global_kind::POSITIVE;
                                    e.globals_epoch = g_epoch;
                                    e.builtins_epoch = b_epoch;
                                    e.globals_ptr = g_ptr;
                                    e.builtins_ptr = b_ptr;
                                    e.v = v.clone();
                                });
                                if recorded.is_some() {
                                    IC_GLOBAL_FILL.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                            stack.push(v);
                            pc += 1;
                        }
                        Err(f) => break Err((cur_line, f)),
                    }
                } else {
                    let v = hop!(crate::interp::lookup_name_pub(interp, frame, name));
                    stack.push(v);
                    pc += 1;
                }
            }
            Instr::StoreGlobal(idx) => {
                // Module-namespace store. Unreachable for bytecode-routed
                // FUNCTION bodies (every assigned name gets a slot; `global`
                // declarations are lowerer-rejected) — but it IS the hot
                // path for gh #578's module lane (every module-level `x = v`
                // is a globals binding). gh #366 discipline: borrow the
                // name (no per-dispatch String clone — the store is
                // statement-atomic and frame.store_global takes &str).
                let Some(name) = code.names.get(idx as usize) else {
                    break Err((cur_line, raise_flow("SystemError", "StoreGlobal name OOB")));
                };
                let v = pop!();
                frame.store_global(name, v);
                pc += 1;
            }

            // ---- stack ------------------------------------------------------
            Instr::PopTop => {
                let _ = pop!();
                pc += 1;
            }

            // ---- operators (instrument ops: sync the frame line first —
            // their helpers dispatch user dunders / raise with the frame's
            // line in the traceback) ---------------------------------------
            Instr::BinOp(kind) => {
                sync_frame_line(frame, cur_line);
                // No-clone pops for the smi fast path: peek both operands
                // through references; only the SLOW path (shared helper)
                // clones (it takes owned Values). The n = stack.len()
                // guard is the underflow check (pop! equivalent).
                let n = stack.len();
                if n < 2 {
                    break 'dispatch Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode operand stack underflow"),
                    ));
                }
                let op = bin_ir(kind);
                let (a_ref, b_ref) = (&stack[n - 2], &stack[n - 1]);
                let fast = fast_smi_binop(a_ref, op, b_ref);
                if let Some(v) = fast {
                    stack.truncate(n - 2);
                    stack.push(v);
                    pc += 1;
                    continue;
                }
                let b = pop!();
                let a = pop!();
                let v = hop!(crate::interp::eval_binop(&a, op, &b));
                stack.push(v);
                pc += 1;
            }
            Instr::LoadConst2BinOp { a, b, op } => {
                sync_frame_line(frame, cur_line);
                let av = match const_value(code, a) {
                    Ok(v) => v,
                    Err(f) => break Err((cur_line, f)),
                };
                let bv = match const_value(code, b) {
                    Ok(v) => v,
                    Err(f) => break Err((cur_line, f)),
                };
                let v = hop!(fused_binop(av, bv, op));
                stack.push(v);
                pc += 1;
            }
            Instr::LoadFastConstBinOp { slot, b, op } => {
                sync_frame_line(frame, cur_line);
                let s = slot as usize;
                let av = match locals.get(s).and_then(|x| x.as_ref()) {
                    Some(v) => v.clone(),
                    None => {
                        let name = code
                            .local_names
                            .get(s)
                            .map(String::as_str)
                            .unwrap_or("<slot>");
                        raise_or_propagate!(raise_flow(
                            "UnboundLocalError",
                            format!(
                                "cannot access local variable '{name}' where it is not \
                                 associated with a value"
                            ),
                        ));
                    }
                };
                let bv = match const_value(code, b) {
                    Ok(v) => v,
                    Err(f) => break Err((cur_line, f)),
                };
                let v = hop!(fused_binop(av, bv, op));
                stack.push(v);
                pc += 1;
            }
            Instr::LoadFast2BinOp { a, b, op } => {
                sync_frame_line(frame, cur_line);
                let fetch = |slot: u16| -> Result<Value, Flow> {
                    let s = slot as usize;
                    match locals.get(s).and_then(|x| x.as_ref()) {
                        Some(v) => Ok(v.clone()),
                        None => {
                            let name = code
                                .local_names
                                .get(s)
                                .map(String::as_str)
                                .unwrap_or("<slot>");
                            Err(raise_flow(
                                "UnboundLocalError",
                                format!(
                                    "cannot access local variable '{name}' where it is not \
                                     associated with a value"
                                ),
                            ))
                        }
                    }
                };
                let av = match fetch(a) {
                    Ok(v) => v,
                    Err(f) => break Err((cur_line, f)),
                };
                let bv = match fetch(b) {
                    Ok(v) => v,
                    Err(f) => break Err((cur_line, f)),
                };
                let v = hop!(fused_binop(av, bv, op));
                stack.push(v);
                pc += 1;
            }
            Instr::UnaryOp(kind) => {
                sync_frame_line(frame, cur_line);
                let x = pop!();
                let v = hop!(crate::interp::eval_unary_pub(interp, unary_ir(kind), x));
                stack.push(v);
                pc += 1;
            }
            Instr::Compare(op) => {
                sync_frame_line(frame, cur_line);
                let n = stack.len();
                if n < 2 {
                    break 'dispatch Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode operand stack underflow"),
                    ));
                }
                // P09 dispatch floor: guarded smi ordering fast path. The
                // shared compare walk (compare_values_pub -> user_compare ->
                // 4 special_lookups + unpack closures) costs ~40ns even when
                // both operands are plain Smi ints — the guard IS the
                // semantics here: two raw Smi ints have no user slots, no
                // int-subclass payload, no bound-method identity; the
                // ordering answer is the machine comparison. Everything
                // else (bool, bigint, float, str, user objects) falls to
                // the SAME shared helper — no semantics forked, only the
                // already-special shape short-circuited.
                let op_ir = cmp_ir(op);
                {
                    let (a_ref, b_ref) = (&stack[n - 2], &stack[n - 1]);
                    if let Some(r) = fast_smi_compare(a_ref, op_ir, b_ref) {
                        stack.truncate(n - 2);
                        stack.push(Value::Bool(r));
                        pc += 1;
                        continue;
                    }
                    if let Some(r) = fast_identity_compare(a_ref, op_ir, b_ref) {
                        stack.truncate(n - 2);
                        stack.push(Value::Bool(r));
                        pc += 1;
                        continue;
                    }
                }
                let b = pop!();
                let a = pop!();
                // c028 (gh #578 gate finding): __eq__/__ne__ return the
                // SLOT'S RAW VALUE (the tree Expr::Compare arm pushes
                // user_compare_value's result unboxed — `1 == REq()` is
                // "reflected-eq", not True). compare_values_pub boolifies
                // via is_truthy, so Eq/NotEq route through the SAME
                // raw-value walk the tree uses; ordering ops keep the
                // bool contract (their slots are bool by definition).
                if matches!(op_ir, CmpOp::Eq | CmpOp::NotEq) {
                    if let Some(rv) = crate::interp::user_compare_value_pub(interp, op_ir, &a, &b) {
                        stack.push(rv?);
                        pc += 1;
                        continue;
                    }
                }
                let r = hop!(crate::interp::compare_values_pub(interp, &a, op_ir, &b));
                stack.push(Value::Bool(r));
                pc += 1;
            }
            Instr::AugOp { kind, sym } => {
                // The AugAssign arm's VALUE op (leaf 01-core/01): the shared
                // aug_binop_value — in-place __iX__ protocol + list += alias
                // mutation — the SAME body the tree-walker's Stmt::AugAssign
                // arm routes through. `sym` (+=, //...) is error-message
                // fidelity only; the dispatch key is `kind`.
                sync_frame_line(frame, cur_line);
                let _ = sym;
                let n = stack.len();
                if n < 2 {
                    break 'dispatch Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode operand stack underflow"),
                    ));
                }
                let op = bin_ir(kind);
                // Smi fast path: a iop b on two raw smis rebinds (immutable
                // value, no aliasing concern) — identical to aug_binop_value.
                let fast = fast_smi_binop(&stack[n - 2], op, &stack[n - 1]);
                if let Some(v) = fast {
                    stack.truncate(n - 2);
                    stack.push(v);
                    pc += 1;
                    continue;
                }
                let b = pop!();
                let a = pop!();
                let v = hop!(crate::interp::aug_binop_value(interp, op, &a, &b));
                stack.push(v);
                pc += 1;
            }

            // ---- attribute / subscript (instrument ops) --------------------
            Instr::LoadAttr { idx, site } => {
                sync_frame_line(frame, cur_line);
                let obj = pop!();
                let name = code
                    .names
                    .get(idx as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("<attr>");
                // INLINE CACHE (leaf fp-inlinecache): user-class receiver
                // reads (the c.x / c.m loop shape). The entry stamps the
                // receiver's class payload identity + type_version +
                // chain_surgery_version + names-dict epoch; a warm hit is
                // four stamp compares + the plan's direct answer. Primitive
                // receivers ride fast_bound_mint below (their method tables
                // are value-family constants — no class counter to stamp).
                let mut ic_answered = false;
                if let Some(t) = receiver_class_ref(&obj) {
                    let stamps = crate::ic::class_stamps(&t);
                    let plan_hit = ic.with_attrs(|attrs| {
                        debug_assert!((site as usize) < attrs.len(), "ic attr site OOB");
                        let e = &attrs[site as usize];
                        if !e.stamps_valid(stamps.0, stamps.1, stamps.2, stamps.3) {
                            return None;
                        }
                        Some((e.plan, e.owner_ptr, e.v.clone()))
                    });
                    if let Some((plan, owner_ptr, cached_v)) = plan_hit {
                        let e = AttrHitView {
                            plan,
                            owner_ptr,
                            v: cached_v,
                        };
                        match e.plan {
                            p if p == AttrPlan::InstDict as u8 => {
                                // Instance-dict supplies the name. The VALUE
                                // re-probes (one lock probe, no walk): the
                                // entry caches the class-level RESOLUTION
                                // (name answered by the instance dict under
                                // these class stamps), not the value — an
                                // `o.x = new` rebind re-reads correctly even
                                // though no class counter moved.
                                let v = match &obj {
                                    Value::Obj(o) => o
                                        .attrs
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .get(&Value::Str(PyString::new(name))),
                                    _ => None,
                                };
                                if let Some(v) = v {
                                    IC_ATTR_HITS.fetch_add(1, Ordering::Relaxed);
                                    stack.push(v);
                                    pc += 1;
                                    ic_answered = true;
                                }
                                // None = the name vanished from the attrs
                                // dict without a class-stamp change (a del
                                // route that bypasses the stamps — instance
                                // dict pops don't bump class counters). The
                                // cached CLASS resolution is now wrong: fall
                                // through to the slow path, which answers
                                // AttributeError or the class member — and
                                // the miss below REFILLS with the fresh
                                // plan (overwriting the stale entry).
                            }
                            p if p == AttrPlan::BindFunc as u8 => {
                                // The MRO supplies a plain function (the
                                // cached answer). Mint the BoundMethod
                                // FRESH per read (CPython identity pin:
                                // c.m is c.m is False — never cache the
                                // mint), with the DEFINING class as the
                                // method owner (zero-arg super() start,
                                // S-03-18). The entry stores the function
                                // Value + the defining class's Arc ptr;
                                // the stamps guarantee the class surface
                                // is unchanged, and the owner re-derives
                                // from the LIVE MRO (one scan answering
                                // only the owner — the function itself
                                // comes from the entry).
                                // `c.m = lambda: ..` shadows this class
                                // method with NO class-stamp movement:
                                // re-probe the live instance dict before
                                // minting a bound method from the cached fn.
                                if !instance_dict_has(&obj, name) && e.owner_ptr != 0 {
                                    let f = e.v.clone();
                                    let owner = t
                                        .lookup_with_owner(name)
                                        .map(|(_, o)| o)
                                        .filter(|o| Arc::as_ptr(o) as usize as u64 == e.owner_ptr);
                                    if let Some(owner_t) = owner {
                                        let bm = ap_obj::PyObject::with_self(
                                            ap_obj::ObjKind::BoundMethod,
                                            name.to_string(),
                                            obj.clone(),
                                        );
                                        *bm.func.lock().unwrap_or_else(|p| p.into_inner()) =
                                            Some(f);
                                        *bm.method_owner
                                            .lock()
                                            .unwrap_or_else(|p| p.into_inner()) =
                                            Some(std::sync::Arc::downgrade(&owner_t));
                                        IC_ATTR_HITS.fetch_add(1, Ordering::Relaxed);
                                        stack.push(Value::Obj(bm));
                                        pc += 1;
                                        ic_answered = true;
                                    }
                                    // Owner ptr drifted (stamps passed, so
                                    // unexpected — belt-and-braces): fall
                                    // through to the slow walk.
                                }
                            }
                            p if p == AttrPlan::ClassValue as u8 => {
                                // Plain class-dict member read off a CLASS
                                // receiver (C.member): value stable under
                                // the stamps. On an INSTANCE receiver this
                                // plan means the instance dict did not
                                // shadow it at fill time — `c.x = 42` moves
                                // no class stamp, so re-probe the live dict
                                // and fall through to the walk if shadowed.
                                if !instance_dict_has(&obj, name) {
                                    let v = e.v.clone();
                                    IC_ATTR_HITS.fetch_add(1, Ordering::Relaxed);
                                    stack.push(v);
                                    pc += 1;
                                    ic_answered = true;
                                }
                            }
                            _ => {} // unknown plan byte: re-walk
                        }
                    }
                }
                if ic_answered {
                    continue;
                }
                // FAST MINT (leaf 01-core/01): the per-iteration
                // `out.append`/`d.get` bound-method read. attr_get's deep
                // walk costs ~1.7us per mint; this guard covers the exact
                // (receiver-family, family-gated name) pairs the walk's
                // fast_eligible arm answers with `PyObject::with_self` —
                // same mint, minus the walk. Non-matching shapes fall to
                // the full attr_get (which owns ALL the fall-through
                // semantics — nothing here changes an answer, only the
                // route).
                if let Some(v) = fast_bound_mint(&obj, name) {
                    stack.push(v);
                    pc += 1;
                    continue;
                }
                match crate::interp::attr_get_public(interp, &obj, name) {
                    Ok(Some(v)) => {
                        // FILL (miss arm): classify the answer the slow
                        // path produced and record the plan + stamps. Only
                        // sound-with-stamps shapes record; everything else
                        // (descriptors, properties, __getattr__ answers,
                        // dynamic surfaces) stays uncached — Slow = the
                        // slot stays empty and every read re-walks.
                        ic_attr_fill(&ic, site, &obj, name, &v);
                        stack.push(v);
                    }
                    Ok(None) => {
                        // T5-modattr diagnosis: name the exact receiver when
                        // a __module__ read misses on the bytecode path.
                        if std::env::var_os("APX_CE_TRACE").is_some() && name == "__module__" {
                            if let Value::Obj(to) = &obj {
                                eprintln!(
                                    "[t5on] BC-ATTR-MISS kind={:?} obj_name={} attr={} display={}",
                                    to.kind,
                                    to.name,
                                    name,
                                    crate::classes::display_type_name(&obj)
                                );
                            } else {
                                eprintln!(
                                    "[t5on] BC-ATTR-MISS non-obj obj={:?} attr={}",
                                    obj, name
                                );
                            }
                        }
                        // CPython 3.14 wording: a module receiver says
                        // `module 'x' has no attribute 'y'` (issue #8 family;
                        // V070's pin); a CLASS receiver says
                        // `type object 'C' has no attribute 'y'` and
                        // suggests a close attr (`... Did you mean:
                        // '__delattr__'?` — the CPython _PyErr_Display
                        // suggestion scan over dir(type)). Everything else
                        // keeps the type-name form.
                        let msg = match &obj {
                            Value::Obj(mo) if mo.kind == ap_obj::ObjKind::Module => {
                                format!("module '{}' has no attribute '{}'", mo.name, name)
                            }
                            Value::Obj(co)
                                if co.kind == ap_obj::ObjKind::UserClass
                                    || co.kind == ap_obj::ObjKind::Type =>
                            {
                                let cn = crate::classes::type_miss_name(&co.name);
                                // CPython's suggestion: the closest name in
                                // dir(type) by edit distance <= 2 (a fixed
                                // scan; the miss site can't run python).
                                const TYPE_DIR: [&str; 8] = [
                                    "__delattr__",
                                    "__getattribute__",
                                    "__setattr__",
                                    "__init_subclass__",
                                    "__subclasses__",
                                    "mro",
                                    "__basicsize__",
                                    "__flags__",
                                ];
                                let sugg = TYPE_DIR
                                    .iter()
                                    .find(|s| crate::methods::lev_lte(name, s, 1 + name.len() / 3))
                                    .map(|s| format!(". Did you mean: '{s}'?"))
                                    .unwrap_or_default();
                                format!("type object '{cn}' has no attribute '{name}'{sugg}")
                            }
                            _ => format!(
                                "'{}' object has no attribute '{}'",
                                crate::classes::display_type_name(&obj),
                                name
                            ),
                        };
                        raise_or_propagate!(raise_flow("AttributeError", msg));
                    }
                    Err(f) => raise_or_propagate!(f),
                }
                pc += 1;
            }
            Instr::Subscript => {
                sync_frame_line(frame, cur_line);
                let k = pop!();
                let o = pop!();
                // gh #358 F-C: the (Dict, Smi) inline arm — the p09
                // getitem shape's hot route. `methods::subscript_get`'s
                // Dict arm does: subscript_key (discarded for Dict),
                // ops::hash (the smi identity: |v| <= 2^59 < the 2^61-1
                // identity band, hash(v)==v except -1 -> -2 — the exact
                // dict.rs `smi_hash_is` constant), a NaN-key scan (the
                // key is an Int — never taken), then `get_hashed`. This
                // arm skips straight to `get_hashed` with the identity
                // hash and raises the identical ExceptionValue the Dict
                // arm builds on a miss (byte-exact KeyError text),
                // routing through raise_or_propagate! like the other
                // inline arms (same handler-table walk `hop!` does).
                // Every other receiver/key shape falls through to the
                // generic hop UNCHANGED. Kill-switch (APX_DICT_SMI_TERMINAL
                // shared with the dict.rs D2 terminal — turning the
                // terminal off makes get_hashed run its generic body
                // verbatim; a separate knob is unnecessary because the
                // ONLY semantic delta here is "skip the redundant hash",
                // and the hash-identity claim is owned by smi_hash_is).
                if let (Value::Dict(d), Value::Int(Int::Smi(kv))) = (&o, &k) {
                    let h = if *kv == -1 { -2i64 } else { *kv } as u64;
                    match d.get_hashed(&k, h) {
                        Some(v) => {
                            stack.push(v);
                            pc += 1;
                            continue 'dispatch;
                        }
                        None => {
                            raise_or_propagate!(Flow::Raise(ExceptionValue::new(
                                "KeyError",
                                vec![k.clone()],
                            )));
                        }
                    }
                }
                // gh #358 dict-floor A1: the (Dict, i64-band Int) inline arm
                // — the p09 getitem shape's Big-key route. The Smi arm above
                // declines Int::Big keys (~7/8 of the p09 key domain: values
                // in [2^59, 2^62)); they fell to the generic
                // `subscript_get` hop: a discarded `subscript_key` Key mint,
                // the full `ops::hash` dispatch, then `read_with_replay`'s
                // `probe_safe` whose (Int, Int) candidate compare clones
                // the Int and DEEP-clones a BigUint per probe step
                // (`as_int` -> `eq_int` -> `cmp_int` -> `to_big`).
                // `get_i64_raw_arm` (the PC-s1 terminal the JIT seam
                // already rides) answers the SAME verdict with pure payload
                // arithmetic: to_i64 exact both sides, no clone, no Key
                // mint, one bounded try_lock. Semantics: an Int key is
                // always hashable (hash cannot fail — no unhashable
                // TypeError path to reproduce); the hash rides the exact
                // `hash_i64` band logic (identity |x| < 2^61-1 with -1 ->
                // -2, modular beyond — equal ints have equal hashes, the
                // table invariant); hit = stored value verbatim; DEFINITIVE
                // miss (EMPTY-terminated recurrence) = the identical
                // KeyError ExceptionValue the Smi arm raises above
                // (byte-exact payload: the key object itself); ABSTAIN
                // (Bool/Float/Obj entry class per #172/#175, kill-switch
                // off, or a contended try_lock) = fall through to the
                // generic hop UNCHANGED (the pre-lane behavior — never a
                // wrong answer). Kill-switch APX_DICT_BC_I64=0 disables
                // this arm only (separate from APX_DICT_SMI_TERMINAL so
                // the bytecode widening A/Bs alone).
                if bc_i64_arm_enabled() {
                    if let (Value::Dict(d), Value::Int(big)) = (&o, &k) {
                        if let Some(raw) = big.to_i64() {
                            if raw < ap_obj::int::SMI_MIN || raw > ap_obj::int::SMI_MAX {
                                let h = ap_obj::hash::hash_i64(raw) as u64;
                                match d.get_i64_raw_arm(raw, h) {
                                    Ok(Some(v)) => {
                                        stack.push(v);
                                        pc += 1;
                                        continue 'dispatch;
                                    }
                                    Ok(None) => {
                                        raise_or_propagate!(Flow::Raise(ExceptionValue::new(
                                            "KeyError",
                                            vec![k.clone()]
                                        )));
                                    }
                                    Err(()) => {}
                                }
                            }
                        }
                    }
                }
                let v = hop!(crate::methods::subscript_get(&o, &k));
                stack.push(v);
                pc += 1;
            }
            Instr::StoreSubscript => {
                // Lowerer layout (lower_store_target, Subscript arm): Assign
                // pushed the VALUE first, then obj, then key — so TOS=key,
                // TOS-1=obj, TOS-2=value. Map to subscript_set(obj, key, value).
                let key = pop!();
                let obj = pop!();
                let value = pop!();
                hop!(crate::methods::subscript_set(&obj, &key, value));
                pc += 1;
            }
            Instr::StoreAttr { idx } => {
                // `obj.attr = v` (leaf 02-calls): Assign pushed the VALUE
                // first, then the obj expr — TOS=obj, TOS-1=value. The
                // tree-walker's exact route (classes::attr_set_protocol —
                // user __setattr__ / descriptor / cell semantics).
                sync_frame_line(frame, cur_line);
                let obj = pop!();
                let value = pop!();
                let name = code
                    .names
                    .get(idx as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("<attr>");
                hop!(crate::classes::attr_set_protocol(interp, &obj, name, value));
                pc += 1;
            }

            // ---- calls (correct-but-slow: through call_value, like the
            // tree-walker; the frame line is the CALL instrument's line for
            // the callee's whole execution — s016 contract) -----------------
            Instr::CallFunction { argc, .. } => {
                sync_frame_line(frame, cur_line);
                let argc = argc as usize;
                if stack.len() < argc + 1 {
                    break Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode call stack underflow"),
                    ));
                }
                let args = stack.split_off(stack.len() - argc);
                let callee = pop!();
                // (The leaf's BoundMethod fast arms were folded into the
                // fused LoadAttrCall opcode — `obj.method(x)` shapes never
                // mint a BoundMethod now. A BoundMethod VALUE reaching
                // CallFunction is the rare first-class route (hoisted
                // `ap = out.append`) and rides call_value unchanged.)
                let v = hop!(crate::interp::call_value_frame_pub(
                    interp,
                    frame,
                    &callee,
                    &args,
                    &[]
                ));
                stack.push(v);
                pc += 1;
            }

            Instr::CallFunctionKw {
                argc,
                kw_first,
                n_kw,
                ..
            } => {
                // Kwarg'd call (leaf 02-calls): the binding is call_value's
                // kwargs slice — the tree-walker's exact machinery
                // (defaults/kw-only/**kwargs binding all live there). Stack:
                // callee, argc positionals, n_kw kwarg VALUES (in
                // names[kw_first..] order), callee on top.
                sync_frame_line(frame, cur_line);
                let argc = argc as usize;
                let n_kw = n_kw as usize;
                if stack.len() < argc + n_kw + 1 {
                    break Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode call stack underflow"),
                    ));
                }
                // Pop the n_kw VALUES first (top-down = LAST kwarg first),
                // reverse to push order, THEN zip with names[kw_first..] —
                // pairing during the pops would hand the LAST value to the
                // FIRST name.
                let mut kvals: Vec<Value> = Vec::with_capacity(n_kw);
                for _ in 0..n_kw {
                    kvals.push(stack.pop().expect("kwarg value checked above"));
                }
                kvals.reverse();
                let mut kwargs: Vec<(String, Value)> = Vec::with_capacity(n_kw);
                for (i, v) in kvals.into_iter().enumerate() {
                    let name = code
                        .names
                        .get(kw_first as usize + i)
                        .cloned()
                        .unwrap_or_else(|| "<kw>".to_string());
                    kwargs.push((name, v));
                }
                let args = stack.split_off(stack.len() - argc);
                let callee = pop!();
                let v = hop!(crate::interp::call_value_frame_pub(
                    interp, frame, &callee, &args, &kwargs
                ));
                stack.push(v);
                pc += 1;
            }

            Instr::LoadAttrCall { idx, argc, site } => {
                // FUSED method call (leaf 01-core/01). Stack: receiver,
                // then args. Semantics = attr_get + call_value EXACTLY;
                // the fast arms below are pure routing shortcuts for the
                // shapes methods::call_method answers natively. Any other
                // shape mints the BoundMethod through attr_get_public and
                // calls it through call_value_frame_pub — the identical
                // two-opcode semantics, one opcode.
                sync_frame_line(frame, cur_line);
                let argc = argc as usize;
                if stack.len() < argc + 1 {
                    break Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode call stack underflow"),
                    ));
                }
                let args = stack.split_off(stack.len() - argc);
                let recv = pop!();
                let name = code
                    .names
                    .get(idx as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("<attr>");
                // INLINE CACHE (leaf fp-inlinecache): the (receiver tag,
                // name, argc) -> dispatcher decision memoizes here. The
                // key re-derives from the live stack receiver each hit
                // (value-family tags are constants — no mutation, no
                // version stamp needed); the entry saves only the
                // tag/classification work on the slow shapes.
                let recv_tag: Option<&'static str> = tag_of(&recv);
                let cached_plan = ic
                    .with_calls(|calls| {
                        debug_assert!((site as usize) < calls.len(), "ic call site OOB");
                        calls[site as usize].is_hit(argc as u16)
                    })
                    .map(|p| {
                        (
                            p == CallPlan::PrimValues as u8,
                            p == CallPlan::CallMethod as u8,
                        )
                    });
                let fast: Option<Result<Value, Flow>> = match (&recv, name) {
                    (Value::List(l), "append") if argc == 1 => {
                        l.append(args[0].clone());
                        Some(Ok(Value::None))
                    }
                    // PyDict::get returns Option<Value>; a missing key is
                    // Value::None — the same answer call_method's dict arm
                    // gives. gh #266: via the raise-carrying shared
                    // terminal — an unhashable key raises the dict-key
                    // TypeError (the raw Dict::get swallow answered None).
                    (Value::Dict(d), "get") if argc == 1 => {
                        Some(crate::methods::dict_get_terminal(d, &args[0], &Value::None))
                    }
                    (Value::Set(s), "add") if argc == 1 => {
                        // gh #569 family 7: a USER-INSTANCE element hashes
                        // through the product __hash__ consult first (the
                        // fast arm skipped it; CPython raises the set-element
                        // TypeError before insert).
                        let elem = args[0].clone();
                        if matches!(&elem, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance)
                        {
                            if let Some(iv) = crate::builtins_modules::current_interp() {
                                match crate::interp::user_hash_pub(&iv, &elem) {
                                    Some(Ok(_)) => {}
                                    Some(Err(Flow::Raise(e))) => {
                                        let inner = e.args.first().and_then(|v| match v {
                                            ap_obj::Value::Str(s) => Some(
                                                s.as_str()
                                                    .trim_start_matches("unhashable type: '")
                                                    .trim_end_matches('\'')
                                                    .to_string(),
                                            ),
                                            _ => None,
                                        });
                                        if e.class == "TypeError" {
                                            if let Some(inner) = inner {
                                                return Err(raise_flow(
                                                    "TypeError",
                                                    format!(
                                                        "cannot use '{}' as a set element (unhashable type: '{}')",
                                                        inner, inner
                                                    ),
                                                ));
                                            }
                                        }
                                        return Err(Flow::Raise(e));
                                    }
                                    Some(Err(other)) => {
                                        // fp-exceptions: this fast arm runs
                                        // inside run_frame (Result<Option,
                                        // Flow>) — return the Flow directly.
                                        return Err(other);
                                    }
                                    None => {}
                                }
                            }
                        }
                        match s.add(elem) {
                            Ok(()) => Some(Ok(Value::None)),
                            Err(e) => Some(Err(Flow::from_py(e))),
                        }
                    }
                    _ => None,
                };
                if let Some(r) = fast {
                    match r {
                        Ok(v) => {
                            stack.push(v);
                            pc += 1;
                            continue;
                        }
                        // fp-exceptions: an INLINE-CONSTRUCTED raise must
                        // reach the exception table like the helper raises
                        // do (raise_or_propagate) — a direct `break` would
                        // skip the handler arc and unwind past an enclosing
                        // try (gh #266 bytecode-arm regression).
                        Err(f) => raise_or_propagate!(f),
                    }
                }
                // PRIMITIVE-RECEIVER DIRECT DISPATCH (leaf fp-calls): str/
                // bytes/int/float/tuple/list/dict/set receivers whose method
                // is in the native value surface ride call_builtin_values
                // DIRECTLY (receiver as args[0]) — skipping the attr walk +
                // fresh BoundMethod mint (~1.5us) the generic route pays per
                // call. The (tag, name) existence gate is the SAME table the
                // mint path consults, and call_builtin_values is the exact
                // dispatcher the minted dotted marker routes to — semantics
                // single-sourced, only the mint intermediate is bypassed.
                // Uncovered shapes (user receivers, dunders, module attrs)
                // fall to the mint route below unchanged.
                let via_call_method = matches!(
                    name,
                    "upper"
                        | "lower"
                        | "join"
                        | "format"
                        | "partition"
                        | "encode"
                        | "translate"
                        | "__len__"
                );
                // The cached decision short-circuits the tag-match +
                // table-exists probes; the dispatcher call itself is
                // identical (the cache never answers, only routes).
                let try_call_method = match cached_plan {
                    Some((_, cm)) => cm,
                    None => recv_tag.is_some() && via_call_method,
                };
                let try_values = match cached_plan {
                    Some((pv, _)) => pv,
                    None => match recv_tag {
                        Some(tag) => {
                            !via_call_method
                                && crate::builtins_modules::builtin_value_method_exists_pub(
                                    tag, name,
                                )
                        }
                        None => false,
                    },
                };
                if try_call_method {
                    let r = match crate::builtins_modules::current_interp() {
                        Some(i) => crate::methods::call_method(&i, &recv, name, &args),
                        None => None,
                    };
                    match r {
                        Some(Ok(v)) => {
                            if cached_plan.is_none() {
                                ic_call_fill(&ic, site, argc as u16, CallPlan::CallMethod);
                            }
                            stack.push(v);
                            pc += 1;
                            continue;
                        }
                        // fp-exceptions: same raise_or_propagate contract as
                        // the fast arms above — call_method's (Dict, "get")
                        // arm now raises the gh #266 dict-key TypeError and
                        // an inline `break` would unwind past an enclosing
                        // try instead of finding the handler.
                        Some(Err(f)) => raise_or_propagate!(f),
                        // call_method answered None = name unknown on
                        // this receiver. NOT always an AttributeError:
                        // e.g. dict.set_int_max_str_digits-style marker
                        // arms return None for shape mismatches. Fall
                        // through to the generic mint route, whose
                        // attr_get owns the full AttributeError/None
                        // semantics.
                        None => {}
                    }
                } else if try_values {
                    // The call_builtin_values table (pystr.startswith,
                    // pybytes.split, pyint.bit_length, ...). Receiver
                    // first — call_builtin_values treats args[0] as recv.
                    let Some(i) = crate::builtins_modules::current_interp() else {
                        break Err((
                            cur_line,
                            raise_flow("RuntimeError", "no interpreter on this thread"),
                        ));
                    };
                    let _ = &i;
                    let mut a2: Vec<Value> = Vec::with_capacity(argc + 1);
                    a2.push(recv.clone());
                    a2.extend_from_slice(&args);
                    match crate::builtins_modules::call_builtin_values(
                        tag_of(&recv).unwrap_or(""),
                        name,
                        &a2,
                        &[],
                    ) {
                        Some(Ok(v)) => {
                            if cached_plan.is_none() {
                                ic_call_fill(&ic, site, argc as u16, CallPlan::PrimValues);
                            }
                            stack.push(v);
                            pc += 1;
                            continue;
                        }
                        // fp-exceptions: same raise_or_propagate contract —
                        // the table arms can raise (gh #266's dict-key
                        // TypeError rides here once the IC has pinned
                        // PrimValues for a d.get site).
                        Some(Err(f)) => raise_or_propagate!(f),
                        // Table claims the name but no arm answered
                        // (marker/subclass shapes) — fall to the generic
                        // route, identical semantics.
                        None => {}
                    }
                }
                // FALLBACK: mint through the walk + call (two-opcode shape).
                let callee = match crate::interp::attr_get_public(interp, &recv, name) {
                    Ok(Some(v)) => v,
                    Ok(None) => {
                        let msg = match &recv {
                            Value::Obj(mo) if mo.kind == ap_obj::ObjKind::Module => {
                                format!("module '{}' has no attribute '{}'", mo.name, name)
                            }
                            _ => format!(
                                "'{}' object has no attribute '{}'",
                                crate::classes::display_type_name(&recv),
                                name
                            ),
                        };
                        raise_or_propagate!(raise_flow("AttributeError", msg));
                    }
                    Err(f) => raise_or_propagate!(f),
                };
                let v = hop!(crate::interp::call_value_frame_pub(
                    interp,
                    frame,
                    &callee,
                    &args,
                    &[]
                ));
                stack.push(v);
                pc += 1;
            }

            // ---- displays ----------------------------------------------------
            Instr::BuildTuple(count) => {
                let items = match take_many(&mut stack, count as usize) {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode build stack underflow"),
                        ));
                    }
                };
                stack.push(Value::Tuple(Gc::new(Tuple(items))));
                pc += 1;
            }
            Instr::BuildList(count) => {
                let items = match take_many(&mut stack, count as usize) {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode build stack underflow"),
                        ));
                    }
                };
                stack.push(Value::List(PyList::from_vec(items)));
                pc += 1;
            }
            Instr::BuildDict(count) => {
                let items = match take_many(&mut stack, (count as usize) * 2) {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode build stack underflow"),
                        ));
                    }
                };
                // TIER-ROUTE R2 (gh #358/#359, owner ruling): the display
                // build routes through the FB2 bulk face — pairs buffer
                // with ONE hash per key (`PyDict::hash_key`, the exact
                // function the per-pair `set` ran internally), then flush
                // through `insert_many_hashed` (one lock, one
                // entries.reserve, one epoch bump; first-key-kept +
                // dup-overwrite + insertion order = the landed S-01-21/23
                // contract). Byte-exactness: an unhashable key raises the
                // V043 TypeError here exactly where the per-pair loop's
                // `set` raised it (at that element; all keys/values are
                // already fully evaluated BEFORE BuildDict pops them, so
                // no user code can observe the buffer-vs-store ordering);
                // `first_unhashable_type` names the tuple member the
                // generic probe names. Kill-switch
                // APX_DICT_ROUTE_BULKBUILD=0 reverts to the verbatim
                // per-pair loop (byte-identical A/B).
                if bc_route_bulkbuild_enabled() {
                    let mut pairs: Vec<(Value, Value, i64)> = Vec::with_capacity(count as usize);
                    let mut hash_err: Option<ExceptionValue> = None;
                    for pair in items.chunks(2) {
                        // gh #635: display keys hash through the product
                        // consult (see bc_display_key_hash) — the same face
                        // every lookup route uses.
                        match crate::builtins_modules::current_interp()
                            .map(|iv| bc_display_key_hash(&iv, &pair[0]))
                            .unwrap_or_else(|| {
                                ap_obj::dict::PyDict::hash_key(&pair[0])
                                    .map_err(ExceptionValue::from_py)
                            }) {
                            Ok(h) => pairs.push((pair[0].clone(), pair[1].clone(), h)),
                            Err(_) => {
                                // V043 text owned here, identical to the
                                // tree display's mint (key_type_name for
                                // the bytearray face).
                                let k = &pair[0];
                                let ktn = crate::methods::key_type_name(k);
                                let inner = if let Value::Tuple(t) = k {
                                    crate::methods::first_unhashable_type(k).unwrap_or_else(|| {
                                        t.0.first()
                                            .map(|e| crate::methods::key_type_name(e))
                                            .unwrap_or_else(|| ktn.clone())
                                    })
                                } else {
                                    ktn.clone()
                                };
                                hash_err = Some(ExceptionValue::msg(
                                    "TypeError",
                                    format!(
                                        "cannot use '{}' as a dict key (unhashable type: '{}')",
                                        ktn, inner
                                    ),
                                ));
                                break;
                            }
                        }
                    }
                    if let Some(e) = hash_err {
                        raise_or_propagate!(Flow::Raise(e));
                    }
                    let dict = ap_obj::dict::PyDict::new();
                    dict.insert_many_hashed(pairs);
                    stack.push(Value::Dict(dict));
                    pc += 1;
                    continue 'dispatch;
                }
                let dict = ap_obj::dict::PyDict::new();
                // Items are in push order: key, value, key, value, ...
                for pair in items.chunks(2) {
                    // gh #635: the per-pair fallback keeps the same
                    // product-consult face as the bulk route above.
                    let h = match crate::builtins_modules::current_interp() {
                        Some(iv) => bc_display_key_hash(&iv, &pair[0]),
                        None => ap_obj::dict::PyDict::hash_key(&pair[0])
                            .map_err(ExceptionValue::from_py),
                    };
                    match h {
                        Ok(h) => dict.set_hashed(pair[0].clone(), pair[1].clone(), h as u64),
                        Err(e) => {
                            // gh #636 follow-up (a4_bytearray regression,
                            // same unified dictobject.c rule as the
                            // tree-tier mint in interp.rs): ANY TypeError
                            // from the hash face wraps as
                            // "cannot use '<keytype>' as a dict key
                            // (<original message>)" — a natively
                            // unhashable key's message is already
                            // "unhashable type: 'X'" so the wrap reproduces
                            // the V043 text byte-exactly, and a user
                            // __hash__ raising TypeError('boom') wraps as
                            // "(boom)". Non-TypeError propagates raw.
                            let k = &pair[0];
                            let raw_msg = e.py_str().unwrap_or_default();
                            if e.class != "TypeError" {
                                hop!(Err(Flow::Raise(e)));
                            }
                            let ktn = match k {
                                // CPython wraps with the key's RUNTIME class
                                // name (same oracle rule as the tree-tier
                                // mint in interp.rs).
                                Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
                                    o.name.clone()
                                }
                                _ => crate::methods::key_type_name(k),
                            };
                            // The raw hash-face message IS the oracle inner
                            // text verbatim (see interp.rs dict mint).
                            hop!(Err(Flow::Raise(ExceptionValue::msg(
                                "TypeError",
                                format!("cannot use '{}' as a dict key ({})", ktn, raw_msg),
                            ))));
                        }
                    }
                }
                stack.push(Value::Dict(dict));
                pc += 1;
            }
            Instr::BuildSet(count) => {
                let items = match take_many(&mut stack, count as usize) {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode build stack underflow"),
                        ));
                    }
                };
                let set = ap_obj::dict::PySet::new();
                for it in items {
                    hop!(set.add(it).map_err(Flow::from_py));
                }
                stack.push(Value::Set(set));
                pc += 1;
            }

            // ---- control flow (jump targets are instruction indices;
            // the lowerer emits no jumps this leaf — defensive coverage for
            // 01-core) -------------------------------------------------------
            Instr::Jump(t) => {
                pc = t as usize;
            }
            Instr::JumpIfFalse(t) => {
                let v = pop!();
                let b = match fast_truthy(&v) {
                    Some(b) => b,
                    None => hop!(crate::interp::truthy_public(interp, &v)),
                };
                pc = if b { pc + 1 } else { t as usize };
            }
            Instr::JumpIfTrue(t) => {
                let v = pop!();
                let b = match fast_truthy(&v) {
                    Some(b) => b,
                    None => hop!(crate::interp::truthy_public(interp, &v)),
                };
                pc = if b { t as usize } else { pc + 1 };
            }
            Instr::JumpIfFalseOrPop(t) => {
                // CPython JUMP_IF_FALSE_OR_POP: falsy TOS is the RESULT —
                // jump KEEPING it; truthy TOS is discarded and the next
                // operand evaluates. (Value rule: `a and b` yields a when
                // a is falsy.)
                let v = match stack.last().cloned() {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode operand stack underflow"),
                        ));
                    }
                };
                let b = match fast_truthy(&v) {
                    Some(b) => b,
                    None => hop!(crate::interp::truthy_public(interp, &v)),
                };
                if b {
                    stack.pop();
                    pc += 1;
                } else {
                    pc = t as usize;
                }
            }
            Instr::JumpIfTrueOrPop(t) => {
                // CPython JUMP_IF_TRUE_OR_POP: truthy TOS is the RESULT —
                // jump KEEPING it; falsy TOS is discarded.
                let v = match stack.last().cloned() {
                    Some(v) => v,
                    None => {
                        break 'dispatch Err((
                            cur_line,
                            raise_flow("SystemError", "bytecode operand stack underflow"),
                        ));
                    }
                };
                let b = match fast_truthy(&v) {
                    Some(b) => b,
                    None => hop!(crate::interp::truthy_public(interp, &v)),
                };
                if b {
                    pc = t as usize;
                } else {
                    stack.pop();
                    pc += 1;
                }
            }
            Instr::GetIter => {
                // iter(TOS) — register through the tree-walker's Stmt::For
                // entry (same registration surface, same iterator table).
                let o = pop!();
                // gh #254: mirror the tree tier's 2e49ca26 guard — the
                // registration is TRACKED: `aliased` is true when the id
                // ALIASES a pre-existing iterator object the user still
                // holds (register_iter resolved the object's own gen_id
                // instead of minting a fresh wrapper). Only a FRESH id may
                // join the frame-exit prune list below: a fresh id is
                // unreachable from user code (the iterable was consumed
                // inline), so removing it at frame exit is observable to
                // nobody — while an ALIASED id models the user's iterator
                // object, and CPython keeps that object live + resumable
                // (and sticky-poisoned after a mid-loop mutation) after the
                // frame returns. Pruning it here made the caller's later
                // next(it) answer a FRESH EMPTY Seq (silent StopIteration)
                // instead of resuming — the issue's exact cross-frame
                // symptom (same-frame loops were never affected: the prune
                // fires only at frame exit). Generator ids (odd) stay
                // excluded — their lifecycle is the generator protocol's.
                let (id, aliased) = match crate::interp::register_iter_tracked_pub(interp, &o) {
                    Ok(pair) => pair,
                    Err(f) => break Err((cur_line, f)),
                };
                // Frame-exit prune list (G1 discipline: a break out of the
                // loop must not pin the registered iterator). Odd ids are
                // the generator-protocol space — never pruned here — and
                // ALIASED ids are the user's own iterator object (gh #254):
                // neither may join the frame-exit prune.
                if id % 2 == 0 && !aliased {
                    frame_iter_ids.push(id);
                }
                // Park the handle for ForNext's cache (even ids only; the
                // registry lookup under the table lock happens once here).
                cached_it = if id % 2 == 0 {
                    interp
                        .iterators
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&id)
                        .map(|it| it.clone())
                } else {
                    None
                };
                let obj = ap_obj::PyObject::new(ap_obj::ObjKind::Iterator, "iterator");
                *obj.gen_id.lock().unwrap_or_else(|p| p.into_inner()) = Some(id);
                // P09: seed the ForNext address cache. This wrapper is the
                // handle ForNext peeks; seeding here makes the loop's FIRST
                // step already mutex-free (no peek-lock needed to validate).
                cached_handle_addr = ap_obj::value::addr_of(&obj);
                stack.push(Value::Obj(obj));
                pc += 1;
            }
            Instr::ForNext(t) => {
                // CPython FOR_ITER shape: the iterator handle STAYS on the
                // stack (peek, not pop) — the next back-edge iteration
                // re-reads it; exhaustion pops it and jumps to the exit.
                //
                // FAST PATH (leaf 01-core/01): the overwhelmingly common
                // pull is an even-id table iterator whose state is one of
                // the simple cursors. That pull needs NO CallFn probe (the
                // CALLFN_ITER_EXISTS gate stays false for plain loops), NO
                // generators-table probe (even id), and NO prune scan —
                // inline the cursor arms and take the mutex once. Any other
                // state (generator, CallFn, dict, zip...) routes through
                // pull_iter_pub unchanged.
                let n = stack.len();
                if n == 0 {
                    break 'dispatch Err((
                        cur_line,
                        raise_flow("SystemError", "bytecode operand stack underflow"),
                    ));
                }
                // P09 dispatch floor: validate the handle cache by payload
                // ADDRESS (one pointer compare) instead of taking the
                // gen_id Mutex twice per step (the old peek + cached_ok
                // re-read locked the same mutex for one value twice).
                // Soundness: gen_id is only ever WRITTEN at handle-mint
                // sites (never reassigned on a live handle), ids are
                // monotone and never recycled, and the operand stack holds
                // a strong Gc to the wrapper for the whole loop — so the
                // payload address is a stable, unique identity.
                let addr_hit = match (&cached_it, &stack[n - 1]) {
                    (Some(it), Value::Obj(o)) => {
                        cached_handle_addr != 0
                            && ap_obj::value::addr_of(o) == cached_handle_addr
                            && it.table_id.get().is_some()
                    }
                    _ => false,
                };
                if !addr_hit {
                    // Miss: the peeked handle is NOT the wrapper this cache
                    // was seeded from (nested loop resumed, or a handle that
                    // did not come from this frame's GetIter). Invalidate —
                    // a dropped wrapper's payload address can be recycled by
                    // the allocator, so a stale address must never answer a
                    // later foreign handle (the old gen_id compare caught
                    // this; the invalidate is the address-check's twin).
                    cached_handle_addr = 0;
                }
                let id = if addr_hit {
                    // Mutex-free: the id rides the cached handle's table_id.
                    cached_it
                        .as_ref()
                        .expect("addr_hit implies cached_it")
                        .table_id
                        .get()
                } else {
                    match &stack[n - 1] {
                        Value::Obj(o) => *o.gen_id.lock().unwrap_or_else(|p| p.into_inner()),
                        _ => None,
                    }
                };
                let Some(id) = id else {
                    break Err((
                        cur_line,
                        raise_flow("TypeError", "'NoneType' object is not an iterator"),
                    ));
                };
                // Inline even-id cursor pull; odd ids (generators) and any
                // non-cursor state go through the full pull_iter_pub.
                let mut fast: Option<Option<Value>> = None;
                if id % 2 == 0 {
                    // Handle-cache hit: GetIter parked the Arc<PyIterator>
                    // right after registering it. P09: the ADDRESS check
                    // above already proved the peeked handle IS the cached
                    // iterator's wrapper (ids are never reassigned on a
                    // live handle), so no gen_id Mutex re-read here.
                    let cached_ok = addr_hit;
                    if cached_ok {
                        let it = cached_it.as_ref().unwrap();
                        let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                        match &mut *st {
                            IterState::Seq(items, cur) => {
                                fast = Some(if *cur < items.len() {
                                    let v = items[*cur].clone();
                                    *cur += 1;
                                    Some(v)
                                } else {
                                    None
                                });
                            }
                            IterState::SharedList(l, cur) => {
                                let v = l.get(*cur);
                                if v.is_some() {
                                    *cur += 1;
                                }
                                fast = Some(v);
                            }
                            IterState::SharedTuple(tup, cur) => {
                                fast = Some(if *cur < tup.0.len() {
                                    let v = tup.0[*cur].clone();
                                    *cur += 1;
                                    Some(v)
                                } else {
                                    None
                                });
                            }
                            IterState::Range {
                                cur, stop, step, ..
                            } => {
                                let cont = if *step >= 0 {
                                    *cur < *stop
                                } else {
                                    *cur > *stop
                                };
                                fast = Some(if cont {
                                    let v = *cur;
                                    // #176: same checked-advance as
                                    // crate::iter::PyIterator::next — on
                                    // overflow the true next value has passed
                                    // every i64-representable stop, so end the
                                    // iteration (CPython-exact; see the domain
                                    // argument in iter.rs's Range arm).
                                    let next = match cur.checked_add(*step) {
                                        Some(next) => next,
                                        None => {
                                            if *step >= 0 {
                                                i64::MAX
                                            } else {
                                                i64::MIN
                                            }
                                        }
                                    };
                                    *cur = next;
                                    // gh #261: the T121 lock-free tier-0 pull
                                    // answers from the range_cursor ATOMIC —
                                    // any pull not taken through this Mutex
                                    // arm (mixed next()/tier switch) would
                                    // otherwise re-yield from a stale mirror.
                                    // Keep it in sync with the advanced cur.
                                    it.range_cursor
                                        .store(next, std::sync::atomic::Ordering::Relaxed);
                                    Some(Value::Int(Int::Smi(v)))
                                } else {
                                    None
                                });
                            }
                            // D1: epoch-validated live pull; a size-change
                            // rejection parks the sticky marker + answers
                            // None (converted to the CPython RuntimeError
                            // right below, at the pulled match).
                            IterState::DictCursor(d, cur) => match d.next_key(cur) {
                                Ok(v) => fast = Some(v),
                                Err(_) => {
                                    it.dict_error.set(true);
                                    fast = Some(None);
                                }
                            },
                            IterState::StrChars(st, cur) => {
                                // Issue #180: iterate the WTF-8 BYTES like the
                                // tree-tier twin (iter.rs StrChars) — st.as_str()
                                // panics by contract (B2/F1 fence) on a lone
                                // surrogate, which made `for ch in s` abort the
                                // process under bytecode while the tree walk
                                // yielded the surrogate as one element.
                                // decode_at advances by the real sequence width,
                                // so the byte cursor stays code-point aligned;
                                // the non-surrogate construction is
                                // byte-identical to the old as_str() path.
                                let b = st.as_bytes();
                                if *cur < b.len() {
                                    let (cp, n) = ap_obj::wtf8::decode_at(b, *cur)
                                        .unwrap_or((0xFFFD, b.len() - *cur));
                                    *cur += n;
                                    fast = Some(Some(Value::Str(match char::from_u32(cp) {
                                        // Ordinary code point: the pre-B2/F1
                                        // construction (single-char String).
                                        Some(c) => PyString::new(c.to_string()),
                                        // Lone surrogate: store it back as WTF-8.
                                        None => PyString::from_code_points([cp]),
                                    })));
                                } else {
                                    fast = Some(None);
                                }
                            }
                            IterState::BytesCursor(b, cur) => {
                                fast = Some(if *cur < b.len() {
                                    let v = Value::Int(Int::Smi(b[*cur] as i64));
                                    *cur += 1;
                                    Some(v)
                                } else {
                                    None
                                });
                            }
                            IterState::SetCursor(st, elems, cur) => {
                                if elems.is_none() {
                                    *elems = Some(st.iter().collect());
                                }
                                let items = elems.as_ref().unwrap();
                                fast = Some(if *cur < items.len() {
                                    let v = items[*cur].clone();
                                    *cur += 1;
                                    Some(v)
                                } else {
                                    None
                                });
                            }

                            _ => {}
                        }
                    }
                    if fast.is_none() {
                        let its = interp.iterators.lock().unwrap_or_else(|p| p.into_inner());
                        if let Some(it) = its.get(&id) {
                            let mut st = it.state.lock().unwrap_or_else(|p| p.into_inner());
                            match &mut *st {
                                IterState::Seq(items, cur) => {
                                    fast = Some(if *cur < items.len() {
                                        let v = items[*cur].clone();
                                        *cur += 1;
                                        Some(v)
                                    } else {
                                        None
                                    });
                                }
                                IterState::SharedList(l, cur) => {
                                    let v = l.get(*cur);
                                    if v.is_some() {
                                        *cur += 1;
                                    }
                                    fast = Some(v);
                                }
                                IterState::SharedTuple(tup, cur) => {
                                    fast = Some(if *cur < tup.0.len() {
                                        let v = tup.0[*cur].clone();
                                        *cur += 1;
                                        Some(v)
                                    } else {
                                        None
                                    });
                                }
                                IterState::Range {
                                    cur, stop, step, ..
                                } => {
                                    let cont = if *step >= 0 {
                                        *cur < *stop
                                    } else {
                                        *cur > *stop
                                    };
                                    fast = Some(if cont {
                                        let v = *cur;
                                        // #176: checked advance + terminate on
                                        // overflow (table-lookup twin of the
                                        // arm above; CPython-exact per the
                                        // domain argument in iter.rs).
                                        let next = match cur.checked_add(*step) {
                                            Some(next) => next,
                                            None => {
                                                if *step >= 0 {
                                                    i64::MAX
                                                } else {
                                                    i64::MIN
                                                }
                                            }
                                        };
                                        *cur = next;
                                        // gh #261: mirror-sync twin of the arm
                                        // above (keeps the T121 lock-free
                                        // atomic honest across mixed pulls).
                                        it.range_cursor
                                            .store(next, std::sync::atomic::Ordering::Relaxed);
                                        Some(Value::Int(Int::Smi(v)))
                                    } else {
                                        None
                                    });
                                }
                                // D1: tree-tier twin of the arm above.
                                IterState::DictCursor(d, cur) => match d.next_key(cur) {
                                    Ok(v) => fast = Some(v),
                                    Err(_) => {
                                        it.dict_error.set(true);
                                        fast = Some(None);
                                    }
                                },
                                IterState::StrChars(st, cur) => {
                                    // Issue #180: WTF-8-safe twin of the fast-pull
                                    // arm above — mirrors iter.rs StrChars
                                    // (as_bytes + wtf8::decode_at) so a lone
                                    // surrogate yields one D800..DFFF element
                                    // instead of panicking in st.as_str().
                                    let b = st.as_bytes();
                                    if *cur < b.len() {
                                        let (cp, n) = ap_obj::wtf8::decode_at(b, *cur)
                                            .unwrap_or((0xFFFD, b.len() - *cur));
                                        *cur += n;
                                        fast = Some(Some(Value::Str(match char::from_u32(cp) {
                                            Some(c) => PyString::new(c.to_string()),
                                            None => PyString::from_code_points([cp]),
                                        })));
                                    } else {
                                        fast = Some(None);
                                    }
                                }
                                IterState::BytesCursor(b, cur) => {
                                    fast = Some(if *cur < b.len() {
                                        let v = Value::Int(Int::Smi(b[*cur] as i64));
                                        *cur += 1;
                                        Some(v)
                                    } else {
                                        None
                                    });
                                }
                                IterState::SetCursor(st, elems, cur) => {
                                    if elems.is_none() {
                                        *elems = Some(st.iter().collect());
                                    }
                                    let items = elems.as_ref().unwrap();
                                    fast = Some(if *cur < items.len() {
                                        let v = items[*cur].clone();
                                        *cur += 1;
                                        Some(v)
                                    } else {
                                        None
                                    });
                                }

                                _ => {}
                            }
                        }
                    }
                }
                let pulled = match fast {
                    Some(v) => v,
                    None => hop!(crate::interp::pull_iter_pub(interp, id)),
                };
                // D1: a None pull from a dict cursor may be a REJECTION
                // (sticky RuntimeError boundary), not exhaustion. Convert
                // BEFORE the exhaustion edge — no table prune, the cursor
                // stays live and poisons (later pulls keep raising).
                if pulled.is_none() {
                    let mut err = false;
                    if let Some(it) = cached_it.as_ref() {
                        if it.table_id.get() == Some(id) {
                            err = it.take_dict_error();
                        }
                    }
                    if !err {
                        err = match interp
                            .iterators
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get(&id)
                        {
                            Some(it) => it.take_dict_error(),
                            None => false,
                        };
                    }
                    if err {
                        hop!(Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
                            "RuntimeError",
                            "dictionary changed size during iteration"
                        ))));
                    }
                    // gh #658 it22: a parked iterator-level raise (batched
                    // strict) converts at the same boundary.
                    let parked = if let Some(it) = cached_it.as_ref() {
                        if it.table_id.get() == Some(id) {
                            it.take_pending_err()
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                    .or_else(|| {
                        interp
                            .iterators
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get(&id)
                            .and_then(|it| it.take_pending_err())
                    });
                    if let Some((cls, msg)) = parked {
                        hop!(Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
                            &cls, &msg
                        ))));
                    }
                }
                match pulled {
                    Some(v) => {
                        stack.push(v);
                        pc += 1;
                    }
                    None => {
                        stack.pop(); // the exhausted iterator handle
                                     // P09: the wrapper leaves the stack (its payload may
                                     // be freed + the address recycled) — the address
                                     // cache must not survive it.
                        cached_handle_addr = 0;
                        // Exhaustion prune (pull_iter's 02.04 discipline —
                        // the fast path bypasses pull_iter, so it prunes
                        // here): drop the finished iterator's table entry.
                        // gh #255: record the id EXHAUSTED first — a later
                        // pull of this user-held id must answer CPython's
                        // StopIteration (the missing-id guard mints a
                        // fresh empty Seq for recorded ids), not the loud
                        // SystemError reserved for pruned-while-live ids.
                        if id % 2 == 0 {
                            crate::interp::note_exhausted_iter_id(id);
                            interp
                                .iterators
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .remove(&id);
                        }
                        pc = t as usize; // -> loop exit
                    }
                }
            }

            // ---- returns ------------------------------------------------------
            Instr::ReturnValue => {
                let v = pop!();
                break Ok(v);
            }
            Instr::ReturnNone => break Ok(Value::None),

            // ---- exceptions (leaf fp-exceptions) ------------------------------
            Instr::Raise { mode } => {
                // mode 0: raise TOS. mode 1: raise TOS0 from TOS (cause on
                // top). mode 2: bare raise (no operands — re-raise).
                sync_frame_line(frame, cur_line);
                let (exc_val, cause_val) = match mode {
                    2 => (None, None),
                    1 => {
                        let c = pop!();
                        let e = pop!();
                        (Some(e), Some(c))
                    }
                    _ => {
                        let e = pop!();
                        (Some(e), None)
                    }
                };
                let f = raise_op(interp, frame, mode, exc_val, cause_val)?;
                if let Flow::Raise(ref exc) = f {
                    if let Some(entry) = code.excs.find_handler(pc as u32) {
                        if unwind_site_line == 0 {
                            unwind_site_line = cur_line;
                        }
                        stack.truncate(entry.stack_depth as usize);
                        exc_enter(interp, frame, exc.clone(), tb_base);
                        pc = entry.handler as usize;
                        continue 'dispatch;
                    }
                }
                break Err((cur_line, f));
            }
            Instr::CheckExcept(target) => {
                // TOS = the handler's type expr. Parked exc -> match ->
                // instance push (fall through) | no match -> target arc.
                sync_frame_line(frame, cur_line);
                let ty = pop!();
                let bound = hop!(check_except(interp, frame, &ty));
                if matches!(bound, Value::None) {
                    pc = target as usize;
                } else {
                    stack.push(bound);
                    pc += 1;
                }
            }
            Instr::CheckExceptBare => {
                stack.push(check_except_bare());
                pc += 1;
            }
            Instr::PopExc { unbind_slot } => {
                pop_exc(interp, frame, unbind_slot, &mut locals, code);
                pc += 1;
            }
            Instr::ClearFast(slot) => {
                // gh #623: unbind a HIDDEN slot (the comp accumulator /
                // clause targets after the comprehension completes). The
                // slot held the result list the consumer just took; leaving
                // it bound pins the whole element graph in the module
                // lane's frame-lifetime locals Vec past `del` (the
                // collector's subtract-refs seeding then reads the pin as
                // an external reference — gc013/gc020's red). Only hidden
                // slots carry this opcode (the lowerer emits it solely in
                // the comp epilogue), and hidden slots are excluded from
                // sync_slots_into_frame, so the unbind is unobservable.
                let s = slot as usize;
                if s < locals.len() {
                    locals[s] = None;
                }
                pc += 1;
            }
            Instr::ResumeUnwind => {
                // Re-propagate the parked in-flight exception (the
                // lowerer's finally-unwind epilogue / no-match arc ends
                // here). Nested-catch consumed the park -> current.
                let parked = BC_PARKED_EXC.with(|c| c.borrow().as_ref().map(|(e, _, _)| e.clone()));
                let exc = match parked {
                    Some(e) => e,
                    None => {
                        let cur = interp
                            .current_exception
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone();
                        match cur {
                            Some(e) => (*e).clone(),
                            None => {
                                break Err((
                                    cur_line,
                                    raise_flow(
                                        "SystemError",
                                        "ResumeUnwind with no in-flight exception",
                                    ),
                                ))
                            }
                        }
                    }
                };
                sync_frame_line(frame, cur_line);
                if let Some(entry) = code.excs.find_handler(pc as u32) {
                    if unwind_site_line == 0 {
                        unwind_site_line = cur_line;
                    }
                    stack.truncate(entry.stack_depth as usize);
                    exc_enter(interp, frame, exc, tb_base);
                    pc = entry.handler as usize;
                    continue 'dispatch;
                }
                break Err((cur_line, Flow::Raise(exc)));
            }

            // ---- gh #578 module-lane tree escape ----------------------------
            Instr::ExecTree(stmt_i) => {
                // Statement-granularity fallback: hand the exact IR
                // statement to the tree-walker's exec_stmt (the reference
                // implementation). Only the module lane emits this; the
                // tree slice rides Compiled.module_tree. Borrow, NEVER
                // clone: a per-dispatch clone frees its Box at arm end and
                // the next def's clone can land on the recycled address —
                // the nested-def dedupe key (scope_path, frame.def_line,
                // AST addr, frame_id) then collides across distinct defs
                // (the g-gets-h's-fn_id probe). Same discipline as the
                // tree walk, which execs the registry-owned node by ref.
                sync_frame_line(frame, cur_line);
                // gh #658 it22 residual: the bytecode lane ran touch_line
                // ONCE at frame entry (line 1), so the tree-walker's
                // line cells — the traceback attribution the renderer
                // reads (exec_module's Err arm, exec_try's W112 arm,
                // interp.rs:2523's Stmt::Raise raise_line) — stayed at
                // line 1 FOREVER. An uncaught raise from a later tree
                // statement reported the STALE cell line (the it22 probe:
                // line 2 instead of 3 — the tree tier's line-2 marker is
                // the last line the cells ever held pre-fix). Sync HERE
                // per ExecTree with the tree statement's OWN marker line:
                // exec_stmt_public's Stmt::Line arm will re-stamp the same
                // value (idempotent), and non-marker statements inherit
                // the marker's line exactly as touch_line(line==0) does on
                // the tree tier (marker discipline, fix-t121-2).
                if let Some(tree) = c.module_tree.as_ref() {
                    if let Some(marker) = tree.prev_marker_line(stmt_i as usize) {
                        sync_frame_line(frame, marker as u32);
                    }
                }
                let (tree_ref, reg) = {
                    let Some(tree) = c.module_tree.as_ref() else {
                        break Err((
                            cur_line,
                            raise_flow("SystemError", "ExecTree outside a module bytecode frame"),
                        ));
                    };
                    let Some(s) = tree.stmts.get(stmt_i as usize) else {
                        break Err((cur_line, raise_flow("SystemError", "ExecTree stmt OOB")));
                    };
                    (s, tree.reg.clone())
                };
                let r = crate::interp::exec_stmt_public(interp, frame, tree_ref, &reg);
                match r {
                    Ok(crate::interp::StmtOutPub::Next) => {}
                    Ok(crate::interp::StmtOutPub::Unwind(f)) => {
                        // Break/Continue/Return cannot occur at module top
                        // level (the tree path's module frame arm swallows
                        // them); route through the exception table like any
                        // in-flight unwind so a try INSIDE a compiled
                        // module statement's enclosing structure stays
                        // consistent... there is none at top level: treat
                        // as the tree path does.
                        break Err((cur_line, f));
                    }
                    // `yield` in a module body is a generator job the
                    // tree-walker handles via the sink protocol; relay
                    // identically (defensive — module-statement yield is
                    // a SyntaxError upstream).
                    Err(Flow::YieldBack(v)) => crate::interp::gen_sink_push_pub(interp, v),
                    Err(f) => {
                        // Route a raise through THIS frame's exception
                        // table (hop! discipline — a lowered try wrapping
                        // the statement catches here).
                        if let Flow::Raise(ref exc) = f {
                            if let Some(entry) = code.excs.find_handler(pc as u32) {
                                if unwind_site_line == 0 {
                                    unwind_site_line = cur_line;
                                }
                                stack.truncate(entry.stack_depth as usize);
                                exc_enter(interp, frame, exc.clone(), tb_base);
                                pc = entry.handler as usize;
                                pc += 1;
                                continue 'dispatch;
                            }
                        }
                        break Err((cur_line, f));
                    }
                }
                pc += 1;
            }

            // ---- fallback marker (entry filters it; never dispatched) ----
            Instr::FallbackToTreeWalk => {
                break Err((
                    cur_line,
                    raise_flow(
                        "SystemError",
                        "bytecode dispatch reached FallbackToTreeWalk (entry routing bug)",
                    ),
                ));
            }
        }
    };

    // Frame exit: publish the final line to the TLS cell (see the loop
    // header comment — the per-instruction store was removed; observers
    // reading BC_LINE between frames see the last executed line).
    BC_LINE.with(|l| l.set(cur_line));
    // gh #441 (band, b4): bc-tier frame-exit tb stamp. The tree tier stamps
    // at the SHARED call_function exit; the bc tier used to stamp nothing,
    // so bc frames vanished from the final traceback entirely (the
    // interpreter-wide deque carried only <module>). Stamp HERE where
    // cur_line is exact; the bc flag tells the shared exit to skip its own
    // insert for THIS frame (no double-count).
    //
    // gh #578 MODULE-FRAME EXCEPTION: the module frame's `<module>` entry
    // is owned by exec_module's Err arm (its exact line/file discipline —
    // frame.last_line + script_path, dedupe-free prepend). run_frame's
    // generic stamp would prepend a SECOND `<module>` entry (the
    // probe_tb duplicate head). Skip the whole stamp block for module
    // frames — sync line/slots only, then propagate raw; exec_module
    // stamps exactly as it always did.
    if frame.is_module {
        if let Err((line_at_fail, _)) = &mut outcome {
            sync_frame_line(frame, *line_at_fail);
            sync_slots_into_frame(frame, entry, code, &locals);
            let (_l, f) = outcome.err().expect("checked Err above");
            return Err(f);
        }
    }
    if let Err((line_at_fail, Flow::Raise(ref mut exc))) = &mut outcome {
        BC_EXIT_TB_STAMPED.with(|s| s.set(true));
        // gh #441 (band, b9-bc): the propagate-out frame entry line:
        //  - a hop re-raise (raise_line==0): the RE-RAISE instruction line
        //  - an exception that ARRIVED at this frame's handler chain AND
        //    left with a DIFFERENT exception raised in the handler body
        //    (the RuntimeError-in-except shape): the raise site (last_line)
        //  - a pure propagate-out of the arrived exception (no new raise):
        //    the UNWIND-SITE line (the call that raised into this frame)
        //  - a raise born in THIS frame: the raise site (last_line)
        let is_hop = exc.raise_line == 0;
        let line = if is_hop {
            (*line_at_fail).max(1) as usize
        } else if unwind_site_line > 0
            && exc.tb.first().is_some_and(|(q, _, _)| q == &entry.qualname)
        {
            // the arrived exception carried this frame's catch stamp: the
            // propagating EV IS that exception (pure unwind) -> unwind site
            unwind_site_line.max(1) as usize
        } else {
            frame.last_line.get().max(1)
        };
        let file = crate::interp::fn_entry_file(interp, entry);
        // gh #441 (band, b6): a bare re-raise pass (raise_line==0) whose tb
        // head is ALREADY this frame's entry — the catch-time stamp — must
        // not re-stamp: the EV keeps its frozen chain AND the deque skips
        // the push (the render reads the deque; a second entry would
        // duplicate this frame at the re-raise line).
        let b6_skip =
            exc.raise_line == 0 && exc.tb.first().is_some_and(|(q, _, _)| q == &entry.qualname);
        if b6_skip {
            sync_frame_line(frame, *line_at_fail);
            sync_slots_into_frame(frame, entry, code, &locals);
            let (_l, f) = outcome.err().expect("checked Err above");
            return Err(f);
        }
        let already = exc
            .tb
            .first()
            .is_some_and(|(q, l, f)| q == &entry.qualname && *l == line && f == &file);
        if !already {
            exc.tb
                .insert(0, (entry.qualname.clone(), line, file.clone()));
        }
        interp
            .tb_frames
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_front((entry.qualname.clone(), line, file));
        sync_frame_line(frame, *line_at_fail);
        sync_slots_into_frame(frame, entry, code, &locals);
        let (_l, f) = outcome.err().expect("checked Err above");
        // gh #441 (band, b6): the bc frame-exit tb insert (the FIRST block
        // above) already stamped THIS frame's entry into the carried EV.
        // A bare re-raise pass marked raise_line=0 (the catch-stamp dedupe)
        // — skip the DEQUE push (the render reads the deque; a second entry
        // would duplicate the frame at the re-raise line).
        let b6_bc_dedupe = is_hop;
        if b6_bc_dedupe {
            return Err(f);
        }
        // gh #441 (band, b4): a park left outstanding at exit — the
        // matching tb_frames entries die with it (exec_try's unwind
        // truncation discipline). This try's park includes the park
        // NESTED in the raising sub-frames (BC_PARKED_EXC is thread-
        // local; run_frame drained the whole slot at frame exit, so the
        // Snapshot we hold is the OUTERMOST park of this frame's own
        // try — draining to it keeps exactly what exec_try would keep).
        {
            let mut d = interp.tb_frames.lock().unwrap_or_else(|p| p.into_inner());
            let pushed = d.len().saturating_sub(tb_base.min(d.len()));
            d.drain(0..pushed);
        }
        return Err(f);
    }
    BC_EXIT_TB_STAMPED.with(|s| s.set(false));
    // fp-exceptions: a park left outstanding at frame exit (the exception
    // propagated OUT of a bytecode handler chain) — the matching tb_frames
    // entries die with it (exec_try's unwind truncation discipline).
    let parked_at_exit = BC_PARKED_EXC.with(|c| c.borrow_mut().take());
    if let Some((_parked_exc, prev, tb_snapshot)) = parked_at_exit {
        // gh #441 (3) mirror (park-discard at frame exit): drain the FRONT
        // entries pushed since the snapshot, keep the older outer tail.
        {
            let mut d = interp.tb_frames.lock().unwrap_or_else(|p| p.into_inner());
            let pushed = d.len().saturating_sub(tb_snapshot.min(d.len()));
            d.drain(0..pushed);
        }
        // gh #640: restore the pre-try current_exception (pop_exc's exact
        // save/restore). A return from inside an except handler breaks out
        // of the dispatch loop BEFORE the handler's PopExc runs, so the
        // frame exits with the park still outstanding and the latch still
        // holding the caught exception — CPython pops the frame's
        // exc_info item on frame exit (the caller sees its own prior
        // state, (None, None, None) when it had none).
        *interp
            .current_exception
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = prev.map(Arc::new);
    }
    // Frame exit: prune every iterator this frame registered (break /
    // return / unwind paths; exhaustion already pruned inside pull_iter).
    // Mirrors the tree-walker Stmt::For exit's table removal (G1).
    if !frame_iter_ids.is_empty() {
        let mut its = interp.iterators.lock().unwrap_or_else(|p| p.into_inner());
        for id in frame_iter_ids {
            its.remove(&id);
        }
    }

    match outcome {
        Ok(v) => {
            sync_frame_line(frame, cur_line);
            sync_slots_into_frame(frame, entry, code, &locals);
            Ok(Some(v))
        }
        Err((line, flow)) => {
            // Exception construction point: the frame exit (call_function's
            // Err arm) reads frame.last_line for THIS frame's traceback
            // entry — sync it from the failing instruction's line.
            sync_frame_line(frame, line);
            sync_slots_into_frame(frame, entry, code, &locals);
            Err(flow)
        }
    }
}

/// Pop `count` items preserving push order ([i0..iTOS] -> [i0..i_{n-1}]).
fn take_many(stack: &mut Vec<Value>, count: usize) -> Option<Vec<Value>> {
    if stack.len() < count {
        return None;
    }
    Some(stack.split_off(stack.len() - count))
}

/// Sync local slots back into the frame (call exit — success AND unwind),
/// mirroring jit_hook::store_slots_into_frame's unbound discipline: the
/// tree-walker never fabricates a binding for a never-assigned name, so an
/// unbound slot (None) with no existing binding is skipped (UnboundLocal
/// reads stay UnboundLocalError, not None). Bytecode bodies have no cells
/// and no declared globals (lowerer rejects those shapes), so plain
/// store_local is the exact store chain for every reachable slot.
fn sync_slots_into_frame(
    frame: &Frame,
    entry: &FnEntry,
    code: &CodeObject,
    locals: &[Option<Value>],
) {
    let _ = entry;
    for (i, name) in code.local_names.iter().enumerate() {
        if i >= locals.len() {
            break;
        }
        let Some(v) = &locals[i] else {
            continue; // never assigned: no binding to fabricate
        };
        let v = v.clone();
        if matches!(v, Value::None) && !frame.has_binding(name) {
            continue;
        }
        frame.store_local(name, v);
    }
}

// ---- IR tag mapping (Copy mirrors; total maps, no semantics here) --------

fn bin_ir(k: BinKind) -> BinOp {
    match k {
        BinKind::Add => BinOp::Add,
        BinKind::Sub => BinOp::Sub,
        BinKind::Mul => BinOp::Mul,
        BinKind::MatMul => BinOp::MatMul,
        BinKind::Div => BinOp::Div,
        BinKind::FloorDiv => BinOp::FloorDiv,
        BinKind::Mod => BinOp::Mod,
        BinKind::Pow => BinOp::Pow,
        BinKind::LShift => BinOp::LShift,
        BinKind::RShift => BinOp::RShift,
        BinKind::BitOr => BinOp::BitOr,
        BinKind::BitXor => BinOp::BitXor,
        BinKind::BitAnd => BinOp::BitAnd,
    }
}

fn unary_ir(k: UnaryKind) -> UnaryOp {
    match k {
        UnaryKind::Plus => UnaryOp::Plus,
        UnaryKind::Minus => UnaryOp::Minus,
        UnaryKind::Invert => UnaryOp::Invert,
        UnaryKind::Not => UnaryOp::Not,
    }
}

fn cmp_ir(k: CompareOp) -> CmpOp {
    match k {
        CompareOp::Eq => CmpOp::Eq,
        CompareOp::NotEq => CmpOp::NotEq,
        CompareOp::Lt => CmpOp::Lt,
        CompareOp::LtE => CmpOp::LtE,
        CompareOp::Gt => CmpOp::Gt,
        CompareOp::GtE => CmpOp::GtE,
        CompareOp::Is => CmpOp::Is,
        CompareOp::IsNot => CmpOp::IsNot,
        CompareOp::In => CmpOp::In,
        CompareOp::NotIn => CmpOp::NotIn,
    }
}

/// Decode a const-pool entry (same shapes the walker's literal arms build).
///
/// gh #366 (J3): STR const memo. `Const::Str` used to mint a fresh
/// `PyString` (Box<str> malloc + memcpy + Arc header alloc) on EVERY
/// LoadConst execution — a str-literal receiver rode that mint per call.
/// CPython loads const objects by pointer from its co_consts tuple: the
/// SAME object every execution (str consts are shared, and identity
/// `is` on a repeated literal const is True in CPython). Memoize per
/// (compiled-body ptr, pool idx) in a thread-local table keyed by the
/// Arc pointer the BC_CACHE already pins for the process (same lifetime
/// discipline as the IC tables — the key never aliases, entries die with
/// the thread). Memoizing ONLY Str: ints mint as unboxed Smi values
/// (cheaper than a HashMap probe), and Bytes/Wtf8 are rare. Semantics:
/// strings are immutable, and CPython's own const sharing makes the
/// shared-object identity MORE exact, not less.
fn const_value_memoized(code_arc_ptr: usize, code: &CodeObject, idx: u32) -> Result<Value, Flow> {
    {
        CONST_STR_MEMO.with(|m| {
            let mut table = m.borrow_mut();
            let entry = table
                .entry(code_arc_ptr)
                .or_insert_with(|| std::cell::RefCell::new(Vec::new()));
            let mut vec = entry.borrow_mut();
            let i = idx as usize;
            if i < vec.len() {
                if let Some((src, v)) = &vec[i] {
                    // gh #506: verify against the live pool string (stale
                    // CodeObject-address reuse guard — see
                    // const_value_memoized).
                    if let Const::Str(cur) = code.consts.get(idx) {
                        if cur == src {
                            return Ok(v.clone());
                        }
                    }
                    vec[i] = None;
                }
            } else {
                vec.resize(i + 1, None);
            }
            // Decode fresh (const pool entries are never Str-None after
            // fill; a None slot is a first-touch).
            if let Const::Str(s) = code.consts.get(idx) {
                let v = Value::Str(PyString::new(s.clone()));
                vec[i] = Some((s.clone(), v.clone()));
                Ok(v)
            } else {
                vec[i] = None;
                const_value(code, idx)
            }
        })
    }
}

fn const_value(code: &CodeObject, idx: u32) -> Result<Value, Flow> {
    match code.consts.get(idx) {
        Const::Int(i) => Ok(Value::Int(Int::from_i64(*i))),
        Const::BigInt(digits) => match Int::parse_base10(digits) {
            Ok(i) => Ok(Value::Int(i)),
            Err(()) => Err(raise_flow("SystemError", "bad bigint literal")),
        },
        Const::Float(f) => Ok(Value::Float(*f)),
        Const::Str(s) => Ok(Value::Str(PyString::new(s.clone()))),
        // B2/F1: WTF-8 bytes — the only literal path that may hold a lone
        // surrogate.
        Const::Wtf8(b) => Ok(Value::Str(PyString::from_wtf8(b.clone()))),
        Const::Bytes(b) => Ok(Value::Bytes(Gc::new(b.clone()))),
    }
}
