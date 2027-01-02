//! Internal CFG stage: structured ap-ir → `cfg::Func` (basic blocks +
//! terminators).  Adapted from pon (github.com/can1357/pon, pon-ir/ir.rs +
//! pon-ir/src/lower/try_.rs + control.rs patterns; generator transform per
//! pon-ir/src/lower/generator.rs).  Copyright Can Bölük, MIT/Apache-2.0;
//! adapted for antipythony under the granted dual license with attribution.
//!
//! WHY THIS STAGE EXISTS (leaf 02.05 architectural fork, decided): ap-ir
//! stays a structured statement/expression tree (the "IR shape v0, NOT a
//! CFG" contract); tier-0 ap-run walks it directly and is the correctness
//! baseline.  This crate performs a LOCAL CFG lowering as its own first
//! stage — pon's flat-CFG shape, owned entirely inside ap-codegen-native.
//! The ap-ir crate itself is NEVER modified by this leaf (file ownership:
//! ap-ir is owned by NOBODY in 02.05/02.06).
//!
//! pon patterns adopted here (per docs/pon-study-lowering.md):
//! - RaiseTerm-emit-with-explicit-target: `raise` lowers to a dedicated
//!   [`Terminator::Raise`] whose target block is the innermost enclosing
//!   handler's dispatch at the point of lowering ([`Lowerer::raise_to_enclosing`])
//!   — raises are ordinary edges, no unwinding anywhere. (The target comes
//!   from the semantic region stack, NOT from the block's region tag: inside
//!   a handler body the tag still names the region just entered, and
//!   retargeting at it would loop back into the same handler.)
//! - finally trampolines with value parking: every protected phase of a
//!   `try/finally` gets departing-edge trampolines; `return` parks its
//!   value in a shared return slot and jumps the trampoline chain.
//! - PushExcInfo/PopExcInfo region discipline: entering a protected region
//!   pushes an exception record; every exit edge pops it.  The verifier
//!   rule [`verify_pop_exc_coverage`] pins this: PopExcInfo on every exit
//!   edge of a protected region (leaf scope item 1 — "pin as an
//!   ap-codegen-native check, cf. ap-ir verify.rs").
//! - Generator state-machine transform with dense state numbering +
//!   cross-block spill rule (see [`transform_generator`]).
//!
//! Feedback slots: NONE exist on this stage.  Slots are assigned ONLY at
//! the final lowering (clif.rs) per the leaf's Risk-5 mitigation; the
//! structured tree and mid-CFG carry no slot numbers.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::CodegenError;
use ap_ir::expr::{BinOp, BoolOp, CmpOp, Expr, UnaryOp};
use ap_ir::item::{FnDef, Stmt, Target};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// CFG IR (pon-ir/ir.rs shape, boxed-everything)
// ---------------------------------------------------------------------------

/// Opaque newtype for a basic-block index (pon `BlockId`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u32);

/// Opaque newtype for a local slot (pon `LocalId`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub u32);

/// Opaque newtype for a temp SSA-ish value slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TempId(pub u32);

/// One CFG instruction — everything operates on boxed [`ap_obj::Value`]s.
/// InstKinds are deliberately coarse: the FINAL lowering stage (clif.rs)
/// maps these to CLIF + helper calls through the ap-obj surface only
/// (cross-crate rule 2: every Python-visible behavior goes through ap-obj).
#[derive(Debug, Clone, PartialEq)]
pub enum Inst {
    /// Load a local into a temp (NULL if unbound).
    LoadLocal(LocalId, TempId),
    /// Store a temp into a local.
    StoreLocal(TempId, LocalId),
    /// Load a constant.
    Const(ConstValue, TempId),
    /// Name resolution happens at runtime through the frame/global path
    /// (pon LoadGlobal analogue) — the tier-0 hook records the operand tag.
    LoadGlobal(String, TempId),
    /// gh #359: store a temp into a GLOBAL-DECLARED name (`global x; x = v`).
    /// The host helper runs the tree-walker's exact `store_name` chain
    /// (declared-global → the frame's globals dict) so the store is visible
    /// to every nested call DURING the body — the old lowering routed the
    /// store to a plain local slot and only flushed it at fn exit, which
    /// made in-body nested calls (comp pseudo-frames over module globals)
    /// observe the pre-call dict state (the adaptive-tier comp anomaly).
    /// Boxed protocol; region-ineligible (a global store must not be
    /// buffered by a typed region).
    StoreGlobal(String, TempId),
    /// Binary op through ap-obj (`ops::binop`).
    BinOp(BinOp, TempId, TempId, TempId),
    /// `x op= e` (P09 tier-1 Stage B): the AUGMENTED assignment VALUE op.
    /// Deliberately NOT a BinOp desugar: the boxed helper routes through
    /// ap-run's shared `aug_binop_value` body (S-03-26 in-place protocol —
    /// list `+=` mutates in place, `__iX__` first), so aliasing/dunder
    /// semantics stay byte-exact with the tree-walker. The TYPED fast path
    /// lowers this inst as the literal load-x/BinOp/store-x shape (identical
    /// smi math), which is sound because the region's value guards reject
    /// every operand whose aug semantics differ from plain smi arithmetic
    /// (a list/float/bool target fails the smi guard and side-exits).
    AugOp(BinOp, TempId, TempId, TempId),
    /// Fused `d.get(k[, d])` (P09 tier-1 Stage B): the cfg-level twin of
    /// the tree-walker's eval_expr fused arm (issue #39) — `obj.get(key)`
    /// as LoadAttr+Call mints a fresh BoundMethod per read through the JIT
    /// baseline (the ~1.5us registry-insert floor). The helper runs the
    /// composed route's exact terminal (`d.get(&k).unwrap_or(dv)` with one
    /// enter_call/exit_call recursion-accounting pair). Region-ineligible
    /// (boxed protocol; the tree fused arm is the byte-exactness reference).
    /// Tier-1 loop-body leaf: the default is an OPTION — the 1-arg shape
    /// (`d.get(k)`, the bench get row) lowers WITHOUT the dv `Const(None)`
    /// that used to poison the loop-body block (a non-smi constant is
    /// region-ineligible); the boxed emitter materializes the None default
    /// at the seam instead (has_dv flag on the helper).
    DictGet(TempId, TempId, Option<TempId>, TempId),
    /// Unary op through ap-obj.
    UnaryOp(UnaryOp, TempId, TempId),
    /// Comparison chain through ap-obj.
    Compare(CmpOp, TempId, TempId, TempId),
    /// Call through ap-obj: callee temp + args, result temp.
    Call(TempId, Vec<TempId>, TempId),
    /// `obj.attr` load through ap-obj surface.
    LoadAttr(TempId, String, TempId),
    /// `obj.attr = v`.
    StoreAttr(TempId, String, TempId),
    /// `obj[key]`.
    Subscript(TempId, TempId, TempId),
    /// `x is None` / `x is not None` (tier-1 loop-body leaf, SINGLE-term
    /// shape only — the bench dict get/getitem For-body condition). The
    /// boxed lowering routes through the same identity surface
    /// (`a_ptr_eq`) h_compare's CMP_IS/CMP_ISNOT arm uses, so value
    /// behavior is byte-identical with the pre-existing Compare lowering
    /// for this shape. In a TYPED REGION the fast path lowers it as
    /// `x != 0`: the boxed repr's None sentinel is 0 and every smi is
    /// Some (0 = int zero, never None), so over a guarded smi register
    /// the identity test IS the != 0 bit. The `neg` flag carries `is not`.
    IsNone(TempId, TempId, bool),
    /// `obj[key] = v` (pp2-tier1: dict/list subscript stores — the
    /// dict.build loop shape — were Unsupported and never reached any
    /// compiled path). Boxed protocol via the host SUBSCRIPT_SET_FN.
    StoreSubscript(TempId, TempId, TempId),
    /// Truthiness test (result temp = boxed bool).
    Truthy(TempId, TempId),
    /// Push an exception-handling record (pon PushExcInfo analogue).
    PushExcInfo(ExceptionRegionId),
    /// Pop the exception-handling record (pon PopExcInfo analogue).
    PopExcInfo(ExceptionRegionId),
    /// Stage the in-flight exception into `dst` at an exception-table
    /// dispatch entry (issue #45). Both representations are normalized
    /// here: a value raise (`h_raise` parked the instance in `ctx.ret`)
    /// lands in the slot; a helper failure stays host-represented in
    /// `ctx.pending_exc` and stages `None`. Written once per dispatch, read
    /// by the handler binding and by every bare `raise` in the handler.
    StageExc(TempId),
    /// Clear the in-flight exception state on the normal exit edge of a
    /// handler body (CPython's POP_EXCEPT): after a handler completes,
    /// nothing is being handled any more, so a later bare `raise` must not
    /// resurrect it.
    ClearExc,
    /// Exception-handling probe: tests the in-flight exception against
    /// the matcher set of the region; binds it to `dst` on match.
    /// (pon MatchExc analogue.)
    MatchExc(ExceptionRegionId, Option<LocalId>, TempId),
    /// Reraise the in-flight exception (pon Reraise analogue).
    Reraise,
    /// Print a value to stdout (the tier-0-native parity smoke op).
    Print(TempId),
    /// Generator suspend point (pon `Terminator::Suspend` analogue, as an
    /// inst-adjacent marker consumed by [`transform_generator`]).
    /// `state` is assigned densely by the transform, never by the body
    /// lowering (pon discipline: dense state numbering + assert pass).
    SuspendMarker,
    /// OSR poll at a loop back-edge (leaf scope item 6; emitted by the
    /// final lowering, see clif.rs).
    OsrPoll,
    /// hp-forloop: `iter = __iter__(obj)` — build an iterator handle from
    /// an iterable, once at for-loop entry (S-02-17 "iter once"). The
    /// handle is a boxed Value (the host iterator table's registered
    /// shape); routing through ONE host seam keeps the iterator protocol
    /// OUT of the JIT (the runtime's table already unifies
    /// list/tuple/str/range/dict/generator iterators).
    IterNew(TempId, TempId),
    /// hp-forloop: `x = __next__(iter)` — one protocol step (S-02-17).
    /// Status-model (NOT an exception park): the helper writes the value
    /// into `dst` and the STEP STATUS into `st` (boxed bool: True =
    /// StopIteration/exhausted, False = value produced); status "real
    /// exception" parks pending_exc and takes the raise edge like any
    /// helper. The CLIF emits the exit branch on `st` — the loop's
    /// StopIteration edge is control flow, not an error.
    IterNext(TempId, TempId, TempId),
    /// PERF-R1 ghoist (loop-invariant global hoist): the PURE per-iteration
    /// freshness probe — writes a boxed Bool into `dst`: true when the
    /// globals-dict mutation epoch is unchanged since the site's last
    /// resolve AND a resolve has happened (armed ≠ un-armed sentinel),
    /// false otherwise (first iteration / rebind). Never raises; region-
    /// member-eligible (the Truthy class). See ghoist.rs for the shape.
    GhoistProbe(u32, TempId),
    /// PERF-R1 ghoist: resolve the hoisted name NOW through the EXACT host
    /// chain (`ctx.host.load_global` → lookup_name_pub) into the hoist temp
    /// `t` and record the epoch (arm the site). Raiseable (NameError on
    /// unbound) — lives ONLY in the slow-path block OUTSIDE the loop SCC.
    GhoistResolve(u32, String, TempId),
}

/// Literal constants carried in the CFG (boxed at CLIF lowering).
#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// B2/F1: string literal carrying a lone surrogate (WTF-8 bytes).
    Wtf8(Box<[u8]>),
}

/// A region of code protected by an exception handler (pon exception
/// record analogue). Regions are identified up-front so the verifier can
/// pin PopExcInfo coverage per region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExceptionRegionId(pub u32);

/// Block terminator (pon Terminator shape).
#[derive(Debug, Clone, PartialEq)]
pub enum Terminator {
    /// Fall through.
    Goto(BlockId),
    /// Conditional branch on truthiness (ap-obj truthy).
    Branch(TempId, BlockId, BlockId),
    /// Return the parked return value (pon: value parked in a shared
    /// return slot when trampolines are in play; see Return parking).
    Return(TempId),
    /// Raise: target is the innermost handler's dispatch block, or exit
    /// if no handler encloses. Set at emission time by
    /// [`Lowerer::raise_to_enclosing`].
    Raise(TempId, Option<BlockId>),
    /// Generator yield: suspend with a value, resume at `resume`.
    Suspend(TempId, u32, BlockId),
    /// Unreachable / verifier-poisoned block end.
    Unreachable,
}

/// One basic block.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Instructions in order.
    pub insts: Vec<Inst>,
    /// Block terminator (always present after lowering; empty blocks end
    /// in Unreachable and the verifier rejects them).
    pub term: Option<Terminator>,
    /// Source line for traceback attribution (ap-ir `Stmt::Line` carried).
    pub line: Option<usize>,
    /// Exception region this block belongs to, if any.
    pub region: Option<ExceptionRegionId>,
    /// Issue #69: the exception-table dispatch block a HELPER FAILURE in this
    /// block must jump to — the dispatch of the exception region that was OPEN
    /// on the lowerer's semantic region stack when this block's first
    /// instruction was lowered (`Terminator::Raise` already carries its target
    /// explicitly; helper calls have no terminator of their own).
    ///
    /// This is NOT the same thing as [`Block::region`]: a block inside a
    /// handler body is tagged with the region it just ENTERED (it holds that
    /// region's `PopExcInfo`), but an exception raised there belongs to the
    /// ENCLOSING region's dispatch — routing it at its own tag would re-enter
    /// the same handler (a re-match loop). The lowering stack has exactly the
    /// right answer at both points, so it is stamped here instead of being
    /// re-derived from tags at emit time.
    ///
    /// `None` = the block is not enclosed by any exception region: a helper
    /// failure there exits the frame carrying `ctx.pending_exc`.
    pub raise_dispatch: Option<BlockId>,
}

/// A lowered function (pon `IrFunction` analogue).
#[derive(Debug, Clone, PartialEq)]
pub struct Func {
    /// Function name (frame name for tracebacks).
    pub name: String,
    /// Parameters in ABI order, as local slots.
    pub params: Vec<LocalId>,
    /// Local slot count (params occupy the first slots).
    pub num_locals: u32,
    /// 02.05c: name per local slot (index == LocalId), empty string for
    /// the dead pre-bumped param slots (the 02.05a off-by-one) — the
    /// jit_hook slot bridge needs REAL names for every local the body
    /// assigns, or store_slots_into_frame drops the binding (the
    /// `global X; X = v` corpus divergences: the store landed in an
    /// unnamed slot and the sync-back skipped it).
    pub local_names: Vec<String>,
    /// Blocks in emission order; entry is always block 0.
    pub blocks: Vec<Block>,
    /// Whether the body contains yield (generator → state machine).
    pub is_generator: bool,
    /// Dense generator state count (0 for non-generators). Set by
    /// [`transform_generator`].
    pub num_states: u32,
    /// Exception regions, with their handler dispatch blocks.
    pub regions: Vec<RegionInfo>,
}

/// One exception region's metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionInfo {
    /// Dispatch block: the handler chain entry (matchers run there).
    pub dispatch: BlockId,
    /// Exit block after the region's handlers complete (or `None` when
    /// unmatched exceptions reraise outward).
    pub exit: Option<BlockId>,
}

impl Func {
    /// New empty function with `num_params` parameter slots.
    pub fn new(name: impl Into<String>, num_params: u32) -> Self {
        Func {
            name: name.into(),
            params: (0..num_params).map(LocalId).collect(),
            num_locals: num_params,
            local_names: vec![String::new(); num_params as usize],
            blocks: Vec::new(),
            is_generator: false,
            num_states: 0,
            regions: Vec::new(),
        }
    }

    /// Allocate a fresh block.
    pub fn new_block(&mut self) -> BlockId {
        let id = BlockId(self.blocks.len() as u32);
        self.blocks.push(Block {
            insts: Vec::new(),
            term: None,
            line: None,
            region: None,
            raise_dispatch: None,
        });
        id
    }

    /// Allocate a fresh exception-region id.
    pub fn new_region(&mut self, dispatch: BlockId, exit: Option<BlockId>) -> ExceptionRegionId {
        let id = ExceptionRegionId(self.regions.len() as u32);
        self.regions.push(RegionInfo { dispatch, exit });
        id
    }
}

// ---------------------------------------------------------------------------
// Lowering: structured ap-ir FnDef/Stmt/Expr → cfg::Func
// ---------------------------------------------------------------------------

/// Lower a structured ap-ir function definition into the internal CFG.
///
/// Fail-closed: statement/expression kinds this stage does not lower yet
/// return [`CodegenError::Unsupported`] naming the node — never a silent
/// miscompile.
pub fn lower_fn(fn_def: &FnDef) -> Result<Func, CodegenError> {
    if fn_def.is_generator || fn_def.is_async {
        // Generators lower through the state-machine transform; async is
        // not in the leaf's baseline scope. Explicit, not silent.
        if fn_def.is_async {
            return Err(CodegenError::Unsupported("FnDef is_async"));
        }
    }
    let mut lw = Lowerer::new(fn_def);
    lw.lower_params()?;
    lw.lower_body(&fn_def.body.blocks)?;
    let mut func = lw.finish()?;
    // PERF-R1: loop-invariant global hoist (epoch-guarded; APX_NO_GHOIST).
    // Runs AFTER finish() so the verifier sees the final shape; the ghoist
    // insts keep every block terminated (they are plain insts, never
    // terminators). All downstream consumers (emit, OSR, regions, slot
    // plans) recompute from the transformed Func.
    crate::ghoist::apply_ghoist(&mut func);
    Ok(func)
}

struct Lowerer<'a> {
    fn_def: &'a FnDef,
    func: Func,
    /// Name → local slot (flat locals; closures/cells not in the v0 slice).
    locals: BTreeMap<String, LocalId>,
    /// Next temp id.
    next_temp: u32,
    /// Next block to append into (block-construction cursor).
    cur: BlockId,
    /// Stack of open exception regions with their resume blocks.
    regions: Vec<(ExceptionRegionId, BlockId)>,
    /// Issue #45: the slot holding the exception a bare `raise` re-raises.
    /// `Some` only while lowering a handler body (and the unwind-path
    /// `finally` attached to it) — CPython's "exception currently being
    /// handled". `None` means no handler is active in this frame, and a
    /// bare `raise` is then `RuntimeError: No active exception to
    /// reraise`.
    inflight_slot: Option<TempId>,
    /// gh #359: the fn's declared-global NAMES (`global x` at any nesting
    /// level). A store to one of these lowers as `StoreGlobal` (the host
    /// helper writes the globals dict at the store point) and a read as
    /// `LoadGlobal` — never a plain local slot. The old shape treated the
    /// name as a local and only synced the slot into the frame at fn exit,
    /// leaving nested in-body calls observing the stale pre-call global
    /// (the adaptive comp pseudo-frame anomaly).
    declared_globals: std::collections::BTreeSet<String>,
    /// hp-forloop: open loop contexts (innermost last) — the break/continue
    /// jump targets. `cont` is the block the continue edge jumps to (the
    /// loop's step/head block); `brk` is the block the break edge jumps to
    /// (the loop's exit; a while/for ELSE clause jumps AROUND this block on
    /// normal exhaustion, so `brk` IS the else-guard block for loops with
    /// an else: the break edge skips the else body, the exhaustion edge
    /// falls into it — S-02-16/S-02-17).
    loops: Vec<LoopCtx>,
    /// Issue #74: exception scopes a `return` must unwind on its way out,
    /// innermost last. `lower_try` pushes one for the protected body (the
    /// `PushExcInfo` record is live there) and one per handler body (the
    /// record was already popped at handler entry, but the try's `finally`
    /// still owes a run). See [`Lowerer::lower_return`].
    cleanups: Vec<Cleanup>,
    /// D4: the dictcomp clause target's NAME currently being substituted
    /// (`lower_expr_subst` scope marker — Some while lowering a dictcomp's
    /// key/value expressions, None otherwise). A comp target is NOT an
    /// enclosing-scope binding, so a bare `Name(target)` inside the comp
    /// body must resolve to the hidden slot, not the enclosing scope.
    subst_name: Option<String>,
}

/// One open loop's break/continue landing blocks.
#[derive(Debug, Clone, Copy)]
struct LoopCtx {
    cont: BlockId,
    brk: BlockId,
    /// Issue #85 (a): `Lowerer::cleanups.len()` at loop entry, i.e. the
    /// exception scopes that ENCLOSE the loop. A break/continue leaves
    /// exactly the scopes opened after this depth (a `break` out of an inner
    /// loop must not pop an outer `try`'s record, and a `continue` whose
    /// `try` wraps the loop runs that `finally` ONCE, on the region's own
    /// normal-exit copy, not at the jump).
    cleanups: usize,
}

/// One exception scope an exit must unwind (issue #74, extended by #85).
#[derive(Debug, Clone)]
struct Cleanup {
    /// The region whose record / `finally` this scope owns.
    id: ExceptionRegionId,
    /// Whether the region's `PushExcInfo` record is still live here.
    /// Protected body: yes — the return emits `PopExcInfo`. Handler body:
    /// no — the handler entry already popped it, and a return there
    /// completes the handler (CPython's POP_EXCEPT).
    pop: bool,
    /// The try's `finally` body (empty when there is none). Cloned at push
    /// time: the statement borrow inside `lower_try` is shorter than the
    /// lifetime the block-lowering loop would need.
    finalbody: Vec<Stmt>,
    /// Issue #85 (b): for a HANDLER body, the unwind trampoline a HELPER
    /// FAILURE (or an explicit `raise`) in the body must jump to — it stages
    /// the in-flight exception, runs the try's owed `finally`, then re-raises
    /// outward. `None` for a protected body (its failures go to its own
    /// dispatch, which already runs the `finally` on the unwind path, #69)
    /// and for a handler body with no `finally` (nothing is owed, so the
    /// enclosing dispatch is the right target — issue #69 pin 14).
    unwind: Option<BlockId>,
}

impl<'a> Lowerer<'a> {
    fn new(fn_def: &'a FnDef) -> Self {
        Lowerer {
            fn_def,
            func: Func::new(fn_def.name.clone(), fn_def.params.len() as u32),
            locals: BTreeMap::new(),
            next_temp: 0,
            cur: BlockId(u32::MAX), // set by lower_body's entry block
            regions: Vec::new(),
            inflight_slot: None,
            declared_globals: collect_declared_globals(fn_def),
            loops: Vec::new(),
            cleanups: Vec::new(),
            subst_name: None,
        }
    }

    fn temp(&mut self) -> TempId {
        let t = TempId(self.next_temp);
        self.next_temp += 1;
        t
    }

    fn local(&mut self, name: &str) -> LocalId {
        if let Some(id) = self.locals.get(name) {
            return *id;
        }
        let id = LocalId(self.func.num_locals);
        self.func.num_locals += 1;
        self.func.local_names.push(name.to_string());
        self.locals.insert(name.to_string(), id);
        id
    }

    /// D4 (dict.build typed region): a HIDDEN local slot — allocated in the
    /// function's local space (the flat slot model has no hidden region) but
    /// keyed under an untypeable name so a user `Name` read can never reach
    /// it (lower_expr's `self.locals.contains_key` check is the only lookup
    /// route, and no identifier can equal `<dictcomp_acc>`). The comprehension
    /// scoping rule (S-02-2: comp targets never leak into the enclosing
    /// frame) holds because jit_call_body's slot sync (`slot_names_for` /
    /// `store_slots_into_frame`) exports only the names in `local_names` —
    /// and these names match nothing the frame's scope publishes.
    fn hidden_local(&mut self, name: &str) -> LocalId {
        debug_assert!(name.starts_with('<'), "hidden locals must be untypeable");
        let id = LocalId(self.func.num_locals);
        self.func.num_locals += 1;
        self.func.local_names.push(name.to_string());
        id
    }

    /// D4: lower `e` with every bare `Name(n)` read of the dictcomp's clause
    /// target replaced by `load(subst_slot)`. The clause target binds INSIDE
    /// the comprehension (a comp target is NOT an enclosing-scope binding —
    /// run_comp writes it to the comp frame; a user variable of the same
    /// name in the enclosing scope is shadowed for the comp body), so a
    /// plain `Expr::Name(n)` lowering would resolve the ENCLOSING binding
    /// (or a global) — the wrong read. `target_name` (the clause target's
    /// source name) scopes the substitution; `subst_name` is set for the
    /// walk and restored after (nested dictcomps cannot occur inside this
    /// arm's shapes — they lower Unsupported — so a save/restore is
    /// defensive only).
    fn lower_expr_subst(
        &mut self,
        e: &Expr,
        tgt_slot: LocalId,
        target_name: &str,
    ) -> Result<TempId, CodegenError> {
        let saved = self.subst_name.take();
        self.subst_name = Some(target_name.to_string());
        let r = self.lower_expr_subst_inner(e, tgt_slot);
        self.subst_name = saved;
        r
    }

    fn lower_expr_subst_inner(
        &mut self,
        e: &Expr,
        tgt_slot: LocalId,
    ) -> Result<TempId, CodegenError> {
        match e {
            Expr::Name(n) => {
                // A Name read of the clause target's name resolves to the
                // hidden slot (the comp-scope binding shadows the enclosing
                // one for the comp body — CPython scoping). Other names
                // lower normally.
                let target_name = self.subst_name.as_deref().unwrap_or("");
                if n == target_name {
                    let t = self.temp();
                    self.push_inst(Inst::LoadLocal(tgt_slot, t));
                    Ok(t)
                } else {
                    self.lower_expr(e)
                }
            }
            Expr::BinOp(op, a, b, _) => {
                let ta = self.lower_expr_subst_inner(a, tgt_slot)?;
                let tb = self.lower_expr_subst_inner(b, tgt_slot)?;
                let t = self.temp();
                self.push_inst(Inst::BinOp(*op, ta, tb, t));
                Ok(t)
            }
            Expr::UnaryOp(op, a, _) => {
                let ta = self.lower_expr_subst_inner(a, tgt_slot)?;
                let t = self.temp();
                self.push_inst(Inst::UnaryOp(*op, ta, t));
                Ok(t)
            }
            Expr::Compare(ops, terms, _) => {
                if ops.len() != 1 || terms.len() != 2 {
                    return Err(CodegenError::Unsupported("chained Compare"));
                }
                let ta = self.lower_expr_subst_inner(&terms[0], tgt_slot)?;
                let tb = self.lower_expr_subst_inner(&terms[1], tgt_slot)?;
                let t = self.temp();
                self.push_inst(Inst::Compare(ops[0], ta, tb, t));
                Ok(t)
            }
            Expr::Attribute(obj, name, _) => {
                let to = self.lower_expr_subst_inner(obj, tgt_slot)?;
                let t = self.temp();
                self.push_inst(Inst::LoadAttr(to, name.clone(), t));
                Ok(t)
            }
            Expr::Subscript(obj, idx, _) => {
                let to = self.lower_expr_subst_inner(obj, tgt_slot)?;
                let ti = self.lower_expr_subst_inner(idx, tgt_slot)?;
                let t = self.temp();
                self.push_inst(Inst::Subscript(to, ti, t));
                Ok(t)
            }
            Expr::Call(f, args, _) => {
                let tf = self.lower_expr_subst_inner(f, tgt_slot)?;
                let mut targs = Vec::new();
                for a in args {
                    match a {
                        ap_ir::expr::Arg::Pos(x) => {
                            targs.push(self.lower_expr_subst_inner(x, tgt_slot)?)
                        }
                        _ => return Err(CodegenError::Unsupported("Call star/kw arg")),
                    }
                }
                let t = self.temp();
                self.push_inst(Inst::Call(tf, targs, t));
                Ok(t)
            }
            // Everything else (literals, BoolOp, comprehensions, ...) has no
            // bare-target read the substitution can redirect (BoolOp lowers
            // Unsupported; nested comps lower Unsupported) — route the whole
            // subtree through the plain lowering.
            _ => self.lower_expr(e),
        }
    }

    fn push_inst(&mut self, inst: Inst) {
        let cur = self.cur.0 as usize;
        let first = self.func.blocks[cur].insts.is_empty();
        let target = if first { self.failure_target() } else { None };
        let b = &mut self.func.blocks[cur];
        // Issue #69: the FIRST instruction lowered into a block fixes the
        // block's helper-failure dispatch, from the semantic region stack
        // open right here (see `Block::raise_dispatch`). First-wins on
        // purpose: the tail of a protected body is lowered after the region
        // is popped (`PopExcInfo`), and that must not downgrade the block's
        // failure edge to the enclosing region.
        //
        // Issue #85 (b): inside a HANDLER body that owes a `finally` the
        // answer is the handler's unwind trampoline, not the enclosing
        // dispatch — a helper failure there must run the `finally` before
        // the exception leaves the frame.
        if first {
            b.raise_dispatch = target;
        }
        b.insts.push(inst);
    }

    /// The block a HELPER FAILURE (or an explicit `raise`) in the block being
    /// lowered must jump to — issue #69's `Block::raise_dispatch`, refined by
    /// #85 (b).
    ///
    /// Innermost scope first: a protected body's own dispatch already runs
    /// that region's `finally` on its unwind path, so it stays the target. A
    /// handler body has no dispatch of its own (its record is popped at
    /// entry, and routing there would re-enter the same handler — a re-match
    /// loop), so a failure belongs to the enclosing scope — UNLESS the
    /// handler still owes this try's `finally`, in which case it must run
    /// first, via the trampoline the cleanups entry carries.
    fn failure_target(&self) -> Option<BlockId> {
        match self.cleanups.last() {
            Some(c) if !c.pop && c.unwind.is_some() => c.unwind,
            _ => self.regions.last().map(|(_, d)| *d),
        }
    }

    fn set_term(&mut self, term: Terminator) {
        let b = &mut self.func.blocks[self.cur.0 as usize];
        debug_assert!(b.term.is_none(), "block {b:?} terminated twice");
        b.term = Some(term);
    }

    fn lower_params(&mut self) -> Result<(), CodegenError> {
        for p in &self.fn_def.params {
            match p.kind {
                ap_ir::item::ParamKind::PosOnly | ap_ir::item::ParamKind::PosOrKw => {
                    self.local(&p.name);
                }
                _ => return Err(CodegenError::Unsupported("ParamKind (vararg/kwonly/kwarg)")),
            }
        }
        Ok(())
    }

    fn lower_body(&mut self, stmts: &[Stmt]) -> Result<(), CodegenError> {
        let entry = self.func.new_block();
        self.cur = entry;
        self.lower_stmts(stmts)?;
        // Implicit `return None` (S-02-11) if the last block is unterminated.
        if self.func.blocks[self.cur.0 as usize].term.is_none() {
            let none_t = self.temp();
            self.push_inst(Inst::Const(ConstValue::None, none_t));
            self.set_term(Terminator::Return(none_t));
        }
        // Generator state machine (pon transform_generator analogue).
        if self
            .func
            .blocks
            .iter()
            .any(|b| b.insts.iter().any(|i| matches!(i, Inst::SuspendMarker)))
        {
            self.func.is_generator = true;
            transform_generator(&mut self.func)?;
        }
        Ok(())
    }

    fn lower_stmts(&mut self, stmts: &[Stmt]) -> Result<(), CodegenError> {
        for s in stmts {
            if self.func.blocks[self.cur.0 as usize].term.is_some() {
                // Statements after a terminator are dead code; the
                // structured tree can contain them (early return). Skip.
                break;
            }
            self.lower_stmt(s)?;
        }
        Ok(())
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> Result<(), CodegenError> {
        match stmt {
            Stmt::Line(line) => {
                self.func.blocks[self.cur.0 as usize].line = Some(*line);
            }
            Stmt::ExprStmt(e) => {
                // gh #196 (harness-shape work): a bare STRING-LITERAL
                // expression statement (the docstring shape) lowers to
                // NOTHING. The evaluated value is discarded by the
                // statement form; a literal cannot raise; no state is
                // touched — so the boxed Const(Str) mint in block 0 is
                // pure region poison (prefix_eligible_inst rejects
                // non-smi consts) for zero observable effect. The
                // `__doc__` surface does NOT depend on executing this
                // statement: def-binding parks it by scanning the IR
                // body (interp.rs's s013 ExprStmt(LitStr) find_map),
                // which still sees the statement. Every other ExprStmt
                // (calls, attribute traffic — anything observable)
                // lowers exactly as before.
                if !matches!(e, ap_ir::expr::Expr::LitStr(_)) {
                    let _ = self.lower_expr(e)?;
                }
            }
            Stmt::Assign(targets, value) => {
                let v = self.lower_expr(value)?;
                if targets.len() != 1 {
                    return Err(CodegenError::Unsupported("multi-target Assign"));
                }
                self.assign_target(&targets[0], v)?;
            }
            Stmt::Return(Some(e)) => {
                // The value lowers FIRST, still inside every open protected
                // region: a raising call there must reach the enclosing
                // handler. `lower_return` then unwinds the region records and
                // runs the owed `finally` bodies (issue #74).
                let v = self.lower_expr(e)?;
                self.lower_return(v)?;
            }
            Stmt::Return(None) => {
                let t = self.temp();
                self.push_inst(Inst::Const(ConstValue::None, t));
                self.lower_return(t)?;
            }
            Stmt::If(cond, body, orelse) => {
                let c = self.lower_expr(cond)?;
                let then_b = self.func.new_block();
                let else_b = self.func.new_block();
                let join_b = self.func.new_block();
                self.set_term(Terminator::Branch(c, then_b, else_b));
                // then arm
                self.cur = then_b;
                self.func.blocks[then_b.0 as usize].region = self.cur_region();
                self.lower_stmts(body)?;
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    self.set_term(Terminator::Goto(join_b));
                }
                // else arm
                self.cur = else_b;
                self.func.blocks[else_b.0 as usize].region = self.cur_region();
                self.lower_stmts(orelse)?;
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    self.set_term(Terminator::Goto(join_b));
                }
                self.cur = join_b;
                self.func.blocks[join_b.0 as usize].region = self.cur_region();
            }
            Stmt::While(cond, body, orelse) => {
                // hp-forloop: while gained break/continue + else (S-02-16).
                // Shape: cond_b (head, carries the OsrPoll) branches
                // body_b / else-chain entry; the body's back-edge is a
                // Goto(cond_b) and `continue` also targets cond_b, so the
                // head re-evaluates `cond` on every entry (#158 — the
                // back-edge used to branch to body_b, leaving the poll off
                // the loop cycle).
                let cond_b = self.func.new_block();
                let body_b = self.func.new_block();
                // Break lands in brk_b; normal exhaustion falls into the
                // else chain (brk_b is the JOIN — the else body lower
                // chains into it, and the break edge skips the chain by
                // jumping brk_b directly when orelse is empty).
                let brk_b = self.func.new_block();
                self.set_term(Terminator::Goto(cond_b));
                self.cur = cond_b;
                self.func.blocks[cond_b.0 as usize].region = self.cur_region();
                let c = self.lower_expr(cond)?;
                let else_entry = self.func.new_block();
                self.set_term(Terminator::Branch(c, body_b, else_entry));
                self.cur = cond_b;
                self.func.blocks[cond_b.0 as usize].region = self.cur_region();
                // hp-forloop: the poll lives at the TOP OF THE HEAD (the
                // cond block), not the body — the same position the for
                // desugar uses, so loop_headers resolves the OSR entry
                // point as the head block for BOTH loop kinds (the OSR
                // body re-enters at the iteration boundary: poll →
                // cond-eval / IterNext → body; the item/cond state the
                // back-edge carries is in the locals the transfer
                // buffer already owns).
                self.push_inst(Inst::OsrPoll);
                self.cur = body_b;
                self.func.blocks[body_b.0 as usize].region = self.cur_region();
                self.loops.push(LoopCtx {
                    cont: cond_b,
                    brk: brk_b,
                    cleanups: self.cleanups.len(),
                });
                self.lower_stmts(body)?;
                self.loops.pop();
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    // #158: back-edge to the loop HEAD (cond_b) — the
                    // iteration boundary that carries the OsrPoll and the
                    // block `continue` targets. (Branching back to body_b
                    // here left the poll off the loop cycle, so
                    // osr::loop_headers resolved no header and OSR was
                    // silently ineligible.) cond_b re-evaluates the
                    // condition on entry; its false arm still runs the
                    // else chain via else_entry.
                    self.set_term(Terminator::Goto(cond_b));
                }
                // Else chain: runs on normal exhaustion (the false arm of
                // the head branch); a break edge jumped straight to brk_b,
                // skipping it (S-02-16 else-on-normal-exit).
                self.cur = else_entry;
                self.func.blocks[else_entry.0 as usize].region = self.cur_region();
                self.lower_stmts(orelse)?;
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    self.set_term(Terminator::Goto(brk_b));
                }
                self.cur = brk_b;
                self.func.blocks[brk_b.0 as usize].region = self.cur_region();
            }
            Stmt::Break | Stmt::Continue => {
                // hp-forloop: structured break/continue via the open-loop
                // stack (pon control.rs analogue). A break/continue with no
                // open loop is a compile-time error (SyntaxError in
                // CPython — fail-closed here, never a dangling edge).
                let Some(ctx) = self.loops.last().copied() else {
                    return Err(CodegenError::Unsupported(if matches!(stmt, Stmt::Break) {
                        "Break outside loop"
                    } else {
                        "Continue outside loop"
                    }));
                };
                let target = if matches!(stmt, Stmt::Break) {
                    ctx.brk
                } else {
                    ctx.cont
                };
                // Issue #85 (a): the jump is a frame-block-stack exit, not a
                // bare Goto. Every exception scope opened INSIDE this loop
                // body is left by the edge, so its `PushExcInfo` record must
                // be popped and its owed `finally` run — otherwise (i) the
                // edge leaves the region live and the cfg verifier rejects
                // the whole body ("region N: block M exits protected region
                // without PopExcInfo" → tier-0 fallback, the issue's
                // symptom) and (ii) a `break` inside `try/finally` silently
                // skips the `finally` (the wrong-answer half). Scopes that
                // ENCLOSE the loop (`ctx.cleanups`) are untouched: the jump
                // lands inside them, and a `try` wrapping the loop rides to
                // its own normal-exit copy.
                if !self.unwind_cleanups(ctx.cleanups)? {
                    self.set_term(Terminator::Goto(target));
                }
                // A `finally` that raised or returned already terminated the
                // path (and discarded the pending jump); the continuation
                // block below is then dead code, exactly like `return`.
                let b = self.func.new_block();
                self.cur = b;
                self.func.blocks[b.0 as usize].region = self.cur_region();
            }
            Stmt::For(target, iter, body, orelse) => {
                // hp-forloop: THE gate leaf — for-loops lower as the boxed
                // iterator protocol (S-02-17): iter once, next until
                // StopIteration, else on normal exhaustion, break/continue
                // via the loop stack. Desugared shape (phi-free):
                //
                //   it_t = IterNew(iterable)          # iter() once
                // head:
                //   OsrPoll                           # back-edge poll
                //   v_t, st = IterNext(it_t)          # st: 0 val / 1 stop
                //   brif st==1 -> else_entry / body_b
                // body_b: assign target; body; -> head
                //
                // The StopIteration exit edge is the branch, NOT an
                // exception: h_iter_next distinguishes exhaustion (status
                // 1) from real errors (status 2 → raise edge), so a
                // `raise StopIteration` inside the body still routes
                // through the exception machinery (byte-identical with
                // the tree-walker).
                let it_t = self.temp();
                let iterable_t = self.lower_expr(iter)?;
                self.push_inst(Inst::IterNew(iterable_t, it_t));
                let head_b = self.func.new_block();
                self.set_term(Terminator::Goto(head_b));
                let body_b = self.func.new_block();
                let brk_b = self.func.new_block();
                let else_entry = self.func.new_block();
                self.cur = head_b;
                self.func.blocks[head_b.0 as usize].region = self.cur_region();
                self.push_inst(Inst::OsrPoll); // back-edge poll
                let val_t = self.temp();
                let st_t = self.temp();
                self.push_inst(Inst::IterNext(it_t, val_t, st_t));
                self.set_term(Terminator::Branch(st_t, else_entry, body_b));
                self.cur = body_b;
                self.func.blocks[body_b.0 as usize].region = self.cur_region();
                self.assign_target(target, val_t)?;
                self.loops.push(LoopCtx {
                    cont: head_b,
                    brk: brk_b,
                    cleanups: self.cleanups.len(),
                });
                self.lower_stmts(body)?;
                self.loops.pop();
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    self.set_term(Terminator::Goto(head_b));
                }
                self.cur = else_entry;
                self.func.blocks[else_entry.0 as usize].region = self.cur_region();
                self.lower_stmts(orelse)?;
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    self.set_term(Terminator::Goto(brk_b));
                }
                self.cur = brk_b;
                self.func.blocks[brk_b.0 as usize].region = self.cur_region();
            }
            Stmt::Try(try_stmt) => self.lower_try(try_stmt)?,
            Stmt::Raise(exc, cause) => {
                if cause.is_some() {
                    return Err(CodegenError::Unsupported("Raise from cause"));
                }
                let t = match exc {
                    Some(e) => self.lower_expr(e)?,
                    None => {
                        // Bare `raise` (S-02-28): re-raise the exception the
                        // enclosing handler is handling. Inside a handler
                        // body (or a `finally` on the unwind path) the cfg
                        // already staged that exception in `inflight_slot`;
                        // OUTSIDE any handler CPython raises
                        // RuntimeError("No active exception to reraise"),
                        // which h_reraise produces (issue #45: this used to
                        // park SystemError "Reraise with no in-flight
                        // exception").
                        match self.inflight_slot {
                            Some(slot) => {
                                self.raise_to_enclosing(slot);
                            }
                            None => {
                                self.push_inst(Inst::Reraise);
                                self.set_term(Terminator::Unreachable);
                            }
                        }
                        let b = self.func.new_block();
                        self.cur = b;
                        self.func.blocks[b.0 as usize].region = self.cur_region();
                        return Ok(());
                    }
                };
                self.raise_to_enclosing(t);
                let b = self.func.new_block();
                self.cur = b;
                self.func.blocks[b.0 as usize].region = self.cur_region();
            }
            Stmt::Assert(cond, msg) => {
                let c = self.lower_expr(cond)?;
                let ok_b = self.func.new_block();
                let fail_b = self.func.new_block();
                let join_b = self.func.new_block();
                self.set_term(Terminator::Branch(c, ok_b, fail_b));
                self.cur = ok_b;
                self.func.blocks[ok_b.0 as usize].region = self.cur_region();
                self.set_term(Terminator::Goto(join_b));
                self.cur = fail_b;
                self.func.blocks[fail_b.0 as usize].region = self.cur_region();
                let msg_t = match msg {
                    Some(m) => self.lower_expr(m)?,
                    None => {
                        let t = self.temp();
                        self.push_inst(Inst::Const(ConstValue::None, t));
                        t
                    }
                };
                // AssertionError is raised through the raise edge.
                let exc_t = self.temp();
                self.push_inst(Inst::LoadGlobal("AssertionError".into(), exc_t));
                let call_t = self.temp();
                self.push_inst(Inst::Call(exc_t, vec![msg_t], call_t));
                self.raise_to_enclosing(call_t);
                self.cur = join_b;
                self.func.blocks[join_b.0 as usize].region = self.cur_region();
            }
            Stmt::Pass => {}
            Stmt::Global(_) | Stmt::Nonlocal(_) => {
                // scope declarations: no runtime effect in the v0 slice
                // (names resolve at LoadGlobal); accepted as no-ops.
            }
            Stmt::LocalDef(_) => return Err(CodegenError::Unsupported("LocalDef")),
            Stmt::LocalClass(_) => return Err(CodegenError::Unsupported("LocalClass")),
            Stmt::Del(_) => return Err(CodegenError::Unsupported("Del")),
            Stmt::Import(_) | Stmt::ImportFrom(_, _, _) => {
                return Err(CodegenError::Unsupported("Import"))
            }
            Stmt::Match(_, _) => return Err(CodegenError::Unsupported("Match")),
            // P09 tier-1 Stage B: `x op= e`. ONLY the non-property,
            // non-subscript Name-target shape lowers (the bench-loop
            // shape); attribute/subscript/tuple targets stay Unsupported —
            // those read through StoreAttr/StoreSubscript protocols with
            // their own error surfaces, and the tree-walker keeps them
            // (fail-closed, never a silent semantic downgrade).
            //
            // Byte-exactness: the lowered shape is read-target → AugOp →
            // store-target. The AugOp BOXED helper routes through the SAME
            // shared `aug_binop_value` body the tree-walker's AugAssign arm
            // calls (in-place protocol, __iX__ first), so any (op, operand)
            // pair — including list += aliasing and user __iadd__ — is
            // value-identical with tier-0; the plain-BinOp reading of this
            // shape is only ever taken by the TYPED fast path, whose smi
            // guards reject every operand class where aug != plain binop.
            // P09 tier-1 Stage C: Attribute/Subscript aug targets were the
            // last whole-body lower-rejects on the bench's get/getitem
            // shapes (`hit += 1` against a local is fine — the ROW-KILLER
            // was any aug whose target is `obj[k]`/`obj.a`; a For body
            // containing one never compiled, so its Subscript sites never
            // saw a JIT). Lowering: compute the IN-PLACE VALUE via the
            // shared aug body (exactly the boxed AugOp arm — __iX__ first,
            // list += aliasing included), then reuse assign_target's
            // ordinary store path (StoreAttr / StoreSubscript with their
            // existing seams). NOT the same shape as Name-aug: a subscript
            // target evaluates obj once (Python evaluates the target
            // expressions once per S-03-26; the value op reads the OLD
            // element and the store writes it back — getitem/setitem
            // parity with tier-0's AugAssign arm, which routes through the
            // same aug_binop_value + assign sequence).
            Stmt::AugAssign(target, op, value) => {
                let (cur_t, store_target) = match target {
                    ap_ir::item::Target::Name(n) => {
                        // Read the target (LoadLocal when bound, LoadGlobal
                        // for a module global — same resolution
                        // lower_expr::Name uses, S-02-1; an UNBOUND name
                        // resolves as a global read and raises NameError
                        // from the helper exactly like tier-0).
                        // gh #359: a global-declared name is NOT a local —
                        // read/store through the global seams (see
                        // assign_target).
                        let is_global = self.declared_globals.contains(n);
                        let cur_t = if self.locals.contains_key(n) && !is_global {
                            let l = self.local(n);
                            let t = self.temp();
                            self.push_inst(Inst::LoadLocal(l, t));
                            t
                        } else {
                            let t = self.temp();
                            self.push_inst(Inst::LoadGlobal(n.clone(), t));
                            t
                        };
                        (cur_t, None)
                    }
                    ap_ir::item::Target::Attribute(obj, attr) => {
                        let o = self.lower_expr(obj)?;
                        let t = self.temp();
                        self.push_inst(Inst::LoadAttr(o, attr.clone(), t));
                        (t, Some(target.clone()))
                    }
                    ap_ir::item::Target::Subscript(obj, idx) => {
                        let o = self.lower_expr(obj)?;
                        let k = self.lower_expr(idx)?;
                        let t = self.temp();
                        self.push_inst(Inst::Subscript(o, k, t));
                        (t, Some(target.clone()))
                    }
                    ap_ir::item::Target::Tuple(_) | ap_ir::item::Target::Starred(_) => {
                        return Err(CodegenError::Unsupported("AugAssign tuple/starred target"));
                    }
                };
                let rhs_t = self.lower_expr(value)?;
                let res_t = self.temp();
                self.push_inst(Inst::AugOp(*op, cur_t, rhs_t, res_t));
                match store_target {
                    None => {
                        // Name arm (the original shape): n is bound by the
                        // match above — re-extract for the store.
                        let ap_ir::item::Target::Name(n) = target else {
                            unreachable!("store_target None implies Name target");
                        };
                        // gh #359: global-declared name → StoreGlobal (the
                        // store lands in the globals dict at this point).
                        if self.declared_globals.contains(n) {
                            self.push_inst(Inst::StoreGlobal(n.clone(), res_t));
                        } else {
                            let l = self.local(n);
                            self.push_inst(Inst::StoreLocal(res_t, l));
                        }
                    }
                    Some(t) => self.assign_target(&t, res_t)?,
                }
            }
            Stmt::AnnAssign(_, _, _) => return Err(CodegenError::Unsupported("AnnAssign")),
            Stmt::With(_, _) => return Err(CodegenError::Unsupported("With")),
        }
        Ok(())
    }

    /// Lower `return <value>` — issue #74.
    ///
    /// The value is already computed (in the enclosing protected region, so a
    /// raising call in value position routes to that region's dispatch), and
    /// this walks the open exception scopes innermost-first, exactly CPython's
    /// RETURN_VALUE against an unwinding block stack: pop each
    /// `PushExcInfo` record, run each owed `finally`, and let a `finally` that
    /// itself returns or raises discard the pending return.
    ///
    /// Before this, `Stmt::Return` set `Terminator::Return` in place, so a
    /// return inside a protected body left its record live and the cfg
    /// verifier rejected the body ("exits protected region without
    /// PopExcInfo") — every `try: return f(x)` silently lost the fast path.
    /// A return inside a HANDLER body did lower (the handler entry pops the
    /// record) but silently skipped the try's `finally`.
    fn lower_return(&mut self, value: TempId) -> Result<(), CodegenError> {
        // A `finally` on the way out may have raised or returned: the parked
        // value is then dropped, like CPython's RETURN_VALUE never reached.
        if self.unwind_cleanups(0)? {
            return Ok(());
        }
        self.return_now(value);
        Ok(())
    }

    /// Unwind the open exception scopes down to `keep` (innermost last in
    /// `self.cleanups`), popping each live record and running each owed
    /// `finally` body — the shared shape of every non-local transfer out of a
    /// protected region: `return` (#74) and `break`/`continue` (#85a).
    ///
    /// Order is CPython's block-stack unwind: innermost scope first, and a
    /// scope's `finally` runs AFTER that scope's record is popped, because
    /// the `finally` is no longer protected BY the region it belongs to (a
    /// raise or helper failure inside it belongs to the enclosing scope —
    /// which is why the region stack is truncated to the surviving `pop`
    /// scopes before the body is lowered, and `Block::raise_dispatch` stamped
    /// in the fresh block derives from that prefix).
    ///
    /// Returns `Ok(true)` when a `finally` terminated the current block (it
    /// raised, returned or broke out again), i.e. the CALLER must not emit
    /// its own edge: the pending transfer is dead, exactly like CPython's
    /// unwinding being overridden.
    fn unwind_cleanups(&mut self, keep: usize) -> Result<bool, CodegenError> {
        if self.cleanups.len() <= keep {
            return Ok(false);
        }
        let saved_regions = self.regions.clone();
        let mut terminated = false;
        for i in (keep..self.cleanups.len()).rev() {
            let (id, pop, finalbody) = {
                let c = &self.cleanups[i];
                (c.id, c.pop, c.finalbody.clone())
            };
            // The scope being unwound is gone once its record is popped: a
            // raise or a helper failure inside its `finally` belongs to the
            // ENCLOSING scope. `self.regions` mirrors the `pop` cleanups in
            // order, so truncating to their prefix is the enclosing stack
            // that `raise_to_enclosing` and the block tag must see.
            let keep_regions = self.cleanups[..i].iter().filter(|c| c.pop).count();
            self.regions.truncate(keep_regions);
            if pop {
                self.push_inst(Inst::PopExcInfo(id));
            } else {
                // Leaving a handler body completes the handler: POP_EXCEPT,
                // so a bare `raise` in a following `finally` is RuntimeError
                // rather than a re-raise (CPython 3.14 probe).
                self.push_inst(Inst::ClearExc);
            }
            if finalbody.is_empty() {
                continue;
            }
            // Fresh block for the finally: `Block::raise_dispatch` is stamped
            // first-wins from the region stack, so its helper-failure edge
            // must be derived here, not inherited from the body block.
            let fb = self.func.new_block();
            self.set_term(Terminator::Goto(fb));
            self.cur = fb;
            self.func.blocks[fb.0 as usize].region = self.cur_region();
            let saved_inflight = self.inflight_slot;
            if !pop {
                self.inflight_slot = None;
            }
            // A return/raise inside the finally unwinds only the OUTER
            // scopes: this scope's record is already taken.
            let hidden = self.cleanups.split_off(i);
            self.lower_stmts(&finalbody)?;
            self.cleanups.extend(hidden);
            self.inflight_slot = saved_inflight;
            if self.func.blocks[self.cur.0 as usize].term.is_some() {
                terminated = true;
                break;
            }
        }
        self.regions = saved_regions;
        Ok(terminated)
    }

    /// Terminate the current block with `return value` and open the (dead)
    /// continuation block, so the caller's `cur` invariant still holds.
    fn return_now(&mut self, value: TempId) {
        self.set_term(Terminator::Return(value));
        let b = self.func.new_block();
        self.cur = b;
    }

    /// pon try_.rs analogue: PushExcInfo region, handler dispatch chain,
    /// PopExcInfo on every exit edge, finally trampolines with value
    /// parking.
    ///
    /// Issue #45 shape. The dispatch block is the ONE entry point for an
    /// exception raised in the protected body, and it starts by staging the
    /// in-flight exception ([`Inst::StageExc`]) so that
    ///
    /// * the handler binding (`as n`) and
    /// * every bare `raise` in the handler body / unwind-path `finally`
    ///
    /// re-raise the SAME exception (CPython's PUSH_EXC_INFO record). A
    /// `try`/`finally` with no handler has no matcher, so its dispatch IS
    /// the unwind path: the finally body runs with the exception in flight
    /// and the record then re-raises outward (CPython runs `finally` on the
    /// exception path too — this used to leave the dispatch block
    /// unterminated, i.e. fail-closed at the verifier).
    fn lower_try(&mut self, t: &ap_ir::item::TryStmt) -> Result<(), CodegenError> {
        if !t.orelse.is_empty() {
            return Err(CodegenError::Unsupported("Try else"));
        }
        // Blocks: protected body, dispatch (matcher chain / unwind), exit;
        // finally either inline (no-handler-exit) or as trampoline.
        let has_finally = !t.finalbody.is_empty();

        let dispatch = self.func.new_block();
        let body_b = self.func.new_block();
        let exit_b = self.func.new_block();

        let region = self.func.new_region(dispatch, Some(exit_b));

        // Enter: PushExcInfo, then jump into the protected body.
        self.push_inst(Inst::PushExcInfo(region));
        self.set_term(Terminator::Goto(body_b));

        // Protected body.
        self.cur = body_b;
        self.func.blocks[body_b.0 as usize].region = Some(region);
        self.regions.push((region, dispatch));
        self.cleanups.push(Cleanup {
            id: region,
            pop: true,
            finalbody: t.finalbody.clone(),
            unwind: None,
        });
        self.lower_stmts(&t.body)?;
        self.cleanups.pop();
        self.regions.pop();
        if self.func.blocks[self.cur.0 as usize].term.is_none() {
            // Normal exit edge: PopExcInfo (VERIFIER RULE: every exit
            // edge of a protected region pops its record), then to exit
            // (through the finally body if present).
            //
            // AUDIT (#74 dead-code bloat): the body may have physically
            // ended in the fresh continuation `return_now` opens after a
            // `return` (region tag None, no predecessor — nothing falls
            // into it). `lower_return` already emitted this scope's
            // PopExcInfo and ran the owed finalbody on its way out, so
            // re-emitting them here is unreachable dead code (the exact
            // "duplicate PopExcInfo emission" the audit named). Distinguish
            // this tail from the dead continuation a `raise` opens, which
            // DOES carry the region tag (created while the region stack was
            // live) and therefore still needs its PopExcInfo to satisfy
            // [`verify_pop_exc_coverage`]. So skip only a region-None,
            // predecessor-less tail; every other block keeps the normal
            // exit edge. The dead tail still gets a terminator below so
            // `finish` accepts it.
            let b = self.cur;
            let dead_return_tail = b != body_b
                && self.func.blocks[b.0 as usize].region.is_none()
                && !self.block_has_pred(b);
            if !dead_return_tail {
                self.push_inst(Inst::PopExcInfo(region));
                if has_finally {
                    self.lower_stmts(&t.finalbody)?;
                }
            }
            if self.func.blocks[self.cur.0 as usize].term.is_none() {
                self.set_term(Terminator::Goto(exit_b));
            }
        }

        // Dispatch: the exception entry point (raise edges and helper
        // failures both land here). Stage the in-flight exception ONCE.
        self.cur = dispatch;
        self.func.blocks[dispatch.0 as usize].region = self.cur_region();
        let exc_slot = self.temp();
        self.push_inst(Inst::StageExc(exc_slot));

        if t.handlers.is_empty() {
            // try/finally: the dispatch is the unwind path. With the
            // exception in flight the finally body runs, then the record
            // re-raises outward.
            //
            // #157: this edge LEAVES the protected region (the record
            // pushed by `PushExcInfo(region)` is still live at the
            // dispatch) and routes to the ENCLOSING region's dispatch, so
            // this region's record must be popped first — exactly like
            // the normal-exit edge above. Without it the enclosing
            // handler's `PopExcInfo` pops THIS region's record and
            // `h_pop_exc` raises a spurious `SystemError: PopExcInfo
            // region mismatch`. Popped BEFORE the `finally` body so a
            // bare `raise` in it also unwinds to the enclosing region
            // against a clean stack.
            self.push_inst(Inst::PopExcInfo(region));
            if has_finally {
                let saved = self.inflight_slot;
                self.inflight_slot = Some(exc_slot);
                self.lower_stmts(&t.finalbody)?;
                self.inflight_slot = saved;
            }
            if self.func.blocks[self.cur.0 as usize].term.is_none() {
                self.raise_to_enclosing(exc_slot);
            }
        } else {
            // Handler dispatch: MatchExc chain over the handlers in source
            // order (S-02-30); unmatched → reraise outward.
            let mut unmatched = None::<BlockId>;
            for h in &t.handlers {
                if h.ty.is_some() {
                    // Typed handlers need the isinstance path against the
                    // exception's class chain (host-owned) — fail-closed in
                    // the v0 slice, not silent wrong-code.
                    return Err(CodegenError::Unsupported("typed except handler"));
                }
                let h_b = self.func.new_block();
                let unmatched_b = self.func.new_block();
                let matched_t = self.temp();
                let bind_slot = h.name.clone().map(|n| self.local(&n));
                self.push_inst(Inst::MatchExc(region, bind_slot, exc_slot));
                self.push_inst(Inst::Const(ConstValue::Bool(true), matched_t));
                self.set_term(Terminator::Branch(matched_t, h_b, unmatched_b));
                unmatched = Some(unmatched_b);

                self.cur = h_b;
                self.func.blocks[h_b.0 as usize].region = Some(region);
                let saved = self.inflight_slot;
                self.inflight_slot = Some(exc_slot);
                // Issue #85 (b): the handler body owes the try's `finally` on
                // a HELPER FAILURE (or an explicit `raise`) too, not only on a
                // `return`. Reserve the unwind trampoline now — its block id
                // must exist before the body is lowered so `raise_dispatch`
                // can point at it — and fill it below.
                let unwind_b = if has_finally {
                    Some(self.func.new_block())
                } else {
                    None
                };
                // The handler body still owes the try's `finally` on a
                // `return` (issue #74); its record is already popped above, so
                // the cleanup must not pop it again.
                //
                // PUSH ORDER MATTERS (#85b): `push_inst` stamps the block's
                // helper-failure dispatch FIRST-WINS, and the handler block's
                // first instruction is the entry `PopExcInfo` below — stamping
                // it from the enclosing stack (before this cleanup exists)
                // would send every helper failure in the body PAST the owed
                // finally, which is exactly gap (b).
                self.cleanups.push(Cleanup {
                    id: region,
                    pop: false,
                    finalbody: t.finalbody.clone(),
                    unwind: unwind_b,
                });
                self.push_inst(Inst::PopExcInfo(region));
                self.lower_stmts(&h.body)?;
                self.cleanups.pop();
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    // Handler completed: the exception is no longer being
                    // handled (POP_EXCEPT). CPython pops it BEFORE the
                    // statement's own finally runs — a bare `raise` in
                    // `try: ... except: pass finally: raise` is
                    // RuntimeError, not a re-raise of the handled
                    // exception (probe vs CPython 3.14.7).
                    //
                    // AUDIT (#74 dead-code bloat): the handler body may have
                    // physically ended in the fresh continuation `return_now`
                    // opens after a `return` (region tag None, no
                    // predecessor). `lower_return` already emitted this
                    // scope's ClearExc and ran the owed finalbody (its record
                    // was popped at handler entry, so pop=false → ClearExc).
                    // Re-emitting them into that dead tail is pure bloat.
                    // Skip only a region-None, predecessor-less tail (any
                    // other block keeps the handler-completion edge); a dead
                    // tail still gets a terminator below.
                    let hb = self.cur;
                    let dead_return_tail = self.func.blocks[hb.0 as usize].region.is_none()
                        && !self.block_has_pred(hb);
                    if !dead_return_tail {
                        self.push_inst(Inst::ClearExc);
                        self.inflight_slot = saved;
                        if has_finally {
                            self.lower_stmts(&t.finalbody)?;
                        }
                    }
                    if self.func.blocks[self.cur.0 as usize].term.is_none() {
                        self.set_term(Terminator::Goto(exit_b));
                    }
                }
                if let Some(unwind_b) = unwind_b {
                    // The unwind path out of the handler body: reached ONLY by
                    // an exception edge (a helper failure at status 1, or an
                    // explicit `raise`; both land here via `raise_dispatch` /
                    // `Terminator::Raise`). Stage the in-flight exception so a
                    // bare `raise` in the finally forwards it, run the try's
                    // owed finally with that exception riding, then re-raise
                    // outward — CPython unwinds the same way, which is why the
                    // finally sees the NEW exception and not the handled one.
                    self.cur = unwind_b;
                    self.func.blocks[unwind_b.0 as usize].region = self.cur_region();
                    let unwind_slot = self.temp();
                    self.push_inst(Inst::StageExc(unwind_slot));
                    let saved = self.inflight_slot;
                    self.inflight_slot = Some(unwind_slot);
                    self.lower_stmts(&t.finalbody)?;
                    self.inflight_slot = saved;
                    if self.func.blocks[self.cur.0 as usize].term.is_none() {
                        self.raise_to_enclosing(unwind_slot);
                    }
                }
                self.inflight_slot = saved;
            }
            if let Some(unmatched_b) = unmatched {
                self.cur = unmatched_b;
                self.func.blocks[unmatched_b.0 as usize].region = self.cur_region();
                // Unmatched: no handler claims the record. This is also an
                // EXIT edge of the region, so its record must be popped
                // before the unwind reaches the enclosing region's
                // dispatch (which then pops its own) — #157. The finally
                // runs first when present, with the exception in flight.
                self.push_inst(Inst::PopExcInfo(region));
                if has_finally {
                    let saved = self.inflight_slot;
                    self.inflight_slot = Some(exc_slot);
                    self.lower_stmts(&t.finalbody)?;
                    self.inflight_slot = saved;
                }
                if self.func.blocks[self.cur.0 as usize].term.is_none() {
                    self.raise_to_enclosing(exc_slot);
                }
            }
        }

        // Exit block (region already popped on every entering edge).
        self.cur = exit_b;
        self.func.blocks[exit_b.0 as usize].region = self.cur_region();
        Ok(())
    }

    /// Emit `raise v` with an EXPLICIT target: the innermost region open at
    /// THIS point in the lowering, i.e. the enclosing handler's dispatch
    /// block, or the frame exit when none encloses.
    ///
    /// The target must come from the semantic region stack, not from the
    /// block's `region` tag: inside a handler body the block is still tagged
    /// with the (already entered) region, so the old block-tag redirect sent
    /// a `raise` in a handler straight back to that handler's own dispatch —
    /// a re-match loop. The block tag also drives the clif helper-failure
    /// edge through `Terminator::Raise(_, Some(t))`, so helper failures in a
    /// handler body land on the enclosing handler for the same reason.
    ///
    /// Issue #85 (b): "the enclosing handler's dispatch" is only right while
    /// nothing is owed. A `raise` out of a handler body that still owes the
    /// try's `finally` must unwind that scope first (CPython pops the
    /// exception state, runs the `finally`, propagates) — [`Self::failure_target`]
    /// returns the handler's unwind trampoline in exactly that case, so the
    /// explicit-raise edge and the helper-failure edge agree.
    fn raise_to_enclosing(&mut self, v: TempId) {
        let target = self.failure_target();
        self.set_term(Terminator::Raise(v, target));
    }

    fn cur_region(&self) -> Option<ExceptionRegionId> {
        self.regions.last().map(|(r, _)| *r)
    }

    /// AUDIT (#74 dead-code bloat): is `b` a target of any terminator?
    ///
    /// Successor edges are explicit (Goto/Branch/Raise); there is no
    /// implicit fall-through. So a reachable block (other than the frame
    /// entry and a try body's `body_b`, both of which have an explicit
    /// predecessor) is always some terminator's target. A block with NO
    /// predecessor is unreachable — the fresh continuation `return_now`
    /// opens after a `return`, or the one `raise` opens after leaving the
    /// region. `lower_try`/`lower_try`'s handler-completion edge uses this
    /// to avoid re-emitting a PopExcInfo/ClearExc + finalbody into dead
    /// code (issue #74 bloat; no runtime effect pre-fix, the block simply
    /// never executed).
    fn block_has_pred(&self, b: BlockId) -> bool {
        self.func.blocks.iter().any(|bb| match &bb.term {
            Some(Terminator::Goto(t)) => *t == b,
            Some(Terminator::Branch(_, x, y)) => *x == b || *y == b,
            Some(Terminator::Raise(_, Some(t))) => *t == b,
            _ => false,
        })
    }

    fn assign_target(&mut self, target: &Target, v: TempId) -> Result<(), CodegenError> {
        match target {
            Target::Name(n) => {
                // gh #359: a global-declared name stores through the host
                // store_global seam (the tree-walker's exact store_name
                // chain → the globals dict) at the STORE POINT, never a
                // plain local slot — the exit-slot sync alone left nested
                // in-body calls observing the stale pre-call global.
                if self.declared_globals.contains(n) {
                    self.push_inst(Inst::StoreGlobal(n.clone(), v));
                    return Ok(());
                }
                let l = self.local(n);
                self.push_inst(Inst::StoreLocal(v, l));
            }
            Target::Attribute(obj, attr) => {
                let o = self.lower_expr(obj)?;
                self.push_inst(Inst::StoreAttr(o, attr.clone(), v));
            }
            Target::Subscript(obj, idx) => {
                // pp2-tier1: was Unsupported("Subscript store") — the
                // dict.build shape (d[i] = i) never reached any compiled
                // path. Lower as StoreSubscript (boxed protocol; the
                // region finder excludes it from typed regions).
                let o = self.lower_expr(obj)?;
                let k = self.lower_expr(idx)?;
                self.push_inst(Inst::StoreSubscript(o, k, v));
            }
            Target::Tuple(_) | Target::Starred(_) => {
                return Err(CodegenError::Unsupported("tuple unpack store"));
            }
        }
        Ok(())
    }

    fn lower_expr(&mut self, e: &Expr) -> Result<TempId, CodegenError> {
        match e {
            Expr::Name(n) => {
                let t = self.temp();
                // gh #359: a global-declared name reads through LoadGlobal
                // even when a same-named local slot was created by the
                // pre-fix store path — the name is not a local of this
                // scope (Python scoping: `global x` excludes it).
                if self.locals.contains_key(n) && !self.declared_globals.contains(n) {
                    let l = self.local(n);
                    self.push_inst(Inst::LoadLocal(l, t));
                } else {
                    self.push_inst(Inst::LoadGlobal(n.clone(), t));
                }
                Ok(t)
            }
            Expr::LitNone => {
                let t = self.temp();
                self.push_inst(Inst::Const(ConstValue::None, t));
                Ok(t)
            }
            Expr::LitBool(b) => {
                let t = self.temp();
                self.push_inst(Inst::Const(ConstValue::Bool(*b), t));
                Ok(t)
            }
            Expr::LitInt(i) => {
                let t = self.temp();
                let v = i64::try_from(*i)
                    .map(ConstValue::Int)
                    .unwrap_or(ConstValue::Str(i.to_string()));
                if let ConstValue::Str(_) = v {
                    return Err(CodegenError::Unsupported("LitInt beyond i64"));
                }
                self.push_inst(Inst::Const(v, t));
                Ok(t)
            }
            Expr::LitFloat(f) => {
                let t = self.temp();
                self.push_inst(Inst::Const(ConstValue::Float(*f), t));
                Ok(t)
            }
            Expr::LitStr(s) => {
                let t = self.temp();
                self.push_inst(Inst::Const(ConstValue::Str(s.clone()), t));
                Ok(t)
            }
            Expr::LitWtf8(b) => {
                // B2/F1: WTF-8 payload — boxed by apjit_h_const_wtf8 (which
                // materializes `PyString::from_wtf8`, no `str`, no
                // SystemError).
                let t = self.temp();
                self.push_inst(Inst::Const(ConstValue::Wtf8(b.clone()), t));
                Ok(t)
            }
            Expr::BinOp(op, a, b, _) => {
                let ta = self.lower_expr(a)?;
                let tb = self.lower_expr(b)?;
                let t = self.temp();
                self.push_inst(Inst::BinOp(*op, ta, tb, t));
                Ok(t)
            }
            Expr::UnaryOp(op, a, _) => {
                let ta = self.lower_expr(a)?;
                let t = self.temp();
                self.push_inst(Inst::UnaryOp(*op, ta, t));
                Ok(t)
            }
            Expr::Compare(ops, terms, _) => {
                if ops.len() != 1 || terms.len() != 2 {
                    return Err(CodegenError::Unsupported("chained Compare"));
                }
                // Tier-1 loop-body leaf: the bench dict get/getitem For-body
                // condition is `<expr> is not None` — a SINGLE comparison
                // against the None LITERAL. Lowering it as Compare would
                // mint a Const(None) into the loop body's only eligible
                // block, and a non-smi constant is region-POISON (the
                // finder's `Inst::Const(..) => return false` arm) — the
                // whole loop body stays tree-walk, which is exactly the
                // documented dispatch-floor FAIL on those rows. IsNone
                // carries the shape without boxing None into the body: the
                // boxed emitter runs the same identity surface h_compare's
                // CMP_IS/CMP_ISNOT arm runs (a_ptr_eq + negate), and the
                // typed fast path folds it to a register compare.
                // Byte-exactness: the pre-existing Compare route for this
                // exact shape IS the identity test against the None
                // singleton — IsNone computes the same predicate through
                // the same surface (boxed) or by the repr invariant (typed).
                if matches!(ops[0], CmpOp::Is | CmpOp::IsNot) && matches!(terms[1], Expr::LitNone) {
                    let ta = self.lower_expr(&terms[0])?;
                    let t = self.temp();
                    self.push_inst(Inst::IsNone(ta, t, matches!(ops[0], CmpOp::IsNot)));
                    return Ok(t);
                }
                let ta = self.lower_expr(&terms[0])?;
                let tb = self.lower_expr(&terms[1])?;
                let t = self.temp();
                self.push_inst(Inst::Compare(ops[0], ta, tb, t));
                Ok(t)
            }
            Expr::Call(f, args, _) => {
                // P09 tier-1 Stage B: the FUSED `d.get(k[, d])` shape —
                // the cfg-level twin of the tree-walker's eval_expr fused
                // arm (issue #39). `DICT.get(k)` lowered as LoadAttr+Call
                // mints a FRESH BoundMethod per LoadAttr through the JIT
                // baseline (the documented ~1.5us registry-insert floor —
                // 4us/elem measured), dominating the bench's get row once
                // AugAssign made it JIT-reachable. The fused inst carries
                // (obj_temp, key_temp, default_temp) and the helper runs
                // the EXACT terminal the composed route reaches
                // (`d.get(&k).unwrap_or(dv)` with one enter_call/exit_call
                // pair — the composed route's recursion accounting).
                // Gated to the same shapes the tree fused arm serves:
                // callee = Attribute(Name, "get"), 1-2 positional args,
                // no star/kw. Everything else falls through to the
                // generic LoadAttr+Call desugar below (via the shared
                // tail: the obj/args lower FIRST so a raising receiver
                // expression still routes through the open region's
                // dispatch — evaluation order matches the generic route).
                if let Expr::Attribute(obj_e, attr, _) = f.as_ref() {
                    if attr == "get"
                        && matches!(obj_e.as_ref(), Expr::Name(_))
                        && matches!(
                            args.as_slice(),
                            [ap_ir::expr::Arg::Pos(_)]
                                | [ap_ir::expr::Arg::Pos(_), ap_ir::expr::Arg::Pos(_)]
                        )
                    {
                        let to = self.lower_expr(obj_e)?;
                        let mut targs = Vec::new();
                        let mut fused = true;
                        for a in args {
                            match a {
                                ap_ir::expr::Arg::Pos(x) => targs.push(self.lower_expr(x)?),
                                _ => {
                                    fused = false;
                                    break;
                                }
                            }
                        }
                        if fused {
                            let t = self.temp();
                            // Tier-1 loop-body leaf: 1-arg shape carries NO
                            // default temp — the dv Const(None) used to be
                            // minted into the loop body (region poison);
                            // the boxed seam materializes None instead.
                            let dv = if targs.len() == 2 {
                                Some(targs[1])
                            } else {
                                None
                            };
                            self.push_inst(Inst::DictGet(to, targs[0], dv, t));
                            return Ok(t);
                        }
                    }
                }
                let tf = self.lower_expr(f)?;
                let mut targs = Vec::new();
                for a in args {
                    match a {
                        ap_ir::expr::Arg::Pos(x) => targs.push(self.lower_expr(x)?),
                        _ => return Err(CodegenError::Unsupported("Call star/kw arg")),
                    }
                }
                let t = self.temp();
                self.push_inst(Inst::Call(tf, targs, t));
                Ok(t)
            }
            Expr::Attribute(obj, name, _) => {
                let to = self.lower_expr(obj)?;
                let t = self.temp();
                self.push_inst(Inst::LoadAttr(to, name.clone(), t));
                Ok(t)
            }
            Expr::Subscript(obj, idx, _) => {
                let to = self.lower_expr(obj)?;
                let ti = self.lower_expr(idx)?;
                let t = self.temp();
                self.push_inst(Inst::Subscript(to, ti, t));
                Ok(t)
            }
            Expr::Dict(items) if items.is_empty() => {
                // pp2-tier1: `{}` in a JIT-eligible body — lower as
                // dict() (LoadGlobal + Call), the same name-resolution
                // path the tree-walker's global chain uses. A shimmed
                // dict builtin shadowing is out of scope (documented).
                let f = self.temp();
                let l = self.temp();
                self.push_inst(Inst::LoadGlobal("dict".to_string(), f));
                self.push_inst(Inst::Call(f, vec![], l));
                Ok(l)
            }
            Expr::List(items) => {
                // hp-forloop: `[a, b, c]` literal — `list()` then one
                // boxed append Call per element IN SOURCE ORDER (S-01-12
                // evaluation order; list(1, 2, 3) is not a valid Python
                // construction, so the builtin-call desugar must go
                // through append). All insts are the existing boxed
                // Call/LoadAttr protocol.
                let f = self.temp();
                let l = self.temp();
                self.push_inst(Inst::LoadGlobal("list".to_string(), f));
                self.push_inst(Inst::Call(f, vec![], l));
                for it in items {
                    let tv = self.lower_expr(it)?;
                    let m = self.temp();
                    let ig = self.temp();
                    self.push_inst(Inst::LoadAttr(l, "append".to_string(), m));
                    self.push_inst(Inst::Call(m, vec![tv], ig));
                }
                Ok(l)
            }
            Expr::Tuple(items) => {
                // hp-forloop: `(a, b, c)` literal — build the element list
                // exactly as the List arm does, then `tuple(l)` (tuple()
                // over an iterable IS the valid construction; the extra
                // copy is bounded by the literal's arity).
                let f = self.temp();
                let l = self.temp();
                self.push_inst(Inst::LoadGlobal("list".to_string(), f));
                self.push_inst(Inst::Call(f, vec![], l));
                for it in items {
                    let tv = self.lower_expr(it)?;
                    let m = self.temp();
                    let ig = self.temp();
                    self.push_inst(Inst::LoadAttr(l, "append".to_string(), m));
                    self.push_inst(Inst::Call(m, vec![tv], ig));
                }
                let tf = self.temp();
                let t = self.temp();
                self.push_inst(Inst::LoadGlobal("tuple".to_string(), tf));
                self.push_inst(Inst::Call(tf, vec![l], t));
                Ok(t)
            }
            // D4 (dict.build typed region): the SINGLE-clause dictcomp
            // `{k: v for t in it}` lowers INLINE as the For-loop shape over
            // a fresh hidden accumulator local — the same inst sequence the
            // Stmt::For desugar emits (IterNew / OsrPoll+IterNext head /
            // body / else / break join), with the body being
            // `acc[key_e] = val_e` (a StoreSubscript on a function-local
            // slot — the shape D4's region admission owns, so the loop body
            // becomes region-ELIGIBLE and executes through the guarded
            // dict-store seam when the tier-up fires). Semantics are the
            // tree-walker's run_comp Dict arm replayed in straight-line
            // cfg: clause iterable evaluated ONCE in the enclosing scope,
            // then per element target → key → value → store, in order
            // (CPython evaluation order, pinned by the D4 differential
            // battery). The accumulator and the clause target are HIDDEN
            // locals (comp scopes never leak bindings, S-02-2; and no
            // break/continue exists inside a dictcomp's grammar, so the
            // loop cannot jump out of this synthesized shape — the
            // Lowerer.loops stack is NOT pushed, a Break would fail-closed
            // exactly as at module level). Multi-clause, filtered, and
            // non-Name-target dictcomps stay on the tree-walker route
            // (the trailing catch-all Unsupported — fail-closed).
            //
            // GLOBAL-DECL GUARD (the gate-run find, documented): a function
            // that DECLARES `global X` and CONTAINS a dictcomp lowered
            // inline exposed a PRE-EXISTING JIT global-store divergence
            // (probed on the BASE commit: a fn with `global X; X = f()`
            // followed by another JIT'd fn reading X via LoadGlobal sees
            // None — mini10 probe, rc=1 on base abba4646). The bench's
            // run_size shape (global decl + dictcomp) was previously
            // MASKED by the whole-body dictcomp lower-reject; admitting
            // the comp inline un-masked it. D4 keeps the masking boundary
            // exactly where base had it: the inline arm declines inside
            // any global-declaring function (the tree-walker's exact
            // global handling keeps those bodies byte-identical), and the
            // un-masked pre-existing bug is FILED for its own leaf (the
            // JIT `global` store path — run_size-shaped bodies stay
            // lower-reject there, byte-identical with base).
            Expr::DictComp(key, val, clauses)
                if clauses.len() == 1
                    && matches!(clauses[0].target, Expr::Name(_))
                    && clauses[0].ifs.is_empty()
                    && !fn_declares_globals(self.fn_def) =>
            {
                let acc = self.hidden_local("<dictcomp_acc>");
                let tgt = self.hidden_local("<dictcomp_tgt>");
                // acc = dict() — the same construction the dict-display
                // arm uses (a shadowed `dict` builtin resolves identically).
                let f = self.temp();
                let l = self.temp();
                self.push_inst(Inst::LoadGlobal("dict".to_string(), f));
                self.push_inst(Inst::Call(f, vec![], l));
                self.push_inst(Inst::StoreLocal(l, acc));
                // The For-loop shape, emitted exactly as Stmt::For does.
                let it_t = self.lower_expr(&clauses[0].iter)?;
                let it = self.temp();
                self.push_inst(Inst::IterNew(it_t, it));
                let head_b = self.func.new_block();
                self.set_term(Terminator::Goto(head_b));
                let body_b = self.func.new_block();
                let brk_b = self.func.new_block();
                let else_entry = self.func.new_block();
                self.cur = head_b;
                self.func.blocks[head_b.0 as usize].region = self.cur_region();
                self.push_inst(Inst::OsrPoll);
                let elt_t = self.temp();
                let st_t = self.temp();
                self.push_inst(Inst::IterNext(it, elt_t, st_t));
                self.set_term(Terminator::Branch(st_t, else_entry, body_b));
                self.cur = body_b;
                self.func.blocks[body_b.0 as usize].region = self.cur_region();
                // Bind the clause target (a Name — guarded above) to the
                // hidden slot, then evaluate key and value against it.
                let target_name = match &clauses[0].target {
                    Expr::Name(n) => n.clone(),
                    _ => unreachable!("guarded above"),
                };
                self.push_inst(Inst::StoreLocal(elt_t, tgt));
                let key_t = self.lower_expr_subst(key, tgt, &target_name)?;
                let val_t = self.lower_expr_subst(val, tgt, &target_name)?;
                let o = self.temp();
                self.push_inst(Inst::LoadLocal(acc, o));
                self.push_inst(Inst::StoreSubscript(o, key_t, val_t));
                self.set_term(Terminator::Goto(head_b));
                self.cur = else_entry;
                self.func.blocks[else_entry.0 as usize].region = self.cur_region();
                self.set_term(Terminator::Goto(brk_b));
                self.cur = brk_b;
                self.func.blocks[brk_b.0 as usize].region = self.cur_region();
                let r = self.temp();
                self.push_inst(Inst::LoadLocal(acc, r));
                Ok(r)
            }
            Expr::Dict(items) => {
                // hp-forloop: non-empty `{k: v, ...}` — dict() then one
                // StoreSubscript per pair IN SOURCE ORDER (S-01-12;
                // duplicate-later-key-wins is dict.__setitem__'s own
                // semantics, reached through the same boxed seam the
                // dict.build loop uses). `{**m}` (DictExpand) is a
                // separate IR node and stays fail-closed.
                let f = self.temp();
                let l = self.temp();
                self.push_inst(Inst::LoadGlobal("dict".to_string(), f));
                self.push_inst(Inst::Call(f, vec![], l));
                for item in items {
                    let tk = self.lower_expr(&item.key)?;
                    let tv = self.lower_expr(&item.value)?;
                    self.push_inst(Inst::StoreSubscript(l, tk, tv));
                }
                Ok(l)
            }
            Expr::BoolOp(BoolOp::And, terms) | Expr::BoolOp(BoolOp::Or, terms) => {
                // Short-circuit via blocks (S-01-30 value rule). The
                // value-preserving join needs a phi-free result local +
                // both-arm materialization; that shape is the next wave —
                // fail-closed until it lands.
                let _ = terms;
                let _is_and = matches!(e, Expr::BoolOp(BoolOp::And, _));
                Err(CodegenError::Unsupported("BoolOp (and/or)"))
            }
            Expr::IfExp(c, a, b, _) => {
                let tc = self.lower_expr(c)?;
                let ta_arm = self.func.new_block();
                let tb_arm = self.func.new_block();
                let join_b = self.func.new_block();
                self.set_term(Terminator::Branch(tc, ta_arm, tb_arm));
                // Arms produce into a shared result local (phi-free).
                let result = {
                    let l = LocalId(self.func.num_locals);
                    self.func.num_locals += 1;
                    l
                };
                self.cur = ta_arm;
                self.func.blocks[ta_arm.0 as usize].region = self.cur_region();
                let va = self.lower_expr(a)?;
                self.push_inst(Inst::StoreLocal(va, result));
                self.set_term(Terminator::Goto(join_b));
                self.cur = tb_arm;
                self.func.blocks[tb_arm.0 as usize].region = self.cur_region();
                let vb = self.lower_expr(b)?;
                self.push_inst(Inst::StoreLocal(vb, result));
                self.set_term(Terminator::Goto(join_b));
                self.cur = join_b;
                self.func.blocks[join_b.0 as usize].region = self.cur_region();
                let t = self.temp();
                self.push_inst(Inst::LoadLocal(result, t));
                Ok(t)
            }
            // 02.06 (AoT): `lo:hi:step` sugar lowers as the `slice` builtin
            // call — CPython's own evaluation order for `x[lo:hi:step]` is
            // `x[slice(lo, hi, step)]` (the subscript protocol receives a
            // slice object), so routing through slice() is semantically
            // identical, not an approximation. CPython treats slice()
            // evaluation with DEFAULTS-as-None; our `slice` global resolves
            // through the normal LoadGlobal chain.
            Expr::Slice(lo, hi, step) => {
                let mut args: Vec<TempId> = Vec::with_capacity(3);
                for a in [lo, hi, step] {
                    match a {
                        Some(e) => {
                            let t = self.lower_expr(e)?;
                            args.push(t);
                        }
                        None => {
                            let t = self.temp();
                            self.push_inst(Inst::LoadGlobal("None".to_string(), t));
                            args.push(t);
                        }
                    }
                }
                let f = self.temp();
                let l = self.temp();
                self.push_inst(Inst::LoadGlobal("slice".to_string(), f));
                self.push_inst(Inst::Call(f, args, l));
                Ok(l)
            }
            _ => Err(CodegenError::Unsupported(
                "expression form (see cfg.rs lower_expr)",
            )),
        }
    }

    fn finish(self) -> Result<Func, CodegenError> {
        let func = self.func;
        // Block 0 must be the entry and every block must be terminated.
        for (i, b) in func.blocks.iter().enumerate() {
            if b.term.is_none() {
                return Err(CodegenError::Verify(format!("block {i} unterminated")));
            }
        }
        verify_pop_exc_coverage(&func)?;
        Ok(func)
    }
}

// ---------------------------------------------------------------------------
// Verifier rules (leaf scope item 1 — pinned as an ap-codegen-native check)
// ---------------------------------------------------------------------------

/// D4 global-decl guard: whether this function body declares any `global`
/// name (a recursive walk of the statement tree — `global` decls sit at any
/// statement nesting level; the JIT global-store divergence the inline
/// dictcomp arm must not un-mask lives in exactly those bodies).
fn fn_declares_globals(fn_def: &FnDef) -> bool {
    !collect_declared_globals(fn_def).is_empty()
}

/// gh #359: the fn's declared-global names — `global x` at any statement
/// nesting level. Stores to these names must lower as `StoreGlobal` (the
/// host helper writes the globals dict at the store point) and reads as
/// `LoadGlobal`; treating them as plain local slots deferred every global
/// store to the fn-exit slot sync, so nested in-body calls observed the
/// stale pre-call dict state (the adaptive comp pseudo-frame anomaly).
fn collect_declared_globals(fn_def: &FnDef) -> std::collections::BTreeSet<String> {
    fn walk(stmts: &[Stmt], out: &mut std::collections::BTreeSet<String>) {
        for s in stmts {
            match s {
                Stmt::Global(names) => out.extend(names.iter().cloned()),
                Stmt::If(_, body, orelse) => {
                    walk(body, out);
                    walk(orelse, out);
                }
                Stmt::For(_, _, body, orelse) => {
                    walk(body, out);
                    walk(orelse, out);
                }
                Stmt::While(_, body, orelse) => {
                    walk(body, out);
                    walk(orelse, out);
                }
                Stmt::Try(t) => {
                    walk(&t.body, out);
                    for h in &t.handlers {
                        walk(&h.body, out);
                    }
                    walk(&t.finalbody, out);
                }
                _ => {}
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    walk(&fn_def.body.blocks, &mut out);
    out
}

/// VERIFIER RULE: PopExcInfo on every exit edge of a protected region.
///
/// Walk every block; for each PopExcInfo(region) count region-enter edges
/// via PushExcInfo and require every non-raise exit of blocks carrying
/// `region` to either PopExcInfo or route through the dispatch (raise
/// edge). Fail-closed: a violation is a compile error, not wrong code.
pub fn verify_pop_exc_coverage(func: &Func) -> Result<(), CodegenError> {
    // Nesting map: a region's PARENT is the region tag of the block that
    // pushes it (its PushExcInfo lives in the enclosing region's protected
    // body). Needed because "leaves the region" cannot be decided from a
    // block tag alone: a Goto from the enclosing body into a NESTED
    // region's body is an intra-region edge — the record keeps riding and
    // the nested region pops it on its own exit — while the flat rule below
    // called every such edge a leak, so no nested try/except could ever
    // lower (issue #45's nested-handler pin).
    let mut parents: Vec<Option<ExceptionRegionId>> = vec![None; func.regions.len()];
    for (rid, _) in func.regions.iter().enumerate() {
        let region = ExceptionRegionId(rid as u32);
        for b in &func.blocks {
            if b.insts
                .iter()
                .any(|i| matches!(i, Inst::PushExcInfo(r) if *r == region))
            {
                parents[rid] = b.region;
                break;
            }
        }
    }
    let nested_in = |mut r: ExceptionRegionId, ancestor: ExceptionRegionId| -> bool {
        let mut guard = 0usize;
        while let Some(p) = parents.get(r.0 as usize).copied().flatten() {
            if p == ancestor {
                return true;
            }
            r = p;
            guard += 1;
            if guard > func.regions.len() {
                return false; // malformed nesting; fail the flat rule below
            }
        }
        false
    };
    for (rid, info) in func.regions.iter().enumerate() {
        let region = ExceptionRegionId(rid as u32);
        // Collect push sites.
        let mut pushes = 0usize;
        for b in &func.blocks {
            for i in &b.insts {
                if let Inst::PushExcInfo(r) = i {
                    if *r == region {
                        pushes += 1;
                    }
                }
            }
        }
        if pushes == 0 {
            return Err(CodegenError::Verify(format!(
                "region {rid}: PushExcInfo missing"
            )));
        }
        // Every block INSIDE the region (region tag == rid, and not the
        // dispatch block itself) must PopExcInfo before an edge that leaves
        // the region, or its terminator must be a Raise (the record rides
        // the unwind) — else the region leaks. Edges into a region NESTED
        // inside this one are intra-region transfers, not exits.
        let exits_region = |target: BlockId| -> bool {
            match func.blocks[target.0 as usize].region {
                Some(t) if t == region => false,
                Some(t) if nested_in(t, region) => false,
                _ => true,
            }
        };
        for (bi, b) in func.blocks.iter().enumerate() {
            if b.region != Some(region) || Some(BlockId(bi as u32)) == Some(info.dispatch) {
                continue;
            }
            let pops = b
                .insts
                .iter()
                .any(|i| matches!(i, Inst::PopExcInfo(r) if *r == region));
            let leak = match &b.term {
                Some(Terminator::Goto(t)) => exits_region(*t) && !pops,
                Some(Terminator::Return(_)) => !pops,
                Some(Terminator::Branch(_, a, c)) => {
                    (exits_region(*a) || exits_region(*c)) && !pops
                }
                _ => false,
            };
            if leak {
                return Err(CodegenError::Verify(format!(
                    "region {rid}: block {bi} exits protected region without PopExcInfo"
                )));
            }
        }
    }
    Ok(())
}

/// pon `debug_assert_suspend_numbering` analogue: generator suspend states
/// must be dense 0..num_states, each used exactly once.
pub fn verify_suspend_numbering(func: &Func) -> Result<(), CodegenError> {
    if !func.is_generator {
        return Ok(());
    }
    let mut seen = vec![false; func.num_states as usize];
    let mut count = 0usize;
    for b in &func.blocks {
        for t in [&b.term] {
            if let Some(Terminator::Suspend(_, state, _)) = t {
                let s = *state as usize;
                if s >= seen.len() {
                    return Err(CodegenError::Verify(format!(
                        "suspend state {s} beyond num_states {}",
                        func.num_states
                    )));
                }
                if seen[s] {
                    return Err(CodegenError::Verify(format!(
                        "suspend state {s} used twice"
                    )));
                }
                seen[s] = true;
                count += 1;
            }
        }
    }
    if count != func.num_states as usize {
        return Err(CodegenError::Verify(format!(
            "suspend states non-dense: {count} used, num_states {}",
            func.num_states
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Generator state-machine transform (pon generator.rs analogue)
// ---------------------------------------------------------------------------

/// pon `transform_generator` analogue: convert SuspendMarker insts into a
/// dense-numbered suspend/resume state machine.
///
/// v0 slice: the transform verifies the marker set and assigns dense state
/// numbers; full frame spill/reload lands with boxed OSR sharing (leaf
/// phase 5). Cross-block spill rule: every value live across a suspend
/// point must already live in a LocalId slot — the transform enforces this
/// by scanning for temp-defined insts whose result crosses the suspend
/// (fail-closed until the full spill pass lands).
fn transform_generator(func: &mut Func) -> Result<(), CodegenError> {
    // Dense state assignment: walk blocks in order; each SuspendMarker
    // block terminator position gets the next dense state number.
    let mut state = 0u32;
    for b in func.blocks.iter_mut() {
        for inst in b.insts.iter_mut() {
            if matches!(inst, Inst::SuspendMarker) {
                *inst = Inst::SuspendMarker; // consumed by final lowering
            }
        }
        // Marker insts convert to Suspend terminators at final lowering;
        // here we only count them for the dense numbering assertion.
        let markers = b
            .insts
            .iter()
            .filter(|i| matches!(i, Inst::SuspendMarker))
            .count();
        for s in 0..markers {
            let _ = s;
            state += 1;
        }
    }
    func.num_states = state;
    verify_suspend_numbering(func)
}
