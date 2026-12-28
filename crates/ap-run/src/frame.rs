//! Frames + name resolution (task brief §1): a global dict, per-frame
//! locals, cells/frees through shared `RefCell` slots (02.04 revisits the
//! representation), builtin fallback chain, and the interpreter state
//! (function table, iterator table, generator registry, output buffer).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use crate::exc_hier::ExceptionValue;
use ap_obj::dict::PyDict;
use ap_obj::int::Gc;
use ap_obj::value::{interned_str_ref, Value};

/// One shared cell: closure variable storage (S-02-12/13).
/// A cell handle: Arc<RefCell<Option<Value>>> with a staged Send+Sync
/// marker (02.09a P4/P5 — see ap_obj::markers + int.rs contract: the cell
/// is touched under the GIL/table-lock protocol; refcount traffic is Arc).
pub type CellSlot = crate::cell_slot::CellSlotHandle;

/// A6: an Arc-shared declared-names set. Resolved ONCE when a FnEntry is
/// registered (from the scope classification) and shared by every frame
/// built from it — building a function frame is an Arc clone, not a
/// HashSet<String> rebuild, per call.
/// Issue #66: Fx-hashed (name sets are private runtime state; no
/// Python-visible order depends on them).
pub type DeclaredNames =
    std::sync::Arc<std::collections::HashSet<String, ap_obj::namehash::FxBuildHasher>>;

/// Issue #66: fast-hasher name map (frame locals/cells — see
/// ap_obj::namehash for the byte-exactness argument).
pub type NameMap<V> = ap_obj::namehash::NameMap<V>;

pub fn empty_declared() -> DeclaredNames {
    std::sync::Arc::new(Default::default())
}

thread_local! {
    /// E8/M2-adj: monotone counter minting Frame::frame_id (unique per
    /// thread; frame ids are never reused, so keyed side tables can't
    /// alias a recycled Arc address to a fresh frame's entries).
    static NEXT_FRAME_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

/// gh #497: one frame's worth of zero-arg-super context —
/// (start-class, self/cls, is-classmethod-receiver).
pub type SuperCtxEntry = (std::sync::Arc<ap_obj::classes::TypeObject>, Value, bool);

/// gh #497: per-(interpreter, thread) zero-arg-super state. CPython keeps
/// the implicit super() context on the CURRENT THREAD's frame chain; a
/// single interpreter driven from several threads (anyio portal,
/// ThreadPoolExecutor, TestClient's portal thread) must therefore keep a
/// SEPARATE stack + staged-pending slot per thread, or a call on thread B
/// steals/corrupts the context a call on thread A staged. The table lives
/// in a thread-local keyed by Interpreter::super_ctx_id, so it needs no
/// Mutex at all on the hot path and dies with the thread.
pub(crate) struct SuperState {
    pub stack: Vec<SuperCtxEntry>,
    pub pending: Option<SuperCtxEntry>,
}

thread_local! {
    static SUPER_STATE: RefCell<HashMap<u64, SuperState>> =
        RefCell::new(HashMap::new());
}

/// Monotone id minting for Interpreter::super_ctx_id.
static NEXT_SUPER_CTX_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Interpreter {
    /// Run `f` with this interpreter's per-thread super state. DROPS of
    /// values that leave the stack/pending slot MUST happen in the caller
    /// (returned from `f`), never inside the borrow — a Drop can trigger a
    /// GC weakref callback that re-enters call_function and would
    /// double-borrow the RefCell (same discipline as the old
    /// "build the sentinel BEFORE borrowing super_stack" comments).
    fn with_super_state<R>(&self, f: impl FnOnce(&mut SuperState) -> R) -> R {
        SUPER_STATE.with(|m| {
            let mut b = m.borrow_mut();
            // Bound the per-thread table: interpreters come and go in
            // long-lived threads (test harnesses); an entry with no live
            // context is pure dead weight and safe to evict.
            if b.len() > 64 {
                b.retain(|_, st| !st.stack.is_empty() || st.pending.is_some());
            }
            let st = b.entry(self.super_ctx_id).or_insert(SuperState {
                stack: Vec::new(),
                pending: None,
            });
            f(st)
        })
    }
    /// Push a super context for a call entered ON THIS THREAD.
    pub fn super_push(&self, ctx: SuperCtxEntry) {
        self.with_super_state(|st| st.stack.push(ctx));
    }
    /// Pop the innermost super context (returns it; the caller drops it
    /// after the borrow is released).
    pub fn super_pop(&self) -> Option<SuperCtxEntry> {
        self.with_super_state(|st| st.stack.pop())
    }
    /// Current depth of this thread's super context stack.
    pub fn super_len(&self) -> usize {
        self.with_super_state(|st| st.stack.len())
    }
    /// Restore the stack to `n` entries (importer's SuperStackGuard). The
    /// drained tail is dropped OUTSIDE the borrow.
    pub fn super_truncate(&self, n: usize) {
        let drained = self.with_super_state(|st| {
            if st.stack.len() != n {
                Some(st.stack.split_off(n))
            } else {
                None
            }
        });
        drop(drained);
    }
    /// Stage a context for the NEXT call_function on this thread.
    pub fn set_pending_super(&self, ctx: SuperCtxEntry) {
        let old = self.with_super_state(|st| st.pending.replace(ctx));
        drop(old);
    }
    /// Take the staged context (consumed by the callee it was staged for).
    pub fn take_pending_super(&self) -> Option<SuperCtxEntry> {
        self.with_super_state(|st| st.pending.take())
    }
    /// Clear a staged context without consuming it (the call errored).
    pub fn clear_pending_super(&self) {
        let old = self.with_super_state(|st| st.pending.take());
        drop(old);
    }
    /// Read the top of this thread's stack without disturbing it
    /// (builtin_super's zero-arg resolution + the _random receiver peek).
    /// The closure sees a slice from bottom to top; it must CLONE (cheap
    /// refcount bumps, no allocation, no Drop) whatever it returns.
    pub fn with_super_stack<R>(&self, f: impl FnOnce(&[SuperCtxEntry]) -> R) -> R {
        SUPER_STATE.with(|m| {
            let b = m.borrow();
            match b.get(&self.super_ctx_id) {
                Some(st) => f(&st.stack),
                None => f(&[]),
            }
        })
    }
}

pub fn next_frame_id() -> u64 {
    NEXT_FRAME_ID.with(|c| {
        let id = c.get();
        c.set(id + 1);
        id
    })
}

/// CPython co_name/co_qualname split (issue #2): `__qualname__` carries the
/// dotted scope chain ('outer.<locals>.inner', 'C.m'); `co_name` is the BARE
/// last dotted component ('inner', 'm'); the module frame is '<module>'.
pub fn co_name_of(qualname: &str) -> &str {
    qualname.rsplit('.').next().unwrap_or(qualname)
}

/// A single execution frame.
pub struct Frame {
    /// Locals (module frames keep this empty and use `globals` directly).
    pub locals: RefCell<crate::frame::NameMap<Loc>>,
    /// A6 (memperf audit 2026-11-06): the ENCLOSING frame for
    /// comprehension/genexpr child scopes. The old run_comp snapshotted
    /// ALL of the parent's bound locals (one Value clone per name) into
    /// the comp frame on every comprehension execution. With a parent
    /// link, `lookup` falls through the parent's live locals/cells instead
    /// — zero per-run allocations, and reads see the CURRENT values
    /// (closer to CPython 3 cell-based comprehension semantics).
    pub parent: Option<Arc<Frame>>,
    /// E8/M2-adj (memperf audit): monotone frame identity, unique across a
    /// thread's lifetime (Arc addresses get recycled once a module frame
    /// drops — the old (addr, name) keys on MODULE_FRAME_CELLS could then
    /// alias a fresh frame's cells).
    pub frame_id: u64,
    /// M2-adj: set when the importer seeded MODULE_FRAME_CELLS entries for
    /// this module frame; gates the Drop-time retire so transient module
    /// frames (eval_default's fallback frame per default-expr eval) don't
    /// scan the table on every drop.
    pub has_frame_cells: std::cell::Cell<bool>,
    /// The module-level dict this frame reads globals from.
    pub globals: Gc<PyDict>,
    /// Scope path for classification lookup ("" for module).
    pub scope_path: String,
    /// Cells THIS function owns (its `cells` classification).
    pub my_cells: crate::frame::NameMap<CellSlot>,
    /// Cells captured from enclosing scopes (its `frees`).
    pub free_cells: crate::frame::NameMap<CellSlot>,
    /// B5 (memperf audit): the DEFINING module's registered scope table,
    /// plumbed from FnEntry.scope_table. Nested-def/lambda scope-path
    /// classification prefers THIS table (exact, no cross-module
    /// richest-wins collision), falling back to the global scan. Cell
    /// because the call site sets it after the Arc<Frame> exists.
    pub scope_table: std::cell::Cell<Option<&'static ap_parse::ScopeInfoModule>>,
    /// Names declared `global` in this scope (S-02-3): stores go to globals.
    /// A6 (memperf audit 2026-11-06): `DeclaredNames` is an Arc-shared set —
    /// the registry caches one per scope path so per-call frames no longer
    /// rebuild two fresh HashSet<String> (2× |names| String allocs per call).
    pub declared_globals: DeclaredNames,
    /// Names declared `nonlocal` (S-02-4).
    pub declared_nonlocals: DeclaredNames,
    /// Qualname for traceback rendering.
    pub qualname: String,
    /// fix-t5-frameval: the frame's Arc<FnDef> registry key (0 for module
    /// frames) — PyFrame_GetCode's mint stamps it as __ap_fn_key__ so
    /// PyCode_Addr2Line can resolve the lowered line table.
    pub fn_key: std::cell::Cell<usize>,
    /// frame. The old frame_stack-of-cells approach let a parent
    /// frame's touch_line overwrite a child's cell mid-unwind (shared
    /// fs.last() writes), so traceback entries recorded the caller's
    /// line. Per-frame cell is written only by this frame's exec_stmt.
    pub last_line: Cell<usize>,
    /// G4-repair: the source line of the def/lambda statement currently
    /// being executed (written by the Stmt::Line marker preceding it in
    /// the lowered block). Joins the nested-def dedupe key as the
    /// "which def in this body" component — stable across calls of the
    /// SAME enclosing function (fresh frames carry the same lines).
    pub def_line: Cell<usize>,
    /// T121-fix (leaf T121-fix): this frame's cell in the interpreter's
    /// `frame_stack` of line cells (the legacy global-ordinal line
    /// mapping). Per-frame = thread-confined by ownership: only THIS
    /// frame's executor ever writes it, so touch_line updates it with no
    /// interpreter lock taken. Arc<Cell<usize>> keeps the frame_stack
    /// Vec-of-Arc shape untouched for its readers.
    pub line_track: std::sync::Arc<Cell<usize>>,
    /// gh #348 deep band: set true the first time the module frame reaches
    /// an AnnAssign (the __conditional_annotations__ set materializes even
    /// when every annotation statement is inside a dead branch — the set
    /// allocation happens once, the ORDINALS only on execution).
    pub has_run_ann_site: Cell<bool>,
    pub is_module: bool,
    /// Class-body frames: the dotted qualname prefix nested classes extend
    /// (S-03-04 `Outer.Inner`); empty elsewhere.
    pub class_qual_prefix: String,
    /// Class-body frames: the `__class__` cell (zero-arg super, S-03-17).
    /// Seeded AFTER the class object exists; methods defined in the body
    /// capture it through their closure `frees` (name `__class__`).
    pub class_cell: std::cell::RefCell<Option<CellSlot>>,
    /// Class-body frames: the class namespace (Some only on class frames).
    pub class_ns: Option<Gc<PyDict>>,
    /// 02.03b: when `__prepare__` returned a dict-subclass INSTANCE
    /// (enum.EnumDict), class-body stores route through its `__setitem__`
    /// (the instance carries the member-tracking side effects) while reads
    /// still hit the shared backing `class_ns` dict.
    pub class_ns_inst: Option<Value>,
    /// 03.07 (GE005): comprehension pseudo-scope marker (Frame::new_child).
    /// A walrus (`:=`) inside a comprehension binds in the nearest
    /// ENCLOSING non-comp scope (S-02-2 / CPython NamedExpr rule) — the
    /// Expr::Named store path walks past comp frames via this flag.
    pub is_comp: bool,
    /// 02RESID-B (warnings attribution): the compiled source filename for
    /// EXEC'd code (`exec(compile(src, "m2mod.py", "exec"), g)`). CPython
    /// exec frames carry f_code.co_filename = the compiled filename; our
    /// py_frame_stub models co_filename from globals.__file__, which exec'd
    /// globals lack (exec must NOT inject __file__) — so the warn()
    /// stacklevel walk attributed exec-frame warnings to the CALLER's file.
    /// None everywhere except exec frames.
    pub exec_co_filename: std::cell::RefCell<Option<String>>,
    /// gh #358 PA-lite: the code-object identity (`Arc<FnDef>` pointer)
    /// for loop back-edge promotion counting. 0 = module / comprehension /
    /// class frames (never counted — no FnEntry dispatch exists for them,
    /// which is exactly why dict.build comp pseudo-frames are unaffected,
    /// gh #362). Separate from `fn_key` (the ce_bridge PyCode_Addr2Line
    /// stamp, generator frames only) to leave that contract untouched.
    pub promo_key: std::cell::Cell<usize>,
    /// Issue #66: single-slot GLOBALS read cache (the tree-tier twin of the
    /// bytecode tier's fp-inlinecache global entry). Hot loops re-read the
    /// same 1-2 globals (the dict, the iterable) per step; the full probe
    /// costs a state Mutex lock + hash + probe chain per read. The cache is
    /// VALIDATED by the dict's mutation epoch — bumped by every PyDict
    /// set/pop/popitem — so a hit can only serve a value the dict still
    /// holds for that key. Hit check compares the name by CONTENT against
    /// the stored key (exact; no hash-aliasing hazard), and only caches a
    /// POSITIVE globals answer on frames WITHOUT class_ns (class frames
    /// consult the ns before globals; the chain order must stay exact).
    /// Unsound directions are covered by construction:
    /// - globals mutated (any key) => epoch bump => miss.
    /// - a local/cell PREDENCED the cached name? impossible: a cache probe
    ///   only runs AFTER locals/free/parent-chain all missed for this name,
    ///   and a later binding to that name in locals makes the locals probe
    ///   HIT first (the cache is never consulted).
    /// - a name moving INTO globals between epochs — bump => miss.
    /// - parent-frame locals churn does NOT invalidate — the cache answers
    ///   only globals-sourced hits; a parent binding the same name is
    ///   checked BEFORE the cache arm (the parent walk is not skipped
    ///   until the hit check runs? NO — it IS skipped on hit; safe ONLY
    ///   because a comp/child frame with a parent chain still consults the
    ///   parents FIRST; the cache arm sits AFTER the parent walk).
    pub glob_cache: RefCell<Option<GlobCache>>,
}

/// Issue #66: the cached (globals dict ptr, name, epoch, value) — see
/// Frame::glob_cache. The dict pointer guards a `frame.globals` re-assignment
/// (the field is pub); the epoch guards every content mutation (PyDict bumps
/// it on set/pop/popitem — the C3 invariant).
pub struct GlobCache {
    pub dict_ptr: usize,
    pub name: String,
    pub epoch: u64,
    pub value: Value,
}

/// Where a local name lives.
#[derive(Clone)]
pub enum Loc {
    /// Direct value slot (None = unbound → UnboundLocalError on read).
    Slot(Arc<RefCell<Option<Value>>>),
    /// A shared cell (closure traffic).
    CellSlot(CellSlot),
}

impl Frame {
    pub fn new_module(globals: Gc<PyDict>) -> Frame {
        Frame {
            locals: RefCell::new(crate::frame::NameMap::default()),
            parent: None,
            frame_id: next_frame_id(),
            globals,
            scope_path: String::new(),
            my_cells: crate::frame::NameMap::default(),
            free_cells: crate::frame::NameMap::default(),
            scope_table: std::cell::Cell::new(None),
            has_frame_cells: std::cell::Cell::new(false),
            declared_globals: empty_declared(),
            declared_nonlocals: empty_declared(),
            qualname: "<module>".to_string(),
            fn_key: std::cell::Cell::new(0),
            promo_key: std::cell::Cell::new(0),
            is_module: true,
            last_line: std::cell::Cell::new(0),
            def_line: std::cell::Cell::new(0),
            line_track: std::sync::Arc::new(std::cell::Cell::new(0)),
            has_run_ann_site: std::cell::Cell::new(false),
            class_qual_prefix: String::new(),
            class_cell: std::cell::RefCell::new(None),
            class_ns: None,
            class_ns_inst: None,
            is_comp: false,
            exec_co_filename: std::cell::RefCell::new(None),
            glob_cache: RefCell::new(None),
        }
    }

    /// A function frame with pre-bound locals and closure cell sets.
    #[allow(clippy::too_many_arguments)] // mirrors the CPython C-function signature shape
    pub fn new_function(
        globals: Gc<PyDict>,
        scope_path: &str,
        qualname: &str,
        declared_globals: DeclaredNames,
        declared_nonlocals: DeclaredNames,
        my_cells: crate::frame::NameMap<CellSlot>,
        free_cells: crate::frame::NameMap<CellSlot>,
        locals: crate::frame::NameMap<Loc>,
    ) -> Frame {
        Frame {
            locals: RefCell::new(locals),
            parent: None,
            frame_id: next_frame_id(),
            globals,
            scope_path: scope_path.to_string(),
            my_cells,
            free_cells,
            scope_table: std::cell::Cell::new(None),
            has_frame_cells: std::cell::Cell::new(false),
            declared_globals,
            declared_nonlocals,
            qualname: qualname.to_string(),
            fn_key: std::cell::Cell::new(0),
            promo_key: std::cell::Cell::new(0),
            is_module: false,
            last_line: std::cell::Cell::new(0),
            def_line: std::cell::Cell::new(0),
            line_track: std::sync::Arc::new(std::cell::Cell::new(0)),
            has_run_ann_site: std::cell::Cell::new(false),
            class_qual_prefix: String::new(),
            class_cell: std::cell::RefCell::new(None),
            class_ns: None,
            class_ns_inst: None,
            exec_co_filename: std::cell::RefCell::new(None),
            glob_cache: RefCell::new(None),
            is_comp: false,
        }
    }

    /// A comprehension/child scope that falls back to `parent` (v0: the
    /// child shares the parent's globals; comp locals are isolated here).
    pub fn new_child(parent: &Arc<Frame>) -> Frame {
        Frame {
            locals: RefCell::new(crate::frame::NameMap::default()),
            parent: Some(parent.clone()),
            frame_id: next_frame_id(),
            globals: parent.globals.clone(),
            scope_path: parent.scope_path.clone(),
            my_cells: crate::frame::NameMap::default(),
            free_cells: parent.my_cells.clone(),
            scope_table: std::cell::Cell::new(parent.scope_table.get()),
            has_frame_cells: std::cell::Cell::new(false),
            declared_globals: empty_declared(),
            declared_nonlocals: empty_declared(),
            qualname: parent.qualname.clone(),
            fn_key: std::cell::Cell::new(0),
            promo_key: std::cell::Cell::new(0),
            is_module: false,
            last_line: std::cell::Cell::new(0),
            def_line: std::cell::Cell::new(0),
            line_track: std::sync::Arc::new(std::cell::Cell::new(0)),
            has_run_ann_site: std::cell::Cell::new(false),
            class_qual_prefix: String::new(),
            class_cell: std::cell::RefCell::new(None),
            class_ns: None,
            exec_co_filename: std::cell::RefCell::new(None),
            glob_cache: RefCell::new(None),
            class_ns_inst: None,
            is_comp: true,
        }
    }

    /// A class-body frame: stores land in the class namespace `ns`
    /// (S-03-3); the namespace is NOT consulted for name LOOKUPS (class
    /// scope reads go straight to globals — S-03-3's "not an enclosing
    /// scope" rule, and CPython class-body semantics).
    pub fn new_class(parent: &Arc<Frame>, ns: Gc<PyDict>) -> Frame {
        // gh #569 family 5: class-body frames carry `class-ns:NAME` in
        // qualname — the __module__ call-site walk (classes.rs dynamic_type)
        // recognizes the shape and takes this frame's PARENT (the frame that
        // executed `class X: ...`) as the call site.
        let mut f = Frame {
            locals: RefCell::new(crate::frame::NameMap::default()),
            // s013/s024: the class body executes inside a FUNCTION that has
            // its own locals (closure vars, params). CPython's class body
            // reads enclosing-function names through the runtime dynamic
            // chain (class scope is not lexically visible to methods, but
            // the BODY itself resolves enclosing locals at exec time —
            // functools.cmp_to_key's `class K` reads `mycmp`, enum's
            // `__str__` reads closure cell values). parent: None made every
            // closure read a NameError; keep the link (lookups walk
            // locals-only up the chain — the class ns itself stays
            // out of the lookup path per S-03-3).
            parent: Some(parent.clone()),
            frame_id: next_frame_id(),
            globals: parent.globals.clone(),
            scope_path: parent.scope_path.clone(),
            my_cells: crate::frame::NameMap::default(),
            free_cells: parent.my_cells.clone(),
            scope_table: std::cell::Cell::new(parent.scope_table.get()),
            has_frame_cells: std::cell::Cell::new(false),
            declared_globals: empty_declared(),
            declared_nonlocals: empty_declared(),
            qualname: parent.qualname.clone(),
            fn_key: std::cell::Cell::new(0),
            promo_key: std::cell::Cell::new(0),
            is_module: false,
            last_line: std::cell::Cell::new(0),
            def_line: std::cell::Cell::new(0),
            line_track: std::sync::Arc::new(std::cell::Cell::new(0)),
            has_run_ann_site: std::cell::Cell::new(false),
            class_qual_prefix: String::new(),
            class_cell: std::cell::RefCell::new(None),
            exec_co_filename: std::cell::RefCell::new(None),
            glob_cache: RefCell::new(None),
            class_ns: Some(ns),
            class_ns_inst: None,
            is_comp: false,
        };
        f.qualname = format!("class-ns:{}", f.qualname);
        f
    }

    pub fn store_local(&self, name: &str, v: Value) {
        let mut locals = self.locals.borrow_mut();
        match locals.get(name) {
            Some(Loc::Slot(slot)) => *slot.borrow_mut() = Some(v),
            Some(Loc::CellSlot(cell)) => *cell.lock().unwrap_or_else(|p| p.into_inner()) = Some(v),
            None => {
                locals.insert(name.to_string(), Loc::Slot(Arc::new(RefCell::new(Some(v)))));
            }
        }
    }

    /// Does this frame hold ANY binding for `name` (local slot, own cell,
    /// or free cell)? jit_hook's slot sync-back uses this to distinguish
    /// "the JIT'd body assigned None" from "the slot was never assigned"
    /// (the cfg ABI models unbound as None; store_name(None) on a fresh
    /// name would fabricate a binding the tree-walker never makes).
    pub fn has_binding(&self, name: &str) -> bool {
        if self.locals.borrow().contains_key(name)
            || self.my_cells.contains_key(name)
            || self.free_cells.contains_key(name)
        {
            return true;
        }
        // Declared globals write through to the module dict, which the
        // caller treats as always-bindable; class-ns frames never reach
        // the JIT hook (the dispatch arm is call_function on FnDef bodies).
        self.declared_globals.contains(name) || self.declared_nonlocals.contains(name)
    }

    pub fn store_global(&self, name: &str, v: Value) {
        // T5-R53 — THE SCALAR-FAMILY REGISTRY SEED (the module-frame store
        // face): numerictypes.py:606 fills its module ns with
        // `globals()[key] = allTypes[key]` — a STORE_GLOBAL in the module
        // frame, never an attr write. The scalar tokens' mint-time tp_name
        // is unreadable (name=<???> mint rows), so the registry never sees
        // them; seed HERE keyed on the ns row spelling when the module ns
        // IS this globals dict (the identity check keeps every non-module
        // globals store silent — CPython parity).
        if crate::classes::scalar_family_row(name) {
            if let Value::Obj(vo) = &v {
                if let Some(block) = ap_ce::state::static_block_for_class_value(vo).or_else(|| {
                    ap_ce::state::heaptype_block_for_class_value(vo).map(|h| h as usize)
                }) {
                    ap_ce::state::note_dtypemeta_class(&format!("numpy.{name}"), block as usize);
                    ap_ce::state::note_dtypemeta_class(name, block as usize);
                    ap_ce::state::scalar_family_seeds()
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert(block, format!("numpy.{name}"));
                    if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                        eprintln!(
                            "[r53] SCALAR-STOREGLOBAL-SEED name={} block={:#x}",
                            name, block
                        );
                    }
                }
            }
        }
        let _ = self.globals.set(Value::Str(ap_obj::PyString::new(name)), v);
    }

    pub fn lookup(&self, name: &str) -> Lookup {
        {
            let locals = self.locals.borrow();
            if let Some(loc) = locals.get(name) {
                return match loc {
                    Loc::Slot(cell) => match &*cell.borrow() {
                        Some(v) => Lookup::Found(v.clone()),
                        None => Lookup::UnboundLocal,
                    },
                    Loc::CellSlot(cell) => match &*cell.lock().unwrap_or_else(|p| p.into_inner()) {
                        Some(v) => Lookup::Found(v.clone()),
                        None => Lookup::UnboundLocal,
                    },
                };
            }
        }
        if let Some(cell) = self.free_cells.get(name) {
            return match &*cell.lock().unwrap_or_else(|p| p.into_inner()) {
                Some(v) => Lookup::Found(v.clone()),
                None => Lookup::UnboundLocal,
            };
        }
        // A6 (memperf audit): comprehension/child frames read the
        // ENCLOSING frame's locals LIVE through the parent link instead of
        // a per-run snapshot copy (one Value clone + one HashMap insert per
        // bound name, per comprehension execution). Precedence replicates
        // the old snapshot EXACTLY: the old child frame's `locals` map
        // merged its own bindings over a copy of the parent's BOUND locals,
        // and a nested comp's parent snapshot transitively carried the
        // grandparent's bound values (they had been seeded into the parent
        // comp frame's own map). So: walk the parent chain consulting ONLY
        // each frame's bound locals (skip unbound slots — the old snapshot
        // never seeded them), self.free_cells first (new_child's
        // `parent.my_cells.clone()` — the parent's OWN cells were visible
        // to the old child through that copy), and ancestor free/my cells
        // NOT consulted beyond that (a 2-level-old child could not see the
        // grandparent's cell-only names; preserved).
        {
            let mut cur = self.parent.as_ref();
            while let Some(p) = cur {
                let locals = p.locals.borrow();
                if let Some(loc) = locals.get(name) {
                    let found = match loc {
                        Loc::Slot(cell) => cell.borrow().clone(),
                        Loc::CellSlot(cell) => {
                            cell.lock().unwrap_or_else(|p| p.into_inner()).clone()
                        }
                    };
                    drop(locals);
                    if let Some(v) = found {
                        return Lookup::Found(v);
                    }
                } else {
                    drop(locals);
                }
                cur = p.parent.as_ref();
            }
        }
        // T1-d fix (@x.setter on __name__-style dunders): the CLASS namespace
        // must be consulted BEFORE module globals — the importer seeds
        // globals["__name__"] = "__main__", which otherwise shadowed a
        // @property __name__ defined in the class body (typing_extensions
        // sentinel class; any @property-over-__name__ + @__name__.setter
        // resolved to the "__main__" STR and `.setter` blew up).
        // CPython: class-body name resolution sees the class namespace
        // before module globals (the body executes with the ns as locals).
        if let Some(ns) = &self.class_ns {
            // Issue #66: str fast path — the old shape minted a fresh
            // PyString (String alloc + Gc alloc + siphash) on EVERY Name
            // read that reached this arm (the profiled hot spot for
            // global-name loops). The strict probe answers directly when
            // every key it met is statically str-decidable (the `ns.get`
            // below and `get_str` agree bit-for-bit on that set); an Obj
            // key (str-payload instance — values_eq CAN match a str) makes
            // it abstain and we replay the EXACT generic probe.
            // Merge (L12): the replay uses the INTERNED key (one Arc bump
            // + cached hash instead of a fresh mint), preserving both.
            match ns.get_str_decidable(name) {
                Some(Some(v)) => return Lookup::Found(v),
                Some(None) => {}
                None => {
                    if let Some(v) = ns.get(&Value::Str(interned_str_ref(name))) {
                        return Lookup::Found(v);
                    }
                }
            }
        }
        // Issue #66: single-slot globals read cache (tree-tier twin of the
        // bytecode tier's fp-inlinecache global entry; same epoch-validation
        // contract). Placement is EXACTLY at globals precedence: the locals,
        // free-cell, parent-chain, and class_ns probes above all run first,
        // so a cache hit can only answer what the globals probe would.
        // Validation: globals dict identity + mutation epoch (bumped by
        // every set/pop/popitem, the C3 invariant ap-gc's seed cache also
        // rides) + content-equal name. Between the two epoch reads a
        // mutation can only RAISE the epoch, so a stored (ptr, epoch, name,
        // value) row is served only while the dict is unmodified since the
        // fill — the answer is exactly what the live probe would give.
        //
        // 02.09 no-GIL review (perf-66 MED-2): the hit path reads the epoch
        // with a Relaxed load and takes NO dict lock. Decision: this is a
        // linearization-validity nuance, NOT a data-race/UB hazard, so the
        // hot path is left as-is. Evidence:
        //   - The cache is per-Frame and `glob_cache` is a `RefCell`;
        //     `Frame` holds `RefCell`s and so is `!Sync`, which makes
        //     `Arc<Frame>` `!Send` — a frame (and its cache + stored epoch)
        //     can only ever be touched by its OWNING worker thread. No
        //     cross-thread access to `c.epoch`/`c.value` at all.
        //   - The only cross-thread datum read here is the dict's epoch
        //     `AtomicU64`; a Relaxed atomic load is well-defined (never UB).
        //   - The worst case is observing a STALE epoch (not yet seeing a
        //     concurrent `globals[name] = v`): the hit then serves the value
        //     the dict held BEFORE that write. That is exactly a valid
        //     linearization — the read is ordered before the concurrent
        //     set/pop — and the free-threading contract for an unsynchronized
        //     racy read permits returning the older of the racing values. The
        //     returned `Value` is a whole `Gc` handle (no torn read); the
        //     dict's own content is never touched on the hit path (the
        //     fallback `try_get` reads it under the dict `Mutex`).
        //   - The epoch REMAINS a pure cache-invalidation token: any change
        //     in the observed epoch invalidates the slot, and both orderings
        //     of (bump, read) yield a value the live probe could legally
        //     return. See `bump_epoch`/`mutation_epoch` for the token contract.
        let g_epoch_pre = self.globals.mutation_epoch();
        let g_ptr = std::sync::Arc::as_ptr(&self.globals) as usize;
        if let Some(c) = self.glob_cache.borrow().as_ref() {
            if c.dict_ptr == g_ptr && c.epoch == g_epoch_pre && c.name == name {
                return Lookup::Found(c.value.clone());
            }
        }
        // 02.07: globals may be momentarily borrowed by the sibling thread
        // (store in flight when the GIL rotated). Retry — writes are
        // statement-atomic. L09 (memperf wave M2): the old shape was an
        // UNBOUNDED `loop { try_get; None => sleep(50us) }` — a name that
        // is genuinely absent spins forever; now a generous bounded window
        // (1000 x ~200us backoff) then MISS. L12: the retry-loop key is
        // interned ONCE outside the loop (no per-retry mint).
        // Issue #66: strict str fast path first (same zero-mint argument as
        // class_ns above); outer None = contention OR abstain (an Obj key
        // in the probe chain) — both fall through to the EXACT generic
        // retry below (02.07 semantics unchanged), so the answer is
        // bit-identical while the uncontended decidable hit/miss pays zero
        // PyString mint.
        let gkey = Value::Str(interned_str_ref(name));
        let mut retries = 0usize;
        let v = loop {
            if let Some(r) = self.globals.try_get_str_decidable(name) {
                break r;
            }
            match self.globals.try_get(&gkey) {
                Some(v) => break v,
                None => {
                    retries += 1;
                    if retries >= 1000 {
                        break None;
                    }
                    // 50us x8, then 200us flat — ~0.2s worst-case window.
                    let us = if retries < 8 {
                        50 * (1 << retries)
                    } else {
                        200
                    };
                    std::thread::sleep(std::time::Duration::from_micros(us));
                }
            }
        };
        if let Some(v) = &v {
            // Fill policy (no thrash): overwrite in place when the SAME
            // name is cached; fill an empty slot; leave a FRESH slot bound
            // to a DIFFERENT name alone (replacing every step would add a
            // String alloc to alternating-global loops, a net regression —
            // those loops keep the exact pre-cache probe cost). Stale slots
            // (epoch moved) are always replaceable.
            let mut slot = self.glob_cache.borrow_mut();
            match slot.as_mut() {
                Some(c) if c.dict_ptr == g_ptr && c.name == name => {
                    c.epoch = g_epoch_pre;
                    c.value = v.clone();
                }
                Some(c) if c.dict_ptr == g_ptr && c.epoch != g_epoch_pre => {
                    c.name.clear();
                    c.name.push_str(name);
                    c.epoch = g_epoch_pre;
                    c.value = v.clone();
                }
                None => {
                    *slot = Some(GlobCache {
                        dict_ptr: g_ptr,
                        name: name.to_string(),
                        epoch: g_epoch_pre,
                        value: v.clone(),
                    });
                }
                _ => {}
            }
            return Lookup::Found(v.clone());
        }
        Lookup::Miss
    }

    /// `del x` — unbind. Returns false when the name was never bound.
    pub fn delete_name(&self, name: &str) -> bool {
        {
            let mut locals = self.locals.borrow_mut();
            if let Some(loc) = locals.get(name).cloned() {
                match loc {
                    // F9 (bughunt 2026-11-27): a del'd plain local must stay
                    // in the locals map as an EMPTY slot — CPython keeps the
                    // name classified local (co_varnames) and reads raise
                    // UnboundLocalError. The old locals.remove(name) let the
                    // read fall through to the module global (printed 1).
                    Loc::Slot(slot) => {
                        *slot.borrow_mut() = None;
                        return true;
                    }
                    Loc::CellSlot(cell) => {
                        *cell.lock().unwrap_or_else(|p| p.into_inner()) = None;
                        // The cell survives del (other closures may read it);
                        // rebind as cleared.
                        return true;
                    }
                }
            }
        }
        // Issue #179 (runtime audit #134): a function-scope `del` that misses
        // its locals must still consult the DECLARED-GLOBAL and FREE-CELL
        // routing — the same two tables lookup() consults on the READ side
        // (the asymmetry was the bug). CPython:
        //   `x=1; def f(): global x; del x` deletes the module binding (and
        //   `def f(): global z; del z` with z absent raises NameError
        //   "name 'z' is not defined" — our false return, rendered by the
        //   Stmt::Del arm, matches exactly).
        //   `def outer(): x=1; def inner(): nonlocal x; del x` clears the
        //   shared cell; outer's later read then raises UnboundLocalError
        //   (lookup()'s empty-cell arm already produces the exact text).
        // The cell clear uses the identical empty-cell write the own-cell
        // Loc::CellSlot arm above performs (CellSlot survives del; other
        // closures see it unbound).
        if self.declared_globals.contains(name) {
            return self
                .globals
                .pop(&Value::Str(ap_obj::PyString::new(name)))
                .map(|r| r.is_some())
                .unwrap_or(false);
        }
        if let Some(cell) = self.free_cells.get(name) {
            *cell.lock().unwrap_or_else(|p| p.into_inner()) = None;
            return true;
        }
        // F9: a `del x` in a FUNCTION scope where `x` is a static local must
        // NOT fall through to the module global — CPython raises NameError
        // (the local is unbound). Only module/class scopes fall through to
        // globals; a function scope that misses its locals has no global
        // fallback for del (`x=1; def f(): x=2; del x; print(x)` must be
        // UnboundLocalError, not a silent global delete). Declared-global and
        // free-cell names were routed above (#179); an ordinary function-scope
        // name with no binding still stops here.
        if !self.is_module && self.class_ns.is_none() {
            return false;
        }
        if let Some(cns) = &self.class_ns {
            if cns
                .pop(&Value::Str(ap_obj::PyString::new(name)))
                .map(|r| r.is_some())
                .unwrap_or(false)
            {
                return true;
            }
        }
        self.globals
            .pop(&Value::Str(ap_obj::PyString::new(name)))
            .map(|r| r.is_some())
            .unwrap_or(false)
    }
}

impl Drop for Frame {
    /// M2-adj (memperf audit 2026-11-06): MODULE_FRAME_CELLS entries keyed
    /// by this frame's id become unreachable the moment the last Arc<Frame>
    /// drops (every consult path goes through a LIVE defining frame), so
    /// retire them here. Failed-import frames are additionally retired
    /// eagerly at the importer's failed-body arm because `defining_frames`
    /// still pins them there (the frame outlives the failed module).
    /// Cross-thread final drops hit another thread's TLS table and no-op
    /// (bounded leak of that frame's cells on that thread, never a wrong
    /// hit — ids are per-thread monotone).
    fn drop(&mut self) {
        if self.is_module && self.has_frame_cells.get() {
            crate::interp::retire_module_frame_cells(self.frame_id);
        }
    }
}

pub enum Lookup {
    Found(Value),
    /// Local slot exists but is unbound (UnboundLocalError, S-02-2).
    UnboundLocal,
    /// Not local/cell/global — caller checks builtins then raises NameError.
    Miss,
}

/// A registered function (function-table entry).
/// A2 (memperf audit 2026-11-06): `def` is an `Arc<FnDef>` — the registry
/// holds one copy of each function's AST and every clone of an entry (per
/// call, per generator start) bumps a refcount instead of deep-cloning the
/// whole body tree twice. B5/A6: the entry carries its PRE-RESOLVED scope
/// classification (from its defining module's own table) plus Arc-shared
/// declared-global/nonlocal sets, so call setup does zero scope lookups
/// and zero HashSet rebuilds.
#[derive(Clone)]
pub struct FnEntry {
    pub def: Arc<ap_ir::item::FnDef>,
    /// Dotted scope path matching ScopeInfoModule.
    pub scope_path: String,
    /// Qualname for tracebacks.
    pub qualname: String,
    /// 02.04a: the DEFINING module's globals (functions from imported
    /// modules must resolve names in THEIR module, not the runner's).
    /// Construction sites default this to interp.globals.
    pub globals: Gc<PyDict>,
    /// B5: scope classification resolved at registration against the
    /// DEFINING module's table (exact; no cross-module path collision).
    pub scope: Option<&'static ap_parse::ScopeInfo>,
    /// B5: the DEFINING module's leaked scope table (nested-def path
    /// lookups resolve against THIS table, not the global richest-wins
    /// merge — the twisted deprecate.py collision class).
    pub scope_table: Option<&'static ap_parse::ScopeInfoModule>,
    /// A6: Arc-shared declared-names sets (see FnRegistry::declared_sets).
    pub declared_globals: DeclaredNames,
    pub declared_nonlocals: DeclaredNames,
}

impl FnEntry {
    /// Construct with scope pre-resolution against `table` (the defining
    /// module's registered scope table) through `reg`'s path index.
    pub(crate) fn with_scope(
        def: ap_ir::item::FnDef,
        scope_path: String,
        qualname: String,
        globals: Gc<PyDict>,
        scope: Option<&'static ap_parse::ScopeInfo>,
        scope_table: Option<&'static ap_parse::ScopeInfoModule>,
    ) -> FnEntry {
        let (dg, dn) = match scope {
            Some(s) => (
                std::sync::Arc::new(s.globals.iter().cloned().collect()),
                std::sync::Arc::new(s.nonlocals.iter().cloned().collect()),
            ),
            None => (empty_declared(), empty_declared()),
        };
        FnEntry {
            def: Arc::new(def),
            scope_path,
            qualname,
            globals,
            scope,
            scope_table,
            declared_globals: dg,
            declared_nonlocals: dn,
        }
    }
}

/// The interpreter: owns module state, function table, iterator table,
/// generator registry, output buffer, traceback accumulation.
pub struct Interpreter {
    pub globals: Gc<PyDict>,
    pub builtins: Gc<PyDict>,
    /// Module-level function table (index == fn_id).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub functions: Mutex<Vec<FnEntry>>,
    /// Nested/lambda functions (ids offset by NESTED_BASE).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub nested_functions: Mutex<Vec<FnEntry>>,
    /// 02.09b P7 (decision 2): Mutex — every worker's for-loops register
    /// iterators here (the GIL-era try_borrow/sleep retry loops dissolve).
    pub iterators:
        Mutex<HashMap<u64, Gc<crate::iter::PyIterator>, ap_obj::namehash::FxBuildHasher>>,
    pub generators: Mutex<HashMap<u64, crate::interp::GenFrame, ap_obj::namehash::FxBuildHasher>>,
    /// Iterator ids are EVEN, generator ids ODD (both share the iterators
    /// table; disjoint namespaces prevent key collisions).
    /// 02.09b P7: atomics — two workers minting ids concurrently must never
    /// collide (the id spaces are process-unique; Cell read-modify-write
    /// raced under the flip).
    pub next_iter_id: std::sync::atomic::AtomicU64,
    pub next_gen_id: std::sync::atomic::AtomicU64,
    /// stdout accumulation (S-06-2 byte gate).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub stdout: Mutex<Vec<u8>>,
    /// gh-t5-stdout-order: CPython `-u` / PYTHONUNBUFFERED semantics. When
    /// set, sys.stdout writes flush to fd 1 IMMEDIATELY (write_through) and
    /// libc stdio is setvbuf'd _IONBF — a C extension's fprintf(stdout,...)
    /// then lands on fd 1 in program order with the Python-level prints.
    /// Without this, antipythony buffered PY output until end-of-run while
    /// the C bytes went out at libc's exit flush (or, with PYTHONUNBUFFERED
    /// set in the environment, CPython emitted the C block FIRST) — the two
    /// runtimes interleaved the two buffers differently and the byte-exact
    /// t5_entries differential diverged on pipe stdout.
    pub stdout_unbuffered: bool,
    /// G6: bytes already drained to fd 1 by the mid-run threshold flush —
    /// re-prepended into RunOutcome.stdout at the end-of-run flush so the
    /// outcome is byte-identical to the unbuffered behavior. G6-repair:
    /// appended ONLY when `stdout_capture` is set (opt-in) — the drained
    /// bytes are already on fd 1, and no production caller reads
    /// RunOutcome.stdout, so the unconditional copy kept ~2x the full
    /// output resident.
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub stdout_flushed_prefix: Mutex<Vec<u8>>,
    /// G6-repair: opt-in RunOutcome.stdout capture (prefix + tail). Set
    /// only by embedders that actually consume RunOutcome.stdout (none of
    /// the production binaries do — they read exit_code and write to fd 1
    /// directly); unset = the drained prefix is NOT retained, and
    /// RunOutcome.stdout comes back EMPTY (only the final <1MB tail when
    /// no mid-run drain happened).
    pub stdout_capture: bool,
    /// Traceback frames of the propagating exception, OUTERMOST-FIRST
    /// (built at each frame exit; module frame pushes last).
    /// Entries: (qualname, lineno, filename) — the filename is the DEFINING
    /// module's __file__ (T2 gate finding 2: per-frame file attribution).
    /// A5 (memperf audit 2026-11-06): VecDeque so the head-records during an
    /// unwind are O(1) per frame instead of O(depth) element shifts (the
    /// old Vec::insert(0, ...) made a depth-d unwind O(depth^2)). All
    /// consumers use len()/iter()/insert(idx)/truncate/drain, which VecDeque
    /// provides with identical logical ordering.
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub tb_frames: Mutex<std::collections::VecDeque<(String, usize, String)>>,
    /// Per-frame current-line trackers (top = innermost frame).
    /// 02.09b P7 (decision 2): Mutex — worker executors share the
    /// Interpreter; this stack is per-mutator execution state that other
    /// threads legitimately read (f_back stubs).
    pub frame_stack: Mutex<Vec<Arc<Cell<usize>>>>,
    /// s016 (02.08 gaps wave 2): LIVE python frames (outermost first) —
    /// module bodies + call_function frames. sys._getframe /
    /// warnings.warn stacklevel walks / inspect.currentframe resolve
    /// through THIS chain (the old synthetic stub ignored the depth arg
    /// and attributed every warning to the script's `<module>` line).
    pub py_frames: Mutex<Vec<Arc<Frame>>>,
    /// Recursion depth + limit (RecursionError at ~1000, task brief §5).
    /// 02.09b P7: Mutex — the counter is shared (workers' depths sum; a
    /// false RecursionError would only fire under extreme concurrency, and
    /// the sum is actually the RIGHT process bound for the 256MB stack
    /// shared by... no: each worker has its OWN stack. The Mutex keeps the
    /// accounting sound without per-thread tables; enter/exit park rarely.
    pub depth: Mutex<usize>,
    /// Recursion limit (sys.getrecursionlimit / sys.setrecursionlimit).
    /// T121-2 (fix-t121-2): AtomicUsize (Relaxed) — the enter_call limit
    /// read was a per-call Mutex acquisition on ONE process-global lock
    /// across all workers. setrecursionlimit is a plain store, so the
    /// atomic is the same protocol (the only writer; readers take the
    /// latest value they observe — same freshness as the Mutex read).
    pub recursion_limit: AtomicUsize,
    /// sys.exit code (SystemExit(n)) — captured at raise site.
    /// 02.09b P7: Mutex (SystemExit code capture).
    pub exit_code: Mutex<Option<i32>>,
    /// The in-flight exception for bare `raise` / implicit chaining.
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub current_exception: Mutex<Option<Arc<ExceptionValue>>>,
    /// The module function registry (set once at entry).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub registry: Mutex<Option<Arc<crate::interp::FnRegistry>>>,
    /// Lambda bodies by fn id (lambdas eval an expression, not a block).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub lambda_bodies: Mutex<HashMap<u32, ap_ir::Expr>>,
    /// Defining frames by fn id (closure/defaults scope wiring).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub defining_frames: Mutex<HashMap<u32, std::sync::Arc<Frame>>>,
    /// Generator yield sink (v0 stream materialization).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub gen_sink: Mutex<Vec<Vec<ap_obj::value::Value>>>,
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub active_gen_sink: Mutex<Option<Arc<RefCell<Vec<ap_obj::value::Value>>>>>,
    /// PEP-342: the return value of the generator that JUST finished
    /// (StopIteration.value; S-02-22). Set by the yield-site return path.
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub si_value: Mutex<Option<ap_obj::value::Value>>,
    /// The sys module object (lazy singleton for `import sys`).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub sys_module: Mutex<Option<Value>>,
    /// Interned builtin type objects (__class__ returns the SAME object
    /// every call so `x.__class__ is T` holds; V045).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub type_objects: Mutex<HashMap<String, Value>>,
    /// Statement start-lines in source order + running ordinal (traceback
    /// line mapping; the IR is span-free).
    pub stmt_lines: std::sync::OnceLock<Vec<usize>>,
    /// T121-2 (fix-t121-2): lock-free MIRROR of the frame_stack's top-cell
    /// line value, paired with `fs_depth` (mirror of the stack's length).
    /// The stack-of-Arc<Cell> itself is now maintained at call/granularity
    /// only (push at call_function / fiber start, pop at exit / suspend) —
    /// the per-STATEMENT write that used to lock it goes through the
    /// mirror instead. Observability contract (same class the T121-fix
    /// ordinal mirror established): the top-cell line is read only by
    /// diagnostic/traceback FALLBACK paths (current_frame_line /
    /// last_executed_line / the gcsupport unraisable bottom-cell read); a
    /// pushed cell is ALWAYS stamped by its owning frame's first
    /// Stmt::Line/touch_line before any statement inside it can raise,
    /// and mirror writes are stamped at the exact same program points,
    /// so every single-threaded execution — the only shape any pinned
    /// corpus/pin output can observe — reads identical bytes.
    pub fs_top_line: AtomicUsize,
    /// T121-2: mirror of frame_stack.len() (Relaxed). 0 == empty stack ==
    /// current_frame_line's legacy `unwrap_or(0)`.
    pub fs_depth: AtomicUsize,
    /// 02.09b P7 (decision 2): Mutex — the statement ordinal is
    /// execution-order state shared across worker executors (traceback
    /// line mapping).
    /// T121-fix: RETIRED as per-statement hot state (touch_line no longer
    /// locks it; kept for the write-once zero at init).
    pub stmt_ordinal: Mutex<usize>,
    /// T121-fix: lock-free ordinal mirror for the residual line==0 legacy
    /// mapping + APX-debug diagnostics. Relaxed fetch_add on the hot path
    /// (line==0 only), diagnostic loads elsewhere.
    pub stmt_ordinal_at: std::sync::atomic::AtomicUsize,
    /// gh #348 deep band (PEP 649): module-level AnnAssign SITE ordinals in
    /// pre-order walk order (ap_parse::collect_module_ann_sites — write-once
    /// at module entry, like stmt_lines). The AnnAssign arm maps its
    /// execution-time walker ordinal onto these to record
    /// `__conditional_annotations__` entries.
    pub mod_ann_sites: std::sync::OnceLock<Vec<usize>>,
    /// Real exception CLASSES by name (02.03: the BaseException tree as
    /// TypeObject-backed class values; populated at entry).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub exc_classes: Mutex<HashMap<String, Value>>,
    /// User-subclass edges (child name -> parent name) for __subclasses__.
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub user_subclasses: Mutex<Vec<(String, String)>>,
    /// User class values by name (identity for __subclasses__ returns).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub user_class_values: Mutex<HashMap<String, Value>>,
    /// The `object` root class payload (lazy intern).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub object_class: Mutex<Option<std::sync::Arc<ap_obj::classes::TypeObject>>>,
    /// The `type` metaclass payload (lazy intern).
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub type_class: Mutex<Option<std::sync::Arc<ap_obj::classes::TypeObject>>>,
    /// Active super() context per frame depth: (start-class, self/cls)
    /// stacked so zero-arg super() inside a method resolves (S-03-17/18).
    /// gh #497: THREAD-SCOPED. This used to be one interpreter-global
    /// Mutex<Vec> shared by every worker/portal thread: a method-call
    /// sentinel pushed by call_function on thread A sat on the SAME stack
    /// thread B's calls pushed/popped/peeked, so a zero-arg super() deep
    /// in B (anyio portal -> Task.cancel -> `super().set_result`) resolved
    /// against A's frame context — producing the three ladder faces
    /// ("super(): no arguments", "'object' has no attribute 'set_result'",
    /// and a super().__init__ that skipped Handle.__init__, losing
    /// _source_traceback on _ThreadSafeHandle). CPython keeps this state on
    /// the per-thread C frame chain; the accessors below (super_push/
    /// super_pop/super_len/super_truncate/super_peek_skipped) key the
    /// process-global table by (this interpreter, current thread) and drop
    /// evicted entries OUTSIDE the borrow (re-entrant GC weakref callbacks
    /// may themselves call super_push).
    pub super_ctx_id: u64,
    /// A6 (memperf audit): interned plain-function super() sentinels —
    /// (non-mcap, mcap). One full TypeObject + fresh PyDict used to be
    /// built on EVERY function call as the super_stack sentinel; nothing
    /// mutates a sentinel or compares it by identity, so the two variants
    /// are minted once per interpreter and cloned by refcount.
    pub plain_super_ctx: (
        std::sync::Arc<ap_obj::classes::TypeObject>,
        std::sync::Arc<ap_obj::classes::TypeObject>,
    ),
    /// Context staged by instantiate() for the __new__/__init__ call it is
    /// about to make (picked up by call_function after its sentinel push).
    /// gh #497: thread-scoped like super_stack (set_pending_super /
    /// take_pending_super) — a ctx staged by a caller thread before a hop
    /// must never be consumed by an unrelated call_function on another
    /// thread (the portal-race steal).
    pub source: String,
    pub script_path: String,
    /// Self handle (set at run_module entry) so &Interpreter surfaces can
    /// reach the Arc'd interpreter for re-entrant calls.
    /// 02.09b P7 (decision 2): Mutex (shared executor state).
    pub self_rc: Mutex<Option<std::sync::Weak<Interpreter>>>,
}

// 02.09b P7 post-flip marker (supersedes the 02.09a GIL-era justification —
// that contract is DELETED with the GIL). Soundness now rests on decision 2:
// every shared executor interior on Interpreter (frame_stack, registry,
// iterators, generators, super_stack, current_exception, stdout, tb_frames,
// depth, exit_code, ...) is a Mutex/RwLock with a documented cross-thread
// contract at the field; FnRegistry is RwLock (F1); refcount traffic is Arc
// (Decision 1). The remaining Cell fields (depth/recursion_limit/exit_code
// were converted too) — no Cell remains on a cross-thread path. Any new
// RefCell/Cell added to this struct breaks the marker's soundness proof.
// SAFETY: 02.09b worker-only-serialization discipline — fields are Arc
// handles (refcount traffic atomic, Decision 1); the FnRegistry is an
// RwLock (F1); no RefCell/Cell remains on a cross-thread path. Any new
// interior-mutability field added here breaks this marker's soundness.
unsafe impl Send for Interpreter {}
// SAFETY: same Arc/RwLock interior as the Send marker above; every
// mutation path holds the registry or worker lock first.
unsafe impl Sync for Interpreter {}

impl Interpreter {
    /// The Arc'd handle (panics when called before run_module sets it).
    pub fn rc(&self) -> std::sync::Arc<Interpreter> {
        self.self_rc
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .expect("interpreter self handle set at entry")
    }
}

/// Nested function ids start above the module-level count (module tables
/// are small; the offset avoids id collisions between the two tables).
pub const NESTED_BASE: u32 = 1_000_000;

thread_local! {
    /// G4 (oom-bughunt-2026-11-06): nested-def/lambda dedupe,
    /// CODE-OBJECT identity -> registered nested-fn id. Key =
    /// (defining scope_path, def/lambda source line, AST-node addr) —
    /// stable across calls of the same enclosing function, so hot loops
    /// re-executing a def statement register ONCE (CPython shares one
    /// code object the same way). Bounded: FIFO eviction past
    /// NESTED_DEDUPE_CAP entries (eviction only costs re-registration of
    /// a long-cold def — semantics unchanged).
    pub static NESTED_DEDUPE:
        std::cell::RefCell<HashMap<(String, usize, usize, u64), u32>> =
        std::cell::RefCell::new(HashMap::new());
    /// Insertion-order ledger for the NESTED_DEDUPE cap (sre.rs style).
    static NESTED_DEDUPE_ORDER: std::cell::RefCell<Vec<(String, usize, usize, u64)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// G4-repair table cap (mirrors SRE_TABLE_CAP, sre.rs).
const NESTED_DEDUPE_CAP: usize = 1024;

/// FIFO-capped insert into NESTED_DEDUPE (oldest key evicted past cap).
pub fn nested_dedupe_insert(key: (String, usize, usize, u64), id: u32) {
    NESTED_DEDUPE.with(|d| {
        let mut map = d.borrow_mut();
        if !map.contains_key(&key) {
            NESTED_DEDUPE_ORDER.with(|l| {
                let mut ledger = l.borrow_mut();
                ledger.push(key.clone());
                if ledger.len() > NESTED_DEDUPE_CAP {
                    let oldest = ledger.remove(0);
                    map.remove(&oldest);
                }
            });
        }
        map.insert(key, id);
    });
}

impl Interpreter {
    pub fn new(source: String, script_path: String) -> Interpreter {
        let globals = PyDict::new();
        let builtins_d = PyDict::new();
        Interpreter {
            globals,
            builtins: builtins_d,
            functions: Mutex::new(Vec::new()),
            nested_functions: Mutex::new(Vec::new()),
            iterators: Mutex::new(Default::default()),
            generators: Mutex::new(Default::default()),
            next_iter_id: std::sync::atomic::AtomicU64::new(2),
            next_gen_id: std::sync::atomic::AtomicU64::new(1),
            stdout: Mutex::new(Vec::new()),
            stdout_unbuffered: {
                // CPython -u / PYTHONUNBUFFERED: sys.stdout writes go to fd 1
                // immediately (TextIOWrapper write_through) AND libc stdio is
                // setvbuf'd _IONBF, so C-extension fprintf(stdout, ...) lands
                // on fd 1 in program order with the Python-level prints. The
                // unset/empty/'0' forms keep the buffered behavior (CPython:
                // '' and '0' are NOT unbuffered).
                match std::env::var("PYTHONUNBUFFERED") {
                    Ok(v) => !v.is_empty() && v != "0",
                    Err(_) => false,
                }
            },
            stdout_flushed_prefix: Mutex::new(Vec::new()),
            stdout_capture: false,
            tb_frames: Mutex::new(std::collections::VecDeque::new()),
            frame_stack: Mutex::new(Vec::new()),
            py_frames: Mutex::new(Vec::new()),
            depth: Mutex::new(0),
            recursion_limit: AtomicUsize::new(1000),
            exit_code: Mutex::new(None),
            current_exception: Mutex::new(None),
            registry: Mutex::new(None),
            lambda_bodies: Mutex::new(HashMap::new()),
            defining_frames: Mutex::new(HashMap::new()),
            gen_sink: Mutex::new(Vec::new()),
            active_gen_sink: Mutex::new(None),
            si_value: Mutex::new(None),
            sys_module: Mutex::new(None),
            type_objects: Mutex::new(HashMap::new()),
            stmt_lines: std::sync::OnceLock::new(),
            fs_top_line: AtomicUsize::new(0),
            fs_depth: AtomicUsize::new(0),
            stmt_ordinal: Mutex::new(0),
            stmt_ordinal_at: std::sync::atomic::AtomicUsize::new(0),
            mod_ann_sites: std::sync::OnceLock::new(),
            exc_classes: Mutex::new(HashMap::new()),
            user_subclasses: Mutex::new(Vec::new()),
            user_class_values: Mutex::new(HashMap::new()),
            object_class: Mutex::new(None),
            type_class: Mutex::new(None),
            super_ctx_id: NEXT_SUPER_CTX_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            plain_super_ctx: {
                // 02.09a P4: build the sentinel in two steps so the MRO
                // Mutex can be seeded with the Arc itself (write-once, same
                // shape as TypeObject::create's self-reference splice).
                let mk = |qual: &str| -> std::sync::Arc<ap_obj::classes::TypeObject> {
                    let placeholder = std::sync::Arc::new(ap_obj::classes::TypeObject {
                        name: "__plain_fn__".to_string(),
                        qualname: qual.to_string(),
                        bases: vec![],
                        mro: std::sync::Mutex::new(Vec::new()),
                        dict: ap_obj::dict::PyDict::new(),
                        flags: ap_obj::classes::TypeFlags::default(),
                        metaclass: std::sync::RwLock::new(None),
                        class_value: std::sync::RwLock::new(None),
                        // 02.05b: super_stack sentinels never mutate (A6
                        // audit: "nothing mutates a sentinel") — counters
                        // stay at seed and never guard an IC.
                        type_version: std::sync::atomic::AtomicU64::new(1),
                        // gh #470: sentinel slots never rename.
                        slots: ap_obj::classes::NameSlots::default(),
                        surgery_version: std::sync::atomic::AtomicU64::new(1),
                    });
                    // Seed the write-once MRO = [self] BEFORE any observer
                    // can see the Arc (identical discipline to `create`).
                    *placeholder.mro.lock().unwrap() = vec![placeholder.clone()];
                    placeholder
                };
                (mk(""), mk("__mcap__"))
            },
            source,
            script_path,
            self_rc: Mutex::new(None),
        }
    }

    pub fn write_out(&self, s: &str) -> Result<(), crate::Flow> {
        // B2/F1 (bughunt 2026-11-28): a payload carrying WTF-8 surrogate
        // triplets is not valid UTF-8 — CPython's stdout TextIOWrapper is a
        // strict utf-8 encoder and raises UnicodeEncodeError AT THE WRITE,
        // with the position counted in code points across the written
        // string (probed vs 3.14.7: earlier buffered output stays flushed;
        // the failing write emits nothing). Mirror that here: flush the
        // buffered prefix first, then surface the exception instead of
        // pushing raw WTF-8 bytes at fd 1 (debug UB check aborts on invalid
        // UTF-8; release would mojibake).
        if ap_obj::wtf8::has_surrogates(s) {
            {
                let mut buf = self.stdout.lock().unwrap_or_else(|p| p.into_inner());
                if !buf.is_empty() {
                    // Flush via the byte-stream write (std, no raw fd write
                    // here — the G6 raw-fd write below stays the single one.
                    // fd-1 byte order is preserved either way.
                    use std::io::Write as _;
                    let ok = std::io::stdout().write_all(&buf).is_ok();
                    let _ = std::io::stdout().flush();
                    if ok {
                        if self.stdout_capture {
                            self.stdout_flushed_prefix
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .extend_from_slice(&buf[..]);
                        }
                        buf.clear();
                    }
                }
            }
            let cps = ap_obj::wtf8::code_points(s);
            // B2/F1: CPython reports the WHOLE consecutive bad run in the
            // strict message (probed: two surrogates -> "position 0-1").
            if let Some((start, _)) = cps
                .iter()
                .enumerate()
                .find(|(_, &c)| ap_obj::wtf8::is_surrogate(c))
            {
                let mut end = start + 1;
                while end < cps.len() && ap_obj::wtf8::is_surrogate(cps[end]) {
                    end += 1;
                }
                let msg = if end == start + 1 {
                    format!(
                        "'utf-8' codec can't encode character '\\u{:04x}' in position {start}: surrogates not allowed",
                        cps[start]
                    )
                } else {
                    format!(
                        "'utf-8' codec can't encode characters in position {start}-{}: surrogates not allowed",
                        end - 1
                    )
                };
                return Err(crate::Flow::Raise(crate::exc_hier::ExceptionValue::msg(
                    "UnicodeEncodeError",
                    msg,
                )));
            }
            // Unreachable: has_surrogates true implies a surrogate exists.
            return Ok(());
        }
        self.write_out_bytes(s.as_bytes());
        Ok(())
    }

    /// B2/F1 step 11: the byte-level console sink. `print` hands over the
    /// already-encoded payload (it refuses surrogate bytes with CPython's
    /// UnicodeEncodeError before reaching here), so this stays a plain
    /// buffered append — no unchecked UTF-8 anywhere.
    pub fn write_out_bytes(&self, s: &[u8]) {
        const STDOUT_FLUSH_THRESHOLD: usize = 1 << 20; // 1MB (G6)

        // gh-t5-stdout-order: PYTHONUNBUFFERED write-through — CPython's
        // TextIOWrapper under -u pushes every write straight to fd 1, which
        // keeps the PY-level stream ordered against the extension's C-level
        // stdout writes (that are themselves unbuffered via the setvbuf in
        // run_module). stdout_capture embedders keep the buffered path (the
        // G6 prefix/tail contract reconstructs the full stream there).
        if self.stdout_unbuffered && !self.stdout_capture {
            use std::io::Write as _;
            let _ = std::io::stdout().write_all(s);
            let _ = std::io::stdout().flush();
            return;
        }
        let mut buf = self.stdout.lock().unwrap_or_else(|p| p.into_inner());
        buf.extend_from_slice(s);
        // G6 (oom-bughunt-2026-11-06 static audit): the buffer used to grow
        // for the WHOLE run (1GB of print output = 1GB RSS before the single
        // end-of-run flush). Past a threshold, drain the buffer to the REAL
        // stdout (fd 1) — both production callers (ap-cli, ap_run_probe) pass
        // std::io::stdout(), and differential suites consume the subprocess's
        // fd 1, so byte-order is preserved. G6-repair: the drained prefix is
        // retained in stdout_flushed_prefix ONLY when stdout_capture is on
        // (an embedder that consumes RunOutcome.stdout); the default keeps
        // nothing — fd 1 already has the bytes and the production callers
        // never read RunOutcome.stdout (verifier: 2x full output resident).
        if buf.len() >= STDOUT_FLUSH_THRESHOLD {
            let n = buf.len();
            // SAFETY: write(2) on fd 1 (always open in a process) with a valid (ptr, len)
            // into the live local buf; a short/failed write is handled by keeping the
            // bytes buffered for the end-of-run flush.
            let ok = unsafe { libc::write(1, buf.as_ptr() as *const libc::c_void, n) };
            if ok == n as isize {
                if self.stdout_capture {
                    self.stdout_flushed_prefix
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .extend_from_slice(&buf[..]);
                }
                buf.clear();
            }
            // A short/failed write keeps the bytes buffered; the end-of-run
            // flush still writes them (correctness over peak RSS).
        }
    }

    /// gh #519: push the buffered console bytes to the REAL stdout (fd 1)
    /// NOW — print(flush=True)'s flush face. Same drain discipline as the
    /// G6 threshold flush: under stdout_capture the drained prefix is
    /// retained so RunOutcome.stdout stays byte-identical; the default
    /// keeps nothing (fd 1 already has the bytes).
    pub fn flush_out_bytes_pub(&self) {
        let mut buf = self.stdout.lock().unwrap_or_else(|p| p.into_inner());
        if buf.is_empty() {
            return;
        }
        if self.stdout_unbuffered && !self.stdout_capture {
            // Write-through mode: nothing buffered here, the real stdout
            // handle is the sink — flush it.
            use std::io::Write as _;
            let _ = std::io::stdout().flush();
            return;
        }
        let n = buf.len();
        // SAFETY: write(2) on fd 1 (always open in a process) with a valid
        // (ptr, len) into the live local buf; a short/failed write keeps
        // the bytes buffered for the end-of-run flush (same posture as the
        // G6 threshold drain).
        let ok = unsafe { libc::write(1, buf.as_ptr() as *const libc::c_void, n) };
        if ok == n as isize {
            if self.stdout_capture {
                self.stdout_flushed_prefix
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .extend_from_slice(&buf[..]);
            }
            buf.clear();
        }
    }

    /// Function entry lookup (module table or nested table by id offset).
    /// 02.04a: module-level ids resolve through the CURRENT registry (the
    /// importer appends imported modules' defs there — the snapshot in
    /// `functions` only knows the main module).
    pub fn fn_entry(&self, fn_id: u32) -> Option<FnEntry> {
        if fn_id >= NESTED_BASE {
            self.nested_functions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get((fn_id - NESTED_BASE) as usize)
                .cloned()
        } else if let Some(reg) = self
            .registry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            reg.entry(fn_id)
        } else {
            self.functions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(fn_id as usize)
                .cloned()
        }
    }

    /// Register a nested def/lambda; returns its id (NESTED_BASE-offset).
    /// G4 (oom-bughunt-2026-11-06): re-registrations of the SAME def
    /// statement (a hot function defining a helper per call,
    /// `sorted(x, key=lambda ...)` in a loop) used to append a fresh
    /// FnEntry (full FnDef AST clone) + defining_frames Arc entry PER
    /// EXECUTION — an unbounded per-call leak. G4-repair: the dedupe key
    /// is the CODE-OBJECT identity — (defining frame's scope_path,
    /// def/lambda source line, AST-node address) — all STABLE across
    /// calls of the same enclosing function (the wave-2 fix's frame
    /// pointer was fresh every call and deduped nothing). CPython mints
    /// a new function OBJECT per execution but shares one CODE object;
    /// this key is that code-object identity. The call-site refreshes
    /// defining_frames[id] per call (fresh per-call closure target), so
    /// no stale frame pins here.
    pub fn register_nested_for(
        &self,
        entry: FnEntry,
        ast_node: usize,
        defining: &Arc<Frame>,
    ) -> u32 {
        let key = (
            defining.scope_path.clone(),
            defining.def_line.get(),
            ast_node,
            defining.frame_id,
        );
        let existing = NESTED_DEDUPE.with(|d| d.borrow().get(&key).copied());
        if let Some(id) = existing {
            return id;
        }
        let id = self.register_nested(entry);
        nested_dedupe_insert(key, id);
        id
    }

    pub fn register_nested(&self, entry: FnEntry) -> u32 {
        let mut t = self
            .nested_functions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let id = NESTED_BASE + t.len() as u32;
        t.push(entry);
        id
    }

    /// Advance depth for a call; Err when over the recursion limit.
    pub fn enter_call(&self) -> Result<(), crate::Flow> {
        // 02.10 2b: the LIMIT check keys on the mounted task's OWN depth
        // (scheduler::task_depth_add) — CPython's recursion limit is
        // per-thread, and the pre-scheduler process-global counter raised
        // spurious RecursionErrors under high task concurrency (10k-task
        // T133 gate: another task's in-flight frames tripped every fresh
        // call). The process-global counter REMAINS as the total-in-flight
        // backstop (the F4 native-stack accounting is per OS thread; the
        // pool's workers are 64 MiB each, so the true native budget is
        // per-worker — the per-task depth IS the right unit for a task's
        // frames on its home worker).
        if crate::scheduler::has_task() {
            // A mounted task: its own frames, its own limit (CPython's
            // recursion limit is per-thread).
            let task_d = crate::scheduler::task_depth_add(1);
            let hard_cap = self.native_frame_cap();
            let limit = self
                .recursion_limit
                .load(std::sync::atomic::Ordering::Relaxed);
            // issue #140 (RT-04) fix: min semantics, matching the sibling
            // non-task path below (`d > limit || d > hard_cap`). The old
            // `limit.max(hard_cap)` WAS the deliberate over-correction for
            // spurious RecursionErrors under high task concurrency (the
            // 10k-task T133 gate) — but that cause was removed by per-task
            // accounting itself: `task_d` counts ONLY this task's in-flight
            // frames, so applying the user limit per task IS CPython's
            // per-thread recursion semantics. The max() inverted it:
            // sys.setrecursionlimit(1000) (the default) was silently a
            // no-op under mounted tasks, which recursed to the native hard
            // cap (~5242 release) instead.
            if task_d as usize > limit || task_d as usize > hard_cap {
                crate::scheduler::task_depth_add(-1);
                return Err(crate::Flow::Raise(ExceptionValue::msg(
                    "RecursionError",
                    "maximum recursion depth exceeded",
                )));
            }
            return Ok(());
        }
        // Main thread / non-scheduler context: legacy global accounting.
        let mut dg = self.depth.lock().unwrap_or_else(|p| p.into_inner());
        let d = *dg + 1;
        let limit = self
            .recursion_limit
            .load(std::sync::atomic::Ordering::Relaxed);
        let hard_cap = self.native_frame_cap();
        if d > limit || d > hard_cap {
            return Err(crate::Flow::Raise(ExceptionValue::msg(
                "RecursionError",
                "maximum recursion depth exceeded",
            )));
        }
        *dg = d;
        Ok(())
    }

    /// F4 native-frame hard cap (the enter_call budget arithmetic, shared
    /// by both accounting paths).
    fn native_frame_cap(&self) -> usize {
        const FRAME_STACK_BYTES: usize = 256 << 20;
        #[cfg(debug_assertions)]
        const BYTES_PER_FRAME: usize = 256 * 1024; // debug frames ~5x release
        #[cfg(not(debug_assertions))]
        const BYTES_PER_FRAME: usize = 50 * 1024;
        (FRAME_STACK_BYTES / BYTES_PER_FRAME).max(1000)
    }

    pub fn exit_call(&self) {
        // 02.10 2b: per-task accounting first; the global counter only
        // moves for main-thread (non-scheduler) frames.
        if crate::scheduler::has_task() {
            crate::scheduler::task_depth_add(-1);
            return;
        }
        let mut dg = self.depth.lock().unwrap_or_else(|p| p.into_inner());
        *dg = dg.saturating_sub(1);
    }
}
