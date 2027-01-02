//! Final lowering: cfg::Func → Cranelift CLIF → JIT'd machine code.
//!
//! THE FEEDBACK-SLOT STAGE (leaf Risk 5): slots are assigned HERE and
//! only here — never on the structured tree, never mid-CFG. Assignment is
//! deterministic (site order within block order), and [`SlotPlan`]
//! carries the slot count so a snapshot mismatch is a compile failure →
//! disable, not a wrong answer.
//!
//! Codegen discipline: boxed-Value baseline (pon baseline.rs analogue).
//! Every helper call goes through [`crate::runtime`] — the ap-obj trait
//! surface only. Every helper failure branches to the block's raise edge
//! (fail-closed control flow; no silent value falls through an error).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::cfg::{ConstValue, Func, Inst, LocalId, TempId, Terminator};
use crate::feedback::FeedbackCell;
use crate::runtime as rt;
use crate::runtime::GUARD_FAIL_SENTINEL;
use crate::CodegenError;
use cranelift::codegen::ir::{types, BlockArg, FuncRef, Function, InstBuilder};
use cranelift::codegen::isa::TargetIsa;
use cranelift::frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift::prelude::*;
use cranelift_module::{Module, ModuleError};

/// Assigned feedback slot for one specializable site + the whole-plan
/// count (Risk-5: snapshot carries slot-count; mismatch = compile
/// failure → disable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotPlan {
    /// One slot per specializable site, in deterministic (block, inst)
    /// order. Slot NUMBERS are indices into this vec.
    pub sites: Vec<SiteKind>,
}

/// Which specializable kind a slot guards (pon `FeedbackKind` analogue —
/// the kind is static per site, no runtime kind bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteKind {
    BinOp,
    LoadAttr,
    LoadGlobal,
    Call,
    /// P09 tier-1 Stage A: Subscript-read sites record (obj_tag, key_tag)
    /// so the baseline helper dispatch can pick the specialized dict
    /// helper. Region eligibility is UNCHANGED (Subscript stays
    /// region-ineligible — Stage B owns that).
    Subscript,
    /// D5: an IterNext site records `(val_tag, IterVal)` — the hotness
    /// signal for loop shapes whose body has no other specializable site
    /// (the dedicated dict.iter bench shape). The slot id is otherwise
    /// unused (the baseline helper records; nothing speculates on it).
    IterNext,
    /// PC stage 3 leaf 03-b: a DictGet site (the fused `d.get(k[, dv])`
    /// desugar) records `(obj_tag, key_tag)` — the value feedback site the
    /// bare-get typing arm reads. The baseline h_dict_get records on its
    /// success path; the slot id also keys the typed admission
    /// (mono_dict_int_site probe at plan time).
    DictGet,
    /// fused-loop leaf 9: an AugOp site records `(cur_tag, rhs_tag)` —
    /// the hotness signal for augop-only loop bodies (`total += i` while
    /// shapes have NO BinOp site in the lowered cfg; before this site the
    /// body had no specializable site at all and never reached the
    /// has_int_hotness enqueue gate, so augop-only loops never tiered up).
    /// The baseline h_augop records on its success path; nothing
    /// speculates on the slot beyond the hotness gate (the typed arms
    /// lower AugOp identically to BinOp from the static admission).
    AugOp,
}

/// The shared specializable-site predicate: the ONE definition of "this
/// inst owns a feedback slot", consumed by `SlotPlan::assign` AND the
/// 02.05c infer/typed passes (Risk-5: one walk order, computed not stored).
pub fn specializable(inst: &Inst) -> Option<SiteKind> {
    match inst {
        Inst::BinOp(..) => Some(SiteKind::BinOp),
        Inst::LoadAttr(..) => Some(SiteKind::LoadAttr),
        Inst::LoadGlobal(..) => Some(SiteKind::LoadGlobal),
        Inst::Call(..) => Some(SiteKind::Call),
        Inst::Subscript(..) => Some(SiteKind::Subscript),
        // P09 tier-1 Stage B: the STORE site records the same
        // (obj_tag, key_tag) pair (the emit arm consumes a slot id).
        Inst::StoreSubscript(..) => Some(SiteKind::Subscript),
        // D5: the loop-step hotness site (see SiteKind::IterNext).
        Inst::IterNext(..) => Some(SiteKind::IterNext),
        // PC stage 3 leaf 03-b: the fused d.get desugar owns a feedback
        // slot (the (obj, key) tag pair the bare-get typing arm probes).
        // Slot-count parity: the baseline DictGet emit arm (and the typed
        // region arms) consume this counter in the same deterministic
        // walk; infer.rs's snap_idx bookkeeping advances for it too.
        Inst::DictGet(..) => Some(SiteKind::DictGet),
        // fused-loop leaf 9: `x op= e` owns a feedback slot — the
        // (cur, rhs) tag pair the has_int_hotness gate reads. Slot-count
        // parity: the baseline AugOp emit arm consumes this counter in
        // the same deterministic walk; infer.rs's snap_idx bookkeeping
        // advances for it (AugOp is a non-subscript site).
        Inst::AugOp(..) => Some(SiteKind::AugOp),
        _ => None,
    }
}

impl SlotPlan {
    /// Deterministic slot assignment over a lowered cfg::Func.
    pub fn assign(func: &Func) -> SlotPlan {
        let mut sites = Vec::new();
        for b in &func.blocks {
            for i in &b.insts {
                // 02.05c: the site predicate is shared with the infer/typed
                // passes (Risk-5 discipline) so both walks cannot drift.
                let k = specializable(i);
                if let Some(k) = k {
                    sites.push(k);
                }
            }
        }
        SlotPlan { sites }
    }

    pub fn len(&self) -> usize {
        self.sites.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
    }
}

/// One compiled JIT function: raw code + the entry signature.
pub struct JitFunc {
    /// `extern "C" fn(*mut ExecCtx) -> i32` pointer into JIT memory.
    pub code_ptr: *const u8,
    /// The feedback slot plan this compilation assigned (Risk 5:
    /// snapshot carries slot-count; mismatch = compile failure).
    pub slots: SlotPlan,
    /// Interned name table in the same first-appearance order the code
    /// embedded as immediates (02.05a — the entry hook copies this into
    /// ExecCtx::names; the old stub interned every name at index 0).
    pub name_table: Vec<String>,
    /// 02.05b: one feedback cell per SlotPlan site (index == slot id).
    /// The boxed helpers record operand tags into these; tier-1 (02.05c)
    /// snapshots from them. Populated even when the plan is empty (the
    /// Vec is empty too — consistent).
    pub feedback_cells: Vec<FeedbackCell>,
    /// libloading-style code blob handle (owning; dropped → unmapped).
    pub _blob: cranelift_jit::JITModule,
}

impl JitFunc {
    /// Call the compiled function. Returns Err(parked exception) on a
    /// raised Python exception.
    ///
    /// # Safety
    ///
    /// The code blob is alive as long as `self` is; `ctx` is
    /// exclusively borrowed for the call duration.
    pub unsafe fn call(&self, ctx: &mut rt::ExecCtx) -> Result<(), ap_obj::PyException> {
        match self.call_status(ctx) {
            CallOutcome::Completed => Ok(()),
            CallOutcome::Raised => Ok(()), // ret carries the raise; host reads it
            CallOutcome::Parked(e) => Err(e),
            CallOutcome::Malformed => Err(ap_obj::PyException::new(
                "SystemError",
                "JIT helper failed without parking an exception",
            )),
        }
    }
}

/// What [`JitFunc::call_status`] observed at the compiled boundary.
pub enum CallOutcome {
    /// Status 0: ret carries the return value.
    Completed,
    /// Status 1 with empty pending_exc: the h_raise terminator's exit —
    /// ret carries the raised exception INSTANCE (not a return value).
    /// hp-forloop (s031 gate): the host boundary (jit_call_body) converts
    /// it through the interpreter's exception-instance surface — the old
    /// behavior turned EVERY propagated JIT'd raise into a SystemError
    /// "JIT helper failed without parking an exception" (raise ValueError
    /// in a JIT'd fn caught at module level; the AoT boundary already
    /// handled this arm, jit_call_body never did).
    Raised,
    /// Status 1 with a helper-parked exception (the normal helper raise
    /// path — binop TypeError, call failure, ...).
    Parked(ap_obj::PyException),
    /// Status 1 with NEITHER: a helper failed fail-closed. Never a silent
    /// continue.
    Malformed,
}

impl JitFunc {
    /// Call with the raw outcome (see [`CallOutcome`]).
    ///
    /// # Safety
    ///
    /// Same contract as [`JitFunc::call`].
    pub unsafe fn call_status(&self, ctx: &mut rt::ExecCtx) -> CallOutcome {
        let f: extern "C" fn(*mut rt::ExecCtx) -> i32 = std::mem::transmute(self.code_ptr);
        let status = f(ctx as *mut rt::ExecCtx);
        match status {
            0 => CallOutcome::Completed,
            _ => match ctx.pending_exc.take() {
                Some(e) => CallOutcome::Parked(e),
                None => {
                    if matches!(ctx.ret, ap_obj::value::Value::None) {
                        CallOutcome::Malformed
                    } else {
                        CallOutcome::Raised
                    }
                }
            },
        }
    }
}

// The JIT module needs Send-adjacent handling; keep it owned by the
// thread that compiled it (the background tier-up driver joins before
// dropping — pon discipline). We do NOT implement Send; caller beware.

/// Running SlotPlan site-id cursor shared by the four specializable emit
/// sites (02.05b). The embedded immediate must equal the site's index in
/// `SlotPlan::sites` — emit_cfg walks blocks/insts in the same order
/// assign() does, so one counter keeps the two in lockstep. The plan rides
/// along for the emit-count lockstep assertion in compile_baseline
/// (fail-closed, Risk-5 discipline).
struct SiteCounter<'a> {
    idx: usize,
    #[allow(dead_code)] // lockstep documentation; assertion lives in compile_baseline
    plan: &'a SlotPlan,
}

impl SiteCounter<'_> {
    /// Take the next site id (the four emit sites share one counter —
    /// ids are the mixed-kind SlotPlan indices, in block walk order).
    fn next(&mut self) -> u32 {
        let id = self.idx as u32;
        self.idx += 1;
        id
    }
}

/// Compile a cfg::Func into machine code (boxed baseline).
///
/// Signature: `(ctx: *mut ExecCtx) -> i32`.
pub fn compile_baseline(func: &Func) -> Result<JitFunc, CodegenError> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .expect("clif.rs:119");
    flag_builder.set("is_pic", "false").expect("clif.rs:120");
    let flags = settings::Flags::new(flag_builder);
    let isa = cranelift_native::builder()
        .map_err(|_| CodegenError::Unsupported("native ISA unavailable"))?
        .finish(flags)
        .map_err(|_| CodegenError::Unsupported("ISA finish failed"))?;

    let mut jb =
        cranelift_jit::JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    // Helper symbols: declare the runtime helpers once.
    for (name, ptr) in helper_symbols() {
        jb.symbol(name, ptr);
    }
    let mut module = cranelift_jit::JITModule::new(jb);

    let mut name_table: Vec<String> = Vec::new();
    let compiled = jit_compile_module(&mut module, func, &mut name_table)?;
    Ok(JitFunc {
        code_ptr: compiled.code_ptr,
        slots: compiled.slot_plan,
        name_table: compiled.name_table,
        feedback_cells: (0..compiled.site_count)
            .map(|_| FeedbackCell::new())
            .collect(),
        _blob: module,
    })
}

/// The shared emit pipeline's product (the JIT-shape pieces).
pub struct CompiledFn {
    pub code_ptr: *const u8,
    pub slot_plan: SlotPlan,
    pub name_table: Vec<String>,
    pub site_count: usize,
}

/// THE SHARED PIPELINE (leaf 02.06 rebase, JIT shape): SlotPlan::assign →
/// flags → declare fn + helpers → emit_cfg_with_osr (no OSR polls: fn_key
/// 0) → define → finalize → code pointer. The object shape (link.rs's
/// emit_program_object) reuses declare/emit/define through
/// emit_cfg_into_object — same emit_cfg stage, same helper signatures, no
/// duplicated lowering.
fn jit_compile_module(
    module: &mut cranelift_jit::JITModule,
    func: &Func,
    name_table: &mut Vec<String>,
) -> Result<CompiledFn, CodegenError> {
    let slot_plan = SlotPlan::assign(func);

    let sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    let func_id = module
        .declare_function("apjit_fn", cranelift_module::Linkage::Local, &sig)
        .map_err(|e| CodegenError::Verify(format!("declare_function: {e}")))?;
    // 02.05b: populated by emit_cfg (sites actually emitted).
    #[allow(unused_assignments)] // read via expect() after the emit scope
    let mut site_count: Option<usize> = None;

    let frontend_config = module.isa().frontend_config();
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(0, func_id.as_u32()),
        sig.clone(),
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    // 02.05g (declare_gc_values analogue): the pointer-typed CLIF values
    // of the boxed baseline are the Rc payload pointers handed to helpers
    // as i64 immediates — but the only CLIF-level pointer-typed value is
    // ctx_ptr, which is NOT GC-visible (it is a Vec alloc, not an Rc
    // payload) and must NOT be marked. The declared set starts empty and
    // grows only when a lowering arm produces a genuinely pointer-typed
    // GC reference CLIF value (today: none — every Value flows through
    // ctx slots as raw i64s; the per-callsite map for THIS baseline is
    // therefore the empty set and the registry arm in ap-gc rootscan
    // reports nothing from JIT frames — the conservative floor holds).
    // Tier-1 typed codegen (02.05c) is where real pointer-typed values
    // appear and where this declaration begins to bite; the machinery
    // (declaration + finalize-time map extraction + registration) lands
    // here so that leaf flips a switch instead of a design.
    let gc_value_declarations: Vec<cranelift::codegen::ir::Value> = Vec::new();
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let entry = fb.create_block();
        fb.append_block_params_for_function_params(entry);
        fb.switch_to_block(entry);
        fb.seal_block(entry);
        let ctx_ptr = fb.block_params(entry)[0];

        // Declare helpers once (cranelift_module func refs).
        let mut helper_refs: std::collections::HashMap<&'static str, FuncRef> =
            std::collections::HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        // CFG blocks → CLIF blocks (same order; BlockId == index).
        let mut clif_blocks = Vec::with_capacity(func.blocks.len());
        for _ in 0..func.blocks.len() {
            clif_blocks.push(fb.create_block());
        }
        // 02.05b: the SlotPlan-id cursor the four specializable emit sites
        // consume (must stay in lockstep with SlotPlan::assign's walk).
        let mut site_counter = SiteCounter {
            idx: 0,
            plan: &slot_plan,
        };
        let mut emit_state = EmitState {
            name_table,
            site_counter: &mut site_counter,
            aot_object_emit: false,
        };
        // ABI entry hand-off: emit the jump to the lowered CFG's block 0
        // BEFORE emit_cfg so the entry block is inserted into the layout
        // FIRST (layout.entry_block() == first inserted block — emitting
        // this after emit_cfg made the first CFG block the layout entry,
        // failing typecheck_entry_block_params with 0 params vs the
        // 1-param signature; 02.05a fix, first real compile_baseline
        // customer — unit tests never exercised the JIT compile path).
        fb.switch_to_block(entry);
        // ABI entry hand-off (02.05a, kept): the entry block is inserted
        // into the layout FIRST, jumping to clif_blocks[0] — whose body
        // now OPENS with the 02.05c twin-start dispatcher (emitted inline
        // by emit_cfg's block-0 arm, before block 0's own insts).
        fb.ins().jump(clif_blocks[0], &[]);

        emit_cfg(
            &mut fb,
            func,
            &mut clif_blocks,
            ctx_ptr,
            module,
            &helper_refs,
            &mut emit_state,
        )?;

        // 02.05g: declare the GC-reference values BEFORE finalize() — the
        // frontend's safepoint pass (spill-to-slot + UserStackMap attach
        // per call) runs inside finalize and reads this declared set.
        for v in &gc_value_declarations {
            fb.declare_value_needs_stack_map(*v);
        }

        fb.seal_all_blocks();
        fb.finalize(frontend_config);
        // 02.05b: sites actually emitted (== SlotPlan::len when emit and
        // assign stay in lockstep; captured through the state because the
        // borrow ends only here and the JitFunc is built after the block
        // closes).
        site_count = Some(emit_state.site_counter.idx);
    }
    let site_count = site_count.expect("emit_cfg always runs");
    if let Err(e) = module.define_function(func_id, &mut ctx) {
        // 02.05a: CompileError's Debug hides the verifier detail list —
        // match the inner CodegenError so the fallback report names the
        // offending construct (fail-closed reporting, never silent).
        let detail = match &e {
            cranelift_module::ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        if std::env::var("APX_RAWITER_DEBUG").as_deref() == Ok("1") {
            eprintln!("[RAWITER-DEBUG] FUNC DUMP:\n{}", ctx.func.display());
        }
        return Err(CodegenError::Verify(format!("define_function: {detail}")));
    }

    // 02.05g (the map-registration tail): the compiled CLIF's user stack
    // maps — one per safepoint (every helper call is a safepoint in
    // Cranelift) — are (code_offset, span, UserStackMap) triples with
    // SP-relative slot offsets, plus the frame layout naming the FP
    // offset. Convert each to a (return_address, [fp-relative offsets])
    // entry and register it in the ap-gc safepoint registry. The
    // return address of a CALL is the instruction AFTER it: the map's
    // CodeOffset is the CALL's offset, so + the call's encoded length —
    // approximated by anchoring on the NEXT map offset when one exists,
    // else the end of the code buffer (a conservative upper bound; a map
    // keyed slightly late still names the same frame, only under a PC
    // that has already returned — harmless, the next frame's map is the
    // one consulted then).
    //
    // Registration happens BEFORE finalize_definitions(): pon pins maps
    // before the code becomes executable (a GC inside the first call
    // after finalize must already find them).
    register_compiled_safepoints(&ctx);

    module
        .finalize_definitions()
        .map_err(|e| CodegenError::Verify(format!("finalize_definitions: {e}")))?;

    let code_ptr = module.get_finalized_function(func_id);
    // 02.05b Risk-5 lockstep assertion: the emitted site count must equal
    // the plan's (a drift means the embedded slot ids index a cell layout
    // that does not match the plan — fail-closed at compile time).
    debug_assert_eq!(
        site_count,
        slot_plan.len(),
        "clif: emitted site count drifted from SlotPlan::assign"
    );
    Ok(CompiledFn {
        code_ptr,
        slot_plan,
        name_table: std::mem::take(name_table),
        site_count,
    })
}

/// 02.06 helper-table plumbing: the object backend's per-function symbol
/// name for `apjit_fn` (linkage name `ap_aot+<FuncId>` — cranelift-object
/// reserves namespace 0 for functions). The CRT manifest references this
/// name; a signature mismatch is a link error, never a silent ABI drift.
pub fn fn_linkage_name(func_id: u32) -> String {
    format!("ap_aot+{func_id}")
}

// ===========================================================================
// 02.06 — the object-shape emit entry (the shared lowering, object module).
// ===========================================================================

/// Emit ONE function body into a caller-owned object module (link.rs's
/// assembler). Declares the helpers as Imports on `module` (cranelift
/// dedupes by name), emits through the SAME emit_cfg stage, defines the
/// function. The interned name table is captured in LAST_EMIT_NAMES.
pub fn emit_cfg_into_object<M: Module>(
    module: &mut M,
    func_id: cranelift_module::FuncId,
    func: &Func,
) -> Result<(), CodegenError> {
    let slot_plan = SlotPlan::assign(func);
    if std::env::var("APX_RAWITER_DEBUG").as_deref() == Ok("1") {
        eprintln!(
            "[RAWITER-DEBUG] emit_cfg_into_object nblocks={}",
            func.blocks.len()
        );
    }
    let mut name_table: Vec<String> = Vec::new();

    let sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(0, func_id.as_u32()),
        sig,
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    // GC declared set: EMPTY (identical reasoning to compile_baseline —
    // boxed i64 reprs carry no pointer-typed CLIF values).
    let gc_value_declarations: Vec<cranelift::codegen::ir::Value> = Vec::new();
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let entry = fb.create_block();
        fb.append_block_params_for_function_params(entry);
        fb.switch_to_block(entry);
        fb.seal_block(entry);
        let ctx_ptr = fb.block_params(entry)[0];

        let mut helper_refs: std::collections::HashMap<&'static str, FuncRef> =
            std::collections::HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        let mut clif_blocks = Vec::with_capacity(func.blocks.len());
        for _ in 0..func.blocks.len() {
            clif_blocks.push(fb.create_block());
        }
        let mut site_counter = SiteCounter {
            idx: 0,
            plan: &slot_plan,
        };
        let mut emit_state = EmitState {
            name_table: &mut name_table,
            site_counter: &mut site_counter,
            aot_object_emit: true,
        };
        // ABI entry hand-off (identical to compile_baseline — the layout
        // entry block jumps to clif_blocks[0], whose body opens with the
        // twin-start dispatcher; a no-op without typed regions).
        fb.switch_to_block(entry);
        fb.ins().jump(clif_blocks[0], &[]);

        // PERF-R3: the AOT raw-list-cursor rewrite first (fail-closed —
        // Ok(false) = the exact pre-R3 emit loop below). AOT OBJECT EMIT
        // ONLY: this caller is the `antipythony build` pipeline.
        if !emit_cfg_aot_rawiter(
            &mut fb,
            func,
            &mut clif_blocks,
            ctx_ptr,
            module,
            &helper_refs,
            &mut emit_state,
        )? {
            emit_cfg(
                &mut fb,
                func,
                &mut clif_blocks,
                ctx_ptr,
                module,
                &helper_refs,
                &mut emit_state,
            )?;
        }

        for v in &gc_value_declarations {
            fb.declare_value_needs_stack_map(*v);
        }
        fb.seal_all_blocks();
        fb.finalize(module.isa().frontend_config());
        // Lockstep assertion (Risk-5, same as the JIT path).
        debug_assert_eq!(
            emit_state.site_counter.idx,
            slot_plan.len(),
            "clif(object): emitted site count drifted from SlotPlan::assign"
        );
    }
    if let Err(e) = module.define_function(func_id, &mut ctx) {
        let detail = match &e {
            ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        if std::env::var("APX_RAWITER_DEBUG").as_deref() == Ok("1") {
            eprintln!("[RAWITER-DEBUG] FUNC DUMP:\n{}", ctx.func.display());
        }
        return Err(CodegenError::Verify(format!("define_function: {detail}")));
    }
    // Capture the interned table for link.rs's manifest (the assembler
    // reads it after ALL emissions; single-threaded per build).
    LAST_EMIT_NAMES.with(|c| {
        let mut v = c.borrow_mut();
        v.push(std::mem::take(&mut name_table));
    });
    Ok(())
}

thread_local! {
    /// The name tables of the most recent emit_cfg_into_object batch (one
    /// per emitted function, in emission order). Cleared by the assembler
    /// before each batch; consumed once after.
    static LAST_EMIT_NAMES: std::cell::RefCell<Vec<Vec<String>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Reset the name-table capture (call before each emission batch).
pub fn reset_emit_name_tables() {
    LAST_EMIT_NAMES.with(|c| c.borrow_mut().clear());
}

/// Take the captured name tables (call once after the batch).
pub fn last_emit_name_tables() -> Vec<Vec<String>> {
    LAST_EMIT_NAMES.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// The SlotPlan site count for a cfg WITHOUT compiling (link.rs sizes
/// the static IC payload with it — one walk, same predicate).
pub fn slot_plan_len(func: &Func) -> usize {
    SlotPlan::assign(func).len()
}

/// gh #620: surface EVERY verifier error entry with its location — never a
/// truncated one-liner. `CodegenError::Verifier`'s Display is literally
/// "Verifier errors" (no entries); the raw Debug dump is complete but
/// unreadable. This formats each `VerifierError` on its own line
/// (`at <location>: <message>  [<context>]`) so the fail-closed build
/// report names every offending instruction and the exact arity/shape
/// mismatch the verifier rejected.
fn format_codegen_error(err: &cranelift::codegen::CodegenError) -> String {
    use std::fmt::Write as _;
    match err {
        cranelift::codegen::CodegenError::Verifier(list) => {
            if list.0.is_empty() {
                return "verifier rejected the function (no entries)".to_string();
            }
            let mut out = String::from("verifier rejected the function (all entries):\n");
            for e in &list.0 {
                let _ = writeln!(
                    out,
                    "  at {}: {}{}",
                    e.location,
                    e.message,
                    match &e.context {
                        Some(c) => format!("  [{c}]"),
                        None => String::new(),
                    }
                );
            }
            out
        }
        other => format!("{other:?}"),
    }
}

fn helper_sig(isa: &dyn TargetIsa, name: &'static str) -> cranelift::codegen::ir::Signature {
    // 02.05c: the pure typed-arithmetic helpers take NO ctx (they operate
    // on raw i64s only) — `apjit_h_mul_smi(a, b) -> i64`.
    let mut params = if ctx_less(name) {
        Vec::new()
    } else {
        vec![AbiParam::new(isa.pointer_type())] // ctx
    };
    params.extend(extra_params(name).iter().map(|_| AbiParam::new(types::I64)));
    // 02.05c: the value-returning typed helpers return i64 (a raw smi),
    // not the i32 HelperStatus convention.
    let ret = if i64_return(name) {
        types::I64
    } else {
        types::I32
    };
    Signature {
        params,
        returns: vec![AbiParam::new(ret)],
        call_conv: isa.default_call_conv(),
    }
}

/// Helpers whose CLIF signature takes NO ctx pointer (pure typed
/// arithmetic over raw i64s).
fn ctx_less(name: &str) -> bool {
    name == "apjit_h_mul_smi"
        // PERF-R3 Lane 1: the raw element pull takes NO ctx (raw homes
        // only) — same ctx-less convention as the pure arithmetic seam.
        || name == "apjit_h_list_cursor_elem"
}

/// Helpers whose CLIF signature returns i64 (the unboxed smi value) rather
/// than the i32 status convention.
fn i64_return(name: &str) -> bool {
    // 02.05f: the OSR poll returns the ENTRY POINTER (i64, possibly NULL)
    // — an I32 CLIF result would truncate the pointer and the indirect
    // call would jump to garbage (the smoke-probe segfault, fixed by
    // declaring the i64 return).
    // P09 Stage B: the entry guards + typed dict seams use the sentinel
    // convention (GUARD_FAIL_SENTINEL) — i64 by contract.
    // PC stage 2 sub-c: the smi-row probe returns the VERDICT (1 = hit,
    // sentinel = abstain) — i64 by contract (sentinel comparison).
    matches!(
        name,
        "apjit_h_slot_smi_v"
            | "apjit_h_slot_i64_v"
            | "apjit_h_mul_smi"
            | "apjit_h_osr_poll"
            | "apjit_h_slot_dict_v"
            | "apjit_h_subscript_dict_t"
            | "apjit_h_subscript_smirow_t"
            | "apjit_h_set_subscript_dict_t"
            | "apjit_h_dict_get_isnone_t"
            // gh #196 Stage B-prime sibling: the WIDENED fused d.get seam
            // (raw i64 key register; 0/1 bit out; sentinel convention).
            | "apjit_h_dict_get_bit_t"
            // PC stage 3 leaf 03-b: the BARE-get VALUE seam (raw i64 key
            // register; raw i64 VALUE out; sentinel convention).
            | "apjit_h_dict_get_val_t"
            // gh #579: the AOT dict fast-path family (typed raw terminals
            // over the boxed twins; kill-switch fallback discipline).
            | "apjit_h_subscript_aot"
            | "apjit_h_dict_get_aot"
            | "apjit_h_iter_next_aot"
            // Boxed-prefix lever: the typed IterNext seam (raw value/flags).
            | "apjit_h_iter_next_t"
            // PERF-R3 Lane 1: the AOT raw-list cursor (open = status i32;
            // elem = i64 verdict; store = status i32). The open stays
            // i32-status by contract; elem is the i64 verdict seam.
            | "apjit_h_list_cursor_elem"
    )
}

fn extra_params(name: &'static str) -> &'static [usize] {
    // Arity table (documented per helper in runtime.rs). Each entry is a
    // placeholder — the COUNT is what matters for the signature.
    match name {
        // 02.05b: h_binop/h_load_global/h_load_attr/h_call gained a
        // leading feedback-slot param (the SlotPlan site id).
        "apjit_h_binop" => &[0, 0, 0, 0, 0], // slot, op, a, b, dst
        // h_compare takes op, a, b, dst; h_call takes slot, callee,
        // arg_start, argc, dst (5) — the pre-02.05c table over-declared
        // h_call by one, which made every function body containing a call
        // fail baseline compile and silently tree-walk (found by the
        // 02.05c gate run; jit_hook fell back by table so bytes stayed
        // identical and the bug hid).
        "apjit_h_compare" => &[0, 0, 0, 0], // op, a, b, dst
        "apjit_h_call" => &[0, 0, 0, 0, 0],
        // fused-loop leaf 18: the mono-call fast lane — IDENTICAL operand
        // shape to h_call (slot, callee, arg_start, argc, dst) so the
        // emitter arm is a pure face swap.
        "apjit_h_call_mono" => &[0, 0, 0, 0, 0],
        "apjit_h_unaryop" => &[0, 0, 0],
        "apjit_h_truthy" | "apjit_h_load_local" | "apjit_h_store_local" => &[0, 0],
        "apjit_h_load_global" => &[0, 0, 0],
        // PERF-R1 ghoist: probe takes (ctx, site, bit_dst); resolve takes
        // (ctx, site, name_idx, ht).
        "apjit_h_ghoist_probe" => &[0, 0],
        "apjit_h_ghoist_resolve" => &[0, 0, 0],
        // gh #359: global-declared store — writes the globals dict at the
        // store point (tree store_name chain). gh #620: TWO extras (name,
        // v_slot) matching the helper's real ABI `h_store_global(ctx,
        // name_idx, v)` — the stale THREE-extras entry declared ctx+3 and
        // every lowered body containing a global-declared store failed
        // Cranelift verify ("mismatched argument count... got 3, expected
        // 4"), fail-closed at `antipythony build` (p06/p08/p10 probes).
        "apjit_h_store_global" => &[0, 0],
        "apjit_h_load_attr" => &[0, 0, 0, 0],
        "apjit_h_store_attr" => &[0, 0, 0],
        "apjit_h_print" | "apjit_h_push_exc" | "apjit_h_pop_exc" | "apjit_h_return" => &[0],
        "apjit_h_const_none" => &[0],
        "apjit_h_const_bool" | "apjit_h_const_int" | "apjit_h_const_float" => &[0, 0],
        "apjit_h_const_str" => &[0, 0, 0],
        // B2/F1: same operand shape as const_str (ptr, len).
        "apjit_h_const_wtf8" => &[0, 0, 0],
        // P09 tier-1 Stage A: subscript read gained a feedback slot param
        // (slot, obj, idx, dst) — the site records (obj_tag, key_tag) and
        // the helper dispatch picks dict-specialized vs generic by it.
        "apjit_h_subscript" => &[0, 0, 0, 0],
        // P09 tier-1 Stage A: dict-specialized subscript read
        // (slot, obj, idx, dst) — registered beside the generic helper;
        // the generic helper dispatches to it, nothing emits it directly.
        "apjit_h_subscript_dict" => &[0, 0, 0, 0],
        // P09 tier-1 Stage B: the subscript STORE gained a feedback slot
        // param (slot, obj, idx, v) — the set seam records the same
        // (obj_tag, key_tag) pair (Stage C consumes it; Stage B only
        // feeds the cell, mirroring the read-site discipline).
        "apjit_h_set_subscript" => &[0, 0, 0, 0],
        // P09 tier-1 Stage B: the augmented-assignment value op — leaf 9
        // gained a leading feedback-slot param (slot, op, cur, rhs, dst):
        // the site records the (cur_tag, rhs_tag) pair on success (the
        // has_int_hotness gate reads it; nothing else speculates on it).
        "apjit_h_augop" => &[0, 0, 0, 0, 0],
        // P09 tier-1 Stage B: the fused d.get(k[, dv]) (obj, k, dv, dst).
        // Tier-1 loop-body leaf: gained the has_dv flag (5 extras).
        "apjit_h_dict_get" => &[0, 0, 0, 0, 0, 0],
        // Tier-1 loop-body leaf: `x is [not] None` (a, dst, neg).
        "apjit_h_is_none" => &[0, 0, 0],
        // Tier-1 loop-body leaf: fused `d.get(k) is not None` (obj, k, dst)
        // — i64-returning (the 0/1 bit; sentinel convention).
        "apjit_h_dict_get_isnone_t" => &[0, 0, 0],
        // gh #196 Stage B-prime sibling: the WIDENED fused d.get seam
        // (obj slot, RAW i64 key, dv slot, has_dv flag, dst slot) —
        // i64-returning (the 0/1 bit; sentinel convention).
        "apjit_h_dict_get_bit_t" => &[0, 0, 0, 0, 0],
        // PC stage 3 leaf 03-b: the BARE-get VALUE seam (obj, key, dst).
        "apjit_h_dict_get_val_t" => &[0, 0, 0],
        // gh #579: the AOT dict fast-path family. Arities match the boxed
        // twins exactly (h_subscript / h_dict_get / h_iter_next) — the emit
        // arms are pure face swaps on the identical call signature.
        "apjit_h_subscript_aot" => &[0, 0, 0, 0],
        "apjit_h_dict_get_aot" => &[0, 0, 0, 0, 0, 0],
        "apjit_h_iter_next_aot" => &[0, 0, 0, 0],
        // PERF-R3 Lane 1 / PERF-R4 buffer cursor: list_cursor_open(ctx,
        // it_slot, out_buf_ptr, out_len) — THREE extras (ctx + 3 = 4 CLIF
        // params); the raw elem pull takes NO ctx (buf_ptr, cur_ptr,
        // out_raw); the counter store matches h_store_smi's (ctx, slot, v).
        "apjit_h_list_cursor_open" => &[0, 0, 0],
        "apjit_h_list_cursor_elem" => &[0, 0, 0],
        // PERF-R5: the dict-descriptor probe family. open(ctx, obj_slot,
        // out_gen, out_mask, out_slots, out_keys, out_vals) — SIX extras
        // (ctx + 6 = 7 CLIF params); pin(ctx, obj_slot) — one extra.
        "apjit_h_dict_desc_open" => &[0, 0, 0, 0, 0, 0],
        "apjit_h_dict_desc_pin" => &[0],
        "apjit_h_rawiter_store" => &[0, 0],
        // The exhaustion/produced slot writers (ctx, slot).
        "apjit_h_store_none" => &[0],
        "apjit_h_store_bool_true" => &[0],
        "apjit_h_store_bool_false" => &[0],
        // P09 tier-1 Stage B: the guarded dict-subscript family. Entry
        // guards are i64-returning (sentinel convention); the typed
        // get/set carry the unboxed smi key.
        "apjit_h_slot_dict_v" => &[0],
        "apjit_h_subscript_dict_t" => &[0, 0, 0],
        // PC stage 2 sub-c: the unboxed smi-row probe
        // (obj slot, RAW i64 key, dst slot, out_raw ptr) — i64-returning
        // verdict (1 = hit, sentinel = abstain).
        "apjit_h_subscript_smirow_t" => &[0, 0, 0, 0],
        "apjit_h_set_subscript_dict_t" => &[0, 0, 0],
        "apjit_h_stage_arg" => &[0, 0],
        "apjit_h_truthy_bit" => &[0],
        // 02.05c typed-region helpers (extra-arg counts AFTER ctx; a
        // helper taking only ctx gets &[] — see apjit_h_twin_start).
        "apjit_h_slot_smi_v" => &[0],
        "apjit_h_slot_i64_v" => &[0],
        "apjit_h_mul_smi" => &[0, 0],
        "apjit_h_store_smi" => &[0, 0],
        "apjit_h_return_smi" => &[0],
        "apjit_h_twin_start" => &[],
        "apjit_h_set_twin_start" => &[0],
        // 02.05d: the deopt note keys the per-function thrash state (the
        // fn identity rides the key field — see emit_fastpath_body).
        "apjit_h_deopt_note" => &[0],
        // 02.05f OSR: poll(ctx, fn_key, header)->i64; fill(ctx, buf, src,
        // idx); load(ctx, buf, idx, dst).
        "apjit_h_osr_poll" => &[0, 0],
        "apjit_h_osr_fill" => &[0, 0, 0],
        "apjit_h_osr_load" => &[0, 0, 0],
        "apjit_h_match_exc" => &[0, 0, 0],
        // issue #45: stage/clear the in-flight exception state.
        "apjit_h_stage_exc" => &[0],
        "apjit_h_clear_exc" => &[],
        // 0206-embed en-route fix: h_raise is ctx + 1 param (the exception
        // value temp) — it was grouped with h_suspend (ctx + 2) here, so
        // the DECLARED helper signature took 3 params while every Raise
        // terminator call site passed 2. Any lowered body containing
        // `raise` failed Cranelift verify: in JIT mode this hid behind the
        // silent tree-walk fallback; in AoT builds it was a fail-closed
        // build error (found by the traceback-verify probe wave).
        "apjit_h_raise" => &[0],
        // gh #428: the context-chaining converter — same ABI as h_raise
        // (ctx + the raised-value temp).
        "apjit_raise_with_context" => &[0],
        "apjit_h_suspend" => &[0, 0],
        "apjit_h_reraise" => &[],
        // hp-forloop: iter_new(ctx, obj, dst); iter_next(ctx, it, dst, st).
        "apjit_h_iter_new" => &[0, 0],
        "apjit_h_iter_next" => &[0, 0, 0, 0],
        // Boxed-prefix lever: typed IterNext seam (it, dst, st) -> i64 flags.
        "apjit_h_iter_next_t" => &[0, 0, 0],
        // Boxed-prefix lever: the fast-path exec attribution counter.
        "apjit_h_fastpath_exec_note" => &[],
        // gh #250 part A: per-block source-line note (traceback linenos).
        "apjit_h_line_note" => &[0],
        _ => &[],
    }
}

/// gh #428: the helper NAME explicit Raise terminators emit. Default is the
/// baseline `apjit_h_raise`; the host (ap-run's install_inflight_chain)
/// swaps it to `apjit_raise_with_context` so a JIT-routed raise chains the
/// interpreter's in-flight exception exactly like the tree Raise arm. A
/// name registered in helper_symbols() is mandatory (an unknown name is a
/// compile-time helpers[] panic) — the override setter documents that
/// contract.
static RAISE_HELPER_NAME: std::sync::RwLock<&'static str> = std::sync::RwLock::new("apjit_h_raise");

/// gh #428: override the explicit-raise helper name (see RAISE_HELPER_NAME).
pub fn set_raise_helper_name(name: &'static str) {
    *RAISE_HELPER_NAME.write().unwrap() = name;
}

/// The name to emit at Raise terminator call sites.
fn raise_helper_name() -> &'static str {
    *RAISE_HELPER_NAME.read().unwrap()
}

/// (symbol-name, fn-pointer) pairs declared into the JIT module.
fn helper_symbols() -> Vec<(&'static str, *const u8)> {
    use rt::*;
    vec![
        ("apjit_h_binop", h_binop as *const u8),
        ("apjit_h_unaryop", h_unaryop as *const u8),
        ("apjit_h_compare", h_compare as *const u8),
        ("apjit_h_truthy", h_truthy as *const u8),
        ("apjit_h_load_local", h_load_local as *const u8),
        ("apjit_h_store_local", h_store_local as *const u8),
        ("apjit_h_load_global", h_load_global as *const u8),
        // PERF-R1 ghoist: pure probe + raiseable resolve (runtime.rs).
        ("apjit_h_ghoist_probe", h_ghoist_probe as *const u8),
        ("apjit_h_ghoist_resolve", h_ghoist_resolve as *const u8),
        // gh #359: global-declared store — writes the globals dict at the
        // store point (tree store_name chain) instead of deferring to the
        // fn-exit slot sync.
        ("apjit_h_store_global", h_store_global as *const u8),
        ("apjit_h_load_attr", h_load_attr as *const u8),
        ("apjit_h_store_attr", h_store_attr as *const u8),
        ("apjit_h_call", h_call as *const u8),
        // fused-loop leaf 18: the mono-call fast lane (same operand shape
        // as h_call; ap-run owns the implementation + its bail arm).
        ("apjit_h_call_mono", h_call_mono as *const u8),
        ("apjit_h_print", h_print as *const u8),
        ("apjit_h_push_exc", h_push_exc as *const u8),
        ("apjit_h_pop_exc", h_pop_exc as *const u8),
        ("apjit_h_match_exc", h_match_exc as *const u8),
        ("apjit_h_stage_exc", h_stage_exc as *const u8),
        ("apjit_h_clear_exc", h_clear_exc as *const u8),
        ("apjit_h_reraise", h_reraise as *const u8),
        ("apjit_h_const_none", h_const_none as *const u8),
        ("apjit_h_const_bool", h_const_bool as *const u8),
        ("apjit_h_const_int", h_const_int as *const u8),
        ("apjit_h_const_float", h_const_float as *const u8),
        ("apjit_h_const_str", h_const_str as *const u8),
        ("apjit_h_const_wtf8", h_const_wtf8 as *const u8),
        ("apjit_h_subscript", h_subscript as *const u8),
        // P09 tier-1 Stage A: the dict-specialized twin the generic
        // helper dispatches to (never emitted directly).
        (
            "apjit_h_subscript_dict",
            crate::runtime::h_subscript_dict as *const u8,
        ),
        (
            "apjit_h_set_subscript",
            crate::runtime::h_set_subscript as *const u8,
        ),
        // P09 tier-1 Stage B: AugOp + the guarded dict-subscript family.
        ("apjit_h_augop", h_augop as *const u8),
        ("apjit_h_dict_get", h_dict_get as *const u8),
        ("apjit_h_is_none", crate::runtime::h_is_none as *const u8),
        (
            "apjit_h_dict_get_isnone_t",
            crate::runtime::h_dict_get_isnone_t as *const u8,
        ),
        // gh #196 Stage B-prime sibling: the WIDENED fused d.get seam
        // (raw-key register; the typed emitter emits it directly).
        (
            "apjit_h_dict_get_bit_t",
            crate::runtime::h_dict_get_bit_t as *const u8,
        ),
        // PC stage 3 leaf 03-b: the BARE-get VALUE seam (raw i64 value out).
        (
            "apjit_h_dict_get_val_t",
            crate::runtime::h_dict_get_val_t as *const u8,
        ),
        // gh #579: the AOT dict fast-path family (typed raw terminals over
        // the boxed twins; declared + emitted only from the object/AOT
        // pipeline).
        (
            "apjit_h_subscript_aot",
            crate::runtime::h_subscript_aot as *const u8,
        ),
        (
            "apjit_h_dict_get_aot",
            crate::runtime::h_dict_get_aot as *const u8,
        ),
        (
            "apjit_h_iter_next_aot",
            crate::runtime::h_iter_next_aot as *const u8,
        ),
        // PERF-R3 Lane 1: the AOT raw-list cursor family.
        (
            "apjit_h_list_cursor_open",
            crate::runtime::h_list_cursor_open as *const u8,
        ),
        (
            "apjit_h_list_cursor_elem",
            crate::runtime::h_list_cursor_elem as *const u8,
        ),
        // PERF-R5: the dict-descriptor probe rawiter family (the p09
        // getitem shape — the once-per-loop open + the pin face).
        (
            "apjit_h_dict_desc_open",
            crate::runtime::h_dict_desc_open as *const u8,
        ),
        (
            "apjit_h_dict_desc_pin",
            crate::runtime::h_dict_desc_pin as *const u8,
        ),
        (
            "apjit_h_rawiter_store",
            crate::runtime::h_rawiter_store as *const u8,
        ),
        (
            "apjit_h_store_none",
            crate::runtime::h_store_none as *const u8,
        ),
        (
            "apjit_h_store_bool_true",
            crate::runtime::h_store_bool_true as *const u8,
        ),
        (
            "apjit_h_store_bool_false",
            crate::runtime::h_store_bool_false as *const u8,
        ),
        ("apjit_h_slot_dict_v", h_slot_dict_v as *const u8),
        ("apjit_h_subscript_dict_t", h_subscript_dict_t as *const u8),
        // PC stage 2 sub-c: the unboxed smi-row probe (typed-region
        // member; the emitter emits it directly, ahead of the full seam).
        (
            "apjit_h_subscript_smirow_t",
            crate::runtime::h_subscript_smirow_t as *const u8,
        ),
        (
            "apjit_h_set_subscript_dict_t",
            h_set_subscript_dict_t as *const u8,
        ),
        ("apjit_h_stage_arg", h_stage_arg as *const u8),
        ("apjit_h_truthy_bit", h_truthy_bit as *const u8),
        // 02.05c typed-region helpers.
        ("apjit_h_slot_smi_v", h_slot_smi_v as *const u8),
        // A-4 perf-mode widened slot load (Smi + Big-fits-i64 → raw i64).
        ("apjit_h_slot_i64_v", h_slot_i64_v as *const u8),
        ("apjit_h_mul_smi", h_mul_smi as *const u8),
        ("apjit_h_store_smi", h_store_smi as *const u8),
        ("apjit_h_return_smi", h_return_smi as *const u8),
        ("apjit_h_twin_start", h_twin_start as *const u8),
        ("apjit_h_set_twin_start", h_set_twin_start as *const u8),
        ("apjit_h_deopt_note", h_deopt_note as *const u8),
        ("apjit_h_return", h_return as *const u8),
        ("apjit_h_raise", h_raise as *const u8),
        // gh #428: the context-chaining explicit-raise converter. Registered
        // under BOTH names so every lookup shape resolves it; which name
        // bodies USE is decided by raise_helper_name (the host override).
        (
            "apjit_raise_with_context",
            crate::runtime::raise_with_context as *const u8,
        ),
        ("apjit_h_suspend", h_suspend as *const u8),
        // 02.05f boxed OSR (poll/fill/load — osr.rs).
        ("apjit_h_osr_poll", h_osr_poll as *const u8),
        ("apjit_h_osr_fill", h_osr_fill as *const u8),
        ("apjit_h_osr_load", h_osr_load as *const u8),
        // hp-forloop iterator protocol (S-02-17 desugaring).
        ("apjit_h_iter_new", crate::runtime::h_iter_new as *const u8),
        (
            "apjit_h_iter_next",
            crate::runtime::h_iter_next as *const u8,
        ),
        // Boxed-prefix lever: the typed IterNext seam + exec counter.
        (
            "apjit_h_iter_next_t",
            crate::runtime::h_iter_next_t as *const u8,
        ),
        (
            "apjit_h_fastpath_exec_note",
            crate::runtime::h_fastpath_exec_note as *const u8,
        ),
        // gh #250 part A: per-block source-line note (traceback linenos).
        (
            "apjit_h_line_note",
            crate::runtime::h_line_note as *const u8,
        ),
    ]
}

/// 02.05b emit-thread state: the mutable cross-cutting cursors emit_cfg
/// advances (name interning + the SlotPlan site-id cursor), bundled to keep
/// the parameter list flat (clippy too_many_arguments on the 8-arg form).
struct EmitState<'a> {
    name_table: &'a mut Vec<String>,
    site_counter: &'a mut SiteCounter<'a>,
    /// gh #579: true only for the OBJECT (AOT `antipythony build`) pipeline
    /// (`emit_cfg_into_object`). The JIT tier-0 baseline (`compile_baseline`,
    /// `jit_compile_module`) keeps `false` and lowers Subscript/DictGet/
    /// IterNext exactly as before — the tier-0 feedback cells feed tier-up,
    /// so their face must not move. Read by the three AOT fast-path emit
    /// arms to face-swap the boxed twin for the typed raw-terminal seam.
    aot_object_emit: bool,
}

/// Emit the whole CFG. Fail-closed on any unhandled inst/terminator.
/// 02.05b: `state.site_counter` carries the running SlotPlan id so every
/// specializable site embeds its own slot id as the first helper immediate.
fn emit_cfg<M: Module>(
    fb: &mut FunctionBuilder,
    func: &Func,
    blocks: &mut [Block],
    ctx_ptr: Value,
    module: &mut M,
    helpers: &HashMap<&'static str, FuncRef>,
    state: &mut EmitState<'_>,
) -> Result<(), CodegenError> {
    // 02.05f: the default emit compiles OSR poll sites as no-ops
    // (osr_fn_key = 0 — no registry probe baked in). Only
    // `compile_baseline_with_osr` (the tier-0 OSR route, jit_hook's
    // cache-insert path) passes a real fn key.
    emit_cfg_with_osr(
        fb,
        func,
        blocks,
        ctx_ptr,
        module,
        helpers,
        state,
        0,
        &mut 0usize,
    )
}

// ===========================================================================
// PERF-R3 — the AOT RAW-LIST CURSOR loop (Lane 1) + unboxed loop-carried
// counters (Lane 2). AOT OBJECT EMIT ONLY (`aot_object_emit` — the JIT
// lane's faces feed tier-up feedback and never move).
//
// The AOT lane has no tier-1 driver and no feedback snapshots, so the
// for-loop desugar stays on the fully boxed protocol per element (~80.9
// ns/iter measured on the empty-loop control; CPython 12.2). When a
// function's single for-loop admits the raw-list rewrite (the admission
// below — fail-closed), the emitter lowers it as a REGISTER loop:
//
//   [boxed prologue, incl. IterNew — ordinary arms]
//   ENTRY BRIDGE (blocks[h], entered once, consumes nothing):
//     counter-establishment loads (widened i64 guards, fail → boxed face
//     — BEFORE any pull, so the boxed face re-iterates from element 0
//     with its own untouched cursor: exact);
//     apjit_h_list_cursor_open(ctx, it_slot, home_list)
//       ok   → REGISTER LOOP        fail → BOXED FACE (fail-closed)
//   REGISTER LOOP (fresh CLIF blocks):
//     head: apjit_h_list_cursor_elem(list, cur, raw) -> i64
//       0        → val/st slot write-through + raw register;
//       sentinel → val=None/st=True slot write + the exit edge.
//     member chain: REGISTER arms (Lane 2: AugOp counters ride raw iadd,
//       no Big mint per iter); latch = cursor += 1 → head.
//   POST-LOOP: ordinary arms.
//
// The boxed face lowers the ORIGINAL head+member blocks through the
// ordinary arms into fresh CLIF blocks — the verbatim pre-R3 chain, run
// on any refused claim (non-list iterable, generator, unwired claim,
// kill switch APX_NO_RAWITER=1). Its exhaustion edge lands on the same
// exit block the register face uses; the two faces share nothing else
// (the face's boxed SharedList cursor is untouched by the raw pulls).
// ===========================================================================

/// PERF-R3: one admitted raw-iter loop, resolved from the CFG.
#[derive(Debug, Clone)]
struct RawIterLoop {
    /// The for-head block (OsrPoll + IterNext + Branch).
    head: u32,
    /// The exhaustion edge's target (the else/after block).
    exit: u32,
    /// The IterNext's (it, val, st) temps.
    it_t: u32,
    val_t: u32,
    st_t: u32,
    /// The loop's member blocks (head + cycle closure), ascending.
    members: Vec<u32>,
    /// PERF-R5: the pre-loop preheader blocks (the R1 ghoist probe/
    /// resolve chain feeding the head) — boxed ONCE in the entry flow.
    preloop: Vec<u32>,
    /// PERF-R5: the dict-probe body shape (the p09 getitem workload).
    /// `Some((obj_t, key_t, sub_t, isnone_t, neg))` when EVERY member's
    /// body is the whitelisted R4 traffic PLUS exactly one
    /// `Subscript(obj_t, key_t) -> sub_t` + optional `IsNone(sub_t,
    /// isnone_t, neg)` whose obj/key come straight from loop traffic:
    ///   * obj_t: a same-body `LoadGlobal`/`LoadLocal` (the dict never
    ///     rebinds mid-loop — no writer of that name is admitted anyway),
    ///   * key_t: EITHER the loop value temp (`val_t` — `D[k]`) OR the
    ///     value under a whitelisted bitwise/i64-band BinOp/AugOp chain
    ///     (`D[k & 4095]`, the getitem32k probe shape), OR an Int Const.
    /// None = the R4 body (no subscript admitted).
    dict_probe: Option<DictProbe>,
}

/// PERF-R5: the resolved dict-probe body shape (see RawIterLoop::dict_probe).
#[derive(Debug, Clone)]
struct DictProbe {
    obj_t: u32,
    key_t: u32,
    sub_t: u32,
    /// `Some(isnone_t)` when the body tests the subscript result with
    /// `is [not] None` (the folded-false register arm only).
    isnone_t: Option<u32>,
    neg: bool,
}

/// PERF-R3: whether ONE inst is admitted raw-iter body traffic (the
/// region.rs unboxable whitelist, transplanted — no snapshot probes: the
/// AOT lane has no feedback, so the admission is purely structural).
fn rawiter_body_inst(inst: &Inst) -> bool {
    match inst {
        Inst::OsrPoll
        | Inst::Const(ConstValue::Int(_), _)
        | Inst::LoadLocal(..)
        | Inst::StoreLocal(..)
        | Inst::BinOp(..)
        | Inst::AugOp(..)
        | Inst::Compare(..)
        | Inst::Truthy(..)
        | Inst::IsNone(..) => true,
        _ => false,
    }
}

/// PERF-R5: whether ONE inst is admissible in a rawiter PRE-LOOP
/// (preheader) block — the boxed prologue traffic plus the R1 ghoist
/// pair (the loop-invariant global resolve chain the cfg desugar hoists
/// out of the body).
fn rawiter_preloop_inst(inst: &Inst) -> bool {
    match inst {
        Inst::GhoistProbe(..) | Inst::GhoistResolve(..) | Inst::OsrPoll => true,
        Inst::Const(..)
        | Inst::LoadLocal(..)
        | Inst::StoreLocal(..)
        | Inst::LoadGlobal(..)
        | Inst::LoadAttr(..)
        | Inst::Call(..)
        | Inst::IterNew(..) => true,
        _ => false,
    }
}

/// PERF-R3: the admission. Returns Some(loop) when the function contains
/// EXACTLY ONE for-loop whose whole cycle closure through the head is
/// raw-iter admissible. Fail-closed (None = the pre-R3 boxed emit).
fn find_rawiter_loop(func: &Func) -> Option<RawIterLoop> {
    let dbg = std::env::var("APX_RAWITER_DEBUG").as_deref() == Ok("1");
    let fail = |why: &str| -> Option<RawIterLoop> {
        if dbg {
            eprintln!("[RAWITER-DEBUG] refuse: {why}");
        }
        None
    };
    // Kill switch (read once at emit time).
    if crate::runtime::aot_rawiter_disabled() {
        return fail("kill switch");
    }
    let n = func.blocks.len();
    let heads: Vec<usize> = (0..n)
        .filter(|&i| crate::region::block_is_for_head(func, i))
        .collect();
    // Exactly ONE for-loop per function (the p09 workload shape; anything
    // else stays boxed — fail-closed v0).
    if heads.len() != 1 {
        return fail("for-head count != 1");
    }
    let h = heads[0];
    let blk = &func.blocks[h];
    let (it_t, val_t, st_t) = match (blk.insts.first(), blk.insts.get(1)) {
        (Some(Inst::OsrPoll), Some(Inst::IterNext(it, v, st))) => (it.0, v.0, st.0),
        _ => return fail("head shape not OsrPoll+IterNext"),
    };
    // The head's terminator must be the st Branch: true = exit (else),
    // false = body (produced) — the cfg.rs For desugar's exact edges.
    // The For desugar's Branch convention (cfg.rs Stmt::For):
    // `Branch(st_t, else_entry, body_b)` — TRUE arm = st (StopIteration) =
    // the EXIT; FALSE arm = produced = the BODY.
    let (exit_b, first_body) = match &blk.term {
        Some(Terminator::Branch(c, t, f)) if c.0 == st_t => (t.0, f.0),
        _ => return fail("head term not the st Branch"),
    };
    // The cycle closure through the head: forward-reachable AND
    // backward-reaching (the fused_loop_context_blocks walk, narrowed).
    let (members, member_set) = rawiter_cycle_closure(func, h as u32);
    if members.is_empty() || !member_set.contains(&first_body) {
        return fail("empty closure / produced edge outside");
    }
    // Every non-head member: raw-iter whitelist insts + NO writer of the
    // `it` temp (the iterator must stay alive + un-rebound) + Goto/Branch
    // terminators only (no Return/Raise inside the loop).
    for &m in &members {
        if m == h as u32 {
            continue;
        }
        let mb = &func.blocks[m as usize];
        for inst in &mb.insts {
            if !rawiter_body_inst(inst) && !matches!(inst, Inst::Subscript(..)) {
                return fail("member inst not whitelisted");
            }
            if crate::region::inst_def_dst(inst) == Some(it_t) {
                return fail("member writes the it temp");
            }
        }
        match &mb.term {
            // v0 SLICE: Goto-only members (the latch chain). Internal
            // Branches (if/else inside the loop) stay boxed — fail-closed
            // (the face/exit plumbing for mid-loop fan-out is not wired).
            Some(Terminator::Goto(t)) => {
                if !member_set.contains(&t.0) && t.0 != h as u32 {
                    return fail("member Goto leaves the loop (break)");
                }
            }
            // PERF-R5: internal Branches admitted when BOTH targets stay
            // inside the loop (the p09 `if D[k] is not None:` shape — the
            // emitter's member chain + the face's non-head Branch arm both
            // lower it; the face's boxed re-run reproduces it exactly).
            Some(Terminator::Branch(_, t, f)) => {
                if (!member_set.contains(&t.0) && t.0 != h as u32)
                    || (!member_set.contains(&f.0) && f.0 != h as u32)
                {
                    return fail("member Branch leaves the loop");
                }
            }
            _ => return fail("member terminator not Goto/Branch"),
        }
    }
    // PERF-R5: resolve the dict-probe body shape. Zero or one Subscript
    // across the whole loop; its obj temp is produced by a member LoadLocal
    // (member_homes are exactly the loop-carried locals) or a member
    // LoadGlobal; its key temp is the loop value, an Int const, or the
    // result of the loop's whitelisted BitAnd/BitOr/BitXor/BitAnd-band
    // BinOp/AugOp over those (the i64-band mask — `k & 4095`). Anything
    // else (a computed/string key, a second subscript, an obj the loop
    // rebuilds) refuses the probe arm and the loop stays R4-exact.
    let mut probe: Option<DictProbe> = None;
    let mut sub_count = 0usize;
    for &m in &members {
        if m == h as u32 {
            continue;
        }
        for inst in &func.blocks[m as usize].insts {
            let Inst::Subscript(obj, key, dst) = inst else {
                continue;
            };
            sub_count += 1;
            if sub_count > 1 {
                return fail("more than one Subscript in the loop");
            }
            let (obj_t, key_t) = (obj.0, key.0);
            if obj_t == it_t || key_t == it_t {
                return fail("subscript over the iterator temp");
            }
            // The obj temp's producer: a MEMBER LoadLocal over a hoisted
            // local or a member LoadGlobal (never the loop value temp —
            // the dict is not the iterated list here; `val_t`'s producer
            // is the IterNext, not a load).
            let mut obj_ok = false;
            // The producer may live in the PROLOGUE (the p09 shape: `D`
            // resolves once before the loop) or in a member — both pin
            // the temp for the loop's extent (the admission forbids
            // global stores/calls/rebinds anywhere in the fn's loop, and
            // the prologue has no writers after the load).
            let mut obj_local: Option<u32> = None;
            'objp: for (bi0, b0) in func.blocks.iter().enumerate() {
                if bi0 == h as usize {
                    continue;
                }
                for p in &b0.insts {
                    match p {
                        Inst::LoadLocal(s2, d2) if d2.0 == obj_t => {
                            obj_ok = true;
                            obj_local = Some(s2.0);
                            break 'objp;
                        }
                        Inst::LoadGlobal(_, d2) if d2.0 == obj_t => {
                            obj_ok = true;
                            break 'objp;
                        }
                        _ => {}
                    }
                }
            }
            if !obj_ok {
                // PERF-R5: the R1 ghoist pass resolves loop-invariant
                // globals (the dict!) ONCE pre-loop through GhoistResolve
                // — its dst temp IS the pinned dict handle the probe
                // opens on. Accept a GhoistResolve producer (its site is
                // pre-loop by construction: the probe/resolve chain is
                // emitted outside the loop SCC) plus the plain loads.
                let mut obj_ok2 = false;
                'objg: for (bi0, b0) in func.blocks.iter().enumerate() {
                    if bi0 == h as usize {
                        continue;
                    }
                    for p in &b0.insts {
                        if let Inst::GhoistResolve(_, _, d2) = p {
                            if d2.0 == obj_t {
                                obj_ok2 = true;
                                break 'objg;
                            }
                        }
                    }
                }
                if !obj_ok2 {
                    return fail("subscript obj not a pinned pre-loop load");
                }
            }
            // PERF-R5: a member LoadLocal producer's local must be
            // STABLE across the loop (never stored by a member) — the
            // register chain skips the load (the probe open reads the
            // ctx slot directly) so an in-loop rebind would desync the
            // raw loop from the boxed face.
            if let Some(l) = obj_local {
                for &pm in &members {
                    if pm == h as u32 {
                        continue;
                    }
                    for p in &func.blocks[pm as usize].insts {
                        if let Inst::StoreLocal(_, d2) = p {
                            if d2.0 == l {
                                return fail("subscript obj local rebinds in the loop");
                            }
                        }
                    }
                }
            }
            // The key temp: loop value / Int const / whitelisted band-op
            // result (resolved by the emitter against the member chain).
            let key_ok = key_t == val_t
                || members.iter().any(|&pm| {
                    pm != h as u32
                        && func.blocks[pm as usize].insts.iter().any(|p| match p {
                            Inst::Const(ConstValue::Int(_), d2) => d2.0 == key_t,
                            // A member LoadLocal over loop-carried
                            // unboxed traffic (the `v = D[k]`-free
                            // shape binds the loop value to a local
                            // first) — the raw local IS the key.
                            Inst::LoadLocal(_, d2) => d2.0 == key_t,
                            Inst::BinOp(
                                ap_ir::expr::BinOp::BitAnd
                                | ap_ir::expr::BinOp::BitOr
                                | ap_ir::expr::BinOp::BitXor,
                                ..,
                            )
                            | Inst::AugOp(
                                ap_ir::expr::BinOp::BitAnd
                                | ap_ir::expr::BinOp::BitOr
                                | ap_ir::expr::BinOp::BitXor,
                                ..,
                            ) => crate::region::inst_def_dst(p) == Some(key_t),
                            _ => false,
                        })
                });
            if !key_ok {
                return fail("subscript key not value/const/band-op");
            }
            // An optional IsNone over the subscript result (the p09
            // `if D[k] is not None` condition). The register fold is
            // exact ONLY for a raw probe verdict (see the emitter arm);
            // the face carries the boxed semantics on any refusal.
            let mut isnone: Option<(u32, bool)> = None;
            for q in &func.blocks[m as usize].insts {
                if let Inst::IsNone(a, d2, neg) = q {
                    if a.0 != dst.0 {
                        return fail("IsNone not over the subscript result");
                    }
                    isnone = Some((d2.0, *neg));
                }
            }
            probe = Some(DictProbe {
                obj_t,
                key_t,
                sub_t: dst.0,
                isnone_t: isnone.map(|(t, _)| t),
                neg: isnone.map(|(_, n)| n).unwrap_or(false),
            });
        }
    }
    let dict_probe = probe;
    // The `it` temp's producer: IterNew over a LOCAL-or-GLOBAL load (the
    // open seam reads the ITERATOR temp slot the IterNew minted; the
    // iterable's own binding is pinned by the no-rebind checks below).
    // The iterable temp must be a same-block LoadLocal or LoadGlobal (the
    // desugar's only producers); anything else (a computed iterable) is
    // not admitted.
    let mut iterable_ok = false;
    'prod: for b0 in &func.blocks {
        for i in &b0.insts {
            if let Inst::IterNew(src, d) = i {
                if d.0 == it_t {
                    iterable_ok = b0.insts.iter().any(|p| {
                        matches!(p, Inst::LoadLocal(_, d2) if d2.0 == src.0)
                            || matches!(p, Inst::LoadGlobal(_, d2) if d2.0 == src.0)
                    });
                    break 'prod;
                }
            }
        }
    }
    if !iterable_ok {
        return fail("iterable not a local/global load");
    }
    // No NON-member edge into the loop EXCEPT the desugar's own entry
    // edge (block 0 → head) and the PERF-R1 GHOIST chain: loop-invariant
    // global loads hoist OUT of the body into a pre-loop probe/resolve
    // DAG (GhoistProbe → Branch → GhoistResolve → head) whose blocks sit
    // outside the closure but feed the head. Allow exactly the pre-loop
    // pre-header set: blocks reachable from block 0 that can reach the
    // head WITHOUT passing through a member (acyclic by construction —
    // members are the whole cycle closure), each admitting only
    // rawiter-prologue insts (the ghoist pair among them). Break/continue
    // from outside the closure — fail-closed.
    let n_blks = func.blocks.len() as u32;
    // Backward BFS over preds of the head through NON-member blocks.
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n_blks as usize];
    for (bi, b) in func.blocks.iter().enumerate() {
        match &b.term {
            Some(Terminator::Goto(t)) => preds[t.0 as usize].push(bi as u32),
            Some(Terminator::Branch(_, t, f)) => {
                preds[t.0 as usize].push(bi as u32);
                preds[f.0 as usize].push(bi as u32);
            }
            _ => {}
        }
    }
    let mut preloop: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut queue: Vec<u32> = vec![h as u32];
    while let Some(b) = queue.pop() {
        for &p in &preds[b as usize] {
            if p != 0 && p != h as u32 && !member_set.contains(&p) && preloop.insert(p) {
                queue.push(p);
            }
        }
    }
    // Every preloop block must admit ONLY prologue traffic (insts) and
    // keep both edges inside (preloop ∪ members).
    for &pb in &preloop {
        let b0 = &func.blocks[pb as usize];
        for inst in &b0.insts {
            if !rawiter_preloop_inst(inst) {
                return fail("preloop inst not admissible");
            }
        }
        match &b0.term {
            Some(Terminator::Goto(t)) => {
                if !member_set.contains(&t.0) && !preloop.contains(&t.0) {
                    return fail("preloop Goto leaves the preheader");
                }
            }
            Some(Terminator::Branch(_, t, f)) => {
                let ok_t = member_set.contains(&t.0) || preloop.contains(&t.0);
                let ok_f = member_set.contains(&f.0) || preloop.contains(&f.0);
                if !ok_t || !ok_f {
                    return fail("preloop Branch leaves the preheader");
                }
            }
            _ => return fail("preloop terminator not Goto/Branch"),
        }
    }
    for (bi, b) in func.blocks.iter().enumerate() {
        if member_set.contains(&(bi as u32)) || preloop.contains(&(bi as u32)) || bi == 0 {
            continue;
        }
        let jumps_in = match &b.term {
            Some(Terminator::Goto(t)) => member_set.contains(&t.0) || preloop.contains(&t.0),
            Some(Terminator::Branch(_, t, f)) => {
                member_set.contains(&t.0)
                    || member_set.contains(&f.0)
                    || preloop.contains(&t.0)
                    || preloop.contains(&f.0)
            }
            _ => false,
        };
        if jumps_in {
            return fail("non-member edge into the loop");
        }
    }
    Some(RawIterLoop {
        head: h as u32,
        exit: exit_b,
        it_t,
        val_t,
        st_t,
        members,
        preloop: preloop.into_iter().collect(),
        dict_probe,
    })
}

/// PERF-R3: the cycle closure through one for-head (forward-reachable
/// from the head AND backward-reaching to it).
fn rawiter_cycle_closure(func: &Func, head: u32) -> (Vec<u32>, std::collections::BTreeSet<u32>) {
    let n = func.blocks.len();
    let mut succs: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (bi, b) in func.blocks.iter().enumerate() {
        let mut add = |t: u32| {
            if !succs[bi].contains(&t) {
                succs[bi].push(t);
            }
            if !preds[t as usize].contains(&(bi as u32)) {
                preds[t as usize].push(bi as u32);
            }
        };
        match &b.term {
            Some(Terminator::Goto(t)) => add(t.0),
            Some(Terminator::Branch(_, t, f)) => {
                add(t.0);
                add(f.0);
            }
            _ => {}
        }
    }
    let reach = |seed: usize, edges: &Vec<Vec<u32>>| -> Vec<bool> {
        let mut seen = vec![false; n];
        let mut queue = vec![seed];
        seen[seed] = true;
        while let Some(b) = queue.pop() {
            for &t in &edges[b] {
                if !seen[t as usize] {
                    seen[t as usize] = true;
                    queue.push(t as usize);
                }
            }
        }
        seen
    };
    let fwd = reach(head as usize, &succs);
    let bwd = reach(head as usize, &preds);
    let mut members = Vec::new();
    let mut set = std::collections::BTreeSet::new();
    for b in 0..n {
        if fwd[b] && bwd[b] {
            members.push(b as u32);
            set.insert(b as u32);
        }
    }
    (members, set)
}

/// PERF-R3: the AOT raw-iter emit. Returns Ok(true) when the function's
/// for-loop was admitted AND fully emitted by this rewrite; Ok(false)
/// means the caller falls back to the ordinary emit loop (the exact pre-R3
/// binary).
///
/// FINAL ARCHITECTURE (exactness by RESTART, no in-function boxed face):
///   * fn_raw: prologue [0,h) boxed → bridge (establishment + claim,
///     BOTH before any pull) → REGISTER LOOP (homes only, NO slot
///     write-through) → exhaustion edge (flush homes + st/val writes →
///     exit block) → post-loop boxed.
///   * fn_face (a SEPARATE compiled function, called on ANY claim/guard/
///     element refusal): the ORIGINAL head+members lowered through the
///     FULLY BOXED ordinary arms; its exhaustion edge returns 2; helper
///     failures return 1. fn_raw maps: 2 → jump the exit block; 1 →
///     return 1 (the exception is parked by the face's helpers).
///   * RESTART EXACTNESS: on any refusal NOTHING has been committed —
///     the register loop writes homes only (the ctx slots hold the
///     PRE-LOOP values) and the raw cursor is loop-private (the face's
///     boxed SharedList cursor is still at 0). The face recomputes the
///     whole loop from identical initial state = the exact boxed result.
///     The body whitelist (no calls / no observable traffic) makes the
///     re-run side-effect-free.
#[allow(clippy::too_many_arguments)]
fn emit_cfg_aot_rawiter<M: Module>(
    fb: &mut FunctionBuilder,
    func: &Func,
    blocks: &mut [Block],
    ctx_ptr: Value,
    module: &mut M,
    helpers: &HashMap<&'static str, FuncRef>,
    state: &mut EmitState<'_>,
) -> Result<bool, CodegenError> {
    let Some(loop_) = find_rawiter_loop(func) else {
        return Ok(false);
    };
    let i64_t = types::I64;
    let h = loop_.head as usize;

    fn mk_home(fb: &mut FunctionBuilder) -> cranelift::codegen::ir::StackSlot {
        fb.create_sized_stack_slot(cranelift::codegen::ir::StackSlotData::new(
            cranelift::codegen::ir::StackSlotKind::ExplicitSlot,
            8,
            3,
        ))
    }
    let home_list = mk_home(fb);
    let home_cur = mk_home(fb);
    // PERF-R4: home_raw is gone — the produced edge loads the element
    // straight off the snapshot buffer (buf[cur], an emitted load; no
    // helper out-param home exists anymore).
    let home_len = mk_home(fb);
    // PERF-R5: the D2 descriptor homes (gen/mask/slots/keys/vals) — the
    // once-block open call parks them; the inline probe dereferences them.
    let (home_gen, home_mask, home_slots, home_keys, home_vals) = if loop_.dict_probe.is_some() {
        (
            Some(mk_home(fb)),
            Some(mk_home(fb)),
            Some(mk_home(fb)),
            Some(mk_home(fb)),
            Some(mk_home(fb)),
        )
    } else {
        (None, None, None, None, None)
    };

    // Member homes: loop-carried LOCALS (StoreLocal dsts in the chain).
    let mut member_homes: HashMap<u32, cranelift::codegen::ir::StackSlot> = HashMap::new();
    for &m in &loop_.members {
        if m == loop_.head {
            continue;
        }
        for inst in &func.blocks[m as usize].insts {
            if let Inst::StoreLocal(_, dst) = inst {
                member_homes.entry(dst.0).or_insert(mk_home(fb));
            }
        }
    }

    // -------- the FACE function (compiled below, called on refusals) ----
    let face_sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    // One face per rawiter function — unique symbol per declaration
    // (multiple functions in one artifact each lower their own face).
    thread_local! {
        static FACE_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    let face_seq = FACE_SEQ.with(|s| {
        let n = s.get() + 1;
        s.set(n);
        n
    });
    let face_name = std::sync::Arc::new(format!("ap_aot_rawiter_face_{face_seq}"));
    let face_id = module
        .declare_function(&face_name, cranelift_module::Linkage::Local, &face_sig)
        .map_err(|e| CodegenError::Verify(format!("rawiter face declare: {e}")))?;
    let face_ref = module.declare_func_in_func(face_id, fb.func);

    // -------- 1. boxed prologue [0, h) + the pre-loop preheader blocks
    // (the R1 ghoist chain — indices may sit above h; they are emitted in
    // ascending order after the prologue and fall into the head) --------
    for bi in 0..h {
        fb.switch_to_block(blocks[bi]);
        let blk = &func.blocks[bi];
        if let Some(l) = blk.line {
            let f = helpers["apjit_h_line_note"];
            let a1 = fb.ins().iconst(i64_t, l as i64);
            let _ = fb.ins().call(f, &[ctx_ptr, a1]);
        }
        for inst in &blk.insts {
            emit_rawiter_prologue_inst(fb, func, inst, ctx_ptr, module, helpers, state)?;
        }
        match &blk.term {
            Some(Terminator::Goto(t)) => {
                fb.ins().jump(blocks[t.0 as usize], &[]);
            }
            Some(Terminator::Branch(c, t, f)) => {
                let f2 = helpers["apjit_h_truthy_bit"];
                let a1 = fb.ins().iconst(i64_t, (func.num_locals + c.0) as i64);
                let call = fb.ins().call(f2, &[ctx_ptr, a1]);
                let bit = fb.inst_results(call)[0];
                fb.ins()
                    .brif(bit, blocks[t.0 as usize], &[], blocks[f.0 as usize], &[]);
            }
            Some(Terminator::Return(v)) => {
                // h_return parks ret + returns 0 (the baseline shape — no
                // dangling check_status cont at function end).
                let f = helpers["apjit_h_return"];
                let a1 = fb.ins().iconst(i64_t, (func.num_locals + v.0) as i64);
                fb.ins().call(f, &[ctx_ptr, a1]);
                let zero = fb.ins().iconst(types::I32, 0);
                fb.ins().return_(&[zero]);
            }
            other => {
                return Err(CodegenError::Verify(format!(
                    "rawiter prologue terminator {other:?} — admission bug"
                )))
            }
        }
    }

    // PERF-R5: the pre-loop preheader blocks (ghoist probe/resolve),
    // lowered through the boxed arms — their edges land on members via
    // the ORIGINAL clif blocks (the head's CLIF block is now the entry
    // bridge, so a preloop Branch targeting the head jumps blocks[h] =
    // the entry bridge — exactly the R4 open path).
    for &pb in &loop_.preloop {
        fb.switch_to_block(blocks[pb as usize]);
        let blk = &func.blocks[pb as usize];
        for inst in &blk.insts {
            match inst {
                Inst::GhoistProbe(site, bit) => {
                    let f = helpers["apjit_h_ghoist_probe"];
                    let a0 = fb.ins().iconst(i64_t, *site as i64);
                    let a1 = fb.ins().iconst(i64_t, (func.num_locals + bit.0) as i64);
                    fb.ins().call(f, &[ctx_ptr, a0, a1]);
                }
                Inst::GhoistResolve(site, name, ht) => {
                    let f = helpers["apjit_h_ghoist_resolve"];
                    let a0 = fb.ins().iconst(i64_t, *site as i64);
                    let nid = {
                        if let Some(i) = state.name_table.iter().position(|n| n == name) {
                            i as i64
                        } else {
                            state.name_table.push(name.clone());
                            (state.name_table.len() - 1) as i64
                        }
                    };
                    let a1 = fb.ins().iconst(i64_t, nid);
                    let a2 = fb.ins().iconst(i64_t, (func.num_locals + ht.0) as i64);
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
                    check_status(fb, r, None);
                }
                other => {
                    emit_rawiter_prologue_inst(fb, func, other, ctx_ptr, module, helpers, state)?;
                }
            }
        }
        match &blk.term {
            Some(Terminator::Goto(t)) => {
                fb.ins().jump(blocks[t.0 as usize], &[]);
            }
            Some(Terminator::Branch(c, t, f)) => {
                let f2 = helpers["apjit_h_truthy_bit"];
                let a1 = fb.ins().iconst(i64_t, (func.num_locals + c.0) as i64);
                let call = fb.ins().call(f2, &[ctx_ptr, a1]);
                let bit = fb.inst_results(call)[0];
                fb.ins()
                    .brif(bit, blocks[t.0 as usize], &[], blocks[f.0 as usize], &[]);
            }
            other => {
                return Err(CodegenError::Verify(format!(
                    "rawiter preloop terminator {other:?} — admission bug"
                )))
            }
        }
    }

    // -------- 2. the ENTRY BRIDGE (blocks[h]) --------
    // Establishment first (fail → face; nothing consumed yet), then the
    // claim (fail → face; the boxed cursor untouched at 0).
    let fast_head = fb.create_block();
    fb.switch_to_block(blocks[h]);
    {
        // Which locals need entry establishment (read before their first
        // in-chain store — the `hit += 1` accumulator)?
        let mut first_store_seen: Vec<u32> = Vec::new();
        let mut to_establish: Vec<u32> = Vec::new();
        for &m in &loop_.members {
            if m == loop_.head {
                continue;
            }
            for inst in &func.blocks[m as usize].insts {
                match inst {
                    Inst::LoadLocal(src, _) => {
                        if !first_store_seen.contains(&src.0)
                            && member_homes.contains_key(&src.0)
                            && !to_establish.contains(&src.0)
                        {
                            to_establish.push(src.0);
                        }
                    }
                    Inst::StoreLocal(_, dst) => {
                        if !first_store_seen.contains(&dst.0) {
                            first_store_seen.push(dst.0);
                        }
                    }
                    _ => {}
                }
            }
        }
        for slot in to_establish {
            let home = member_homes[&slot];
            let f = helpers["apjit_h_slot_i64_v"];
            let a = fb.ins().iconst(i64_t, slot as i64);
            let call = fb.ins().call(f, &[ctx_ptr, a]);
            let v = fb.inst_results(call)[0];
            let bad = fb.ins().icmp_imm_s(
                cranelift::codegen::ir::condcodes::IntCC::Equal,
                v,
                crate::runtime::GUARD_FAIL_SENTINEL,
            );
            let fail_b = fb.create_block();
            let cont_b = fb.create_block();
            fb.ins().brif(bad, fail_b, &[], cont_b, &[]);
            fb.switch_to_block(fail_b);
            emit_rawiter_face_call(fb, ctx_ptr, face_ref, &loop_, blocks, i64_t, types::I32);
            fb.switch_to_block(cont_b);
            let addr = fb.ins().stack_addr(i64_t, home, 0);
            let flags3 = cranelift::codegen::ir::MemFlagsData::new();
            fb.ins().store(flags3, v, addr, 0);
        }
    }
    {
        // PERF-R4 BUFFER CURSOR: the open call mints the snapshot buffer
        // (leaked pool ptr) + the len home in ONE host call; the hot edge
        // then serves every element with ZERO helper calls — the head's
        // exhaustion check is an emitted register icmp (cur home vs len
        // home) and the pull is an emitted load off the buffer pointer
        // (the elem helper survives ONLY as the face-restart / debug
        // path; nothing on the hot loop calls it).
        let f = helpers["apjit_h_list_cursor_open"];
        let a1 = fb
            .ins()
            .iconst(i64_t, (func.num_locals + loop_.it_t) as i64);
        let a2 = fb.ins().stack_addr(i64_t, home_list, 0);
        let a4 = fb.ins().stack_addr(i64_t, home_len, 0);
        let call = fb.ins().call(f, &[ctx_ptr, a1, a2, a4]);
        let rv = fb.inst_results(call)[0];
        let zero = fb.ins().iconst(i64_t, 0);
        let addr = fb.ins().stack_addr(i64_t, home_cur, 0);
        let flags0 = cranelift::codegen::ir::MemFlagsData::new();
        fb.ins().store(flags0, zero, addr, 0);
        let bad = fb
            .ins()
            .icmp_imm_s(cranelift::codegen::ir::condcodes::IntCC::NotEqual, rv, 0);
        let face_call_b = fb.create_block();
        // PERF-R5: the probe head sits BETWEEN the R4 open and the loop
        // head — a ONCE block (the latch jumps fast_head, not here), so
        // the descriptor snapshot happens exactly once per loop entry.
        let probe_head = fb.create_block();
        fb.ins().brif(bad, face_call_b, &[], probe_head, &[]);
        // face_call_b: call the face, map its status.
        fb.switch_to_block(face_call_b);
        emit_rawiter_face_call(fb, ctx_ptr, face_ref, &loop_, blocks, i64_t, types::I32);
        fb.switch_to_block(probe_head);
        // PERF-R5 DICT PROBE OPEN: one host call per LOOP snapshots the
        // dict's published D2 descriptor into five stack homes. Refusal
        // (non-dict, kill switch, no mirror) → the face (the R4-exact
        // boxed restart); the homes stay unwritten and nothing commits.
        if loop_.dict_probe.is_some() {
            let dp = loop_.dict_probe.as_ref().unwrap();
            let f = helpers["apjit_h_dict_desc_open"];
            let a0 = fb.ins().iconst(i64_t, (func.num_locals + dp.obj_t) as i64);
            let ag = fb.ins().stack_addr(i64_t, home_gen.unwrap(), 0);
            let am = fb.ins().stack_addr(i64_t, home_mask.unwrap(), 0);
            let asl = fb.ins().stack_addr(i64_t, home_slots.unwrap(), 0);
            let ak = fb.ins().stack_addr(i64_t, home_keys.unwrap(), 0);
            let av = fb.ins().stack_addr(i64_t, home_vals.unwrap(), 0);
            let call = fb.ins().call(f, &[ctx_ptr, a0, ag, am, asl, ak, av]);
            let rv2 = fb.inst_results(call)[0];
            let bad2 =
                fb.ins()
                    .icmp_imm_s(cranelift::codegen::ir::condcodes::IntCC::NotEqual, rv2, 0);
            let face_call_b2 = fb.create_block();
            let fast2 = fb.create_block();
            fb.ins().brif(bad2, face_call_b2, &[], fast2, &[]);
            fb.switch_to_block(face_call_b2);
            emit_rawiter_face_call(fb, ctx_ptr, face_ref, &loop_, blocks, i64_t, types::I32);
            fb.switch_to_block(fast2);
        }
        fb.ins().jump(fast_head, &[]);
        // Section 3 emits the loop head INTO fast_head — the current
        // block here is probe_head/fast2 (the once-block chain), so the
        // explicit switch is required (R4 landed on fast_head directly).
        fb.switch_to_block(fast_head);
    }

    // -------- 3. the REGISTER LOOP --------
    let mut ssa: HashMap<u32, Value> = HashMap::new();
    let prod_b;
    {
        let flagsp = cranelift::codegen::ir::MemFlagsData::new();
        // PERF-R4: the head is CALL-FREE. cur home vs len home — the
        // exhaustion edge is a register icmp; the pull is a plain load
        // off the snapshot buffer (home_list carries the buffer's
        // first-pointer the OPEN call minted). No helper call anywhere on
        // the produced path: the ~26 ns/emitted-call floor leaves the
        // per-iteration cost entirely.
        let buf_addr = fb.ins().stack_addr(i64_t, home_list, 0);
        let buf_ptr = fb.ins().load(i64_t, flagsp, buf_addr, 0);
        let cur_addr = fb.ins().stack_addr(i64_t, home_cur, 0);
        let cur_v = fb.ins().load(i64_t, flagsp, cur_addr, 0);
        let len_addr = fb.ins().stack_addr(i64_t, home_len, 0);
        let len_v = fb.ins().load(i64_t, flagsp, len_addr, 0);
        let is_exh = fb.ins().icmp(
            cranelift::codegen::ir::condcodes::IntCC::UnsignedGreaterThanOrEqual,
            cur_v,
            len_v,
        );
        let done_b = fb.create_block();
        prod_b = fb.create_block();
        fb.ins().brif(is_exh, done_b, &[], prod_b, &[]);
        // True exhaustion: flush homes → slots (the ONLY commit point),
        // then the st/val writes (the exact boxed Ok(None) state).
        fb.switch_to_block(done_b);
        {
            let flagsf = cranelift::codegen::ir::MemFlagsData::new();
            for (slot, &home) in &member_homes {
                let addr = fb.ins().stack_addr(i64_t, home, 0);
                let v = fb.ins().load(i64_t, flagsf, addr, 0);
                let fs = helpers["apjit_h_rawiter_store"];
                // PERF-R4 FIX: the flush slot is the LOCAL id AS-IS — the
                // same convention the entry establish uses
                // (h_slot_i64_v(ctx, slot) with NO num_locals offset).
                // The R3 formula (+ num_locals) wrote the flush into the
                // TEMP band (num_locals+L), so the exit block's read of
                // the local saw the pre-loop value: every rawiter loop
                // returned its pre-loop accumulator (exposed by R4 —
                // R3's smoke battery rode face paths for its exits).
                let a = fb.ins().iconst(i64_t, *slot as i64);
                fb.ins().call(fs, &[ctx_ptr, a, v]);
            }
            let fs = helpers["apjit_h_store_none"];
            let vs = fb
                .ins()
                .iconst(i64_t, (func.num_locals + loop_.val_t) as i64);
            fb.ins().call(fs, &[ctx_ptr, vs]);
            let fb2 = helpers["apjit_h_store_bool_true"];
            let ss = fb
                .ins()
                .iconst(i64_t, (func.num_locals + loop_.st_t) as i64);
            fb.ins().call(fb2, &[ctx_ptr, ss]);
        }
        fb.ins().jump(blocks[loop_.exit as usize], &[]);
        // PRODUCED: raw element = load off buf[cur] (one emitted load +
        // an emitted cursor increment — the latch at the member chain's
        // head-exit does the advancing store). NO call, NO sentinel
        // protocol on this edge: a refused element is impossible by
        // construction (the OPEN snapshot refused the whole loop).
        fb.switch_to_block(prod_b);
        let shifted = fb.ins().ishl_imm_u(cur_v, 3);
        let elem_addr = fb.ins().iadd(buf_ptr, shifted);
        let raw_v = fb.ins().load(i64_t, flagsp, elem_addr, 0);
        ssa.insert(loop_.val_t, raw_v);
    }

    // -------- 4. the member chain (register arms) --------
    let member: HashMap<u32, Block> = loop_
        .members
        .iter()
        .filter(|&&m| m != loop_.head)
        .map(|&m| (m, fb.create_block()))
        .collect();
    let mut first = true;
    for &m in &loop_.members {
        if m == loop_.head {
            continue;
        }
        let home = if first { prod_b } else { member[&m] };
        first = false;
        fb.switch_to_block(home);
        let blk = &func.blocks[m as usize];
        for inst in &blk.insts {
            emit_rawiter_body_inst(
                fb,
                func,
                inst,
                ctx_ptr,
                helpers,
                &mut ssa,
                &member_homes,
                face_ref,
                blocks,
                &loop_,
                if loop_.dict_probe.is_some() {
                    Some((
                        home_mask.unwrap(),
                        home_slots.unwrap(),
                        home_keys.unwrap(),
                        home_vals.unwrap(),
                    ))
                } else {
                    None
                },
            )?;
        }
        match &blk.term {
            Some(Terminator::Goto(t)) => {
                if member.contains_key(&t.0) {
                    fb.ins().jump(member[&t.0], &[]);
                } else if t.0 == loop_.head {
                    let addr = fb.ins().stack_addr(i64_t, home_cur, 0);
                    let flags2 = cranelift::codegen::ir::MemFlagsData::new();
                    let cv = fb.ins().load(i64_t, flags2, addr, 0);
                    let one = fb.ins().iconst(i64_t, 1);
                    let nv = fb.ins().iadd(cv, one);
                    fb.ins().store(flags2, nv, addr, 0);
                    fb.ins().jump(fast_head, &[]);
                } else {
                    fb.ins().jump(blocks[t.0 as usize], &[]);
                }
            }
            Some(Terminator::Branch(c, t, f)) => {
                let bit = *ssa.get(&c.0).ok_or_else(|| {
                    CodegenError::Verify("rawiter branch bit undefined — emitter bug".to_string())
                })?;
                let t_clif = member.get(&t.0).copied().unwrap_or(blocks[t.0 as usize]);
                let f_clif = member.get(&f.0).copied().unwrap_or(blocks[f.0 as usize]);
                fb.ins().brif(bit, t_clif, &[], f_clif, &[]);
            }
            other => {
                return Err(CodegenError::Verify(format!(
                    "rawiter member terminator {other:?} — admission bug"
                )))
            }
        }
    }

    // -------- 5. the FACE function body (compiled now, same module) ------
    // A SEPARATE cranelift Function — fresh Context/FunctionBuilder. The
    // face lowers the ORIGINAL head+members through the FULLY BOXED
    // ordinary arms; exhaustion → return 2; helper failure → the raise
    // convention (status 1, exception parked in ctx).
    emit_rawiter_face_function(module, face_id, face_sig, func, helpers, state, &loop_)?;

    // -------- 6. post-loop blocks --------
    // PERF-R5: emit EVERY remaining block (the exit may sit BELOW the
    // max member index once the body carries an internal branch — the
    // R4 `max_member+1` start left interior blocks unfilled and the
    // verifier rejected the "invalid block reference").
    for bi in (h as usize + 1)..func.blocks.len() {
        if loop_.members.contains(&(bi as u32)) || loop_.preloop.contains(&(bi as u32)) {
            continue;
        }
        fb.switch_to_block(blocks[bi]);
        let blk = &func.blocks[bi];
        if let Some(l) = blk.line {
            let f = helpers["apjit_h_line_note"];
            let a1 = fb.ins().iconst(i64_t, l as i64);
            let _ = fb.ins().call(f, &[ctx_ptr, a1]);
        }
        for inst in &blk.insts {
            emit_rawiter_prologue_inst(fb, func, inst, ctx_ptr, module, helpers, state)?;
        }
        emit_rawiter_plain_term(fb, func, blk, blocks, ctx_ptr, helpers)?;
    }
    Ok(true)
}

/// PERF-R3: the face CALL + status map (emitted at a refusal point).
/// face(ctx) -> i32: 2 = exhausted (fn_raw jumps the exit edge — the
/// face's boxed chain committed the slot state), 1 = a real exception
/// (propagate status 1), 0 = unreachable (the face cannot complete
/// without exhausting or raising — the admission forbids `return` in the
/// body; kept as a defensive fallthrough to the exit edge).
fn emit_rawiter_face_call(
    fb: &mut FunctionBuilder,
    ctx_ptr: Value,
    face_ref: FuncRef,
    loop_: &RawIterLoop,
    blocks: &mut [Block],
    i64_t: cranelift::codegen::ir::Type,
    i32_t: cranelift::codegen::ir::Type,
) {
    let call = fb.ins().call(face_ref, &[ctx_ptr]);
    let rv = fb.inst_results(call)[0];
    let two = fb.ins().iconst(i32_t, 2);
    let exh = fb
        .ins()
        .icmp(cranelift::codegen::ir::condcodes::IntCC::Equal, rv, two);
    let exh_b = fb.create_block();
    let exc_b = fb.create_block();
    fb.ins().brif(exh, exh_b, &[], exc_b, &[]);
    fb.switch_to_block(exh_b);
    fb.ins().jump(blocks[loop_.exit as usize], &[]);
    fb.switch_to_block(exc_b);
    let one = fb.ins().iconst(i32_t, 1);
    fb.ins().return_(&[one]);
    let _ = i64_t;
}

/// PERF-R3: the FACE function compiler — a SEPARATE cranelift function
/// `(ctx) -> i32` lowering the ORIGINAL head+members through the FULLY
/// BOXED ordinary arms. Exhaustion edge (the head's st Branch true arm)
/// returns 2 (fn_raw maps it to the exit-block jump); helper failures take
/// the ordinary raise route (status 1, exception parked). The face's own
/// per-op slot writes ARE the boxed semantics — the slots it leaves are
/// exactly the baseline's.
fn emit_rawiter_face_function<M: Module>(
    module: &mut M,
    face_id: cranelift_module::FuncId,
    face_sig: cranelift::codegen::ir::Signature,
    func: &Func,
    helpers: &HashMap<&'static str, FuncRef>,
    state: &mut EmitState<'_>,
    loop_: &RawIterLoop,
) -> Result<(), CodegenError> {
    use cranelift::codegen::ir::Function;
    use cranelift::frontend::FunctionBuilderContext;
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(0, face_id.as_u32()),
        face_sig,
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let entry = fb.create_block();
        fb.append_block_params_for_function_params(entry);
        fb.switch_to_block(entry);
        fb.seal_block(entry);
        let ctx_ptr = fb.block_params(entry)[0];

        let mut helper_refs: HashMap<&'static str, FuncRef> = HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        let i64_t = types::I64;
        let temp_slot = |t: u32| (func.num_locals + t) as i64;
        // Face CLIF blocks for head + members (fresh, internal).
        let mut face: HashMap<u32, Block> = HashMap::new();
        // (the entry → head jump is emitted after the map is built)
        for &m in &loop_.members {
            let b = fb.create_block();
            face.insert(m, b);
        }
        // The ABI entry hand-off: layout entry jumps the face head.
        fb.switch_to_block(entry);
        fb.ins().jump(face[&loop_.head], &[]);
        for &m in &loop_.members {
            fb.switch_to_block(face[&m]);
            let blk = &func.blocks[m as usize];
            if let Some(l) = blk.line {
                let f = helper_refs["apjit_h_line_note"];
                let a1 = fb.ins().iconst(i64_t, l as i64);
                let _ = fb.ins().call(f, &[ctx_ptr, a1]);
            }
            for inst in &blk.insts {
                match inst {
                    Inst::OsrPoll => {}
                    Inst::Const(ConstValue::Int(v), dst) => {
                        let f = helper_refs["apjit_h_const_int"];
                        let a1 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let a2 = fb.ins().iconst(i64_t, *v);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        rawiter_face_check(&mut fb, r);
                    }
                    Inst::LoadLocal(src, dst) => {
                        let f = helper_refs["apjit_h_load_local"];
                        let a1 = fb.ins().iconst(i64_t, src.0 as i64);
                        let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        rawiter_face_check(&mut fb, r);
                    }
                    Inst::StoreLocal(src, dst) => {
                        let f = helper_refs["apjit_h_store_local"];
                        let a1 = fb.ins().iconst(i64_t, temp_slot(src.0));
                        let a2 = fb.ins().iconst(i64_t, dst.0 as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        let _ = r;
                    }
                    Inst::BinOp(op, a, b, dst) => {
                        let f = helper_refs["apjit_h_binop"];
                        let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
                        let a1 = fb.ins().iconst(i64_t, op_code(*op));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(a.0));
                        let a3 = fb.ins().iconst(i64_t, temp_slot(b.0));
                        let a4 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                        rawiter_face_check(&mut fb, r);
                    }
                    Inst::AugOp(op, a, b, dst) => {
                        let f = helper_refs["apjit_h_augop"];
                        let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
                        let a1 = fb.ins().iconst(i64_t, op_code(*op));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(a.0));
                        let a3 = fb.ins().iconst(i64_t, temp_slot(b.0));
                        let a4 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                        rawiter_face_check(&mut fb, r);
                    }
                    Inst::Compare(op, a, b, dst) => {
                        let f = helper_refs["apjit_h_compare"];
                        let a1 = fb.ins().iconst(i64_t, cmp_code(*op));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(a.0));
                        let a3 = fb.ins().iconst(i64_t, temp_slot(b.0));
                        let a4 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2, a3, a4]);
                        rawiter_face_check(&mut fb, r);
                    }
                    Inst::Truthy(a, dst) => {
                        let f = helper_refs["apjit_h_truthy"];
                        let a1 = fb.ins().iconst(i64_t, temp_slot(a.0));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        fb.ins().call(f, &[ctx_ptr, a1, a2]);
                    }
                    Inst::IsNone(a, dst, neg) => {
                        let f = helper_refs["apjit_h_is_none"];
                        let a1 = fb.ins().iconst(i64_t, temp_slot(a.0));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let a3 = fb.ins().iconst(i64_t, i64::from(*neg));
                        fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                    }
                    Inst::Subscript(obj, key, dst) => {
                        // PERF-R5: the face's BOXED subscript arm (the
                        // exact restart body for any probe miss/refusal —
                        // h_subscript_aot owns the KeyError raise and the
                        // descriptor-probe fast face; identical shape to
                        // the ordinary emitter's boxed Subscript arm).
                        let f = helper_refs["apjit_h_subscript_aot"];
                        let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
                        let a1 = fb.ins().iconst(i64_t, temp_slot(obj.0));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(key.0));
                        let a3 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                        rawiter_face_check(&mut fb, r);
                    }
                    Inst::IterNext(it, dst, st) => {
                        let f = helper_refs["apjit_h_iter_next_aot"];
                        let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
                        let a1 = fb.ins().iconst(i64_t, temp_slot(it.0));
                        let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
                        let a3 = fb.ins().iconst(i64_t, temp_slot(st.0));
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                        rawiter_face_check(&mut fb, r);
                    }
                    other => {
                        return Err(CodegenError::Verify(format!(
                            "rawiter face inst {other:?} — admission bug"
                        )))
                    }
                }
            }
            match &blk.term {
                Some(Terminator::Goto(t)) => {
                    fb.ins().jump(face[&t.0], &[]);
                }
                Some(Terminator::Branch(c, t, f)) => {
                    // THE HEAD's st Branch: TRUE = exhausted → return 2
                    // (fn_raw maps to the exit edge); FALSE = produced →
                    // the body member. Non-head Branches (if/else inside
                    // the loop): boxed truthy_bit + internal edges.
                    if m == loop_.head && c.0 == loop_.st_t {
                        // The desugar convention: TRUE arm = st (exhausted)
                        // → the face's answer 2; FALSE arm = produced →
                        // the body member.
                        let f2 = helper_refs["apjit_h_truthy_bit"];
                        let a1 = fb.ins().iconst(i64_t, temp_slot(c.0));
                        let call = fb.ins().call(f2, &[ctx_ptr, a1]);
                        let bit = fb.inst_results(call)[0];
                        let exh_b = fb.create_block();
                        let prod_b = fb.create_block();
                        fb.ins().brif(bit, exh_b, &[], prod_b, &[]);
                        fb.switch_to_block(exh_b);
                        let two = fb.ins().iconst(types::I32, 2);
                        fb.ins().return_(&[two]);
                        fb.switch_to_block(prod_b);
                        let Some(&pf) = face.get(&f.0) else {
                            return Err(CodegenError::Verify(format!(
                                "rawiter face: produced edge {} not a member (members={:?}) — admission bug",
                                f.0, loop_.members
                            )));
                        };
                        fb.ins().jump(pf, &[]);
                    } else {
                        let f2 = helper_refs["apjit_h_truthy_bit"];
                        let a1 = fb.ins().iconst(i64_t, temp_slot(c.0));
                        let call = fb.ins().call(f2, &[ctx_ptr, a1]);
                        let bit = fb.inst_results(call)[0];
                        let Some(&pt) = face.get(&t.0) else {
                            return Err(CodegenError::Verify(format!(
                                "rawiter face: branch-t {} not a member — admission bug",
                                t.0
                            )));
                        };
                        let Some(&pf) = face.get(&f.0) else {
                            return Err(CodegenError::Verify(format!(
                                "rawiter face: branch-f {} not a member — admission bug",
                                f.0
                            )));
                        };
                        fb.ins().brif(bit, pt, &[], pf, &[]);
                    }
                }
                other => {
                    return Err(CodegenError::Verify(format!(
                        "rawiter face terminator {other:?} — admission bug"
                    )))
                }
            }
        }
        fb.seal_all_blocks();
        fb.finalize(module.isa().frontend_config());
    }
    if let Err(e) = module.define_function(face_id, &mut ctx) {
        let detail = match &e {
            cranelift_module::ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        return Err(CodegenError::Verify(format!(
            "rawiter face define: {detail}"
        )));
    }
    Ok(())
}

/// PERF-R3: the face's helper status check (raise route → status 1).
fn rawiter_face_check(fb: &mut FunctionBuilder, call: cranelift::codegen::ir::Inst) {
    let status = fb.inst_results(call)[0];
    let raise_b = fb.create_block();
    let cont_b = fb.create_block();
    fb.ins().brif(status, raise_b, &[], cont_b, &[]);
    fb.switch_to_block(raise_b);
    let one = fb.ins().iconst(types::I32, 1);
    fb.ins().return_(&[one]);
    fb.switch_to_block(cont_b);
}

/// PERF-R3: one PROLOGUE/post-loop inst through the ordinary boxed arms
/// (the shapes the desugar mints pre-loop: consts, local traffic, global/
/// attr loads, calls, iter mints; anything else is a fail-closed build
/// error the AOT build surfaces loudly).
fn emit_rawiter_prologue_inst<M: Module>(
    fb: &mut FunctionBuilder,
    func: &Func,
    inst: &Inst,
    ctx_ptr: Value,
    module: &mut M,
    helpers: &HashMap<&'static str, FuncRef>,
    state: &mut EmitState<'_>,
) -> Result<(), CodegenError> {
    let i64_t = types::I64;
    let temp_slot = |t: u32| (func.num_locals + t) as i64;
    match inst {
        Inst::Const(c, dst) => {
            let dst_i = temp_slot(dst.0);
            match c {
                ConstValue::None => {
                    let f = helpers["apjit_h_const_none"];
                    let a1 = fb.ins().iconst(i64_t, dst_i);
                    let r = fb.ins().call(f, &[ctx_ptr, a1]);
                    check_status(fb, r, None);
                }
                ConstValue::Bool(v) => {
                    let f = helpers["apjit_h_const_bool"];
                    let a1 = fb.ins().iconst(i64_t, dst_i);
                    let a2 = fb.ins().iconst(i64_t, *v as i64);
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                    check_status(fb, r, None);
                }
                ConstValue::Int(v) => {
                    let f = helpers["apjit_h_const_int"];
                    let a1 = fb.ins().iconst(i64_t, dst_i);
                    let a2 = fb.ins().iconst(i64_t, *v);
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                    check_status(fb, r, None);
                }
                ConstValue::Str(s) => {
                    // Static string payload: data object in the module (the
                    // baseline arm's exact shape).
                    let mut desc = cranelift_module::DataDescription::new();
                    desc.define(s.as_bytes().to_vec().into_boxed_slice());
                    let did = module
                        .declare_anonymous_data(true, false)
                        .map_err(|e| CodegenError::Verify(format!("data: {e}")))?;
                    module
                        .define_data(did, &desc)
                        .map_err(|e| CodegenError::Verify(format!("data def: {e}")))?;
                    let ptr = module.declare_data_in_func(did, fb.func);
                    let addr = fb.ins().symbol_value(i64_t, ptr);
                    let f = helpers["apjit_h_const_str"];
                    let a1 = fb.ins().iconst(i64_t, dst_i);
                    let a3 = fb.ins().iconst(i64_t, s.len() as i64);
                    let r = fb.ins().call(f, &[ctx_ptr, a1, addr, a3]);
                    check_status(fb, r, None);
                }
                ConstValue::Float(v) => {
                    let f = helpers["apjit_h_const_float"];
                    let a1 = fb.ins().iconst(i64_t, dst_i);
                    let fconst = fb.ins().f64const(*v);
                    let flags = cranelift::codegen::ir::MemFlagsData::new();
                    let bits = fb.ins().bitcast(i64_t, flags, fconst);
                    let r = fb.ins().call(f, &[ctx_ptr, a1, bits]);
                    check_status(fb, r, None);
                }
                other => {
                    return Err(CodegenError::Verify(format!(
                        "rawiter prologue const {other:?} — not admitted"
                    )))
                }
            }
        }
        Inst::LoadLocal(src, dst) => {
            let f = helpers["apjit_h_load_local"];
            let a1 = fb.ins().iconst(i64_t, src.0 as i64);
            let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
            let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
            check_status(fb, r, None);
        }
        Inst::StoreLocal(src, dst) => {
            let f = helpers["apjit_h_store_local"];
            let a1 = fb.ins().iconst(i64_t, temp_slot(src.0));
            let a2 = fb.ins().iconst(i64_t, dst.0 as i64);
            let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
            let _ = r;
        }
        Inst::LoadGlobal(name, dst) => {
            let f = helpers["apjit_h_load_global"];
            let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
            let nid = {
                if let Some(i) = state.name_table.iter().position(|n| n == name) {
                    i as i64
                } else {
                    state.name_table.push(name.clone());
                    (state.name_table.len() - 1) as i64
                }
            };
            let a1 = fb.ins().iconst(i64_t, nid);
            let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
            let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
            check_status(fb, r, None);
        }
        Inst::LoadAttr(obj, name, dst) => {
            let f = helpers["apjit_h_load_attr"];
            let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
            let a1 = fb.ins().iconst(i64_t, temp_slot(obj.0));
            let nid = {
                if let Some(i) = state.name_table.iter().position(|n| n == name) {
                    i as i64
                } else {
                    state.name_table.push(name.clone());
                    (state.name_table.len() - 1) as i64
                }
            };
            let a2 = fb.ins().iconst(i64_t, nid);
            let a3 = fb.ins().iconst(i64_t, temp_slot(dst.0));
            let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
            check_status(fb, r, None);
        }
        Inst::Call(callee, args, dst) => {
            let stage = helpers["apjit_h_stage_arg"];
            for (k, a) in args.iter().enumerate() {
                let a1 = fb.ins().iconst(i64_t, k as i64);
                let a2 = fb.ins().iconst(i64_t, temp_slot(a.0));
                fb.ins().call(stage, &[ctx_ptr, a1, a2]);
            }
            let f = helpers["apjit_h_call"];
            let a0 = fb.ins().iconst(i64_t, state.site_counter.next() as i64);
            let a1 = fb.ins().iconst(i64_t, temp_slot(callee.0));
            let a2 = fb.ins().iconst(i64_t, 0i64);
            let a3 = fb.ins().iconst(i64_t, args.len() as i64);
            let a4 = fb.ins().iconst(i64_t, temp_slot(dst.0));
            let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
            check_status(fb, r, None);
        }
        Inst::IterNew(obj, dst) => {
            let f = helpers["apjit_h_iter_new"];
            let a1 = fb.ins().iconst(i64_t, temp_slot(obj.0));
            let a2 = fb.ins().iconst(i64_t, temp_slot(dst.0));
            let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
            check_status(fb, r, None);
        }
        Inst::OsrPoll => {
            // The AOT artifact never OSRs; a no-op (the baseline's arm).
        }
        other => {
            return Err(CodegenError::Verify(format!(
                "rawiter prologue inst {other:?} — not admitted (fail-closed build error)"
            )))
        }
    }
    Ok(())
}

/// PERF-R3: one REGISTER-CHAIN body inst (Lane 2's unboxed ops). Guards
/// funnel to the FACE (exact restart — nothing committed).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn emit_rawiter_body_inst(
    fb: &mut FunctionBuilder,
    func: &Func,
    inst: &Inst,
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
    ssa: &mut HashMap<u32, Value>,
    member_homes: &HashMap<u32, cranelift::codegen::ir::StackSlot>,
    face_ref: FuncRef,
    blocks: &mut [Block],
    loop_: &RawIterLoop,
    probe_homes: Option<(
        cranelift::codegen::ir::StackSlot,
        cranelift::codegen::ir::StackSlot,
        cranelift::codegen::ir::StackSlot,
        cranelift::codegen::ir::StackSlot,
    )>,
) -> Result<(), CodegenError> {
    // PERF-R5: the local mk_home twin (the probe's steps home is
    // created at emit time inside this function's scope).
    fn mk_home_local(fb: &mut FunctionBuilder) -> cranelift::codegen::ir::StackSlot {
        fb.create_sized_stack_slot(cranelift::codegen::ir::StackSlotData::new(
            cranelift::codegen::ir::StackSlotKind::ExplicitSlot,
            8,
            3,
        ))
    }
    let i64_t = types::I64;
    let flags = cranelift::codegen::ir::MemFlagsData::new();
    use cranelift::codegen::ir::condcodes::IntCC;
    let load_ssa = |ssa: &HashMap<u32, Value>, t: u32| -> Result<Value, CodegenError> {
        ssa.get(&t).copied().ok_or_else(|| {
            CodegenError::Verify(format!(
                "rawiter body reads undefined temp {t} — emitter bug"
            ))
        })
    };
    // The register-chain guard funnel: any exactness failure → the face
    // (which recomputes the whole loop boxed from untouched state).
    // PERF-R5: terminal variant — same refusal funnel, but the
    // continuation block is UNREACHABLE by construction (a probe
    // miss/unknown always routes through the face); fill it with the
    // defensive `return 0` the face-call convention documents so no
    // cranelift block is left unfilled.
    let face_jmp_terminal = |fb: &mut FunctionBuilder, bad: Value| {
        let fail_b = fb.create_block();
        let cont_b = fb.create_block();
        fb.ins().brif(bad, fail_b, &[], cont_b, &[]);
        fb.switch_to_block(fail_b);
        let call = fb.ins().call(face_ref, &[ctx_ptr]);
        let rv = fb.inst_results(call)[0];
        let two = fb.ins().iconst(types::I32, 2);
        let exh = fb.ins().icmp(IntCC::Equal, rv, two);
        let exh_b = fb.create_block();
        let exc_b = fb.create_block();
        fb.ins().brif(exh, exh_b, &[], exc_b, &[]);
        fb.switch_to_block(exh_b);
        fb.ins().jump(blocks[loop_.exit as usize], &[]);
        fb.switch_to_block(exc_b);
        let one = fb.ins().iconst(types::I32, 1);
        fb.ins().return_(&[one]);
        fb.switch_to_block(cont_b);
        let zero32 = fb.ins().iconst(types::I32, 0);
        fb.ins().return_(&[zero32]);
    };
    let face_jmp = |fb: &mut FunctionBuilder, bad: Value| {
        let fail_b = fb.create_block();
        let cont_b = fb.create_block();
        fb.ins().brif(bad, fail_b, &[], cont_b, &[]);
        fb.switch_to_block(fail_b);
        let call = fb.ins().call(face_ref, &[ctx_ptr]);
        let rv = fb.inst_results(call)[0];
        let two = fb.ins().iconst(types::I32, 2);
        let exh = fb.ins().icmp(IntCC::Equal, rv, two);
        let exh_b = fb.create_block();
        let exc_b = fb.create_block();
        fb.ins().brif(exh, exh_b, &[], exc_b, &[]);
        fb.switch_to_block(exh_b);
        fb.ins().jump(blocks[loop_.exit as usize], &[]);
        fb.switch_to_block(exc_b);
        let one = fb.ins().iconst(types::I32, 1);
        fb.ins().return_(&[one]);
        fb.switch_to_block(cont_b);
    };
    match inst {
        Inst::OsrPoll => {}
        Inst::Const(ConstValue::Int(v), dst) => {
            let c = fb.ins().iconst(i64_t, *v);
            ssa.insert(dst.0, c);
        }
        Inst::LoadLocal(src, dst) => {
            // PERF-R5: the dict-probe's obj temp rides the CTX SLOT (the
            // once-block h_dict_desc_open reads it directly) — the body
            // never needs it in a register, so the load is a no-op.
            if let Some(dp) = loop_.dict_probe.as_ref() {
                if dst.0 == dp.obj_t {
                    return Ok(());
                }
            }
            let Some(&home) = member_homes.get(&src.0) else {
                return Err(CodegenError::Verify(format!(
                    "rawiter body reads unhoisted local {} — admission bug",
                    src.0
                )));
            };
            let addr = fb.ins().stack_addr(i64_t, home, 0);
            let v = fb.ins().load(i64_t, flags, addr, 0);
            ssa.insert(dst.0, v);
        }
        Inst::StoreLocal(src, dst) => {
            // Loop-carried store: register → home ONLY (the commit is the
            // exhaustion flush; refusals restart from the pre-loop slots).
            let v = load_ssa(ssa, src.0)?;
            let Some(&home) = member_homes.get(&dst.0) else {
                return Err(CodegenError::Verify(format!(
                    "rawiter body stores unhoisted local {} — admission bug",
                    dst.0
                )));
            };
            let addr = fb.ins().stack_addr(i64_t, home, 0);
            fb.ins().store(flags, v, addr, 0);
            ssa.insert(dst.0, v);
        }
        Inst::BinOp(op, a, b, dst) | Inst::AugOp(op, a, b, dst) => {
            let va = load_ssa(ssa, a.0)?;
            let vb = load_ssa(ssa, b.0)?;
            use ap_ir::expr::BinOp;
            let result = match op {
                BinOp::Add => {
                    let (v, of) = fb.ins().sadd_overflow(va, vb);
                    face_jmp(fb, of);
                    v
                }
                BinOp::Sub => {
                    let (v, of) = fb.ins().ssub_overflow(va, vb);
                    face_jmp(fb, of);
                    v
                }
                BinOp::Mul => {
                    let (v, of) = fb.ins().smul_overflow(va, vb);
                    face_jmp(fb, of);
                    v
                }
                BinOp::BitOr => fb.ins().bor(va, vb),
                BinOp::BitXor => fb.ins().bxor(va, vb),
                BinOp::BitAnd => fb.ins().band(va, vb),
                BinOp::FloorDiv => {
                    let zero = fb.ins().iconst(i64_t, 0);
                    let is_zero = fb.ins().icmp(IntCC::Equal, vb, zero);
                    face_jmp(fb, is_zero);
                    let min = fb.ins().iconst(i64_t, i64::MIN);
                    let minus_one = fb.ins().iconst(i64_t, -1);
                    let a_min = fb.ins().icmp(IntCC::Equal, va, min);
                    let b_m1 = fb.ins().icmp(IntCC::Equal, vb, minus_one);
                    let traps = fb.ins().band(a_min, b_m1);
                    face_jmp(fb, traps);
                    fb.ins().sdiv(va, vb)
                }
                BinOp::Mod => {
                    let zero = fb.ins().iconst(i64_t, 0);
                    let is_zero = fb.ins().icmp(IntCC::Equal, vb, zero);
                    face_jmp(fb, is_zero);
                    let min = fb.ins().iconst(i64_t, i64::MIN);
                    let minus_one = fb.ins().iconst(i64_t, -1);
                    let a_min = fb.ins().icmp(IntCC::Equal, va, min);
                    let b_m1 = fb.ins().icmp(IntCC::Equal, vb, minus_one);
                    let traps = fb.ins().band(a_min, b_m1);
                    face_jmp(fb, traps);
                    let q = fb.ins().sdiv(va, vb);
                    let prod = fb.ins().imul(q, vb);
                    fb.ins().isub(va, prod)
                }
                other => {
                    return Err(CodegenError::Verify(format!(
                        "rawiter body binop {other:?} — admission bug"
                    )))
                }
            };
            ssa.insert(dst.0, result);
        }
        Inst::Compare(cop, a, b, dst) => {
            let va = load_ssa(ssa, a.0)?;
            let vb = load_ssa(ssa, b.0)?;
            let cc = rawiter_cmp_cc(*cop)?;
            let bit = fb.ins().icmp(cc, va, vb);
            let wide = fb.ins().uextend(i64_t, bit);
            ssa.insert(dst.0, wide);
        }
        Inst::Truthy(a, dst) => {
            let v = load_ssa(ssa, a.0)?;
            let bit = fb.ins().icmp_imm_s(IntCC::NotEqual, v, 0);
            let wide = fb.ins().uextend(i64_t, bit);
            ssa.insert(dst.0, wide);
        }
        Inst::IsNone(a, dst, neg) => {
            // Every register value is a REAL i64 (the pulls never carry
            // None) — the tier-1 fold's exactness argument carries over.
            let bit = if *neg { 1i64 } else { 0i64 };
            let wide = fb.ins().iconst(i64_t, bit);
            let _ = a;
            ssa.insert(dst.0, wide);
        }
        Inst::Subscript(obj, key, dst) => {
            // PERF-R5: the INLINE D2 DESCRIPTOR PROBE (the p09 getitem
            // shape). Reachable exactly when the admission resolved
            // loop_.dict_probe for THIS (obj_t, key_t); anything else is
            // an admission bug. Transliterates DescPub::probe_hashed
            // over the homes the once-block open call parked, with
            // hash_i64's IDENTITY band guarded: the probe is exact for
            // -2^61 < k < 2^61 (h = k, -1 -> -2); outside that band the
            // hash is modular — the emitter face-jumps and the boxed
            // face reproduces the exact verdict (hash + generic get).
            //
            // Probe arithmetic note: probe_hashed runs in usize/u64 —
            // band, wrapping imul/add and the LOGICAL perturb >>= 5.
            // Cranelift i64 band/imul/add are bitwise-identical to the
            // u64 ops; the only signedness-sensitive op is the shift,
            // emitted as ushr_imm (logical). `i` stays masked (band
            // mask), so pointer arithmetic below is in-bounds by the
            // same argument smi_desc.rs documents for the Rust reader.
            let dp = loop_.dict_probe.as_ref().ok_or_else(|| {
                CodegenError::Verify(
                    "rawiter body Subscript outside the dict-probe shape — admission bug"
                        .to_string(),
                )
            })?;
            if obj.0 != dp.obj_t || key.0 != dp.key_t || dst.0 != dp.sub_t {
                return Err(CodegenError::Verify(
                    "rawiter body Subscript temp mismatch — admission bug".to_string(),
                ));
            }
            let flagsp = cranelift::codegen::ir::MemFlagsData::new();
            let load_home = |fb: &mut FunctionBuilder, home| {
                let addr = fb.ins().stack_addr(i64_t, home, 0);
                fb.ins().load(i64_t, flagsp, addr, 0)
            };
            let (home_mask, home_slots, home_keys, home_vals) =
                probe_homes.expect("probe homes with a dict-probe shape");
            let mask_v = load_home(fb, home_mask);
            let slots_v = load_home(fb, home_slots);
            let keys_v = load_home(fb, home_keys);
            let vals_v = load_home(fb, home_vals);
            let key_v = load_ssa(ssa, dp.key_t)?;
            // -- hash_i64 identity band: -P < k < P (P = 2^61-1).
            //    Outside → the boxed face (modular hash + generic get).
            let pos_band = fb
                .ins()
                .icmp_imm_s(IntCC::SignedLessThan, key_v, 0x1fff_ffff_ffff_ffff);
            let neg_band =
                fb.ins()
                    .icmp_imm_s(IntCC::SignedGreaterThan, key_v, -0x1fff_ffff_ffff_ffff);
            let bad_band = fb.ins().band(pos_band, neg_band);
            let one_bit = fb.ins().iconst(types::I8, 1);
            let not_in_band = fb.ins().bxor(bad_band, one_bit);
            face_jmp(fb, not_in_band);
            // h = k == -1 ? -2 : k (the canonical remap).
            let is_neg1 = fb.ins().icmp_imm_s(IntCC::Equal, key_v, -1);
            let m2 = fb.ins().iconst(i64_t, -2);
            let h_v = fb.ins().select(is_neg1, m2, key_v);
            // i = h & mask; perturb = h. (u64 band semantics; the mask
            // is a table-size-minus-1 so the result is in bounds.)
            let i_v = fb.ins().band(h_v, mask_v);
            let perturb_v = h_v;
            // steps = 0 (loop-private home — a fresh home per emitted
            // probe site; the emitter runs this arm once per loop).
            let steps_home = mk_home_local(fb);
            let zero = fb.ins().iconst(i64_t, 0);
            let one = fb.ins().iconst(i64_t, 1);
            let sa0 = fb.ins().stack_addr(i64_t, steps_home, 0);
            fb.ins().store(flagsp, zero, sa0, 0);
            // -- the probe loop (blocks local to this emission; all
            //    sealed by fb.seal_all_blocks at function end).
            let probe_body = fb.create_block();
            let probe_adv = fb.create_block();
            let probe_hit = fb.create_block();
            let probe_load = fb.create_block();
            let probe_rec = fb.create_block();
            let probe_iter = fb.create_block();
            let probe_unknown = fb.create_block();
            let probe_miss = fb.create_block();
            let probe_done = fb.create_block();
            let merged_v = fb.append_block_param(probe_done, i64_t);
            let head_params: Vec<cranelift::codegen::ir::Value> = vec![i_v, perturb_v];
            let (bi_param, pert_param) = {
                let bi = fb.append_block_param(probe_body, i64_t);
                let pt = fb.append_block_param(probe_body, i64_t);
                (bi, pt)
            };
            fb.ins().jump(
                probe_body,
                &[
                    BlockArg::Value(head_params[0]),
                    BlockArg::Value(head_params[1]),
                ],
            );
            // BODY: s = slots[i] (Acquire in the Rust face — a plain
            // load here; the loop's no-writer admission argument covers
            // coherence, and every word was published before the open).
            fb.switch_to_block(probe_body);
            let shl = fb.ins().ishl_imm_u(bi_param, 3);
            let s_addr = fb.ins().iadd(slots_v, shl);
            let s = fb.ins().load(i64_t, flagsp, s_addr, 0);
            let is_empty = fb.ins().icmp_imm_s(IntCC::Equal, s, -1);
            fb.ins().brif(is_empty, probe_miss, &[], probe_adv, &[]);
            // ADVANCE: s >= 0 → key compare; else (RETIRED -2 / DUMMY)
            // → the recurrence.
            fb.switch_to_block(probe_adv);
            let is_pos = fb.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, s, 0);
            fb.ins().brif(is_pos, probe_hit, &[], probe_rec, &[]);
            // HIT ARM: k = keys[s]; k == key → load vals[s] → done;
            // else → recurrence.
            fb.switch_to_block(probe_hit);
            let ksh = fb.ins().ishl_imm_u(s, 3);
            let k_addr = fb.ins().iadd(keys_v, ksh);
            let kv = fb.ins().load(i64_t, flagsp, k_addr, 0);
            let eq = fb.ins().icmp(IntCC::Equal, kv, key_v);
            fb.ins().brif(eq, probe_load, &[], probe_rec, &[]);
            // probe_load: v = vals[s] → probe_done(v).
            fb.switch_to_block(probe_load);
            let vsh = fb.ins().ishl_imm_u(s, 3);
            let v_addr = fb.ins().iadd(vals_v, vsh);
            let vv = fb.ins().load(i64_t, flagsp, v_addr, 0);
            fb.ins().jump(probe_done, &[BlockArg::Value(vv)]);
            // REC: steps += 1; steps > mask+1 → Unknown; perturb >>= 5
            // (LOGICAL); i = (i*5 + perturb + 1) & mask → body.
            fb.switch_to_block(probe_rec);
            let sa = fb.ins().stack_addr(i64_t, steps_home, 0);
            let steps = fb.ins().load(i64_t, flagsp, sa, 0);
            let steps1 = fb.ins().iadd(steps, one);
            fb.ins().store(flagsp, steps1, sa, 0);
            let mask_p1 = fb.ins().iadd(mask_v, one);
            let over = fb.ins().icmp(IntCC::UnsignedGreaterThan, steps1, mask_p1);
            fb.ins().brif(over, probe_unknown, &[], probe_iter, &[]);
            fb.switch_to_block(probe_iter);
            let p5 = fb.ins().ushr_imm(pert_param, 5);
            let five = fb.ins().iconst(i64_t, 5);
            let i5 = fb.ins().imul(bi_param, five);
            let i_sum = fb.ins().iadd(i5, p5);
            let i_sum = fb.ins().iadd(i_sum, one);
            let i_next = fb.ins().band(i_sum, mask_v);
            fb.ins()
                .jump(probe_body, &[BlockArg::Value(i_next), BlockArg::Value(p5)]);
            // UNKNOWN (safety valve / corruption): the boxed face owns
            // the verdict (fail-closed, the Rust reader's same posture).
            fb.switch_to_block(probe_unknown);
            let always_bad = fb.ins().iconst(types::I8, 1);
            face_jmp_terminal(fb, always_bad);
            // MISS (definitive: EMPTY terminated the recurrence): the
            // live subscript raises KeyError — the boxed face re-runs
            // the loop from untouched state and h_subscript_aot raises
            // the exact error. Pin the generation first (one refcount
            // bump; the face's re-read survives any teardown window).
            fb.switch_to_block(probe_miss);
            {
                let f = helpers["apjit_h_dict_desc_pin"];
                let a0 = fb.ins().iconst(i64_t, (func.num_locals + dp.obj_t) as i64);
                let _ = fb.ins().call(f, &[ctx_ptr, a0]);
            }
            let always_bad = fb.ins().iconst(types::I8, 1);
            face_jmp_terminal(fb, always_bad);
            // DONE: the raw value feeds the SSA temp; the IsNone fold
            // (if the body tests it) is CONSTANT: a mirror hit is by
            // construction an i64-domain Int — never None — so
            // `is None` folds false and `is not None` folds true (the
            // exact same fold the register arm above applies).
            fb.switch_to_block(probe_done);
            ssa.insert(dp.sub_t, merged_v);
            if let Some(it) = dp.isnone_t {
                let bit = if dp.neg { 1i64 } else { 0i64 };
                let wide = fb.ins().iconst(i64_t, bit);
                ssa.insert(it, wide);
            }
        }
        other => {
            return Err(CodegenError::Verify(format!(
                "rawiter body inst {other:?} — admission bug"
            )))
        }
    }
    Ok(())
}

/// PERF-R3: the register-chain compare codes (the relational whitelist).
fn rawiter_cmp_cc(
    op: ap_ir::expr::CmpOp,
) -> Result<cranelift::codegen::ir::condcodes::IntCC, CodegenError> {
    use ap_ir::expr::CmpOp::*;
    use cranelift::codegen::ir::condcodes::IntCC;
    Ok(match op {
        Eq => IntCC::Equal,
        NotEq => IntCC::NotEqual,
        Lt => IntCC::SignedLessThan,
        LtE => IntCC::SignedLessThanOrEqual,
        Gt => IntCC::SignedGreaterThan,
        GtE => IntCC::SignedGreaterThanOrEqual,
        Is | IsNot | In | NotIn => {
            return Err(CodegenError::Verify(
                "rawiter body non-relational compare — admission bug".to_string(),
            ))
        }
    })
}

/// PERF-R3: a plain Goto/Branch/Return terminator for post-loop blocks
/// (boxed arms).
fn emit_rawiter_plain_term(
    fb: &mut FunctionBuilder,
    func: &Func,
    blk: &crate::cfg::Block,
    blocks: &mut [Block],
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
) -> Result<(), CodegenError> {
    let i64_t = types::I64;
    match &blk.term {
        Some(Terminator::Goto(t)) => {
            fb.ins().jump(blocks[t.0 as usize], &[]);
        }
        Some(Terminator::Branch(c, t, f)) => {
            let f2 = helpers["apjit_h_truthy_bit"];
            let a1 = fb.ins().iconst(i64_t, (func.num_locals + c.0) as i64);
            let call = fb.ins().call(f2, &[ctx_ptr, a1]);
            let bit = fb.inst_results(call)[0];
            fb.ins()
                .brif(bit, blocks[t.0 as usize], &[], blocks[f.0 as usize], &[]);
        }
        Some(Terminator::Return(v)) => {
            // h_return parks the value into ctx.ret and returns 0 (the
            // baseline terminator's exact shape — no check_status: the
            // cont block would dangle at function end).
            let f = helpers["apjit_h_return"];
            let a1 = fb.ins().iconst(i64_t, (func.num_locals + v.0) as i64);
            fb.ins().call(f, &[ctx_ptr, a1]);
            let zero = fb.ins().iconst(types::I32, 0);
            fb.ins().return_(&[zero]);
        }
        other => {
            return Err(CodegenError::Verify(format!(
                "rawiter post-loop terminator {other:?} — not admitted"
            )))
        }
    }
    Ok(())
}

/// The tier-0 baseline WITH live OSR polls: identical to
/// [`compile_baseline`] except the poll sites probe the host OSR
/// registry under `fn_key` (the executing function's stable identity,
/// the same key jit_hook's cache + the tier-up driver use) and, on a
/// non-null entry pointer, run the boxed transfer + OSR-BY-CALL. Every
/// other byte of the compile is the deterministic baseline lowering.
///
/// D4 (dict.build typed region) DECLINE rule: a cfg carrying the inline
/// dictcomp desugar (the hidden `<dictcomp_acc>` accumulator) returns
/// Unsupported here — jit_hook's compile_for treats that as the
/// ordinary lower-reject and the body stays on the TUNED tree route
/// (run_comp's dict arm: nursery pre-sizing + the D1 epoch cursor).
/// Measured on this leaf (release, bench build row, 6144 keys): the
/// JIT-baseline For+store loop runs the shape at 0.79 ms vs the tree
/// route's 0.51 ms — a 1.54x adaptive-mode regression with ZERO offset
/// (the typed region cannot fire for the bench's non-smi key shape, and
/// never fires at all until a baseline exists to record feedback — the
/// cells come from the route this rule declines). The structural tier-1
/// machinery (region admission + guards + the typed set arm + the fast
/// emitter) is fully wired and pinned; the RUNTIME hand-off is gated on
/// D3's insert fast path / D5's loop floor landing (P09 leaf order).
/// Plain [`compile_baseline`] (unit pins, AOT, in-process tests) keeps
/// lowering the shape so the machinery stays exercised.
///
/// gh #268 wall 1 RE-MEASURE (2026-12-09, release, quiet window load
/// 2.3-2.5, best-of-5 medians, M2 Ultra): the wall-1 widening made the
/// seam serve the full i64 key domain, but the VERDICT for the committed
/// dict.build row is UNCHANGED — the decline STAYS. The dictcomp build
/// shape reaches tier-1 only through a baseline (the cells come from the
/// baseline route this rule declines), and the measured routes are:
/// JIT-baseline For+store region ~140-145 ns/store steady-state BUT
/// ~1.8 us/store through the sync-compile engine shape the dictcomp row
/// would take (the row calls the build fn once per best-of-5 rep — the
/// compile+install cost dominates at that call frequency), vs the tuned
/// tree route's ~168-175 ns/store. The committed row re-measured 0.199x
/// -> 0.204x (48KiB) / 0.212x -> 0.177x (32k, within noise) — the tree
/// route still owns the shape and the decline keeps it. Where a For+store
/// region DOES install (explicit loop bodies, tier1_store_seam_raw pins),
/// the widened seam serves i64 keys with side_exits=0.
pub fn compile_baseline_with_osr(func: &Func, fn_key: u64) -> Result<JitFunc, CodegenError> {
    if func.local_names.iter().any(|n| n == "<dictcomp_acc>") {
        return Err(CodegenError::Unsupported(
            "D4: dict.build For-body stays tree-routed (JIT-baseline floor above the tuned comp route)",
        ));
    }
    let slot_plan = SlotPlan::assign(func);

    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .expect("clif.rs:119");
    flag_builder.set("is_pic", "false").expect("clif.rs:120");
    let flags = settings::Flags::new(flag_builder);
    let isa = cranelift_native::builder()
        .map_err(|_| CodegenError::Unsupported("native ISA unavailable"))?
        .finish(flags)
        .map_err(|_| CodegenError::Unsupported("ISA finish failed"))?;

    let mut module =
        cranelift_jit::JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    for (name, ptr) in helper_symbols() {
        module.symbol(name, ptr);
    }
    let mut module = cranelift_jit::JITModule::new(module);

    let mut name_table: Vec<String> = Vec::new();

    let sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    let func_id = module
        .declare_function("apjit_fn", cranelift_module::Linkage::Local, &sig)
        .map_err(|e| CodegenError::Verify(format!("declare_function: {e}")))?;
    #[allow(unused_assignments)]
    let mut site_count: Option<usize> = None;

    let frontend_config = module.isa().frontend_config();
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(0, func_id.as_u32()),
        sig.clone(),
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    // GC declared set: EMPTY (identical reasoning to compile_baseline —
    // OSR frames stay on the conservative-scan path; pon discipline).
    let gc_value_declarations: Vec<cranelift::codegen::ir::Value> = Vec::new();
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let entry = fb.create_block();
        fb.append_block_params_for_function_params(entry);
        fb.switch_to_block(entry);
        fb.seal_block(entry);
        let ctx_ptr = fb.block_params(entry)[0];

        let mut helper_refs: std::collections::HashMap<&'static str, FuncRef> =
            std::collections::HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        let mut clif_blocks = Vec::with_capacity(func.blocks.len());
        for _ in 0..func.blocks.len() {
            clif_blocks.push(fb.create_block());
        }
        let mut site_counter = SiteCounter {
            idx: 0,
            plan: &slot_plan,
        };
        let mut emit_state = EmitState {
            name_table: &mut name_table,
            site_counter: &mut site_counter,
            aot_object_emit: false,
        };
        fb.switch_to_block(entry);
        fb.ins().jump(clif_blocks[0], &[]);

        // THE difference vs compile_baseline: the poll sites probe the
        // host OSR registry under this function's key. The header cursor
        // starts fresh; loop_headers() must resolve one header per poll
        // (the while-shape invariant — a body whose polls outnumber the
        // resolved headers degrades those extra polls to no-ops, reported
        // via the OSR eligibility report at compile_osr_entry time).
        emit_cfg_with_osr(
            &mut fb,
            func,
            &mut clif_blocks,
            ctx_ptr,
            &mut module,
            &helper_refs,
            &mut emit_state,
            fn_key,
            &mut 0usize,
        )?;

        for v in &gc_value_declarations {
            fb.declare_value_needs_stack_map(*v);
        }

        fb.seal_all_blocks();
        fb.finalize(frontend_config);
        site_count = Some(emit_state.site_counter.idx);
    }
    let site_count = site_count.expect("emit_cfg always runs");
    if let Err(e) = module.define_function(func_id, &mut ctx) {
        let detail = match &e {
            cranelift_module::ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        return Err(CodegenError::Verify(format!("define_function: {detail}")));
    }
    register_compiled_safepoints(&ctx);
    module
        .finalize_definitions()
        .map_err(|e| CodegenError::Verify(format!("finalize_definitions: {e}")))?;
    let code_ptr = module.get_finalized_function(func_id);
    debug_assert_eq!(
        site_count,
        slot_plan.len(),
        "clif: emitted site count drifted from SlotPlan::assign"
    );
    Ok(JitFunc {
        code_ptr,
        slots: slot_plan,
        name_table,
        feedback_cells: (0..site_count).map(|_| FeedbackCell::new()).collect(),
        _blob: module,
    })
}

/// The OSR-parameterized emit body (see emit_cfg). `osr_fn_key` == 0
/// disables the OSR poll semantics entirely (poll sites emit as no-ops):
/// the tier-1 fast-path emitter walks the SAME cfg but never executes
/// polls, and unit tests that count sites without compiling OSR entries
/// pass `0` so no registry probe is baked in.
#[allow(clippy::too_many_arguments)]
fn emit_cfg_with_osr<M: Module>(
    fb: &mut FunctionBuilder,
    func: &Func,
    blocks: &mut [Block],
    ctx_ptr: Value,
    module: &mut M,
    helpers: &HashMap<&'static str, FuncRef>,
    state: &mut EmitState<'_>,
    osr_fn_key: u64,
    osr_header_cursor: &mut usize,
) -> Result<(), CodegenError> {
    let i64_t = types::I64;
    let i32_t = types::I32;
    // Slot-space fix (02.05a): locals and temps used to SHARE index space
    // (LocalId(n) == TempId(n)) — a temp write clobbered the local at the
    // same index (t1_016 `1 + f(n-1)` evaluated `None <= 0`). Params/
    // locals keep their indices (the entry hook bridges by name at those
    // slots); temps are offset above every local.
    let num_locals = func.num_locals as i64;
    let local_slot = |l: LocalId| l.0 as i64;
    let temp_slot = |t: TempId| num_locals + t.0 as i64;
    #[allow(unused_macros)]
    macro_rules! iconst {
        ($fb:expr, $v:expr) => {
            $fb.ins().iconst(types::I64, $v)
        };
    }

    // ctx field offsets (repr(Rust) is not stable — we go through
    // accessor helpers instead of raw field addressing; each accessor is
    // an imported helper). Simpler and ABI-proof: ctx field access is
    // always inside a runtime helper.
    let _ = ctx_ptr;

    for (bi, block) in func.blocks.iter().enumerate() {
        let b = blocks[bi];
        fb.switch_to_block(b);
        // 02.05c cold-twin seam: block 0 (the CLIF layout entry) opens
        // with the twin_start dispatcher — if ctx.twin_start == k, jump
        // straight to block k (region-exit continuation); checks
        // ascending, then FALLS THROUGH into block 0's own body, which
        // the normal emit path below appends into this same block. No
        // extra blocks, no re-binding: the original CFG edges all keep
        // their targets.
        if bi == 0 {
            for (k, tgt_ref) in blocks.iter().enumerate().skip(1) {
                let tgt = *tgt_ref;
                let cont = fb.create_block();
                let f = helpers["apjit_h_twin_start"];
                let call = fb.ins().call(f, &[ctx_ptr]);
                let start = fb.inst_results(call)[0];
                let k_v = fb.ins().iconst(i32_t, k as i64);
                let eq = fb
                    .ins()
                    .icmp(cranelift::codegen::ir::condcodes::IntCC::Equal, start, k_v);
                fb.ins().brif(eq, tgt, &[], cont, &[]);
                fb.switch_to_block(cont);
            }
            // Fall through into block 0's body: the cont chain's LAST
            // block is now current; block 0's insts+terminator emit there
            // via the normal path (rebind blocks[0] so internal CFG edges
            // to block 0 land in that same block).
        }
        // gh #250 part A: per-block source-line note — ONE infallible
        // helper call before the block's own insts (after the block-0
        // twin dispatcher above, which falls through into this same
        // block). `Block::line` is the ap-ir `Stmt::Line` marker's line
        // (cfg.rs carries it for exactly this attribution); the host
        // boundary syncs ctx.jit_line into frame.last_line at call exit
        // so tb entries name the raise line, not the def line. Blocks
        // without a marker (entry/emit-synthesized) emit nothing: the
        // previous line stays current, matching the tree-walker's
        // marker-before-every-statement coverage.
        if let Some(l) = block.line {
            let f = helpers["apjit_h_line_note"];
            let a1 = iconst!(fb, l as i64);
            let r = fb.ins().call(f, &[ctx_ptr, a1]);
            let _ = r; // infallible (documented 0 return)
        }
        // The block's raise edge (helper-failure route). An explicit
        // `raise` carries its target on the terminator; a HELPER failure has
        // no terminator of its own, so it takes the dispatch the cfg stage
        // stamped from the semantic region stack (`Block::raise_dispatch`,
        // issue #69 — deriving this from the terminator made every
        // `try: x = 1/0` skip its handler and return status 1 out of the
        // frame). None → function exit (return 1). Computed once per block.
        //
        // gh #432: the stamped dispatch is the answer for EVERY helper call
        // in the block — the terminator-based match below collapsed the
        // edge to `None` (frame exit) whenever the protected body's last
        // helper call shared its block with the unwind path lowered
        // in-place (PopExcInfo + the finally body end in
        // Terminator::Raise(_, None) after the region pop): a helper
        // failure there exited the frame and the try's finally NEVER ran
        // (`[][5]` in a try body + finally-raise). The stamp is the
        // semantic answer (where the region stack stood when this block's
        // FIRST instruction lowered); the terminator describes the RAISE
        // edge, which carries its target explicitly — a different edge.
        let raise_target: Option<Block> = block.raise_dispatch.map(|d| blocks[d.0 as usize]);
        for inst in &block.insts {
            match inst {
                Inst::Const(c, dst) => {
                    // Boxed constants: materialized via a per-const helper.
                    // (Args computed into locals first — two-phase borrow.)
                    let dst_i = temp_slot(*dst);
                    match c {
                        ConstValue::None => {
                            let f = helpers["apjit_h_const_none"];
                            let a1 = iconst!(fb, dst_i);
                            let r = fb.ins().call(f, &[ctx_ptr, a1]);
                            check_status(fb, r, raise_target);
                        }
                        ConstValue::Bool(v) => {
                            let f = helpers["apjit_h_const_bool"];
                            let a1 = iconst!(fb, dst_i);
                            let a2 = iconst!(fb, *v as i64);
                            let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                            check_status(fb, r, raise_target);
                        }
                        ConstValue::Int(v) => {
                            let f = helpers["apjit_h_const_int"];
                            let a1 = iconst!(fb, dst_i);
                            let a2 = iconst!(fb, *v);
                            let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                            check_status(fb, r, raise_target);
                        }
                        ConstValue::Float(v) => {
                            let f = helpers["apjit_h_const_float"];
                            let fconst = fb.ins().f64const(*v);
                            let flags = cranelift::codegen::ir::MemFlagsData::new();
                            let bits = fb.ins().bitcast(types::I64, flags, fconst);
                            let a1 = iconst!(fb, dst_i);
                            let r = fb.ins().call(f, &[ctx_ptr, a1, bits]);
                            check_status(fb, r, raise_target);
                        }
                        ConstValue::Str(s) => {
                            // Static string payload: data object in the module.
                            let mut desc = cranelift_module::DataDescription::new();
                            desc.define(s.as_bytes().to_vec().into_boxed_slice());
                            let did = module
                                .declare_anonymous_data(true, false)
                                .map_err(|e| CodegenError::Verify(format!("data: {e}")))?;
                            module
                                .define_data(did, &desc)
                                .map_err(|e| CodegenError::Verify(format!("data def: {e}")))?;
                            let ptr = module.declare_data_in_func(did, fb.func);
                            let addr = fb.ins().symbol_value(i64_t, ptr);
                            let f = helpers["apjit_h_const_str"];
                            let a1 = iconst!(fb, dst_i);
                            let a3 = iconst!(fb, s.len() as i64);
                            let r = fb.ins().call(f, &[ctx_ptr, a1, addr, a3]);
                            check_status(fb, r, raise_target);
                        }
                        ConstValue::Wtf8(b) => {
                            // B2/F1: WTF-8 const payload — same static-data
                            // path, but materialized with from_wtf8 (no
                            // `str`, no SystemError).
                            let mut desc = cranelift_module::DataDescription::new();
                            desc.define(b.to_vec().into_boxed_slice());
                            let did = module
                                .declare_anonymous_data(true, false)
                                .map_err(|e| CodegenError::Verify(format!("data: {e}")))?;
                            module
                                .define_data(did, &desc)
                                .map_err(|e| CodegenError::Verify(format!("data def: {e}")))?;
                            let ptr = module.declare_data_in_func(did, fb.func);
                            let addr = fb.ins().symbol_value(i64_t, ptr);
                            let f = helpers["apjit_h_const_wtf8"];
                            let a1 = iconst!(fb, dst_i);
                            let a3 = iconst!(fb, b.len() as i64);
                            let r = fb.ins().call(f, &[ctx_ptr, a1, addr, a3]);
                            check_status(fb, r, raise_target);
                        }
                    }
                }
                Inst::LoadLocal(src, dst) => {
                    let f = helpers["apjit_h_load_local"];
                    let a1 = iconst!(fb, local_slot(*src));
                    let a2 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                    let _ = r; // infallible
                }
                Inst::StoreLocal(src, dst) => {
                    let f = helpers["apjit_h_store_local"];
                    let a1 = iconst!(fb, temp_slot(*src));
                    let a2 = iconst!(fb, local_slot(*dst));
                    fb.ins().call(f, &[ctx_ptr, a1, a2]);
                }
                Inst::LoadGlobal(name, dst) => {
                    // 02.05b: FEEDBACK SLOT id embedded as the first
                    // immediate (GlobalIC key: host cache + feedback cell).
                    let f = helpers["apjit_h_load_global"];
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, name_id(state.name_table, name) as i64);
                    // t1_016 fix (86d0c09; re-landed on 02.05b's call
                    // shape): dst MUST bridge through temp_slot() (temps
                    // live at num_locals + t). The raw TempId made the
                    // load land in a param/dead slot and every
                    // JIT-routed call site read None as the callee.
                    let a2 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
                    check_status(fb, r, raise_target);
                }
                Inst::GhoistProbe(site, bit) => {
                    // PERF-R1 ghoist: the PURE freshness probe — writes a
                    // boxed Bool (never raises; no raise edge). The bit is
                    // block-local: defined here, consumed by the block's
                    // Branch terminator (ghoist.rs shape).
                    let f = helpers["apjit_h_ghoist_probe"];
                    let a0 = iconst!(fb, *site as i64);
                    let a1 = iconst!(fb, temp_slot(*bit));
                    fb.ins().call(f, &[ctx_ptr, a0, a1]);
                }
                Inst::GhoistResolve(site, name, ht) => {
                    // PERF-R1 ghoist: resolve through the EXACT host chain
                    // (the unhoisted load's chain) into the hoist temp and
                    // arm the site's epoch. Raiseable (NameError) — the
                    // slow-path block carries the preheader's raise edge.
                    let f = helpers["apjit_h_ghoist_resolve"];
                    let a0 = iconst!(fb, *site as i64);
                    let a1 = iconst!(fb, name_id(state.name_table, name) as i64);
                    let a2 = iconst!(fb, temp_slot(*ht));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
                    check_status(fb, r, raise_target);
                }
                Inst::StoreGlobal(name, v) => {
                    // gh #359: global-declared store — the host helper runs
                    // the tree-walker's exact store_name chain so the store
                    // is visible to nested calls at the store point (the
                    // exit-slot sync alone left them the stale pre-call
                    // global). Boxed; region-ineligible by the finder.
                    let f = helpers["apjit_h_store_global"];
                    let a1 = iconst!(fb, name_id(state.name_table, name) as i64);
                    let a2 = iconst!(fb, temp_slot(*v));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                    check_status(fb, r, raise_target);
                }
                Inst::BinOp(op, a, b, dst) => {
                    // FEEDBACK SLOT: assigned at this final lowering stage
                    // (Risk 5). The slot id is embedded as an immediate —
                    // the recording/tier-1 raw-load path keys on it. The
                    // boxed baseline calls the recording helper after the
                    // op helper (no semantic effect; hooks only).
                    // 02.05b: the BinOp site's own slot id feeds the cell
                    // via h_binop (tag recording inside the helper).
                    let f = helpers["apjit_h_binop"];
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, op_code(*op));
                    let a2 = iconst!(fb, temp_slot(*a));
                    let a3 = iconst!(fb, temp_slot(*b));
                    let a4 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                    check_status(fb, r, raise_target);
                }
                Inst::UnaryOp(op, a, dst) => {
                    let f = helpers["apjit_h_unaryop"];
                    let a1 = iconst!(fb, uop_code(*op));
                    let a2 = iconst!(fb, temp_slot(*a));
                    let a3 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::Compare(op, a, b, dst) => {
                    let f = helpers["apjit_h_compare"];
                    let a1 = iconst!(fb, cmp_code(*op));
                    let a2 = iconst!(fb, temp_slot(*a));
                    let a3 = iconst!(fb, temp_slot(*b));
                    let a4 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2, a3, a4]);
                    check_status(fb, r, raise_target);
                }
                Inst::IsNone(a, dst, neg) => {
                    // Tier-1 loop-body leaf: `x is [not] None` — the boxed
                    // baseline arm routes through the same identity surface
                    // h_compare's CMP_IS/CMP_ISNOT arm uses (a_ptr_eq over
                    // the None singleton), so the bit is value-identical
                    // with the pre-existing Compare route for this shape.
                    let f = helpers["apjit_h_is_none"];
                    let a1 = iconst!(fb, temp_slot(*a));
                    let a2 = iconst!(fb, temp_slot(*dst));
                    let a3 = iconst!(fb, i64::from(*neg));
                    fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                }
                Inst::Truthy(a, dst) => {
                    let f = helpers["apjit_h_truthy"];
                    let a1 = iconst!(fb, temp_slot(*a));
                    let a2 = iconst!(fb, temp_slot(*dst));
                    fb.ins().call(f, &[ctx_ptr, a1, a2]);
                }
                Inst::Call(f_slot, args, dst) => {
                    // Stage args into ctx.args[arg_start..] then call.
                    // h_call stages via h_stage_arg per arg.
                    let stage = helpers["apjit_h_stage_arg"];
                    let arg_start = ARG_AREA_BASE + arg_area_reserve();
                    for (k, a) in args.iter().enumerate() {
                        let a1 = iconst!(fb, (arg_start as usize + k) as i64);
                        let a2 = iconst!(fb, temp_slot(*a));
                        fb.ins().call(stage, &[ctx_ptr, a1, a2]);
                    }
                    // 02.05b: the Call site's feedback slot id rides as the
                    // first helper param (CallIC key + callee tag recording).
                    let f = helpers["apjit_h_call"];
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, temp_slot(*f_slot));
                    let a2 = iconst!(fb, arg_start);
                    let a3 = iconst!(fb, args.len() as i64);
                    let a4 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                    check_status(fb, r, raise_target);
                }
                Inst::LoadAttr(obj, name, dst) => {
                    // 02.05b: the Attr site's feedback slot id rides as the
                    // first helper param (AttrIC key + receiver tag record).
                    let f = helpers["apjit_h_load_attr"];
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, temp_slot(*obj));
                    let a2 = iconst!(fb, name_id(state.name_table, name) as i64);
                    let a3 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::StoreAttr(obj, name, v) => {
                    let f = helpers["apjit_h_store_attr"];
                    let a1 = iconst!(fb, temp_slot(*obj));
                    let a2 = iconst!(fb, name_id(state.name_table, name) as i64);
                    let a3 = iconst!(fb, temp_slot(*v));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::Subscript(obj, idx, dst) => {
                    // P09 tier-1 Stage A: the Subscript site now owns a
                    // feedback slot (SiteKind::Subscript); the slot id
                    // rides as the first helper param (same pattern as
                    // BinOp at :1098) so the helper can (a) record the
                    // (obj_tag, key_tag) pair and (b) dispatch to the
                    // specialized dict helper off the recorded snapshot.
                    let f = if state.aot_object_emit {
                        // gh #579 (AOT object emit ONLY): the typed dict
                        // subscript fast path. h_subscript_aot runs the
                        // IDENTICAL boxed-twin ABI (slot, obj, idx, dst ->
                        // HelperStatus) but first tries the UNBOXED raw
                        // terminal (dict stamp re-check + get_i64_raw_
                        // unboxed probe) with no Value clones, no
                        // RwLock'd seam read, no String re-parse; every
                        // other shape (non-dict receiver, non-int key,
                        // miss, abstain, unwired, APX_NO_AOT_DICT_FAST=1)
                        // falls back to the boxed body VERBATIM inside the
                        // seam — one helper call, byte-exact by fallback,
                        // no side-exit edges in the emitted CFG (the twin
                        // baseline stays structurally available for the
                        // object file's raise path). The JIT tier-0 lane
                        // keeps the boxed face (its feedback cells feed
                        // tier-up).
                        helpers["apjit_h_subscript_aot"]
                    } else {
                        helpers["apjit_h_subscript"]
                    };
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, temp_slot(*obj));
                    let a2 = iconst!(fb, temp_slot(*idx));
                    let a3 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::StoreSubscript(obj, idx, v) => {
                    // pp2-tier1: d[i] = v — boxed protocol store (the
                    // dict.build loop shape). Region-ineligible by the
                    // finder (Subscript traffic is unboxable); baseline
                    // twin + tree-walker parity is the goal.
                    // P09 tier-1 Stage B: the site gained a feedback slot
                    // (slot, obj, idx, v) — the seam records the
                    // (obj_tag, key_tag) pair; Stage C consumes it.
                    //
                    // D4 (dict.build typed region): inside a typed REGION the
                    // member emitter lowers this as the guarded dict store
                    // h_set_subscript_dict_t — the obj is a PROVABLY dict-valued
                    // ctx slot (the finder's store_obj_is_dict_slot probe; the
                    // entry guard h_slot_dict_v establishes the tag), the key is
                    // an unboxed smi register, the value stays boxed (read from
                    // its ctx slot verbatim — write-through boxing per Stage B).
                    // Sentinel → twin continuation (exact TypeError/unhashable
                    // path there; watcher semantics ride the seam's twin-only
                    // convention). Any OTHER shape keeps the baseline boxed arm
                    // (the region emitter's StoreSubscript arm below owns that
                    // path; this baseline arm never sees an admitted shape
                    // because block_eligible filtered it).
                    let f = helpers["apjit_h_set_subscript"];
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, temp_slot(*obj));
                    let a2 = iconst!(fb, temp_slot(*idx));
                    let a3 = iconst!(fb, temp_slot(*v));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::AugOp(op, a, b, dst) => {
                    // P09 tier-1 Stage B: `x op= e` — the augmented VALUE
                    // op. The helper routes through ap-run's shared
                    // aug_binop_value body (S-03-26 in-place protocol), so
                    // list += / __iadd__ semantics are byte-identical with
                    // the tree-walker. The op encoding is the BinOp family.
                    // fused-loop leaf 9: FEEDBACK SLOT — the site id rides
                    // as the first immediate (the (cur_tag, rhs_tag) pair
                    // h_augop records on success; the has_int_hotness gate
                    // reads it — before this slot an augop-only loop body
                    // had NO specializable site and never tiered up).
                    let f = helpers["apjit_h_augop"];
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, op_code(*op));
                    let a2 = iconst!(fb, temp_slot(*a));
                    let a3 = iconst!(fb, temp_slot(*b));
                    let a4 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                    check_status(fb, r, raise_target);
                }
                Inst::DictGet(o, k, dv, dst) => {
                    // P09 tier-1 Stage B: the fused d.get(k[, dv]) — the
                    // tree fused arm's exact terminal, no BoundMethod mint.
                    // Tier-1 loop-body leaf: the 1-arg shape carries
                    // NO default temp; the helper's has_dv flag makes the
                    // seam use Value::None (the None is materialized at
                    // the seam, never as a Const inst in the CFG).
                    // PC stage 3 leaf 03-b: the site's feedback slot id
                    // rides as the first immediate (the (obj, key) tag
                    // pair the bare-get typing arm reads; h_dict_get
                    // records on success, same discipline as h_subscript).
                    let f = if state.aot_object_emit {
                        // gh #579 (AOT object emit ONLY): the typed d.get
                        // fast path — same ABI as the boxed seam, raw
                        // unboxed terminal first (the exact h_dict_get_
                        // val_t read the fused lane uses: i64-magnitude
                        // hit → raw payload + write-through; miss → the
                        // None/default answer; anything else → the boxed
                        // body verbatim incl. the \0FALLBACK composed
                        // route). APX_NO_AOT_DICT_FAST=1 → the boxed body
                        // for every call (the A/B lever).
                        helpers["apjit_h_dict_get_aot"]
                    } else {
                        helpers["apjit_h_dict_get"]
                    };
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, temp_slot(*o));
                    let a2 = iconst!(fb, temp_slot(*k));
                    let a3 = iconst!(
                        fb,
                        match dv {
                            Some(dv) => temp_slot(*dv),
                            None => temp_slot(*dst), // scratch; unused when has_dv=0
                        }
                    );
                    let a4 = iconst!(fb, i64::from(dv.is_some()));
                    let a5 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4, a5]);
                    check_status(fb, r, raise_target);
                }
                Inst::IterNew(obj, dst) => {
                    // hp-forloop: iter(obj) — boxed protocol build. The
                    // host iterator table unifies list/tuple/str/range/
                    // dict/generator; a TypeError parks on the raise edge.
                    let f = helpers["apjit_h_iter_new"];
                    let a1 = iconst!(fb, temp_slot(*obj));
                    let a2 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                    check_status(fb, r, raise_target);
                }
                Inst::IterNext(it, dst, st) => {
                    // hp-forloop: next(it) — one protocol step. The helper
                    // writes BOTH the value (dst) and the exhausted flag
                    // (st, boxed bool); status 0 covers produced AND
                    // exhausted (the branch on st is the loop's exit
                    // edge), status 1 = a real exception on the raise
                    // edge. D5: slot 0 carries the feedback site id — the
                    // helper records (val_tag, IterVal) so loop shapes
                    // with no other specializable site accumulate
                    // hotness.
                    let f = if state.aot_object_emit {
                        // gh #579 (AOT object emit ONLY): the typed dict
                        // iter fast path — same ABI as the boxed helper,
                        // the D7 raw pull FIRST (RawSmiStep: zero boxed
                        // Value mints per element; produced/exc/exhausted
                        // write exactly what the boxed body writes),
                        // RawSmiStep::Boxed → the boxed body VERBATIM.
                        // APX_NO_AOT_DICT_FAST=1 → the boxed body for
                        // every pull (the A/B lever).
                        helpers["apjit_h_iter_next_aot"]
                    } else {
                        helpers["apjit_h_iter_next"]
                    };
                    let a0 = iconst!(fb, state.site_counter.next() as i64);
                    let a1 = iconst!(fb, temp_slot(*it));
                    let a2 = iconst!(fb, temp_slot(*dst));
                    let a3 = iconst!(fb, temp_slot(*st));
                    let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::PushExcInfo(region) => {
                    let f = helpers["apjit_h_push_exc"];
                    let a1 = iconst!(fb, region.0 as i64);
                    fb.ins().call(f, &[ctx_ptr, a1]);
                }
                Inst::PopExcInfo(region) => {
                    let f = helpers["apjit_h_pop_exc"];
                    let a1 = iconst!(fb, region.0 as i64);
                    fb.ins().call(f, &[ctx_ptr, a1]);
                }
                Inst::StageExc(dst) => {
                    // Issue #45: normalize the in-flight exception into the
                    // dispatch's staged slot before the handler binding and
                    // any bare `raise` read it.
                    let f = helpers["apjit_h_stage_exc"];
                    let a1 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a1]);
                    check_status(fb, r, raise_target);
                }
                Inst::ClearExc => {
                    let f = helpers["apjit_h_clear_exc"];
                    fb.ins().call(f, &[ctx_ptr]);
                }
                Inst::MatchExc(region, bind, dst) => {
                    let f = helpers["apjit_h_match_exc"];
                    let bind_i = bind.map(local_slot).unwrap_or(-1);
                    let a1 = iconst!(fb, region.0 as i64);
                    let a2 = iconst!(fb, bind_i);
                    let a3 = iconst!(fb, temp_slot(*dst));
                    let r = fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                    check_status(fb, r, raise_target);
                }
                Inst::Reraise => {
                    let f = helpers["apjit_h_reraise"];
                    let r = fb.ins().call(f, &[ctx_ptr]);
                    check_status(fb, r, raise_target);
                }
                Inst::Print(v) => {
                    let f = helpers["apjit_h_print"];
                    let a1 = iconst!(fb, temp_slot(*v));
                    let r = fb.ins().call(f, &[ctx_ptr, a1]);
                    check_status(fb, r, raise_target);
                }
                Inst::SuspendMarker => {
                    // Generator suspend marker: the state-machine transform
                    // rewrites these before emission; a residual one in a
                    // non-generator body is a no-op (the terminator arm
                    // owns actual suspension).
                }
                Inst::OsrPoll => {
                    // 02.05f — the boxed OSR back-edge poll + transfer.
                    // Emitted at every loop back-edge (the cfg stage places
                    // OsrPoll there). Shape (osr.rs module docs):
                    //
                    //   entry = h_osr_poll(ctx, fn_key, header)  // i64
                    //   if entry == 0: continue the loop in tier-0 (the
                    //       poll fast path: one helper call + one branch).
                    //   else: build an OsrTransferBuffer in an Explicit
                    //       stack slot, fill it via the canonical table
                    //       (locals in LocalId order, then live-ins
                    //       ascending — ONE shared OsrPlan), and CALL the
                    //       entry (OSR-BY-CALL). Its statuses:
                    //         0 → completed, ret parked — forward as OUR
                    //             return (this tier-0 frame is abandoned);
                    //         1 → exception in flight — forward likewise.
                    //         anything else → fail-closed to the exception
                    //             exit (host reports the unparked
                    //             SystemError — the OSR body, a full
                    //             baseline lowering, never emits these).
                    //
                    // osr_fn_key == 0 (unit-test/emit-only paths) keeps the
                    // whole arm a no-op: no registry probe is baked in.
                    if osr_fn_key != 0 {
                        let headers = crate::osr::loop_headers(func);
                        if *osr_header_cursor < headers.len() {
                            let osr_header = headers[*osr_header_cursor];
                            *osr_header_cursor += 1;
                            // ELIGIBILITY FIRST (pp2-tier1 fix): check the
                            // header's OSR live-set BEFORE emitting any of
                            // the poll's block structure. An ineligible
                            // header degrades the poll to a NO-OP (one
                            // registry probe, no branch) — never an
                            // early-return: the old path emitted
                            // brif(has_entry, osr_b, ..) FIRST and then
                            // bailed with `return Ok(())` when the plan
                            // didn't resolve, leaving the CURRENT block
                            // terminated by the brif while its successors
                            // (referenced handles) were never defined →
                            // Cranelift "invalid block reference blockN"
                            // at verify, and the whole body silently fell
                            // back to the tree-walker (the dict-get loop
                            // shape: c = c + D.get(ks[i]), 17 > 16 live).
                            if crate::osr::osr_plan_resolved(func, osr_header).is_none() {
                                let f = helpers["apjit_h_osr_poll"];
                                let a1 = iconst!(fb, osr_fn_key as i64);
                                let a2 = iconst!(fb, osr_header.0 as i64);
                                let call = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                                let _ = fb.inst_results(call)[0];
                                continue;
                            }
                            let entry_v = {
                                let f = helpers["apjit_h_osr_poll"];
                                let a1 = iconst!(fb, osr_fn_key as i64);
                                let a2 = iconst!(fb, osr_header.0 as i64);
                                let call = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                                fb.inst_results(call)[0]
                            };
                            let has_entry = fb.ins().icmp_imm_s(IntCC::NotEqual, entry_v, 0);
                            let osr_b = fb.create_block();
                            let cont_b = fb.create_block();
                            fb.ins().brif(has_entry, osr_b, &[], cont_b, &[]);
                            // --- transfer path ---
                            fb.switch_to_block(osr_b);
                            // The entry pointer can only arrive for a
                            // header whose compile PASSED the eligibility
                            // gate (the registry's compile arm refuses
                            // ineligible headers), so osr_plan_resolved
                            // must succeed here; a None would mean the
                            // registry and this table disagree — fail
                            // closed by terminating the frame (the host
                            // reads it as a helper-failure SystemError),
                            // never a mis-transfer.
                            // INELIGIBLE HEADER: the poll degrades to a
                            // NO-OP (same discipline as the osr_fn_key == 0
                            // arm and the cursor-overflow arm below) — never
                            // an early-return (a block's terminator belongs
                            // to the TERMINATOR match, and an early return
                            // left this block unterminated while predecessors
                            // had already branched to its successors →
                            // "invalid block reference blockN" at verify).
                            if let Some(plan) = crate::osr::osr_plan_resolved(func, osr_header) {
                                let buf_size =
                                    std::mem::size_of::<crate::osr::OsrTransferBuffer>() as u32;
                                let slot = fb.create_sized_stack_slot(
                                    cranelift::codegen::ir::StackSlotData::new(
                                        cranelift::codegen::ir::StackSlotKind::ExplicitSlot,
                                        buf_size,
                                        0, // natural alignment (align_shift)
                                    ),
                                );
                                let buf_addr = fb.ins().stack_addr(i64_t, slot, 0);
                                // Header + live_count: one combined i64
                                // store at offset 0 — repr(C) puts the two
                                // u32 fields (header, live_count) at bytes
                                // 0..4 / 4..8, which is exactly the
                                // little-endian i64 layout
                                // (header | count << 32). Two separate
                                // i64 stores would stomp bytes 4..12 (the
                                // second store's high half lands INSIDE
                                // slots[0]'s Value — the smoke-probe
                                // corruption).
                                let flags = cranelift::codegen::ir::MemFlagsData::new();
                                let hdr_cnt = iconst!(
                                    fb,
                                    (osr_header.0 as i64) | ((plan.live_count() as i64) << 32)
                                );
                                fb.ins().store(flags, hdr_cnt, buf_addr, 0);
                                // ZERO the slot array before any fill: the
                                // Explicit stack slot starts UNINITIALIZED,
                                // and the conservative GC scan (osr frames
                                // are deliberately ON that path — pon
                                // discipline) reads the whole native stack
                                // region including this buffer. Garbage
                                // bytes misread as Gc pointers = crash on
                                // the first allocation inside the fill
                                // stream (observed live). Two zero words
                                // per slot covers the 16-byte Value.
                                for k in 0..crate::osr::OSR_MAX_LIVE {
                                    let zero = iconst!(fb, 0);
                                    fb.ins().store(flags, zero, buf_addr, (8 + k * 16) as i32);
                                    fb.ins().store(flags, zero, buf_addr, (16 + k * 16) as i32);
                                }
                                // Fill the slots through the canonical table:
                                // locals first (LocalId order), then live-ins
                                // (ascending TempId). Each fill is a Rust-side
                                // 16-byte Value clone from ctx.slots[src] into
                                // buf.slots[idx] (h_osr_fill — the Value layout
                                // is shared by construction, both sides Rust).
                                let mut idx = 0usize;
                                for l in &plan.locals {
                                    let f = helpers["apjit_h_osr_fill"];
                                    let a1 = buf_addr;
                                    let a2 = iconst!(fb, local_slot(*l));
                                    let a3 = iconst!(fb, idx as i64);
                                    fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                                    idx += 1;
                                }
                                for t in &plan.live_in {
                                    let f = helpers["apjit_h_osr_fill"];
                                    let a1 = buf_addr;
                                    let a2 = iconst!(fb, temp_slot(*t));
                                    let a3 = iconst!(fb, idx as i64);
                                    fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                                    idx += 1;
                                }
                                // OSR-BY-CALL: entry ABI `(ctx, buf) -> i32`,
                                // indirect through the poll's returned pointer.
                                let mut sig = cranelift::codegen::ir::Signature::new(
                                    fb.func.signature.call_conv,
                                );
                                sig.params
                                    .push(cranelift::codegen::ir::AbiParam::new(i64_t));
                                sig.params
                                    .push(cranelift::codegen::ir::AbiParam::new(i64_t));
                                sig.returns
                                    .push(cranelift::codegen::ir::AbiParam::new(i32_t));
                                let sigref = fb.import_signature(sig);
                                let r =
                                    fb.ins()
                                        .call_indirect(sigref, entry_v, &[ctx_ptr, buf_addr]);
                                let status = fb.inst_results(r)[0];
                                // Forward 0/1 as our own exit; anything else is
                                // fail-closed to the exception exit.
                                let ok =
                                    fb.ins()
                                        .icmp_imm_s(IntCC::UnsignedLessThanOrEqual, status, 1);
                                let ok_b = fb.create_block();
                                let bad_b = fb.create_block();
                                fb.ins().brif(ok, ok_b, &[], bad_b, &[]);
                                fb.switch_to_block(bad_b);
                                let one = fb.ins().iconst(i32_t, 1);
                                fb.ins().return_(&[one]);
                                fb.switch_to_block(ok_b);
                                fb.ins().return_(&[status]);
                                // --- continue the loop in tier-0 ---
                                fb.switch_to_block(cont_b);
                            } // if let Some(plan) — ineligible header: poll no-ops
                        }
                    }
                }
            }
        }
        match &block.term {
            Some(Terminator::Goto(t)) => {
                fb.ins().jump(blocks[t.0 as usize], &[]);
            }
            Some(Terminator::Branch(c, t, f)) => {
                // Truthiness is pre-materialized by the cfg stage into a
                // boxed bool; branch on its unboxed bit through h_truthy_bit.
                let bit_f = helpers["apjit_h_truthy_bit"];
                let a1 = iconst!(fb, temp_slot(*c));
                let bit = fb.ins().call(bit_f, &[ctx_ptr, a1]);
                let bit_v = fb.inst_results(bit)[0];
                fb.ins()
                    .brif(bit_v, blocks[t.0 as usize], &[], blocks[f.0 as usize], &[]);
            }
            Some(Terminator::Return(v)) => {
                // h_return parks the value into ctx.ret and returns 0.
                let f = helpers["apjit_h_return"];
                let a1 = iconst!(fb, temp_slot(*v));
                fb.ins().call(f, &[ctx_ptr, a1]);
                let zero = fb.ins().iconst(i32_t, 0);
                fb.ins().return_(&[zero]);
            }
            Some(Terminator::Raise(v, target)) => {
                // h_raise parks the exception value in ctx.pending_exc and
                // returns 1; then jump to the raise edge (dispatch or exit).
                // gh #428: the host override swaps in the context-chaining
                // converter (same ABI); uninstalled = the baseline helper.
                let f = helpers[raise_helper_name()];
                let a1 = iconst!(fb, temp_slot(*v));
                fb.ins().call(f, &[ctx_ptr, a1]);
                match target {
                    Some(t) => {
                        fb.ins().jump(blocks[t.0 as usize], &[]);
                    }
                    None => {
                        let ret = fb.ins().iconst(i32_t, 1);
                        fb.ins().return_(&[ret]);
                    }
                }
            }
            Some(Terminator::Suspend(val, state, resume)) => {
                // Generator suspend: h_suspend stores state + parks value,
                // returns 1 (host resumes later); resume point jumps in.
                let f = helpers["apjit_h_suspend"];
                let a1 = iconst!(fb, *state as i64);
                let a2 = iconst!(fb, temp_slot(*val));
                let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                let _ = r;
                fb.ins().jump(blocks[resume.0 as usize], &[]);
            }
            Some(Terminator::Unreachable) | None => {
                // The cfg verifier rejects unterminated blocks before we
                // get here; a poisoned Unreachable returns error status.
                let two = fb.ins().iconst(i32_t, 2);
                fb.ins().return_(&[two]);
            }
        }
    }
    Ok(())
}

/// 02.05g map-registration tail: extract the compiled function's user
/// stack maps + frame layout and register (return_address → fp-relative
/// root offsets) entries in the ap-gc safepoint registry.
///
/// See the registration note at the call site for the return-address
/// anchoring rule. With an EMPTY declared set (today's boxed baseline)
/// Cranelift emits no maps and this registers nothing — the correct
/// degenerate behavior (the subtract-refs floor covers every root); with
/// tier-1 pointer-typed declarations (02.05c+) the maps appear per call
/// and this tail hands them to the collector unmodified.
fn register_compiled_safepoints(ctx: &cranelift::codegen::Context) {
    let Some(compiled) = ctx.compiled_code() else {
        return;
    };
    let maps = compiled.buffer.user_stack_maps();
    if maps.is_empty() {
        return;
    }
    let code_len = compiled.buffer.total_size();
    let frame_layout = compiled.buffer.frame_layout();
    let fp_bias = frame_layout.map(|fl| fl.frame_to_fp_offset).unwrap_or(0);
    for (idx, (offset, _span, map)) in maps.iter().enumerate() {
        // Return address = just past the call instruction (see the call
        // site note).
        let ret_off = match maps.get(idx + 1) {
            Some((next, _, _)) => (*offset).min(*next),
            None => (*offset).min(code_len),
        };
        // The registry keys on ABSOLUTE code addresses; the module is not
        // finalized yet, so compute the address lazily is impossible here
        // — instead register at (ret_off) and let the caller-side base be
        // resolved through the code-buffer-relative scheme the walker
        // understands: the JIT blob is a single contiguous mapping whose
        // base is captured once at finalize (see JitFunc::call). We store
        // the relative offset XOR-tagged and add the blob base at lookup
        // time in ap-gc — but ap-gc has no such knowledge, so the simplest
        // correct scheme is: register the RELATIVE offset only when the
        // blob base is knowable (post-finalize); in the pre-finalize tail
        // we defer: collect entries now, register after finalize.
        let _ = fp_bias;
        let mut roots = Vec::new();
        for (_ty, sp_off) in map.entries() {
            // UserStackMap offsets are SP-relative at this PC; the walker
            // resolves from FP. With frame_layout present, the FP-to-SP
            // distance is frame_to_fp_offset (frame grows DOWN from FP,
            // so SP = FP - frame_to_fp_offset and a slot at SP + sp_off
            // is at FP - frame_to_fp_offset + sp_off). Sign-biased into
            // the i32 fp_offset the registry stores.
            let fp_off = sp_off as i64 - fp_bias as i64;
            if fp_off >= i32::MIN as i64 && fp_off <= i32::MAX as i64 {
                roots.push(ap_gc::StackRootSlot {
                    fp_offset: fp_off as i32,
                });
            }
        }
        if !roots.is_empty() {
            // Registration keyed on the code-buffer-relative offset under
            // the RESERVED blob-base scheme: ap-gc's registry stores raw
            // usize keys, and pre-finalize we cannot know the base — so
            // this arm registers through the module-agnostic placeholder
            // `PENDING_MAP_BASE + ret_off`, replaced by the real base at
            // finalize (see the finalize tail in compile_baseline). The
            // two-phase scheme keeps map data pinned before code runs
            // without a second extraction pass.
            ap_gc::register_safepoint(PENDING_MAP_BASE + ret_off as usize, roots);
        }
    }
}

/// Base address placeholder for pre-finalize map registration (see
/// `register_compiled_safepoints`).
const PENDING_MAP_BASE: usize = 0x0001_0000_0000;

/// Status check: helper returned 0 → continue; non-zero → take the block's
/// raise edge (dispatch or exit). Emits the branch ONCE per fallible call.
fn check_status(
    fb: &mut FunctionBuilder,
    call: cranelift::codegen::ir::Inst,
    raise_target: Option<Block>,
) {
    let status = fb.inst_results(call)[0];
    let raise_b = fb.create_block();
    let cont_b = fb.create_block();
    fb.ins().brif(status, raise_b, &[], cont_b, &[]);
    fb.switch_to_block(raise_b);
    match raise_target {
        Some(t) => {
            fb.ins().jump(t, &[]);
        }
        None => {
            let one = fb.ins().iconst(types::I32, 1);
            fb.ins().return_(&[one]);
        }
    }
    fb.switch_to_block(cont_b);
}

pub fn op_code(op: ap_ir::expr::BinOp) -> i64 {
    use ap_ir::expr::BinOp::*;
    match op {
        Add => rt::OP_ADD,
        Sub => rt::OP_SUB,
        Mul => rt::OP_MUL,
        MatMul => rt::OP_MATMUL,
        Div => rt::OP_DIV,
        FloorDiv => rt::OP_FLOORDIV,
        Mod => rt::OP_MOD,
        Pow => rt::OP_POW,
        LShift => rt::OP_LSHIFT,
        RShift => rt::OP_RSHIFT,
        BitOr => rt::OP_BOR,
        BitXor => rt::OP_BXOR,
        BitAnd => rt::OP_BAND,
    }
}

fn cmp_code(op: ap_ir::expr::CmpOp) -> i64 {
    use ap_ir::expr::CmpOp::*;
    match op {
        Eq => rt::CMP_EQ,
        NotEq => rt::CMP_NOTEQ,
        Lt => rt::CMP_LT,
        LtE => rt::CMP_LTE,
        Gt => rt::CMP_GT,
        GtE => rt::CMP_GTE,
        Is => rt::CMP_IS,
        IsNot => rt::CMP_ISNOT,
        In => rt::CMP_IN,
        NotIn => rt::CMP_NOTIN,
    }
}

fn uop_code(op: ap_ir::expr::UnaryOp) -> i64 {
    use ap_ir::expr::UnaryOp::*;
    match op {
        Plus => rt::UOP_PLUS,
        Minus => rt::UOP_MINUS,
        Invert => rt::UOP_INVERT,
        Not => rt::UOP_NOT,
    }
}

/// Name ids are emitted as immediates; the mapping table travels with the
/// compiled artifact (apjit_name_table symbol) — the entry hook (ap-run
/// jit_hook.rs) rebuilds ctx.names from the same deterministic order:
/// first-appearance order of LoadGlobal/LoadAttr names during emit_cfg.
/// 02.05a: the stub that returned 0 for every name made all name-keyed
/// sites collide on names[0] — this pass now interns for real.
fn name_id(table: &mut Vec<String>, name: &str) -> u32 {
    if let Some(i) = table.iter().position(|n| n == name) {
        i as u32
    } else {
        table.push(name.to_string());
        (table.len() - 1) as u32
    }
}

const ARG_AREA_BASE: i64 = 0;
fn arg_area_reserve() -> i64 {
    0
}

// ===========================================================================
// 02.05c — tier-1 typed codegen (fast path over a compiled cold twin).
//
// compile_tier1(func) = compile_baseline(func)  (the cold twin) + a SECOND
// JIT function (the fast path) that executes only the typed regions; every
// block outside a region in the fast path is a straight jump to the twin's
// corresponding entry (implemented as: fast path returns "run twin" via a
// NULL-marker convention — see Tier1Func below).
//
// Fast-path shape per region:
//   entry:  for each guard slot: h_slot_smi(ctx, slot, &stack_slot)
//           fail → h_deopt_note + jump twin_entry
//   body:   iadd/isub/imul native; div-zero + i64-overflow checked per op,
//           failure → h_deopt_note + twin (recomputation uses the BOXED
//           ctx slots, which the fast path kept in sync write-through)
//   exits:  h_store_smi (write-through re-box), then the block's normal
//           terminator edge (twin block / boxed return via h_return_smi).
//
// The fast path never raises: every guard/arith failure side-exits to the
// twin, which re-executes the block with exact baseline semantics (cold
// twin deopt — the study optimizing.rs:287 analogue).
// ===========================================================================

/// A compiled tier-1 function pair: the fast path plus its cold twin.
pub struct Tier1Func {
    /// `extern "C" fn(*mut ExecCtx) -> i32` fast-path entry. Status 0 =
    /// completed (ret parked), 1 = exception (never: the fast path cannot
    /// raise), 2 = "hand off to the twin" (the guard failed at region
    /// entry; ctx is untouched).
    pub fast_ptr: *const u8,
    /// The boxed cold twin (a full baseline compilation of the same CFG).
    pub twin: JitFunc,
    /// The plan the fast path was emitted from (regions + guards).
    pub regions: usize,
    /// 02.05e: the fast path's code blob, OWNED here (was leaked via
    /// mem::forget in emit_typed_fastpath before this leaf). The blob must
    /// stay mapped for every call through `fast_ptr`; the owner is whoever
    /// retains the Tier1Func — the 02.05e driver pins it until retire (see
    /// tierup.rs). Not Send: keep the blob on the thread that compiled it
    /// (pon discipline) and ship only the raw pointers (tierup::Tier1Exec).
    pub _fast_blob: cranelift_jit::JITModule,
}

impl Tier1Func {
    /// Run the fast path; on the hand-off status, run the twin from the
    /// top. The twin is a FULL baseline compile, so a hand-off re-executes
    /// from function entry — semantically identical because the fast path
    /// has made no observable progress before its first guard (guards are
    /// the first thing it emits; see emit_typed_fastpath).
    ///
    /// # Safety
    /// Same contract as [`JitFunc::call`]: code blobs alive, `ctx`
    /// exclusively borrowed.
    pub unsafe fn call(&self, ctx: &mut rt::ExecCtx) -> Result<(), ap_obj::PyException> {
        let f: extern "C" fn(*mut rt::ExecCtx) -> i32 = std::mem::transmute(self.fast_ptr);
        let status = f(ctx as *mut rt::ExecCtx);
        match status {
            0 => Ok(()),
            2 => {
                // Guard failure at region entry: zero observable progress
                // made; run the boxed twin from the top.
                self.twin.call(ctx)
            }
            _ => match ctx.pending_exc.take() {
                Some(e) => Err(e),
                None => Err(ap_obj::PyException::new(
                    "SystemError",
                    "tier-1 fast path failed without parking an exception",
                )),
            },
        }
    }
}

/// Compile the tier-1 pair for `func`: cold twin (baseline) + typed fast
/// path. Returns None when the CFG admits no typed region (caller runs the
/// twin alone). Compile failure of the fast path degrades to twin-only
/// (reported via the error — the caller logs and proceeds boxed).
pub fn compile_tier1(
    func: &Func,
    snapshots: &[crate::feedback::CellSnapshot],
    fn_key: u64,
) -> Result<Option<Tier1Func>, CodegenError> {
    let twin = compile_baseline(func)?;
    let info = crate::infer::infer(func, snapshots);
    if info.site_count != twin.slots.len() {
        // Risk-5 lockstep: the infer walk and the SlotPlan walk disagree —
        // fail-closed (compile error → twin-only fallback by the caller).
        return Err(CodegenError::Verify(format!(
            "infer site count {} != SlotPlan count {} (Risk-5 walk drift)",
            info.site_count,
            twin.slots.len()
        )));
    }
    let plan = {
        // P09 tier-1 Stage B: publish the snapshot slice to the region
        // finder (thread-local carriage, one compile call — the pon
        // snapshot-at-enqueue discipline already guarantees the compile
        // thread owns these). The finder keys Subscript-site admission on
        // the MONO (Dict, IntI64) probe.
        crate::region::set_region_snapshots(snapshots.to_vec());
        crate::optimizing::plan_function(func, info, twin, false)
    };
    crate::region::clear_region_snapshots();
    if !crate::optimizing::has_typed_regions(&plan) {
        return Ok(None);
    }
    crate::optimizing::verify_region_terminators(func, &plan)?;
    let (fast_ptr, fast_blob) = emit_typed_fastpath(func, &plan, fn_key)?;
    let regions = plan.regions.len();
    // 02.05d: record the successful install in the thrash table (Tier1,
    // counters reset) so a re-specialization after a Deferred drop starts
    // a clean epoch.
    crate::deopt::note_tier1_installed(fn_key);
    Ok(Some(Tier1Func {
        fast_ptr,
        twin: plan.cold_twin,
        regions,
        _fast_blob: fast_blob,
    }))
}

/// Emit the typed fast path over the plan's regions. `fn_key` is the
/// executing function's stable identity (02.05d), compiled into the
/// deopt tail so `h_deopt_note` can key the per-function thrash state.
fn emit_typed_fastpath(
    func: &Func,
    plan: &crate::optimizing::OptimizingPlan,
    fn_key: u64,
) -> Result<(*const u8, cranelift_jit::JITModule), CodegenError> {
    // 02.05d guard-fix: the thread-local SSA temp map is per-EMIT — a
    // stale entry from a previous function's fast-path emission would be
    // read by this one (same temp id = silent WRONG VALUE). Clear at the
    // top of every emit.
    ssa_temps::clear();
    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .expect("clif.rs:119");
    flag_builder.set("is_pic", "false").expect("clif.rs:120");
    let flags = settings::Flags::new(flag_builder);
    let isa = cranelift_native::builder()
        .map_err(|_| CodegenError::Unsupported("native ISA unavailable"))?
        .finish(flags)
        .map_err(|_| CodegenError::Unsupported("ISA finish failed"))?;

    let mut module =
        cranelift_jit::JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    for (name, ptr) in helper_symbols() {
        module.symbol(name, ptr);
    }
    let mut module = cranelift_jit::JITModule::new(module);

    let sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    let func_id = module
        .declare_function("apjit_fn_fast", cranelift_module::Linkage::Local, &sig)
        .map_err(|e| CodegenError::Verify(format!("declare_function fast: {e}")))?;

    let frontend_config = module.isa().frontend_config();
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(1, func_id.as_u32()),
        sig,
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    let num_slots = crate::infer::max_temp(func) as i64 + func.num_locals as i64;
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let entry = fb.create_block();
        fb.append_block_params_for_function_params(entry);
        fb.switch_to_block(entry);
        fb.seal_block(entry);
        let ctx_ptr = fb.block_params(entry)[0];

        let mut helper_refs: HashMap<&'static str, FuncRef> = HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        emit_fastpath_body(
            &mut fb,
            entry,
            func,
            plan,
            ctx_ptr,
            &helper_refs,
            num_slots,
            fn_key,
        )?;

        fb.seal_all_blocks();
        fb.finalize(frontend_config);
    }
    if let Err(e) = module.define_function(func_id, &mut ctx) {
        let detail = match &e {
            cranelift_module::ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        return Err(CodegenError::Verify(format!("define fast: {detail}")));
    }
    module
        .finalize_definitions()
        .map_err(|e| CodegenError::Verify(format!("finalize fast: {e}")))?;
    let ptr = module.get_finalized_function(func_id);
    // 02.05e: the fast path's JITModule is OWNED by the Tier1Func (the
    // driver pins the finished compilation until retire). Dropped-on-drop
    // is SAFE here: cranelift-jit 0.134's SystemMemoryProvider::drop
    // deliberately LEAKS the mapped code ("leak memory to guarantee
    // validity of function pointers"), so even an accidental early drop
    // cannot unmap executing code — the failure mode of the old
    // mem::forget-less shape is gone by construction, and the leak is
    // bounded per function exactly as before. The stale mem::forget note
    // is retired with this refactor.
    Ok((ptr, module))
}

/// The fast-path body: entry guards + region bodies + hand-off tail.
#[allow(clippy::too_many_arguments)]
fn emit_fastpath_body(
    fb: &mut FunctionBuilder,
    entry: Block,
    func: &Func,
    plan: &crate::optimizing::OptimizingPlan,
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
    _num_slots: i64,
    fn_key: u64,
) -> Result<(), CodegenError> {
    let i32_t = types::I32;
    // P09 Stage B: the slot-offset closure the baseline emit uses (temps
    // live at num_locals + t — the t1_016 slot-layout rule).
    let temp_slot = |t: TempId| (func.num_locals + t.0) as i64;
    let Some(region) = plan.regions.first() else {
        return Ok(());
    };
    let guards = plan
        .fast_path
        .guards
        .first()
        .ok_or_else(|| CodegenError::Verify("region without a guard plan".to_string()))?;
    // D5 (unboxed-slot region body): CLIF stack homes for the resident
    // slots (explicit 8-byte slots — SpillSlot-safe explicit storage the
    // register allocator may coalesce into registers at -O3). One home
    // per resident ctx slot, created up-front so every arm can reference
    // them. The twin never sees these; every side-exit FLUSHES them back
    // into the ctx slots (write-through) before the hand-off.
    let mut resident_homes: HashMap<u32, cranelift::codegen::ir::StackSlot> = HashMap::new();
    for &s in &guards.resident_slots {
        let home = fb.create_sized_stack_slot(cranelift::codegen::ir::StackSlotData::new(
            cranelift::codegen::ir::StackSlotKind::ExplicitSlot,
            8,
            3, // 8-byte aligned (align_shift = log2)
        ));
        resident_homes.insert(s, home);
    }
    let flush_ctx = FlushCtx {
        slots: &guards.resident_slots,
        homes: &resident_homes,
    };
    // Re-anchor on the layout entry (create_block moves the cursor; the
    // guard chain below must emit into the entry).
    fb.switch_to_block(entry);

    // Member blocks (CLIF) + exit landing blocks — created FIRST so the
    // fast ENTRY (the function's layout-entry block) can emit into itself
    // without ever being "already filled" (the guard chain lands here).
    // Tier-1 loop-body leaf: fused DictGet+IsNone pairs CONSUME their
    // IsNone inst (the fused probe emits the bit); tracked per emit pass.
    let mut fused_consumed: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let member: HashMap<u32, Block> = region
        .blocks
        .iter()
        .map(|&b| (b, fb.create_block()))
        .collect();
    let mut exits: HashMap<u32, Block> = HashMap::new();
    for &b in &region.blocks {
        let blk = &func.blocks[b as usize];
        let mut targets: Vec<u32> = Vec::new();
        match &blk.term {
            Some(Terminator::Goto(t)) => targets.push(t.0),
            Some(Terminator::Branch(_, t, f)) => {
                targets.push(t.0);
                targets.push(f.0);
            }
            _ => {}
        }
        for t in targets {
            if !region.contains(t) && !exits.contains_key(&t) {
                exits.insert(t, fb.create_block());
            }
        }
    }

    // The single hand-off tail: deopt-note + return status 2 (call the
    // twin). All side-exits funnel here. (Filled LAST; block created here
    // but the cursor returns to the entry for the guard chain.)
    let tail = fb.create_block();
    // The guard landing: the block the guard chain lives in. Created
    // BEFORE the prefix emission so prefix-block terminators can jump to
    // it (block handles may be referenced before their body is filled).
    // When the region entry is block 0 the prefix is empty and the guard
    // chain emits straight into the layout `entry` block (the historical
    // layout, bit-for-bit).
    let prefix = plan.prefix_blocks.clone().unwrap_or_default();
    if region.entry.0 != 0 && prefix.is_empty() {
        // Defensive: a non-zero entry without a prefix cannot happen
        // (plan_function only retains prefix-admissible regions).
        return Err(CodegenError::Verify(
            "fast path: region entry > 0 but no prefix blocks (plan bug)".to_string(),
        ));
    }
    let guard_landing = if prefix.is_empty() {
        entry
    } else {
        fb.create_block()
    };

    // ---- Boxed-prefix fast-path entry (the NEXT-TIER1-LOOPBODY lever) ----
    // For a region rooted at E > 0 the fast path first EXECUTES blocks
    // [0, E) through the EXISTING boxed helper arms (emit_prefix_block),
    // then runs the guard chain, then enters the region. The prefix is
    // boxed-EXACT (same helpers, same slots, same feedback-cell site ids
    // as the twin — the replay tables below), so no branch-condition
    // speculation crosses into the region: the prefix computes the real
    // conditions, which SUPERSEDES the plan-time entry==0 demotion.
    // Prefix failures (a raising helper or an explicit raise terminator)
    // CONTINUE in the twin at the failing block via h_set_twin_start +
    // status 2 — never a restart (a restart would re-run prior side
    // effects AND re-iterate a consumed iterator).
    if !prefix.is_empty() {
        // The prefix's name table: a replay of the twin's deterministic
        // first-appearance interning walk. ctx.names is the TWIN's table
        // at runtime — the prefix must index it with twin-identical ids
        // or name lookups (and the GlobalIC key, which is the site id)
        // diverge.
        let prefix_names = twin_name_table(func);
        // CLIF homes for the prefix blocks: block 0 lives in the layout
        // `entry` (the function's first block — ABI params land there);
        // the rest get their own CLIF blocks.
        let mut prefix_home: HashMap<u32, Block> = HashMap::new();
        for (i, &pb) in prefix.iter().enumerate() {
            let home = if i == 0 { entry } else { fb.create_block() };
            prefix_home.insert(pb, home);
        }
        let pctx = PrefixEmitCtx {
            func,
            names: &prefix_names,
            ctx_ptr,
            helpers,
            tail,
            guard_landing,
            entry_block: region.entry.0,
        };
        for &pb in &prefix {
            let blk = &func.blocks[pb as usize];
            fb.switch_to_block(prefix_home[&pb]);
            emit_prefix_block(fb, &pctx, blk, pb, &prefix_home)?;
        }
    }

    // ---- Region-entry guard chain ----
    fb.switch_to_block(guard_landing);
    // Dict-aware entry guards FIRST (the boxed-prefix lever): slots the
    // region reads as dict operands (Subscript/DictGet obj) — the smi
    // guard would sentinel on the first iteration and the region would
    // never execute.
    for slot in &guards.dict_slots {
        let f = helpers["apjit_h_slot_dict_v"];
        let a = fb.ins().iconst(types::I64, *slot as i64);
        let call = fb.ins().call(f, &[ctx_ptr, a]);
        let v = fb.inst_results(call)[0];
        let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
        // D5: the dict slots are never resident, so the flush list is
        // EMPTY here — but the chain must still funnel through the same
        // tail (which flushes nothing).
        guard_or_cont(fb, bad, tail, ctx_ptr, helpers, region.entry.0, &flush_ctx);
    }
    // The smi entry guards (existing 02.05c contract). A-4 perf mode:
    // the widened i64 load (Smi + Big-fits-i64) replaces the smi-only
    // gate — the P1 machine-word domain.
    let entry_load_helper = if crate::perf_mode_flags::enabled() {
        "apjit_h_slot_i64_v"
    } else {
        "apjit_h_slot_smi_v"
    };
    for slot in &guards.guarded_slots {
        let f = helpers[entry_load_helper];
        let a = fb.ins().iconst(types::I64, *slot as i64);
        let call = fb.ins().call(f, &[ctx_ptr, a]);
        let v = fb.inst_results(call)[0];
        let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
        // Entry-guard failure parks twin_start = entry: for E == 0 that
        // is the historical twin-from-top (zero observable progress);
        // for the prefix shapes it re-runs the (boxed-EXACT) region
        // entry block in the twin.
        //
        // gh #404 (the warm-widen Class-S break): this chain's fail edge
        // MUST NOT flush the resident homes (`flush_ctx`), unlike every
        // mid-region guard. At chain-fail time the homes are
        // UNINITIALIZED — a resident slot's register is established only
        // AFTER its own guard passes (the park below runs on the cont
        // path) — so the full flush writes CLIF STACK GARBAGE into the
        // ctx slots and then hands the twin a mid-function start
        // (twin_start = region.entry, the prefix's blocks [0, E) already
        // executed). The warm-widen repro: slot n guards clean, slot
        // acc's strict smi guard sentinels on the boxed BIG (2^59 is
        // outside the band BY DESIGN — the caller's live value), the
        // fail edge flushed garbage over acc/j, and the twin resumed at
        // the loop head with j = -1 and a wrapped acc — the
        // `bench_widen(3000000)` → `3000000` wrong result. Soundness at
        // BOTH arrivals with an EMPTY flush: at function entry the slots
        // hold the caller's frame state verbatim (the twin may re-run
        // from the top or continue at E — either reads live slots); at a
        // prefix shape the prefix just re-wrote blocks [0, E)'s slot
        // effects boxed-exact, so continuing at E is exactly the twin's
        // own control flow. The registers are never live before the
        // chain completes, so flushing nothing is always exact. This is
        // the same contract emit_typed_osr_body fixed for the OSR route
        // (its entry_flush_ctx: "a spurious flush would corrupt the
        // slots with stack garbage"); the tier-1 route gained resident
        // slots (D5) + prefix shapes without gaining the empty-flush
        // entry chain — the strict smi gate on a banded-out entry value
        // is simply the first shape that reaches the corner. Perf mode
        // is unreachable-by-construction here (its widened i64 entry
        // load admits the BIG), so one shared empty flush keeps both
        // modes on one code path.
        guard_or_cont(
            fb,
            bad,
            tail,
            ctx_ptr,
            helpers,
            region.entry.0,
            &FlushCtx {
                slots: &[],
                homes: &resident_homes,
            },
        );
        // D5 (unboxed-slot region body): the guard's raw smi doubles as
        // the resident register's establishing value — park it in the
        // slot's CLIF stack home. (Non-resident slots: the value is
        // discarded as before.)
        if let Some(&home) = resident_homes.get(slot) {
            let addr = fb.ins().stack_addr(types::I64, home, 0);
            let flags = cranelift::codegen::ir::MemFlagsData::new();
            fb.ins().store(flags, v, addr, 0);
        }
    }
    if !prefix.is_empty() {
        // Attribution: the fast path reached the region-entry guards —
        // one exec counted per PREFIXED fast-path invocation (the bench
        // pin only needs execs > 0; unprefixed shapes keep the old
        // counter behavior).
        let f = helpers["apjit_h_fastpath_exec_note"];
        fb.ins().call(f, &[ctx_ptr]);
    }
    fb.ins().jump(member[&region.entry.0], &[]);

    // Member blocks, in region order (deterministic emission).
    // The dict-guard slots: LoadLocals whose temp feeds only Subscript /
    // DictGet obj operands — the seams read the obj from the ctx slot and
    // re-check the Dict tag per access, so these loads emit no smi guard.
    let dict_load_slots = &guards.dict_slots;
    // PC stage 3 leaf 03-b (fused-loop runtime formation): the dict seams'
    // OBJ-slot resolver. The region LoadLocal arm SKIPS the emission for
    // dict-guard slot loads (the loads emit no guard and no helper call —
    // the temp's ctx slot is never written), so a seam that reads the obj
    // through temp_slot(obj_temp) reads a NEVER-WRITTEN slot (None) and
    // sentinels on EVERY access whose receiver came from a function-local
    // (the production `for k in keys: total += d.get(k)` shape: `d` is a
    // parameter). The fix: resolve the seam's obj argument to the LOCAL
    // slot the obj temp was loaded from when (and only when) the defining
    // LoadLocal's src is a dict-guard slot; every other producer
    // (LoadGlobal — the slot IS written; a subscript result — the typed
    // seam wrote the temp slot write-through) keeps temp_slot. Pure
    // function of the cfg + the guard plan; fail-closed to the temp slot.
    let dict_obj_slot = |t: &TempId| -> i64 {
        for blk in &func.blocks {
            for i in &blk.insts {
                if let Inst::LoadLocal(src, d) = i {
                    if d.0 == t.0 && dict_load_slots.contains(&src.0) {
                        return src.0 as i64;
                    }
                }
            }
        }
        temp_slot(*t)
    };
    // The typed IterNext's remaining-block home: when the head block's
    // IterNext arm splits (fast value vs slow classification), the rest of
    // the head block (usually just the st Branch) emits into `fast_b` and
    // the slow class block is filled after the loop. One region member per
    // emit pass can split (the for-head); a second would be a finder bug.
    let mut head_rest: Option<Block> = None;
    let mut head_slow: Option<Block> = None;
    let mut head_st_t: Option<TempId> = None;
    let mut head_iter_ret: Option<Value> = None;
    // The For-head's st Branch block id (the split head's own id) — the
    // slow-class block needs its Branch targets.
    let mut head_block: Option<u32> = None;
    // The current CLIF block the member emitter writes into (switched to
    // fast_b when the typed IterNext splits the head).
    let mut current_emit_home: Option<Block> = None;
    for &b in &region.blocks {
        let blk = &func.blocks[b as usize];
        if let Some(home) = current_emit_home.take() {
            // Continue the split head block: the remaining insts + the
            // terminator of block `b` emit into `home`.
            fb.switch_to_block(home);
        } else {
            fb.switch_to_block(member[&b]);
        }
        for inst in &blk.insts {
            match inst {
                Inst::Const(ConstValue::Int(v), dst) => {
                    let v = fb.ins().iconst(types::I64, *v);
                    store_ssa_temp(dst.0, v);
                }
                Inst::LoadLocal(src, dst) => {
                    // Dict-slot loads (the boxed-prefix lever): the temp
                    // feeds only Subscript/DictGet obj operands, whose
                    // typed seams re-check the Dict tag per access — a
                    // per-load smi guard here would sentinel on the first
                    // iteration (the slot holds a dict). No guard; the
                    // consumers read the ctx slot themselves.
                    if dict_load_slots.contains(&src.0) {
                        continue;
                    }
                    // D5 (unboxed-slot region body): a RESIDENT slot's
                    // register is established at (a) the entry guard
                    // chain (its raw smi parked in the home) or (b) the
                    // first in-region StoreLocal. A load before either
                    // is impossible: the residency analysis proved
                    // every in-region load of an entry-undefined slot
                    // is preceded by a same-block store; a non-undefined
                    // resident slot is guarded at entry.
                    if resident_homes.contains_key(&src.0) {
                        let home = resident_homes[&src.0];
                        let addr = fb.ins().stack_addr(types::I64, home, 0);
                        let flags = cranelift::codegen::ir::MemFlagsData::new();
                        let v = fb.ins().load(types::I64, flags, addr, 0);
                        store_ssa_temp(dst.0, v);
                        continue;
                    }
                    // Guard-load (region RE-ENTRY shape): the local may
                    // hold any boxed value since the last fast run.
                    // Failure → twin CONTINUATION at this block (never a
                    // restart: a mid-For-loop restart would re-iterate a
                    // consumed iterator).
                    // A-4 perf mode: the widened i64 load (P1 domain).
                    let load_helper = if crate::perf_mode_flags::enabled() {
                        "apjit_h_slot_i64_v"
                    } else {
                        "apjit_h_slot_smi_v"
                    };
                    let f = helpers[load_helper];
                    let a = fb.ins().iconst(types::I64, src.0 as i64);
                    let call = fb.ins().call(f, &[ctx_ptr, a]);
                    let v = fb.inst_results(call)[0];
                    let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
                    guard_or_cont(fb, bad, tail, ctx_ptr, helpers, b, &flush_ctx);
                    store_ssa_temp(dst.0, v);
                }
                Inst::StoreLocal(src, dst) => {
                    // D5 (unboxed-slot region body): a resident slot
                    // stores REGISTER-ONLY — the ctx slot is written at
                    // the side-exit flush (guard tail) and at the region
                    // exits (write-through landing blocks). No helper
                    // call on the hot path.
                    if resident_homes.contains_key(&dst.0) {
                        let home = resident_homes[&dst.0];
                        let v = load_ssa_temp(src.0);
                        let addr = fb.ins().stack_addr(types::I64, home, 0);
                        let flags = cranelift::codegen::ir::MemFlagsData::new();
                        fb.ins().store(flags, v, addr, 0);
                        // Establish the SSA temp too (the value flows
                        // through the same register bank).
                        store_ssa_temp(dst.0, v);
                        continue;
                    }
                    // Write-through re-box: the value IS in the smi domain
                    // by construction (every producer is range-checked).
                    let v = load_ssa_temp(src.0);
                    let f = helpers["apjit_h_store_smi"];
                    let a = fb.ins().iconst(types::I64, dst.0 as i64);
                    fb.ins().call(f, &[ctx_ptr, a, v]);
                }
                Inst::BinOp(op, a, b, dst) => {
                    emit_typed_binop(
                        fb, *op, a.0, b.0, dst.0, ctx_ptr, helpers, tail, b.0, &flush_ctx,
                    );
                }
                Inst::Compare(cop, a, b, dst) => {
                    let va = load_ssa_temp(a.0);
                    let vb = load_ssa_temp(b.0);
                    let cc = cmp_cc(*cop);
                    let bit = fb.ins().icmp(cc, va, vb);
                    let wide = fb.ins().uextend(types::I64, bit);
                    store_ssa_temp(dst.0, wide);
                }
                Inst::Truthy(a, dst) => {
                    let v = load_ssa_temp(a.0);
                    let bit = fb.ins().icmp_imm_s(IntCC::NotEqual, v, 0);
                    let wide = fb.ins().uextend(types::I64, bit);
                    store_ssa_temp(dst.0, wide);
                }
                Inst::AugOp(op, a, b, dst) => {
                    // P09 Stage B: `x op= e` types as the IDENTICAL smi
                    // arithmetic (`x = x + e` reading; the finder's
                    // unboxable admission proves both operands are smi, so
                    // the aug-vs-plain divergence classes — list aliasing,
                    // __iadd__, coercion — cannot be present). Exactness
                    // checks are the BinOp ones.
                    emit_typed_binop(
                        fb, *op, a.0, b.0, dst.0, ctx_ptr, helpers, tail, b.0, &flush_ctx,
                    );
                }
                Inst::DictGet(o, k, dv, dst) => {
                    // PC stage 3 leaf 03-b: the BARE-get VALUE emission
                    // FIRST (the fused-loop body shape `total += d.get(k)`).
                    // Admission (region.rs): the C1/C3 fused-loop bare-get
                    // arm requires the site's MONO(Dict, IntI64) feedback —
                    // a bare DictGet WITHOUT that hot site never reaches
                    // this region body, so the fused_pair_bit probe below
                    // is the fused-shape discriminator, and a bare get with
                    // a hot site but no IsNone pairing takes the VALUE seam.
                    // Order of contract: (1) fused pair (IsNone bit) — the
                    // gh #196 shape, bit into the IsNone's SSA temp,
                    // misses served in-path; (2) bare VALUE — h_dict_get_
                    // val_t, raw i64 into the dst SSA register, miss/None/
                    // non-int VALUE side-exits to the twin (get semantics:
                    // None is a legal answer the register cannot carry —
                    // exact by the twin recompute).
                    if fused_pair_bit(func, blk, dst).is_none() {
                        // BARE VALUE get. The default (2-arg shape) stays
                        // OUT of the typed value lane: a non-None default
                        // is a legal miss answer the register cannot carry
                        // — the seam sentinel-routes those to the twin by
                        // construction (the VALUE body answers only the
                        // no-default None-default miss via the sentinel).
                        // The 2-arg shape with a non-None default would
                        // WRONG-answer if served raw — but the region
                        // admission (fused_dictget_default_ok + the hot
                        // mono probe) admits it and the seam's Err(()) on
                        // any default-bearing miss is exactly the twin
                        // recompute. Keep the seam call default-blind:
                        // pass only obj/key/dst; the host body never sees
                        // the default (its Err covers the miss case).
                        let f = helpers["apjit_h_dict_get_val_t"];
                        let a1 = fb.ins().iconst(types::I64, dict_obj_slot(o));
                        let key_v = load_ssa_temp(k.0);
                        let a3 = fb.ins().iconst(types::I64, temp_slot(*dst));
                        let call = fb.ins().call(f, &[ctx_ptr, a1, key_v, a3]);
                        let v = fb.inst_results(call)[0];
                        let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
                        guard_or_cont(fb, bad, tail, ctx_ptr, helpers, b, &flush_ctx);
                        // gh #383 strict-mode band gate (the Subscript
                        // seam's contract, mirrored): the widened value
                        // domain stays out of the strict-mode typed-BinOp
                        // smi contract — out-of-smi-range → twin.
                        if !crate::perf_mode_flags::enabled() {
                            check_smi_range_or_tail(fb, v, tail, ctx_ptr, helpers, b, &flush_ctx);
                        }
                        store_ssa_temp(dst.0, v);
                        continue;
                    }
                    // Tier-1 loop-body leaf: the FUSED `d.get(k[, dv]) is
                    // not None` superinstruction (region.rs admission: the
                    // fused consumer shape — an IsNone(neg=true) LATER in
                    // the block whose bit is this block's Branch condition;
                    // the 2-arg shape additionally passed the literal-or-
                    // resident default-temp check at plan time). ONE probe
                    // call emits the 0/1 bit straight into the IsNone's SSA
                    // temp; the boxed IsNone inst is consumed below (its
                    // dst is in fused_consumed). Any other DictGet shape
                    // here is a finder bug — fail closed to the twin.
                    let Some(isnone_bit) = fused_pair_bit(func, blk, dst) else {
                        return Err(CodegenError::Verify(format!(
                            "typed region contains non-fused DictGet {dst:?} — finder bug"
                        )));
                    };
                    // gh #196 Stage B-prime sibling: the WIDENED seam — the
                    // key rides the RAW i64 SSA register (the exact shape
                    // the Subscript arm emits); the old h_store_smi slot
                    // write-through + boxed slot-clone round-trip is GONE.
                    // Misses are served IN-PATH by the seam (get semantics:
                    // the default IS the miss answer); only a non-dict
                    // receiver / unwired seam sentinels → twin.
                    let f = helpers["apjit_h_dict_get_bit_t"];
                    let a1 = fb.ins().iconst(types::I64, temp_slot(*o));
                    let key_v = load_ssa_temp(k.0);
                    // gh #196 Stage B-prime sibling (2-arg only): write the
                    // default INTO its temp ctx slot (write-through, the
                    // exact convention the old key round-trip used). The
                    // region body parks defaults in the SSA map only (Const
                    // parks the raw i64; LoadLocal's guard stores the raw
                    // smi) — the seam reads the ctx slot verbatim on a
                    // miss, so without this store the slot holds a stale
                    // temp value. h_store_smi reboxes from the raw i64
                    // (exact for both producers — every region-eligible
                    // default is in the smi domain by admission).
                    if let Some(dv_t) = dv {
                        let dv_val = load_ssa_temp(dv_t.0);
                        let fs = helpers["apjit_h_store_smi"];
                        let ss = fb.ins().iconst(types::I64, temp_slot(*dv_t));
                        fb.ins().call(fs, &[ctx_ptr, ss, dv_val]);
                    }
                    // The 1-arg shape has no default slot: pass the dst
                    // slot id with has_dv=0 (the seam ignores it).
                    let dv_slot = match dv {
                        Some(dv) => temp_slot(*dv),
                        None => temp_slot(*dst),
                    };
                    let a3 = fb.ins().iconst(types::I64, dv_slot);
                    let a4 = fb
                        .ins()
                        .iconst(types::I64, if dv.is_some() { 1i64 } else { 0i64 });
                    let a5 = fb.ins().iconst(types::I64, temp_slot(*dst)); // write-through slot
                    let call = fb.ins().call(f, &[ctx_ptr, a1, key_v, a3, a4, a5]);
                    let v = fb.inst_results(call)[0];
                    let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
                    guard_or_cont(fb, bad, tail, ctx_ptr, helpers, b, &flush_ctx);
                    store_ssa_temp(isnone_bit.0, v);
                    fused_consumed.insert(isnone_bit.0);
                }
                Inst::IsNone(a, dst, neg) => {
                    // Fused-pair consumption: the DictGet superinstruction
                    // already produced this bit.
                    if fused_consumed.contains(&dst.0) {
                        continue;
                    }
                    // Boxed-prefix lever correctness fix: the old fold
                    // (`is not None` → `x != 0`) was UNSOUND for the int
                    // value 0 — d[0] = 0 must count as not-None, but the
                    // raw register cannot distinguish int zero from a
                    // None sentinel. The exact constant fold: every value
                    // a region register can hold is a REAL i64 int — the
                    // guards sentinel on None (h_slot_smi_v), the typed
                    // seams deopt on None values (h_subscript_dict_t
                    // matches only Ok(Int) with i64 magnitude — Stage B'
                    // widened the value domain to the full IntI64 tag
                    // domain, None STILL sentinels so the fold's
                    // soundness argument carries over unchanged), and
                    // non-smi constants never enter — so `x is None` is
                    // provably FALSE for every reachable state and
                    // `x is not None` provably TRUE.
                    // (The fused DictGet pair is the exception — its
                    // operand CAN be None — and that IsNone is consumed
                    // by the seam above, never reaches this arm; the
                    // finder's admission guarantees it.)
                    let bit = if *neg { 1i64 } else { 0i64 };
                    let wide = fb.ins().iconst(types::I64, bit);
                    store_ssa_temp(dst.0, wide);
                    let _ = a;
                }
                Inst::Subscript(obj, k, dst) => {
                    // P09 Stage B: the GUARDED dict read. The unboxed key
                    // is the SSA register; the obj operand stays a boxed
                    // ctx-slot read (the seam re-checks the Dict tag per
                    // access — value-level guard convention). Returns the
                    // RAW i64 into the SSA map (the AugOp consumer reads
                    // the register) AND boxes it into the dst slot
                    // (write-through GC floor). Sentinel → twin (exact
                    // KeyError there). Stage B': the key domain is the
                    // FULL i64 register (the SSA consumer is typed i64
                    // int arithmetic) — the seam serves i64-magnitude
                    // hits natively; non-int-magnitude VALUES still
                    // deopt (None included — the IsNone fold below).
                    // PC stage 2 sub-c (DISCOUNT-TIER-PLAN §3.2): the
                    // INLINE SMI-ROW PROBE runs FIRST — a lean helper
                    // (no try_lock, no probe walk) that answers from the
                    // reader-private unboxed mono-Smi row and abstains
                    // (sentinel) unless (dict, epoch, key, identity-hash)
                    // all validate. On a hit the raw register is the
                    // committed answer and the boxed write-through is
                    // the canonical Smi mint; on an abstain the FULL
                    // seam below runs verbatim (the pre-stage-2 lane —
                    // probe walk, boxed ladder replay, commit side
                    // effect). The per-access host-call floor is paid
                    // ONLY on the row's abstain paths; the bench shape's
                    // steady-state (2^62 Big keys) abstains by the
                    // identity-hash gate by construction — the probe
                    // costs one call + a four-word compare, never a
                    // wrong answer (see h_subscript_smirow_t's guard
                    // discipline).
                    {
                        // PC stage 2 sub-c: the smi-row result backing
                        // store — one explicit 8-byte stack slot per
                        // Subscript site (created lazily at the site;
                        // the helper writes it on a hit and the store
                        // below reads it — an SSA value cannot cross the
                        // helper boundary because the call's result is
                        // the VERDICT, not the payload).
                        let out_raw_slot =
                            fb.create_sized_stack_slot(cranelift::codegen::ir::StackSlotData::new(
                                cranelift::codegen::ir::StackSlotKind::ExplicitSlot,
                                8,
                                3, // 8-byte aligned (align_shift = log2)
                            ));
                        let f_probe = helpers["apjit_h_subscript_smirow_t"];
                        let a1p = fb.ins().iconst(types::I64, dict_obj_slot(obj));
                        let key_vp = load_ssa_temp(k.0);
                        let a3p = fb.ins().iconst(types::I64, temp_slot(*dst));
                        let out_slot = fb.ins().stack_addr(types::I64, out_raw_slot, 0);
                        let vprobe = fb
                            .ins()
                            .call(f_probe, &[ctx_ptr, a1p, key_vp, a3p, out_slot]);
                        let vres = fb.inst_results(vprobe)[0];
                        let abstain = fb.ins().icmp_imm_s(IntCC::Equal, vres, GUARD_FAIL_SENTINEL);
                        // CFG: HIT — the helper already wrote the dst
                        // slot + claimed the step; load the raw payload
                        // off the backing store (a canonical Smi by row
                        // construction — the strict-mode gate below is
                        // structural parity with the seam edge and can
                        // never fire on it), store the register, join
                        // the block's normal continuation. ABSTAIN —
                        // fall into the full seam verbatim (the
                        // pre-stage-2 lane). The miss block's join is
                        // sequenced by the emission order below: the
                        // seam chain runs INSIDE the miss block (the
                        // cursor switches there), its guard_or_cont /
                        // store_ssa_temp land there, and the original
                        // terminator emission continues in this same
                        // CLIF block (a Cranelift block may hold the
                        // whole fall-through chain; only the TERMINATOR
                        // splits) — so `hit_blk` is the only extra edge.
                        let hit_blk = fb.create_block();
                        let miss_blk = fb.create_block();
                        fb.ins().brif(abstain, miss_blk, &[], hit_blk, &[]);
                        fb.switch_to_block(hit_blk);
                        let flags = cranelift::codegen::ir::MemFlagsData::new();
                        let raw_v = fb.ins().load(types::I64, flags, out_slot, 0);
                        if !crate::perf_mode_flags::enabled() {
                            check_smi_range_or_tail(
                                fb, raw_v, tail, ctx_ptr, helpers, b, &flush_ctx,
                            );
                        }
                        store_ssa_temp(dst.0, raw_v);
                        // Jump to the CURRENT hot block's continuation —
                        // the seam's own cont (guard_or_cont creates its
                        // blocks against the CURRENT cursor; the miss
                        // path's cont is where the block's terminator
                        // will emit). The terminator is emitted in this
                        // same CLIF block (miss_blk) — jump the hit edge
                        // there too: a shared tail with the miss path's
                        // normal flow (no terminator is duplicated; the
                        // jump target is the block's own later content).
                        // Because a Cranelift block cannot jump INTO
                        // itself mid-body, the hit edge lands on the
                        // SAME block the miss path continues into —
                        // switch_to_block(miss_blk) BELOW re-homes the
                        // cursor, and this jump targets it (forward edge
                        // into the shared continuation).
                        fb.ins().jump(miss_blk, &[]);
                        fb.switch_to_block(miss_blk);
                    }
                    let f = helpers["apjit_h_subscript_dict_t"];
                    let a1 = fb.ins().iconst(types::I64, dict_obj_slot(obj));
                    let key_v = load_ssa_temp(k.0);
                    let a3 = fb.ins().iconst(types::I64, temp_slot(*dst));
                    let call = fb.ins().call(f, &[ctx_ptr, a1, key_v, a3]);
                    let v = fb.inst_results(call)[0];
                    let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
                    guard_or_cont(fb, bad, tail, ctx_ptr, helpers, b, &flush_ctx);
                    // gh #383 (strict mode ONLY): the widened seam serves
                    // the FULL i64 value domain, but the strict-mode
                    // typed BinOps downstream carry the "operands ≤2^59,
                    // cannot wrap" contract — a near-2^63 dict value
                    // entering an Add/Sub would iadd-wrap silently back
                    // into the smi band (a Class S wrong VALUE, not a
                    // repr drift), and i64::MIN //-1 would trap sdiv.
                    // Gate the widened load itself: out-of-smi-range
                    // values → twin continuation (exact bigint recompute
                    // there). Perf mode is UNCHANGED — its P1 contract
                    // already runs the overflow-checked i64 ops with the
                    // full-i64 register domain, and re-running the gate
                    // here would re-thrash the p09 2^62-value shape the
                    // Stage B' widening exists to serve.
                    if !crate::perf_mode_flags::enabled() {
                        check_smi_range_or_tail(fb, v, tail, ctx_ptr, helpers, b, &flush_ctx);
                    }
                    store_ssa_temp(dst.0, v);
                }
                Inst::StoreSubscript(obj, k, v) => {
                    // P09 Stage B: the GUARDED dict store — same gate
                    // shape as the read (per-access Dict tag re-check;
                    // unhashable/non-dict → twin for the exact TypeError).
                    // gh #268 wall 1: the key domain is the FULL i64
                    // register (Stage B' symmetry — the helper's smi
                    // range gate came off; the SSA consumer is typed i64
                    // int arithmetic; the value stays boxed verbatim).
                    let f = helpers["apjit_h_set_subscript_dict_t"];
                    let a1 = fb.ins().iconst(types::I64, dict_obj_slot(obj));
                    let key_v = load_ssa_temp(k.0);
                    let a3 = fb.ins().iconst(types::I64, temp_slot(*v));
                    let call = fb.ins().call(f, &[ctx_ptr, a1, key_v, a3]);
                    let r = fb.inst_results(call)[0];
                    let bad = fb.ins().icmp_imm_s(IntCC::Equal, r, GUARD_FAIL_SENTINEL);
                    guard_or_cont(fb, bad, tail, ctx_ptr, helpers, b, &flush_ctx);
                }
                Inst::OsrPoll => {
                    // Stage B: the back-edge poll is a NO-OP inside a
                    // typed region (the fast path never OSRs out of the
                    // code that replaced it). The twin's poll is
                    // unchanged, so OSR into the loop still works — it
                    // lands on the baseline shape.
                }
                Inst::LoadGlobal(name, dst) => {
                    // Boxed-prefix lever: the DICT-valued global receiver
                    // (region.rs admission: Mono(Dict,_) snapshot + the
                    // dst feeds only Subscript/DictGet obj operands). The
                    // load runs the REAL boxed helper (exact: fresh global
                    // lookup, same site id, same name id as the twin) —
                    // the typed seams re-check the Dict tag per access, so
                    // a rebinding to a non-dict side-exits exactly. A load
                    // failure (NameError) → twin continuation at this
                    // block (the twin re-runs the load and raises there).
                    let f = helpers["apjit_h_load_global"];
                    let a0 = fb
                        .ins()
                        .iconst(types::I64, region_site_id(func, b, inst) as i64);
                    let a1 = fb.ins().iconst(types::I64, twin_name_id(func, name) as i64);
                    let a2 = fb.ins().iconst(types::I64, temp_slot(*dst));
                    let call = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
                    let r = fb.inst_results(call)[0];
                    let bad = fb.ins().icmp_imm_s(IntCC::NotEqual, r, 0);
                    guard_or_cont(fb, bad, tail, ctx_ptr, helpers, b, &flush_ctx);
                }
                Inst::IterNext(it, val_t, st_t) => {
                    // Boxed-prefix lever: the TYPED For-head protocol
                    // step (h_iter_next_t). The helper runs the SAME
                    // host stepper the boxed helper runs and ALWAYS
                    // writes the boxed value into dst and the boxed
                    // exhausted bool into st (write-through — the twin
                    // continuation sees identical slot state). The i64
                    // return classifies the step:
                    //   raw smi (bits 61+ clear) → value in SSA; run the
                    //       region body member block.
                    //   ITER_EXH_BIT → exhausted; take the st branch's
                    //       exhausted edge (the region exit).
                    //   GUARD_FAIL_SENTINEL → a NON-smi value was
                    //       produced (str-key loops): slots are already
                    //       correct — branch BOXED on truthy(st): st
                    //       true → exit (exhaustion), st false → twin
                    //       CONTINUATION at the body block (never a
                    //       restart — the step already consumed exactly
                    //       one element).
                    //   ITER_EXC_BIT → a real exception is parked; the
                    //       fast path returns status 1 (exact
                    //       propagation — the iterator already advanced;
                    //       any twin re-run would re-step it).
                    // D5 (unboxed-slot region body): on the FAST edge the
                    // helper's val/st slot writes are REDUNDANT for a
                    // resident val temp (the register overwrites it) —
                    // the helper's writes are kept (the slow classification
                    // paths and the EXH/SENTINEL continuations read the
                    // boxed slots), but the SSA temps on the fast edge are
                    // parked in the resident homes so the subsequent
                    // StoreLocal(val→k) flushes read the fresh values.
                    let f = helpers["apjit_h_iter_next_t"];
                    let a1 = fb.ins().iconst(types::I64, temp_slot(*it));
                    let a2 = fb.ins().iconst(types::I64, temp_slot(*val_t));
                    let a3 = fb.ins().iconst(types::I64, temp_slot(*st_t));
                    let call = fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                    let r = fb.inst_results(call)[0];
                    // Classify: slow = any of bits 61/62/63 set (sign bit
                    // → all-ones via arithmetic shift; a pure bit test).
                    let exc_bit = fb.ins().iconst(types::I64, rt::ITER_EXC_BIT);
                    let exh_bit = fb.ins().iconst(types::I64, rt::ITER_EXH_BIT);
                    let has_exc = fb.ins().band(r, exc_bit);
                    let has_exh = fb.ins().band(r, exh_bit);
                    let sign = fb.ins().sshr_imm(r, 63);
                    let neg1 = fb.ins().iconst(types::I64, -1);
                    let has_sent = fb.ins().band(sign, neg1);
                    let slow_a = fb.ins().bor(has_exc, has_exh);
                    let slow_bits = fb.ins().bor(slow_a, has_sent);
                    let slow = fb.ins().icmp_imm_s(IntCC::NotEqual, slow_bits, 0);
                    let slow_b = fb.create_block();
                    let fast_b = fb.create_block();
                    fb.ins().brif(slow, slow_b, &[], fast_b, &[]);
                    // --- fast path: a raw smi was produced ---
                    fb.switch_to_block(fast_b);
                    let zero_v = fb.ins().iconst(types::I64, 0);
                    store_ssa_temp(st_t.0, zero_v);
                    store_ssa_temp(val_t.0, r);
                    // D5: the val temp's temp slot holds a stale smi box
                    // after the first iterations IF the val temp maps to
                    // a resident local (the emitter's StoreLocal arm no
                    // longer refreshes the TEMP slot). The next body
                    // consumer reading the temp slot is the h_store_smi
                    // FLUSH — which reads the HOME, not the temp slot —
                    // so no refresh is needed on the fast edge. (The
                    // slow-class continuations are re-guarded/re-read
                    // from the BOXED slots the helper just wrote.)
                    // The rest of this member block (the st Branch — and
                    // anything the finder ever admits after the head
                    // signature) emits into fast_b; the slow-class block
                    // is filled after the member loop (it needs the st
                    // Branch targets, resolved there).
                    if head_rest.is_some() {
                        return Err(CodegenError::Verify(
                            "typed region contains TWO IterNext head splits — finder bug"
                                .to_string(),
                        ));
                    }
                    head_rest = Some(fast_b);
                    head_slow = Some(slow_b);
                    head_st_t = Some(*st_t);
                    head_iter_ret = Some(r);
                    head_block = Some(b);
                    // Record which member block we are splitting (the
                    // cursor stays in fast_b for the remaining insts).
                    current_emit_home = Some(fast_b);
                }
                other => {
                    return Err(CodegenError::Verify(format!(
                        "typed region contains non-traffic inst {other:?} — finder bug"
                    )))
                }
            }
        }
        // Terminator edges.
        match &blk.term {
            Some(Terminator::Goto(t)) => {
                if region.contains(t.0) {
                    fb.ins().jump(member[&t.0], &[]);
                } else {
                    fb.ins().jump(exits[&t.0], &[]);
                }
            }
            Some(Terminator::Branch(c, t, f)) => {
                let bit = load_ssa_temp(c.0);
                let t_clif = if region.contains(t.0) {
                    member[&t.0]
                } else {
                    exits[&t.0]
                };
                let f_clif = if region.contains(f.0) {
                    member[&f.0]
                } else {
                    exits[&f.0]
                };
                fb.ins().brif(bit, t_clif, &[], f_clif, &[]);
            }
            Some(Terminator::Return(v)) => {
                // The region-return shape rule (region.rs) admits only
                // Int-typed returns; FLUSH the resident registers into
                // their ctx slots first (D5 — a caller reading the frame's
                // locals after return sees the final values), then box +
                // park + complete.
                {
                    let flags = cranelift::codegen::ir::MemFlagsData::new();
                    for &s in flush_ctx.slots {
                        let Some(&home) = flush_ctx.homes.get(&s) else {
                            continue;
                        };
                        let addr = fb.ins().stack_addr(types::I64, home, 0);
                        let fv = fb.ins().load(types::I64, flags, addr, 0);
                        let f = helpers["apjit_h_store_smi"];
                        let a = fb.ins().iconst(types::I64, s as i64);
                        fb.ins().call(f, &[ctx_ptr, a, fv]);
                    }
                }
                let val = load_ssa_temp(v.0);
                let f = helpers["apjit_h_return_smi"];
                fb.ins().call(f, &[ctx_ptr, val]);
                let zero = fb.ins().iconst(i32_t, 0);
                fb.ins().return_(&[zero]);
            }
            other => {
                return Err(CodegenError::Verify(format!(
                    "typed region terminator {other:?} — finder bug"
                )))
            }
        }
        // The split head's terminator landed in fast_b — the split is
        // consumed; the NEXT member block switches to its own member home.
        current_emit_home = None;
    }

    // The typed IterNext's slow-class block: EXH → branch on the st bit
    // (the split head's own Branch, evaluating the REAL st bit: true →
    // exhausted exit, false → unreachable-but-exact re-branch); SENTINEL
    // → boxed truthy(st) branch (st true → exhausted exit, st false →
    // twin continuation AT THE BODY BLOCK — the step already consumed
    // exactly one element, so a restart would re-iterate); EXC → return
    // status 1 (the exception is already parked — exact propagation).
    if let (Some(slow_b), Some(st_t), Some(r), Some(hb)) =
        (head_slow, head_st_t, head_iter_ret, head_block)
    {
        if let Some(Terminator::Branch(_, exhausted_t, produced_f)) =
            func.blocks[hb as usize].term.clone()
        {
            fb.switch_to_block(slow_b);
            // 1. exception parked? → status 1 (no twin, no re-step).
            let exc_bit = fb.ins().iconst(types::I64, rt::ITER_EXC_BIT);
            let has_exc = fb.ins().band(r, exc_bit);
            let exc_b = fb.create_block();
            let next1 = fb.create_block();
            fb.ins().brif(has_exc, exc_b, &[], next1, &[]);
            fb.switch_to_block(exc_b);
            let one = fb.ins().iconst(i32_t, 1);
            fb.ins().return_(&[one]);
            // 2. exhausted (ITER_EXH_BIT)? → the st Branch's exhausted
            //    edge directly (the helper wrote st == True).
            fb.switch_to_block(next1);
            let exh_bit = fb.ins().iconst(types::I64, rt::ITER_EXH_BIT);
            let has_exh = fb.ins().band(r, exh_bit);
            let exh_b = fb.create_block();
            let next2 = fb.create_block();
            fb.ins().brif(has_exh, exh_b, &[], next2, &[]);
            fb.switch_to_block(exh_b);
            let exhausted_clif = if region.contains(exhausted_t.0) {
                member[&exhausted_t.0]
            } else {
                exits[&exhausted_t.0]
            };
            fb.ins().jump(exhausted_clif, &[]);
            // 3. sentinel (sign bit): a NON-smi value was produced. The
            //    slots are already correct — branch BOXED on truthy(st).
            fb.switch_to_block(next2);
            let f = helpers["apjit_h_truthy_bit"];
            let a1 = fb.ins().iconst(types::I64, temp_slot(st_t));
            let call = fb.ins().call(f, &[ctx_ptr, a1]);
            let bit_v = fb.inst_results(call)[0];
            // st true (bit set) → the exhausted edge; st false → twin
            // continuation at the produced/body block. NOTE: produced_f
            // is a region member (the body), so the continuation target
            // is the TWIN's copy of it via the twin-start seam — never
            // the fast-path member (re-entering the fast member would
            // skip the value re-guard; the twin re-guards by
            // construction).
            let cont_b = fb.create_block();
            fb.ins().brif(bit_v, exhausted_clif, &[], cont_b, &[]);
            fb.switch_to_block(cont_b);
            // D5: flush the resident registers BEFORE the twin hand-off —
            // the twin's boxed body re-runs LoadLocal(hit)-class traffic
            // from the CTX SLOTS, which this exit path must leave
            // write-through fresh (the fast path's iterations 1..n live
            // in the registers until this flush).
            {
                let flags = cranelift::codegen::ir::MemFlagsData::new();
                for &s in flush_ctx.slots {
                    let Some(&home) = flush_ctx.homes.get(&s) else {
                        continue;
                    };
                    let addr = fb.ins().stack_addr(types::I64, home, 0);
                    let fv = fb.ins().load(types::I64, flags, addr, 0);
                    let f = helpers["apjit_h_store_smi"];
                    let a = fb.ins().iconst(types::I64, s as i64);
                    fb.ins().call(f, &[ctx_ptr, a, fv]);
                }
            }
            let f = helpers["apjit_h_set_twin_start"];
            let a = fb.ins().iconst(types::I64, produced_f.0 as i64);
            fb.ins().call(f, &[ctx_ptr, a]);
            fb.ins().jump(tail, &[]);
        } else {
            return Err(CodegenError::Verify(
                "split For-head block does not end in a Branch — finder bug".to_string(),
            ));
        }
    }

    // Exit landing blocks: FLUSH the resident registers into their ctx
    // slots FIRST (D5 write-through — the twin continues from the exit
    // target and its inputs are the ctx slots), then park the twin start
    // block and hand off.
    for (&target, &clif_b) in &exits {
        fb.switch_to_block(clif_b);
        {
            let flags = cranelift::codegen::ir::MemFlagsData::new();
            for &s in flush_ctx.slots {
                let Some(&home) = flush_ctx.homes.get(&s) else {
                    continue;
                };
                let addr = fb.ins().stack_addr(types::I64, home, 0);
                let v = fb.ins().load(types::I64, flags, addr, 0);
                let f = helpers["apjit_h_store_smi"];
                let a = fb.ins().iconst(types::I64, s as i64);
                fb.ins().call(f, &[ctx_ptr, a, v]);
            }
        }
        let f = helpers["apjit_h_set_twin_start"];
        let a = fb.ins().iconst(types::I64, target as i64);
        fb.ins().call(f, &[ctx_ptr, a]);
        fb.ins().jump(tail, &[]);
    }
    // Fill the deopt tail LAST (its handle existed since before the guard
    // chain; every failure edge jumps here). 02.05d: the note carries the
    // function key so the thrash backoff is PER FUNCTION.
    fb.switch_to_block(tail);
    {
        let f = helpers["apjit_h_deopt_note"];
        let key = fb.ins().iconst(types::I64, fn_key as i64);
        fb.ins().call(f, &[ctx_ptr, key]);
        let two = fb.ins().iconst(i32_t, 2);
        fb.ins().return_(&[two]);
    }
    Ok(())
}

/// Tier-1 loop-body leaf: for the FUSED `d.get(k[, dv]) is not None`
/// shape, the IsNone bit temp the pair's probe must produce (region.rs's
/// shape rule: the IsNone(neg=true) reading the DictGet dst whose bit is
/// the block's Branch condition; the 2-arg shape rides the same scan —
/// region.rs's default-temp admission is the plan-time gate). Returns
/// None for any non-fused DictGet.
fn fused_pair_bit(_func: &Func, block: &crate::cfg::Block, dictget_dst: &TempId) -> Option<TempId> {
    // Walk forward from the DictGet.
    let mut started = false;
    for i in &block.insts {
        if !started {
            if let Inst::DictGet(_, _, dv, dst) = i {
                // gh #196 Stage B-prime sibling: the 2-arg shape is
                // admitted here too — the default temp's plan-time check
                // (literal or resident slot) lives entirely in region.rs's
                // fused_dictget_isnone_shape (fail-closed BEFORE the
                // emitter ever sees it).
                let _ = dv;
                if dst.0 == dictget_dst.0 {
                    started = true;
                }
            }
            continue;
        }
        if let Inst::IsNone(a, bit, true) = i {
            if a.0 == dictget_dst.0 {
                if let Some(Terminator::Branch(c, _, _)) = &block.term {
                    if c.0 == bit.0 {
                        return Some(*bit);
                    }
                }
            }
        }
    }
    None
}

/// Guard-or-tail (legacy shape, E == 0 entry-guard equivalent): branch on
/// a failure bit to a landing that jumps the deopt tail. No longer used by
/// the region body emitters (they take the continuation form below — a
/// mid-For-loop restart would re-iterate a consumed iterator); kept only
/// as the doc anchor for the continuation's behavioral delta. Dead unless
/// a future caller needs the restart form.
#[allow(dead_code)]
fn guard_or_tail(fb: &mut FunctionBuilder, bad: Value, tail: Block) {
    let fail_b = fb.create_block();
    let cont_b = fb.create_block();
    fb.ins().brif(bad, fail_b, &[], cont_b, &[]);
    fb.switch_to_block(fail_b);
    fb.ins().jump(tail, &[]);
    fb.switch_to_block(cont_b);
}

/// Guard-or-CONTINUATION (the boxed-prefix lever): on failure, park
/// `ctx.twin_start = fail_block` and hand off through `tail` (deopt note
/// + status 2) — the twin CONTINUES at the failing block instead of
/// restarting. Sound because region blocks read only ctx slots (kept
/// write-through fresh) and temps are block-local (the twin recomputes
/// them); mid-For-loop failures therefore never re-iterate a consumed
/// iterator. For E == 0 entry guards, fail_block == 0 == the historical
/// twin-from-top behavior, bit-for-bit.
///
/// D5 (unboxed-slot region body): `flush` carries the RESIDENT slots'
/// homes — the tail emits their ctx-slot flushes (stack_load → h_store_smi)
/// BEFORE the hand-off, so the twin continues from flushed slots (the
/// register value IS the current slot value: residency proved the region
/// wrote it last). GUARD-FAILURE FLUSH IS EMPTY-SAFE: the guard failing
/// may fire BEFORE the first in-region store established the register
/// (e.g. an entry guard fails); flush guard gates on `written` below.
#[allow(clippy::too_many_arguments)]
fn guard_or_cont(
    fb: &mut FunctionBuilder,
    bad: Value,
    tail: Block,
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
    fail_block: u32,
    flush: &FlushCtx<'_>,
) {
    let fail_b = fb.create_block();
    let cont_b = fb.create_block();
    fb.ins().brif(bad, fail_b, &[], cont_b, &[]);
    fb.switch_to_block(fail_b);
    // D5: flush the resident registers back into their ctx slots
    // (write-through). h_store_smi is EXACT here: every flushable
    // register value is in the smi domain by construction (the residency
    // admission proved every store-src temp unboxable, and every BinOp
    // result is range-checked before it can reach a StoreLocal).
    let flags = cranelift::codegen::ir::MemFlagsData::new();
    for &s in flush.slots {
        let Some(&home) = flush.homes.get(&s) else {
            continue;
        };
        let addr = fb.ins().stack_addr(types::I64, home, 0);
        let v = fb.ins().load(types::I64, flags, addr, 0);
        let f = helpers["apjit_h_store_smi"];
        let a = fb.ins().iconst(types::I64, s as i64);
        fb.ins().call(f, &[ctx_ptr, a, v]);
    }
    let f = helpers["apjit_h_set_twin_start"];
    let a = fb.ins().iconst(types::I64, fail_block as i64);
    fb.ins().call(f, &[ctx_ptr, a]);
    fb.ins().jump(tail, &[]);
    fb.switch_to_block(cont_b);
}

/// D5 (unboxed-slot region body): the flush context threaded through the
/// region-body emitters — the resident slot set + their CLIF stack homes.
/// Precomputed once per fast-path emit; every guard_or_cont call site in
/// the region body passes it so a side-exit tail flushes the registers.
struct FlushCtx<'a> {
    slots: &'a [u32],
    homes: &'a HashMap<u32, cranelift::codegen::ir::StackSlot>,
}

// ===========================================================================
// Boxed-prefix fast-path entry (the NEXT-TIER1-LOOPBODY lever): the prefix
// emitter. Blocks [0, E) of a prefix-admissible region run through the
// EXISTING boxed helper arms inside the fast-path function — byte-exact
// with the twin's lowering for those blocks (same helpers, same ctx slot
// indices, same feedback-cell site ids, same name ids), with TWO edge
// differences:
//   1. every failure edge (helper status != 0 or an explicit raise) parks
//      ctx.twin_start = the failing block and hands off via the shared
//      tail (status 2) — the twin CONTINUES there; the failing helper
//      re-runs exactly once in the twin (prefix insts are pure or
//      idempotent — the plan-time admission proved this);
//   2. the edge into the region entry lands on the guard landing (every
//      arrival into E runs the value guard chain).
// ===========================================================================

/// Per-call state for the prefix emitter.
struct PrefixEmitCtx<'a> {
    func: &'a Func,
    /// The twin's replayed name table (first-appearance order) — ctx.names
    /// is this exact table at runtime.
    names: &'a Vec<String>,
    ctx_ptr: Value,
    helpers: &'a HashMap<&'static str, FuncRef>,
    /// The shared hand-off tail (deopt note + status 2).
    tail: Block,
    /// The guard-chain landing (the target of every edge into E).
    guard_landing: Block,
    /// The region entry block id (E).
    entry_block: u32,
}

/// Emit one prefix block through the boxed arms. `home` is the CLIF block
/// the terminator emits into (already current on the builder).
fn emit_prefix_block(
    fb: &mut FunctionBuilder,
    pctx: &PrefixEmitCtx<'_>,
    blk: &crate::cfg::Block,
    block_id: u32,
    homes: &HashMap<u32, Block>,
) -> Result<(), CodegenError> {
    let ctx_ptr = pctx.ctx_ptr;
    let temp_slot = |t: TempId| (pctx.func.num_locals + t.0) as i64;
    // Site ids: the specializable-inst count in deterministic block order
    // (the SlotPlan::assign walk). The prefix runs BEFORE the region in
    // block order, so a running counter seeded at 0 and walked in prefix
    // order matches the twin's ids for the prefix's own sites (site ids
    // are GLOBAL across the function — the walk order IS the block order).
    let mut site_cursor = 0usize;
    for (bi, b) in pctx.func.blocks.iter().enumerate() {
        if bi as u32 >= block_id {
            break;
        }
        site_cursor += b
            .insts
            .iter()
            .filter(|i| specializable(i).is_some())
            .count();
    }
    // Exception dispatch: prefix blocks are admitted only when they carry
    // NO exception machinery, so raise_dispatch must be None (a helper
    // failure in an unenclosed block exits the frame with pending_exc —
    // which the TWIN re-derives when it re-runs the failing helper).
    let raise_target: Option<Block> = None;
    // gh #250 part A: same per-block line note as the twin's emitter —
    // an explicit raise (or a helper failure) in a PREFIX block must
    // attribute to the raise line too (the twin continuation re-runs the
    // block and re-notes it; the fast-path prefix executes it first).
    if let Some(l) = blk.line {
        let f = pctx.helpers["apjit_h_line_note"];
        let a1 = fb.ins().iconst(types::I64, l as i64);
        let r = fb.ins().call(f, &[pctx.ctx_ptr, a1]);
        let _ = r; // infallible
    }
    for inst in &blk.insts {
        match inst {
            Inst::Const(c, dst) => {
                let dst_i = temp_slot(*dst);
                match c {
                    ConstValue::None => {
                        let f = pctx.helpers["apjit_h_const_none"];
                        let a1 = fb.ins().iconst(types::I64, dst_i);
                        let r = fb.ins().call(f, &[ctx_ptr, a1]);
                        check_prefix_status(fb, r, pctx, block_id);
                    }
                    ConstValue::Bool(v) => {
                        let f = pctx.helpers["apjit_h_const_bool"];
                        let a1 = fb.ins().iconst(types::I64, dst_i);
                        let a2 = fb.ins().iconst(types::I64, *v as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        check_prefix_status(fb, r, pctx, block_id);
                    }
                    ConstValue::Int(v) => {
                        let f = pctx.helpers["apjit_h_const_int"];
                        let a1 = fb.ins().iconst(types::I64, dst_i);
                        let a2 = fb.ins().iconst(types::I64, *v);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        check_prefix_status(fb, r, pctx, block_id);
                    }
                    // Float/Str/Wtf8 constants need static-data objects the
                    // prefix emitter does not build (module-scoped data
                    // definitions) — the plan-time admission keeps them
                    // OUT (they are not in the allowlist), so this arm is
                    // unreachable; fail loud if a finder change widens it.
                    other => {
                        return Err(CodegenError::Verify(format!(
                            "prefix block {block_id}: non-admissible const {other:?} — plan bug"
                        )));
                    }
                }
            }
            Inst::LoadLocal(src, dst) => {
                let f = pctx.helpers["apjit_h_load_local"];
                let a1 = fb.ins().iconst(types::I64, src.0 as i64);
                let a2 = fb.ins().iconst(types::I64, temp_slot(*dst));
                fb.ins().call(f, &[ctx_ptr, a1, a2]);
            }
            Inst::StoreLocal(src, dst) => {
                let f = pctx.helpers["apjit_h_store_local"];
                let a1 = fb.ins().iconst(types::I64, temp_slot(*src));
                let a2 = fb.ins().iconst(types::I64, dst.0 as i64);
                fb.ins().call(f, &[ctx_ptr, a1, a2]);
            }
            Inst::LoadGlobal(name, dst) => {
                // Site id must equal the twin's GlobalIC slot for this
                // inst (the replay walk above); the name id must index
                // ctx.names (the twin's replayed table).
                let f = pctx.helpers["apjit_h_load_global"];
                let a0 = fb.ins().iconst(types::I64, site_cursor as i64);
                let name_idx = pctx.names.iter().position(|n| n == name).ok_or_else(|| {
                    CodegenError::Verify(format!(
                        "prefix LoadGlobal {name:?} missing from the twin name table — replay bug"
                    ))
                })? as i64;
                let a1 = fb.ins().iconst(types::I64, name_idx);
                let a2 = fb.ins().iconst(types::I64, temp_slot(*dst));
                let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
                check_prefix_status(fb, r, pctx, block_id);
            }
            Inst::IterNew(obj, dst) => {
                let f = pctx.helpers["apjit_h_iter_new"];
                let a1 = fb.ins().iconst(types::I64, temp_slot(*obj));
                let a2 = fb.ins().iconst(types::I64, temp_slot(*dst));
                let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                check_prefix_status(fb, r, pctx, block_id);
            }
            Inst::LoadAttr(obj, name, dst) => {
                // gh #259: the `d.values()` attribute read. Emitted as the
                // ordinary boxed h_load_attr with the TWIN's site id (the
                // SlotPlan walk order — the AttrIC key) and the twin's name
                // id (the name is in the replayed table: twin_name_table
                // interns LoadAttr names). A pure read — nothing to re-run.
                let site_id = {
                    // Replay the twin's site-id walk up to this inst.
                    let mut idx = 0usize;
                    'outer_attr: for (bi, b) in pctx.func.blocks.iter().enumerate() {
                        for i in &b.insts {
                            if bi as u32 == block_id && std::ptr::eq(i, inst) {
                                break 'outer_attr;
                            }
                            if specializable(i).is_some() {
                                idx += 1;
                            }
                        }
                    }
                    idx
                };
                let f = pctx.helpers["apjit_h_load_attr"];
                let a0 = fb.ins().iconst(types::I64, site_id as i64);
                let a1 = fb.ins().iconst(types::I64, temp_slot(*obj));
                let name_idx = pctx.names.iter().position(|n| n == name).ok_or_else(|| {
                    CodegenError::Verify(format!(
                        "prefix LoadAttr {name:?} missing from the twin name table — replay bug"
                    ))
                })? as i64;
                let a2 = fb.ins().iconst(types::I64, name_idx);
                let a3 = fb.ins().iconst(types::I64, temp_slot(*dst));
                let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                check_prefix_status(fb, r, pctx, block_id);
            }
            // fused-loop leaf 5: the `range(n)` mint — the ARG'D Call
            // whose callee is a same-block LoadGlobal("range") (the
            // block_prefix_eligible leaf-5 admission). Boxed h_call with
            // the twin's site id + stage_arg discipline, verbatim from the
            // baseline emit (the mint runs exactly once per transfer — the
            // OSR prefix is executed once, never re-run).
            Inst::Call(callee, args, dst)
                if !args.is_empty()
                    && blk.insts.iter().any(|p| {
                        matches!(
                            p,
                            Inst::LoadGlobal(n, cd) if n == "range" && cd.0 == callee.0
                        )
                    }) =>
            {
                let site_id = {
                    let mut idx = 0usize;
                    'outer_rng: for (bi, b) in pctx.func.blocks.iter().enumerate() {
                        for i in &b.insts {
                            if bi as u32 == block_id && std::ptr::eq(i, inst) {
                                break 'outer_rng;
                            }
                            if specializable(i).is_some() {
                                idx += 1;
                            }
                        }
                    }
                    idx
                };
                let stage = pctx.helpers["apjit_h_stage_arg"];
                let arg_start = ARG_AREA_BASE + arg_area_reserve();
                for (k, a) in args.iter().enumerate() {
                    let a1 = fb.ins().iconst(types::I64, (arg_start as usize + k) as i64);
                    let a2 = fb.ins().iconst(types::I64, temp_slot(*a));
                    fb.ins().call(stage, &[ctx_ptr, a1, a2]);
                }
                let f = pctx.helpers["apjit_h_call"];
                let a0 = fb.ins().iconst(types::I64, site_id as i64);
                let a1 = fb.ins().iconst(types::I64, temp_slot(*callee));
                let a2 = fb.ins().iconst(types::I64, arg_start);
                let a3 = fb.ins().iconst(types::I64, args.len() as i64);
                let a4 = fb.ins().iconst(types::I64, temp_slot(*dst));
                let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                check_prefix_status(fb, r, pctx, block_id);
            }
            Inst::Call(callee, args, dst) if args.is_empty() => {
                // D4 (dict.build typed region): the dict-initializer Call
                // — `acc = dict()` (zero-arg Call, callee LoadGlobal("dict")
                // in the same block; the plan-time admission
                // block_prefix_eligible verified the shape). gh #259: ALSO
                // the `d.values()` view mint (zero-arg Call, callee a
                // same-block LoadAttr result — the admission's second
                // shape). Emitted as the ordinary boxed h_call with the
                // TWIN's site id (the SlotPlan walk order — the CallIC key)
                // and the twin's name id ("dict" is in the replayed table:
                // this block's LoadGlobal interned it during
                // compile_baseline; the LoadAttr route needs no name).
                // Re-run safety: the IterNew precedent — a failed mint
                // mints nothing; a succeeded mint dropped on twin
                // continuation (the slot is overwritten; unreachable
                // values prune).
                let site_id = {
                    // Replay the twin's site-id walk up to this inst.
                    let mut idx = 0usize;
                    'outer: for (bi, b) in pctx.func.blocks.iter().enumerate() {
                        for i in &b.insts {
                            if bi as u32 == block_id && std::ptr::eq(i, inst) {
                                break 'outer;
                            }
                            if specializable(i).is_some() {
                                idx += 1;
                            }
                        }
                    }
                    idx
                };
                let f2 = pctx.helpers["apjit_h_call"];
                let a0 = fb.ins().iconst(types::I64, site_id as i64);
                let a1 = fb.ins().iconst(types::I64, temp_slot(*callee));
                let a2 = fb.ins().iconst(types::I64, 0i64); // arg_start
                let a3 = fb.ins().iconst(types::I64, 0i64); // argc
                let a4 = fb.ins().iconst(types::I64, temp_slot(*dst));
                let r = fb.ins().call(f2, &[ctx_ptr, a0, a1, a2, a3, a4]);
                check_prefix_status(fb, r, pctx, block_id);
            }
            Inst::Subscript(obj, idx, dst) => {
                // gh #268 wall 3: the PREFIX d[k] — emitted as the ordinary
                // boxed h_subscript with the TWIN's site id (the SlotPlan
                // walk order — the SiteKind::Subscript key; the recorded
                // Mono(Dict, IntI64) snapshot routes the dispatch to the
                // dict-specialized baseline helper exactly like a twin
                // execution). Re-run safety (the miss-idempotence
                // argument — region.rs prefix_eligible_inst's wall-3
                // comment block, pinned by tier1_prefix_subscript.rs
                // (c)/(d)): a FAILED read parks the exception here and
                // the twin CONTINUES at this block (check_prefix_status
                // below); a dict read is probe-only, so the twin's
                // re-execution is idempotent — it consumed nothing and a
                // later failing inst drops this result via the slot
                // overwrite (the IterNew/D4 prune precedent). A mutation
                // between prefix run and twin re-run answers from the
                // CURRENT dict (the region never committed a value the
                // twin did not recompute). StoreSubscript stays OUT — a
                // store is NOT idempotent on re-run.
                let site_id = {
                    // Replay the twin's site-id walk up to this inst.
                    let mut idx = 0usize;
                    'outer_sub: for (bi, b) in pctx.func.blocks.iter().enumerate() {
                        for i in &b.insts {
                            if bi as u32 == block_id && std::ptr::eq(i, inst) {
                                break 'outer_sub;
                            }
                            if specializable(i).is_some() {
                                idx += 1;
                            }
                        }
                    }
                    idx
                };
                let f = pctx.helpers["apjit_h_subscript"];
                let a0 = fb.ins().iconst(types::I64, site_id as i64);
                let a1 = fb.ins().iconst(types::I64, temp_slot(*obj));
                let a2 = fb.ins().iconst(types::I64, temp_slot(*idx));
                let a3 = fb.ins().iconst(types::I64, temp_slot(*dst));
                let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3]);
                check_prefix_status(fb, r, pctx, block_id);
            }
            Inst::OsrPoll => {
                // The fast path never OSRs out of itself (the region IS
                // the optimized code); the twin's poll is unchanged.
            }
            other => {
                return Err(CodegenError::Verify(format!(
                    "prefix block {block_id}: non-admissible inst {other:?} — plan bug"
                )));
            }
        }
        if specializable(inst).is_some() {
            site_cursor += 1;
        }
    }
    // Terminator edges.
    match &blk.term {
        Some(Terminator::Goto(t)) => {
            let target = prefix_edge_target(*t, pctx, homes)?;
            fb.ins().jump(target, &[]);
        }
        Some(Terminator::Branch(c, t, f)) => {
            // Boxed truthiness through h_truthy_bit — identical to the
            // baseline terminator arm.
            let bit_f = pctx.helpers["apjit_h_truthy_bit"];
            let a1 = fb.ins().iconst(types::I64, temp_slot(*c));
            let bit = fb.ins().call(bit_f, &[ctx_ptr, a1]);
            let bit_v = fb.inst_results(bit)[0];
            let t_clif = prefix_edge_target(*t, pctx, homes)?;
            let f_clif = prefix_edge_target(*f, pctx, homes)?;
            fb.ins().brif(bit_v, t_clif, &[], f_clif, &[]);
        }
        Some(Terminator::Return(v)) => {
            let f = pctx.helpers["apjit_h_return"];
            let a1 = fb.ins().iconst(types::I64, temp_slot(*v));
            fb.ins().call(f, &[ctx_ptr, a1]);
            let zero = fb.ins().iconst(types::I32, 0);
            fb.ins().return_(&[zero]);
        }
        Some(Terminator::Raise(v, _)) => {
            // Explicit raise: h_raise parks the instance in ctx.ret and
            // returns 1 WITHOUT pending_exc — the fast path cannot express
            // the Raised outcome, so hand off to the twin AT THIS BLOCK:
            // the twin re-runs the (idempotent) block and its h_raise,
            // exiting with the exact Raised semantics + dispatch.
            // gh #428: same host override as the baseline emitter above.
            let f = pctx.helpers[raise_helper_name()];
            let a1 = fb.ins().iconst(types::I64, temp_slot(*v));
            fb.ins().call(f, &[ctx_ptr, a1]);
            let f2 = pctx.helpers["apjit_h_set_twin_start"];
            let a = fb.ins().iconst(types::I64, block_id as i64);
            fb.ins().call(f2, &[ctx_ptr, a]);
            fb.ins().jump(pctx.tail, &[]);
        }
        other => {
            return Err(CodegenError::Verify(format!(
                "prefix block {block_id}: non-admissible terminator {other:?} — plan bug"
            )));
        }
    }
    let _ = raise_target;
    Ok(())
}

/// The CLIF target of a prefix-block edge: into the region entry → the
/// guard landing; into another prefix block → its home; anything else is
/// a plan bug (the prefix is straight-line [0, E) with all edges internal
/// or into E).
fn prefix_edge_target(
    t: crate::cfg::BlockId,
    pctx: &PrefixEmitCtx<'_>,
    homes: &HashMap<u32, Block>,
) -> Result<Block, CodegenError> {
    if t.0 == pctx.entry_block {
        return Ok(pctx.guard_landing);
    }
    if let Some(&h) = homes.get(&t.0) {
        return Ok(h);
    }
    Err(CodegenError::Verify(format!(
        "prefix edge escapes [0, E) to block {} — plan bug",
        t.0
    )))
}

/// Prefix helper-status check: 0 → continue; anything else → twin
/// CONTINUATION at the failing block (h_set_twin_start + the shared tail).
/// The twin re-runs the failing helper with exact baseline semantics —
/// including its exception dispatch (prefix blocks carry no exception
/// machinery, so the failure exits the frame exactly as tier-0 would).
fn check_prefix_status(
    fb: &mut FunctionBuilder,
    call: cranelift::codegen::ir::Inst,
    pctx: &PrefixEmitCtx<'_>,
    block_id: u32,
) {
    let status = fb.inst_results(call)[0];
    let raise_b = fb.create_block();
    let cont_b = fb.create_block();
    fb.ins().brif(status, raise_b, &[], cont_b, &[]);
    fb.switch_to_block(raise_b);
    let f = pctx.helpers["apjit_h_set_twin_start"];
    let a = fb.ins().iconst(types::I64, block_id as i64);
    fb.ins().call(f, &[pctx.ctx_ptr, a]);
    // In the tier-1 fast path the tail returns status 2 and jit_call_body
    // CALLS the twin (which reads twin_start and CONTINUES at block_id).
    // The OSR body has no such outer twin call — its in-module BASELINE is
    // the twin, and the baseline's block-0 dispatcher reads twin_start the
    // same way. The prefix's failure edge therefore jumps a tail that
    // routes the baseline dispatcher (emit_osr_prefix's dead_tail is that
    // route when a failure can actually arrive; today's admitted prefix
    // insts are infallible, so this edge stays cold).
    fb.ins().jump(pctx.tail, &[]);
    fb.switch_to_block(cont_b);
}

/// Replay the twin's deterministic name-interning walk (first-appearance
/// order of LoadGlobal/LoadAttr names over blocks in order) — the exact
/// table `name_id` builds during compile_baseline. The prefix emitter
/// indexes ctx.names (this table) with the positions computed here.
fn twin_name_table(func: &Func) -> Vec<String> {
    let mut table: Vec<String> = Vec::new();
    let mut intern = |table: &mut Vec<String>, n: &str| {
        if !table.iter().any(|x| x == n) {
            table.push(n.to_string());
        }
    };
    for b in &func.blocks {
        for i in &b.insts {
            match i {
                Inst::LoadGlobal(n, _) => intern(&mut table, n),
                Inst::LoadAttr(_, n, _) => intern(&mut table, n),
                _ => {}
            }
        }
    }
    table
}

/// The twin's name id for one name (position in the replayed table).
fn twin_name_id(func: &Func, name: &str) -> i64 {
    twin_name_table(func)
        .iter()
        .position(|n| n == name)
        .unwrap_or_else(|| panic!("name {name:?} missing from the twin name table — replay bug"))
        as i64
}

/// The twin's feedback-slot id for one inst: the count of specializable
/// insts preceding it in the deterministic (block, inst) walk — the same
/// order SlotPlan::assign and the prefix emitter's site cursor use.
fn region_site_id(func: &Func, block: u32, inst: &Inst) -> usize {
    let mut idx = 0usize;
    'outer: for (bi, b) in func.blocks.iter().enumerate() {
        for i in &b.insts {
            if bi as u32 == block && std::ptr::eq(i, inst) {
                break 'outer;
            }
            if specializable(i).is_some() {
                idx += 1;
            }
        }
    }
    idx
}

// ===========================================================================
// fused-loop emission campaign, slice 1 — TYPED OSR entry compilation
// (plans/fused-loop/CAMPAIGN.md).
//
// The boxed OSR entry (compile_osr_entry above) is a BASELINE compile: the
// OSR body runs the full boxed lowering, so a 3M-iteration while loop that
// OSRs into its body pays the boxed seam (helper call + Value clone) per op
// — the A-4 verdict's wall (a), loop shapes 22-36x behind CPython.
//
// The typed OSR entry fuses the two proven halves:
//   - the OSR ABI + transfer (osr.rs: `(ctx, buf) -> i32`, h_osr_load
//     prologue, the SAME osr::OsrPlan table), and
//   - the tier-1 typed body machinery (emit_fastpath_body's member arms:
//     entry guards, D5 register residency, native arith + per-op exactness
//     checks, write-through flush), with
//   - the BOXED BASELINE emitted INTO THE SAME CLIF FUNCTION as the deopt
//     target: a side-exit parks ctx.twin_start = fail_block (the 02.05c
//     seam, reused in-function instead of across functions) and jumps the
//     baseline's block-0 dispatcher, which continues at the failing block
//     with the flushed slot state — the deopt contract is byte-identical
//     to the boxed OSR's behavior (the boxed body simply continues the
//     same loop; values, control flow, exceptions unchanged).
//
// Admission is FAIL-CLOSED: any shape the typed plan cannot admit returns
// Err and the caller falls back to the boxed OSR entry (reported under
// APX_TIER_DEBUG). Class S untouched. APX_OSR_TYPED=0 disables the route
// at the tierup seam. Perf-mode interplay: NONE new — the body compiles
// with the same per-mode arms the tier-1 fast path uses (strict: smi
// domain + range gate, byte-exact; perf: P1 i64 domain + overflow ops).
// ===========================================================================

/// Compile a TYPED OSR entry for `func` entering at `header`. The body
/// runs the typed region machinery for the loop at `header`; every
/// side-exit continues IN THIS SAME FUNCTION through the in-module boxed
/// baseline (twin_start seam). Fails closed (caller falls back to the
/// boxed entry) when the shape admits no typed region covering the
/// header, or on any lowering error.
pub fn compile_osr_entry_typed(
    func: &Func,
    header: crate::cfg::BlockId,
    fn_key: u64,
    snapshots: &[crate::feedback::CellSnapshot],
) -> Result<OsrEntryFunc, CodegenError> {
    use crate::optimizing::plan_function;
    // ---- typed planning (fail-closed admission) ----
    // fused-loop leaf 19: the feedback snapshot slice IS carried now (the
    // mutator freezes it at request time — the same pon snapshot-at-enqueue
    // discipline compile_tier1 uses; the compiler thread owns it alone).
    // The infer walk reads the DictGet/Subscript snapshots so a mono
    // dict-int site types its dst unboxable; the region finder's admission
    // probes (mono_dict_int_site via the published slice) then admit the
    // dict-op loop body. Sites without hot snapshots stay Unknown → boxed
    // (the slice-1 pure-int-arith admission is the unchanged zero-snapshot
    // degenerate case: `infer(func, &[])`).
    let info = crate::infer::infer(func, snapshots);
    // The cold twin half of the plan is DISCARDED (the OSR body carries its
    // own in-module boxed baseline below; a separate twin JitFunc would be
    // a second code blob for nothing).
    let _twin_disposable = compile_baseline(func)?;
    let info2 = info.clone();
    // fused-loop leaf 19: publish the snapshot slice to the region
    // finder — the SAME carriage compile_tier1 uses (mono_dict_int_site
    // / mono_dict_global_site read the thread-local; without this the
    // dict-op body admission fails closed and the OSR header falls
    // back to the boxed entry, the pre-leaf-19 behavior). SCOPED (the
    // gh#404 flush-contract discipline): the thread-local is consumed
    // during plan_function only and re-armed per publish — never left
    // parked on stale slices across interleaved emissions.
    crate::region::set_region_snapshots(snapshots.to_vec());
    let plan = plan_function(func, info, _twin_disposable, true);
    crate::region::clear_region_snapshots();
    // fused-loop leaf 12 (per-header region selection): pick the region
    // CONTAINING the OSR request's header — a multi-loop function gets one
    // typed entry PER LOOP HEADER (the tierup keyspace is (fn_key, header)),
    // not just the first. The guard plan is index-aligned with regions.
    let region_idx = plan.regions.iter().position(|r| r.contains(header.0));
    let ext_region_scratch: Option<crate::region::TypedRegion>;
    let ext_guards_scratch: Option<crate::optimizing::EntryGuards>;
    let (region, guards, extended_mode) = match region_idx {
        Some(idx) => {
            ext_region_scratch = None;
            ext_guards_scratch = None;
            (
                &plan.regions[idx],
                plan.fast_path
                    .guards
                    .get(idx)
                    .ok_or(CodegenError::Unsupported("typed OSR: no guard plan"))?,
                false,
            )
        }
        None if crate::region::boxed_call_osr_enabled() => {
            // fused-loop leaf 10: the call-in-loop EXTENDED route (calls
            // stay boxed through the helper seams, loop control rides
            // typed registers). Fail-closed: any refusal here falls back
            // to the boxed OSR entry verbatim.
            let ext = crate::region::find_boxed_call_region(func, header.0).ok_or(
                CodegenError::Unsupported(
                    "typed OSR: no typed region contains the OSR header (boxed fallback)",
                ),
            )?;
            let g = crate::optimizing::plan_osr_extended_guards(func, &ext, &info2);
            ext_region_scratch = Some(ext);
            ext_guards_scratch = Some(g);
            (
                ext_region_scratch.as_ref().expect("just set"),
                ext_guards_scratch.as_ref().expect("just set"),
                true,
            )
        }
        None => {
            return Err(CodegenError::Unsupported(
                "typed OSR: no typed region contains the OSR header (boxed fallback)",
            ));
        }
    };
    // The region must CONTAIN the OSR header. Entry shapes:
    //   * entry == 0 (the slice-1 prefix-empty while shape) — the guard
    //     chain parks block 0 on failure (boxed run from the top
    //     re-derives identical values);
    //   * entry E > 0 with the PREFIX-ADMISSIBLE boxed prefix [0, E)
    //     (the leaf-5 for-head-chain shape) — the OSR prologue RUNS the
    //     prefix boxed (the same emit_prefix_block arms the tier-1 fast
    //     path uses: identical helpers, site ids, name ids — the range
    //     mint + IterNew execute exactly once per transfer), then the
    //     guard chain, then the region at E. The prefix's mint is
    //     exact-once per transfer BY CONSTRUCTION: the OSR body is entered
    //     once per poll transfer and its deopt continuations start at
    //     parked blocks PAST the prefix (never a restart).
    // Header outside the region = the loop stays boxed — fall back.
    // The typed body's ENTRY POINT (the transfer-contract fix — the
    // leaf-12 probe caught the prefix-execution route re-running pre-header
    // state on a mid-loop transfer, resetting loop-init locals and minting
    // a FRESH iterator: the s023 cursor-reset hazard, byte-WRONG):
    //   * region.entry == header → enter AT THE HEADER (exact mid-loop
    //     continuation; the buffer carries locals + live-ins for exactly
    //     this). The for-head shape (entry 1 == header 1) and leaf-12's
    //     loop-2 (entry 5 == header 5) land here — no pre-header code runs.
    //   * region.entry == 0 → enter at block 0 (the prefix-empty while
    //     shape; the init consts re-run — value-identical re-derivation
    //     for accumulator bodies, the documented leaf-2 entry-0 contract).
    // Any other shape (entry != 0 != header) refuses: entering anywhere
    // else would either re-run stateful pre-header code or skip the
    // region's entry guards.
    if region.entry.0 != 0 && region.entry.0 != header.0 {
        return Err(CodegenError::Unsupported(
            "typed OSR: region entry is neither 0 nor the OSR header (no sound entry \
             point for the transfer; boxed fallback)",
        ));
    }
    // The OSR eligibility gate is unchanged (shared table contract).
    let osr_plan = crate::osr::osr_plan_resolved(func, header).ok_or(CodegenError::Unsupported(
        "OSR: live set exceeds OSR_MAX_LIVE",
    ))?;
    if header.0 >= func.blocks.len() as u32 {
        return Err(CodegenError::Verify(format!(
            "OSR header {} out of range (blocks: {})",
            header.0,
            func.blocks.len()
        )));
    }

    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .expect("clif.rs:1300");
    flag_builder.set("is_pic", "false").expect("clif.rs:1302");
    let flags = settings::Flags::new(flag_builder);
    let isa = cranelift_native::builder()
        .map_err(|_| CodegenError::Unsupported("native ISA unavailable"))?
        .finish(flags)
        .map_err(|_| CodegenError::Unsupported("ISA finish failed"))?;

    let mut module =
        cranelift_jit::JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    for (name, ptr) in helper_symbols() {
        module.symbol(name, ptr);
    }
    let mut module = cranelift_jit::JITModule::new(module);

    // OSR ABI: (ctx, buf) -> i32 — identical to the boxed entry (the poll
    // call site cannot tell the two apart).
    let sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    let func_id = module
        .declare_function("apjit_fn_osr_typed", cranelift_module::Linkage::Local, &sig)
        .map_err(|e| CodegenError::Verify(format!("declare_function osr_typed: {e}")))?;

    let frontend_config = module.isa().frontend_config();
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(3, func_id.as_u32()),
        sig,
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let abi_entry = fb.create_block();
        fb.append_block_params_for_function_params(abi_entry);
        fb.switch_to_block(abi_entry);
        fb.seal_block(abi_entry);
        let ctx_ptr = fb.block_params(abi_entry)[0];
        let buf_ptr = fb.block_params(abi_entry)[1];

        let mut helper_refs: HashMap<&'static str, FuncRef> = HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        // Prologue: transfer load — IDENTICAL to the boxed entry (locals
        // in LocalId order, then live-ins ascending; the SAME OsrPlan).
        let mut idx = 0usize;
        for l in &osr_plan.locals {
            let f = helper_refs["apjit_h_osr_load"];
            let a1 = buf_ptr;
            let a2 = fb.ins().iconst(types::I64, idx as i64);
            let a3 = fb.ins().iconst(types::I64, l.0 as i64);
            fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
            idx += 1;
        }
        for t in &osr_plan.live_in {
            let f = helper_refs["apjit_h_osr_load"];
            let a1 = buf_ptr;
            let a2 = fb.ins().iconst(types::I64, idx as i64);
            let a3 = fb
                .ins()
                .iconst(types::I64, func.num_locals as i64 + t.0 as i64);
            fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
            idx += 1;
        }
        // Into the typed body. The body's CLIF layout entry is a FRESH
        // block (not the ABI entry): the guard chain + region + deopt tail
        // emit into it and it is jumped from here.
        let typed_entry = fb.create_block();

        // ---- the in-module boxed baseline (the deopt target) ----
        // Created BEFORE the typed body so the tail can jump its block 0
        // (the twin_start dispatcher). emit_cfg_with_osr runs with
        // osr_fn_key = 0 (polls disabled — the baseline continuation never
        // re-OSRs, identical to the boxed entry's body discipline). Name
        // table: twin_name_table order, the same first-appearance walk the
        // tier-0 frame's own table was built with — the embedded name ids
        // resolve identically inside the calling frame's ctx.names.
        let mut baseline_blocks = Vec::with_capacity(func.blocks.len());
        for _ in 0..func.blocks.len() {
            baseline_blocks.push(fb.create_block());
        }
        let baseline_dispatch = baseline_blocks[0];

        // ---- the typed body ----
        // ABI entry → typed body: emit the jump BEFORE the body (the
        // prologue block must be TERMINATED before any switch_to_block —
        // Cranelift's fill check fires on a pristine-unterminated
        // current block otherwise).
        fb.ins().jump(typed_entry, &[]);
        // The per-EMIT SSA temp map guard (the 02.05d discipline
        // emit_typed_fastpath runs at its top): compile_osr_entry_typed
        // runs on the COMPILER THREAD interleaved with tier-1 fast-path
        // emissions — a stale entry from another function's in-progress
        // or completed fast-path emit would be read by THIS body's
        // typed member arms (same temp id = silent WRONG VALUE; the
        // load panics "undefined SSA temp" when the ids do not
        // collide). Clear at the top of the OSR body emit too.
        ssa_temps::clear();
        emit_typed_osr_body(
            &mut fb,
            typed_entry,
            func,
            region,
            guards,
            header,
            baseline_dispatch,
            ctx_ptr,
            &helper_refs,
            fn_key,
            &baseline_blocks,
            extended_mode,
        )?;

        let osr_name_table: Vec<String> = twin_name_table(func);
        let mut site_counter = SiteCounter {
            idx: 0,
            plan: &SlotPlan::assign(func),
        };
        let mut emit_state = EmitState {
            name_table: Box::leak(Box::new(osr_name_table)),
            site_counter: &mut site_counter,
            aot_object_emit: false,
        };
        emit_cfg_with_osr(
            &mut fb,
            func,
            &mut baseline_blocks,
            ctx_ptr,
            &mut module,
            &helper_refs,
            &mut emit_state,
            0,
            &mut 0usize,
        )?;
        fb.seal_all_blocks();
        fb.finalize(frontend_config);
    }
    if let Err(e) = module.define_function(func_id, &mut ctx) {
        let detail = match &e {
            cranelift_module::ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        return Err(CodegenError::Verify(format!("define osr_typed: {detail}")));
    }
    module
        .finalize_definitions()
        .map_err(|e| CodegenError::Verify(format!("finalize osr_typed: {e}")))?;
    let ptr = module.get_finalized_function(func_id);
    Ok(OsrEntryFunc {
        ptr,
        header,
        _blob: module,
    })
}

/// fused-loop leaf 10: the SlotPlan site id of one inst — the count of
/// `specializable` insts preceding it in the full-function walk (the SAME
/// deterministic order SlotPlan::assign and the baseline's EmitState walk
/// use), so the typed body's boxed helper calls key the SAME feedback
/// cells the in-module baseline's arms will record/consume.
fn site_id_of(func: &Func, block: u32, inst: &Inst) -> usize {
    let mut idx = 0usize;
    'outer: for (bi, b) in func.blocks.iter().enumerate() {
        for i in &b.insts {
            if bi as u32 == block && std::ptr::eq(i, inst) {
                break 'outer;
            }
            if specializable(i).is_some() {
                idx += 1;
            }
        }
    }
    idx
}

/// The typed OSR body: guard chain + region members + the shared deopt
/// tail that jumps the in-module baseline dispatcher. This is the
/// emit_fastpath_body structure narrowed to the OSR shape: no prefix
/// (region entry == 0 enforced at admission), no exit landings, no
/// IterNext head split, no DictGet fusion (slice-1 admission: the finder
/// with no snapshots admits only pure int-arith blocks; the member arms
/// for those shapes are exactly the ones the tier-1 fast path runs). The
/// deopt tail jumps `baseline_entry` (the boxed baseline's block-0 CLIF
/// block) instead of returning status 2 — the continuation stays INSIDE
/// the OSR entry frame, which is what makes this a fused single function.
#[allow(clippy::too_many_arguments)]
fn emit_typed_osr_body(
    fb: &mut FunctionBuilder,
    typed_entry: Block,
    func: &Func,
    region: &crate::region::TypedRegion,
    guards: &crate::optimizing::EntryGuards,
    header: crate::cfg::BlockId,
    baseline_dispatch: Block,
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
    fn_key: u64,
    baseline_blocks: &[Block],
    extended_mode: bool,
) -> Result<(), CodegenError> {
    let i32_t = types::I32;
    // D5 resident homes (identical to the tier-1 fast path).
    let mut resident_homes: HashMap<u32, cranelift::codegen::ir::StackSlot> = HashMap::new();
    for &s in &guards.resident_slots {
        let home = fb.create_sized_stack_slot(cranelift::codegen::ir::StackSlotData::new(
            cranelift::codegen::ir::StackSlotKind::ExplicitSlot,
            8,
            3,
        ));
        resident_homes.insert(s, home);
    }
    let flush_ctx = FlushCtx {
        slots: &guards.resident_slots,
        homes: &resident_homes,
    };
    // The ENTRY-CHAIN flush context: EMPTY. At guard-chain failure no
    // register has mutated anything — the ctx slots hold the EXACT
    // transfer state (h_osr_load wrote them; the prefix is never re-run),
    // which is precisely what the baseline continuation at the header
    // needs. Flushing the (unestablished) homes here would corrupt the
    // slots with stack garbage (the widen 2^59 deopt corrupted acc/j —
    // the root cause of the leaf-12 diverge probe). Mid-REGION failures
    // keep the full flush_ctx (registers hold live values there).
    let entry_flush_ctx = FlushCtx {
        slots: &[],
        homes: &resident_homes,
    };
    let member: HashMap<u32, Block> = region
        .blocks
        .iter()
        .map(|&b| (b, fb.create_block()))
        .collect();
    // fused-loop leaf 5: the split For-head's state (mirrors
    // emit_fastpath_body's head_* locals — ONE split per region, a second
    // is a finder bug). The slow-class block is filled after the member
    // loop (it needs the head's Branch targets).
    let mut osr_head_rest: Option<Block> = None;
    let mut osr_head_slow: Option<Block> = None;
    let mut osr_head_st_t: Option<crate::cfg::TempId> = None;
    let mut osr_head_ret: Option<Value> = None;
    let mut osr_head_block: Option<u32> = None;
    // The shared deopt tail: flush resident registers (guard_or_cont
    // already emitted the flush edges; this tail is for the guard CHAIN's
    // funnel) — parks twin_start = 0 (baseline runs FROM THE TOP: at OSR
    // entry the transfer state IS the loop header's state, so a guard
    // failure at the chain must re-run from the function top like the
    // boxed entry would... NO: it must continue at the HEADER, which is
    // what twin_start = header parks. The baseline's block-0 dispatcher
    // then jumps the header block with the transferred slot state — the
    // boxed-OSR-equivalent continuation).
    let deopt_tail = fb.create_block();
    fb.switch_to_block(typed_entry);
    // Entry guard chain (mode-selective, identical helpers to tier-1).
    // Dict slots first (none in the slice-1 admission, but the chain is
    // shape-identical so a future admission slice keeps one code path).
    for slot in &guards.dict_slots {
        let f = helpers["apjit_h_slot_dict_v"];
        let a = fb.ins().iconst(types::I64, *slot as i64);
        let call = fb.ins().call(f, &[ctx_ptr, a]);
        let v = fb.inst_results(call)[0];
        let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
        guard_or_cont(
            fb,
            bad,
            deopt_tail,
            ctx_ptr,
            helpers,
            header_cont_block(region, header),
            &entry_flush_ctx,
        );
    }
    let entry_load_helper = if crate::perf_mode_flags::enabled() {
        "apjit_h_slot_i64_v"
    } else {
        "apjit_h_slot_smi_v"
    };
    for slot in &guards.guarded_slots {
        let f = helpers[entry_load_helper];
        let a = fb.ins().iconst(types::I64, *slot as i64);
        let call = fb.ins().call(f, &[ctx_ptr, a]);
        let v = fb.inst_results(call)[0];
        let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
        guard_or_cont(
            fb,
            bad,
            deopt_tail,
            ctx_ptr,
            helpers,
            header_cont_block(region, header),
            &entry_flush_ctx,
        );
        if let Some(&home) = resident_homes.get(slot) {
            let addr = fb.ins().stack_addr(types::I64, home, 0);
            let flags = cranelift::codegen::ir::MemFlagsData::new();
            fb.ins().store(flags, v, addr, 0);
        }
    }
    // Entry-UNDEFINED resident slots (the For-target shape): no slot data
    // exists at transfer time — park None-equivalent zeros in their homes
    // so a spurious pre-store load reads a defined (never-observed) value.
    for &s in &guards.entry_undefined_slots {
        if let Some(&home) = resident_homes.get(&s) {
            let addr = fb.ins().stack_addr(types::I64, home, 0);
            let flags = cranelift::codegen::ir::MemFlagsData::new();
            let zero = fb.ins().iconst(types::I64, 0);
            fb.ins().store(flags, zero, addr, 0);
        }
    }
    // gh #412 (the warm-widen SEED-LOCAL break): a transfer whose header is
    // INSIDE the region but != its entry (the while shape: init block 0,
    // header cond block 1) must NOT enter at block 0 — block 0 re-runs the
    // loop-init stores (j = 0) and RESETS loop-carried state mid-loop while
    // every accumulator the body ADDS onto keeps its transferred value (the
    // observed wrong sums: full-loop re-run stacked on the boxed prefix).
    // The old "value-identical re-derivation" entry-0 contract holds only
    // when the inits OVERWRITE all loop-carried state (intsum's total = 0);
    // it silently corrupts any shape whose loop accumulates onto state born
    // BEFORE the loop (an argument-seeded `acc`). So: header != entry →
    // enter at THE HEADER (the iteration boundary the buffer transferred
    // for — the header re-derives its own branch condition from the locals)
    // and establish every resident home from the ctx slots HERE: the
    // h_osr_load prologue already wrote the exact transferred values into
    // the slots, so the raw load is the truth; guarded slots were just
    // loaded (their homes are parked by the chain above), the rest are
    // region-written locals (j) whose loads must read the transferred
    // value. Strict mode uses the smi-only loader: a banded-out mid-loop
    // local deopts to the twin (which recomputes boxed from the same slot —
    // exact); perf mode uses the widened i64 loader (P1 domain).
    if header.0 != region.entry.0 {
        let home_helper = if crate::perf_mode_flags::enabled() {
            "apjit_h_slot_i64_v"
        } else {
            "apjit_h_slot_smi_v"
        };
        for &s in &guards.resident_slots {
            if guards.entry_undefined_slots.contains(&s) {
                continue; // zeros parked above — no slot data exists
            }
            if let Some(&home) = resident_homes.get(&s) {
                let f = helpers[home_helper];
                let a = fb.ins().iconst(types::I64, s as i64);
                let call = fb.ins().call(f, &[ctx_ptr, a]);
                let v = fb.inst_results(call)[0];
                let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
                guard_or_cont(
                    fb,
                    bad,
                    deopt_tail,
                    ctx_ptr,
                    helpers,
                    header_cont_block(region, header),
                    &entry_flush_ctx,
                );
                let addr = fb.ins().stack_addr(types::I64, home, 0);
                let flags = cranelift::codegen::ir::MemFlagsData::new();
                fb.ins().store(flags, v, addr, 0);
            }
        }
        fb.ins().jump(member[&header.0], &[]);
    } else {
        fb.ins().jump(member[&region.entry.0], &[]);
    }

    // ---- member blocks ----
    // fused-loop leaf 10: the extended (boxed-call) per-block mode. The
    // HEADER block keeps the typed arms (raw-register compare + branch);
    // every OTHER member block routes ALL its insts through the boxed
    // slot-helper arms below (exact boxed semantics, no raw registers, no
    // restart edges). Body blocks are Goto-only by admission, so the
    // Branch arm never runs in a boxed block — the SSA condition map stays
    // valid for every Branch emitted (header-typed defs only).
    for &b in &region.blocks {
        let blk = &func.blocks[b as usize];
        fb.switch_to_block(member[&b]);
        let ext_boxed = extended_mode && b != header.0;
        for inst in &blk.insts {
            // fused-loop leaf 10: the extended BODY arms. Every helper
            // here is an EXISTING boxed face the baseline twin runs —
            // byte-identical semantics by construction. Failure edges
            // return status 1 (the OSR frame boundary propagates the
            // parked exception; the leaf-5 head-split EXC arm shape) —
            // NO restart edge exists after a call executed.
            if ext_boxed {
                match inst {
                    Inst::OsrPoll => {
                        // The region IS the optimized code; the poll
                        // no-ops (the lldb-proven constraint: no
                        // per-back-edge re-entry).
                    }
                    Inst::LoadLocal(src, dst) => {
                        // Slot convention (the baseline arms / Risk-5):
                        // a LOCAL slot is LocalId.0 raw; a TEMP slot is
                        // num_locals + TempId.0. src is the LOCAL, dst
                        // the TEMP.
                        let f = helpers["apjit_h_load_local"];
                        let a1 = fb.ins().iconst(types::I64, src.0 as i64);
                        let a2 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + dst.0) as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        check_status(fb, r, None);
                    }
                    Inst::StoreLocal(src, dst) => {
                        let f = helpers["apjit_h_store_local"];
                        let a1 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + src.0) as i64);
                        let a2 = fb.ins().iconst(types::I64, dst.0 as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        let _ = r; // infallible
                    }
                    Inst::Const(ConstValue::Int(v), dst) => {
                        let f = helpers["apjit_h_const_int"];
                        let a1 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + dst.0) as i64);
                        let a2 = fb.ins().iconst(types::I64, *v);
                        let r = fb.ins().call(f, &[ctx_ptr, a1, a2]);
                        let _ = r; // infallible
                    }
                    Inst::LoadGlobal(name, dst) => {
                        let site_id = site_id_of(func, b, inst);
                        let f = helpers["apjit_h_load_global"];
                        let name_idx = twin_name_table(func)
                            .iter()
                            .position(|n| n == name)
                            .ok_or_else(|| {
                                CodegenError::Verify(format!(
                                    "leaf-10 LoadGlobal {name:?} missing from the name table — emit bug"
                                ))
                            })? as i64;
                        let a0 = fb.ins().iconst(types::I64, site_id as i64);
                        let a1 = fb.ins().iconst(types::I64, name_idx);
                        let a2 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + dst.0) as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2]);
                        check_status(fb, r, None);
                    }
                    Inst::Call(callee, args, dst) => {
                        let site_id = site_id_of(func, b, inst);
                        let stage = helpers["apjit_h_stage_arg"];
                        let arg_start = ARG_AREA_BASE + arg_area_reserve();
                        for (k, a) in args.iter().enumerate() {
                            let a1 = fb.ins().iconst(types::I64, (arg_start as usize + k) as i64);
                            let a2 = fb.ins().iconst(types::I64, (func.num_locals + a.0) as i64);
                            fb.ins().call(stage, &[ctx_ptr, a1, a2]);
                        }
                        // fused-loop leaf 18: the MONO-CALL arm. When the
                        // site's feedback snapshot admits (Mono(Func, _) —
                        // region::mono_call_site; the kill switch
                        // APX_OSR_MONO_CALL=0 refuses inside that probe),
                        // emit apjit_h_call_mono instead of the plain
                        // boxed face. The helper re-checks the callee's
                        // kind per call and bails to the EXACT h_call
                        // route on any edge the plain route would serve
                        // (non-def callee, kwargs-bearing shapes never
                        // lower here, exceptions) — so the arm is sound
                        // under post-compile polymorphism and the boxed
                        // face stays the twin. Same slot ids, same
                        // staging discipline: the arg area and the site
                        // id are IDENTICAL to the h_call emission (the
                        // feedback cells stay aligned either way).
                        let mono = crate::region::mono_call_site(func, inst);
                        if std::env::var("APX_MONO_CALLDBG").is_ok() {
                            eprintln!("[MONO-CALL] site {} mono={}", site_id, mono);
                        }
                        let f = if mono {
                            helpers["apjit_h_call_mono"]
                        } else {
                            helpers["apjit_h_call"]
                        };
                        let a0 = fb.ins().iconst(types::I64, site_id as i64);
                        let a1 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + callee.0) as i64);
                        let a2 = fb.ins().iconst(types::I64, arg_start);
                        let a3 = fb.ins().iconst(types::I64, args.len() as i64);
                        let a4 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + dst.0) as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                        check_status(fb, r, None);
                    }
                    Inst::BinOp(op, a, b2, dst) | Inst::AugOp(op, a, b2, dst) => {
                        let (site, f) = if matches!(inst, Inst::BinOp(..)) {
                            (site_id_of(func, b, inst), helpers["apjit_h_binop"])
                        } else {
                            (site_id_of(func, b, inst), helpers["apjit_h_augop"])
                        };
                        let a0 = fb.ins().iconst(types::I64, site as i64);
                        let a1 = fb.ins().iconst(types::I64, op_code(*op));
                        let a2 = fb.ins().iconst(types::I64, (func.num_locals + a.0) as i64);
                        let a3 = fb.ins().iconst(types::I64, (func.num_locals + b2.0) as i64);
                        let a4 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + dst.0) as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4]);
                        check_status(fb, r, None);
                    }
                    // fused-loop leaf 19 (the dictget typed-dict-arm verdict):
                    // the bare `d.get(k[, dv])` desugar rides the extended
                    // body as the BOXED baseline seam h_dict_get — the EXACT
                    // face the boxed OSR entry's body runs (same helper, same
                    // slot ids via site_id_of, so the feedback cells record
                    // identically). No typed dict value-lane here on purpose:
                    // the EXTENDED route's contract is boxed body arms + typed
                    // loop control (the leaf-10 design criterion), which keeps
                    // get semantics (default/None miss answers) exact without
                    // the sentinel-side-exit ladder the typed value seam
                    // needs. The slot layout: h_dict_get(slot, obj, k, dv,
                    // has_dv, dst); the 1-arg shape passes the dst slot as
                    // the unused dv scratch (the same convention the baseline
                    // arm uses).
                    Inst::DictGet(o, k, dv, dst) => {
                        let site = site_id_of(func, b, inst);
                        let f = helpers["apjit_h_dict_get"];
                        let a0 = fb.ins().iconst(types::I64, site as i64);
                        let a1 = fb.ins().iconst(types::I64, (func.num_locals + o.0) as i64);
                        let a2 = fb.ins().iconst(types::I64, (func.num_locals + k.0) as i64);
                        let a3 = fb.ins().iconst(
                            types::I64,
                            match dv {
                                Some(dv) => (func.num_locals + dv.0) as i64,
                                None => (func.num_locals + dst.0) as i64,
                            },
                        );
                        let a4 = fb.ins().iconst(types::I64, i64::from(dv.is_some()));
                        let a5 = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + dst.0) as i64);
                        let r = fb.ins().call(f, &[ctx_ptr, a0, a1, a2, a3, a4, a5]);
                        check_status(fb, r, None);
                    }
                    other => {
                        return Err(CodegenError::Verify(format!(
                            "leaf-10 extended body contains non-admitted inst {other:?} — finder bug"
                        )));
                    }
                }
                continue;
            }
            match inst {
                Inst::OsrPoll => {
                    // The region IS the optimized code; the poll no-ops
                    // (identical to the tier-1 fast path's rule).
                }
                Inst::Const(ConstValue::Int(v), dst) => {
                    let v = fb.ins().iconst(types::I64, *v);
                    store_ssa_temp(dst.0, v);
                }
                Inst::LoadLocal(src, dst) => {
                    if resident_homes.contains_key(&src.0) {
                        let home = resident_homes[&src.0];
                        let addr = fb.ins().stack_addr(types::I64, home, 0);
                        let flags = cranelift::codegen::ir::MemFlagsData::new();
                        let v = fb.ins().load(types::I64, flags, addr, 0);
                        store_ssa_temp(dst.0, v);
                        continue;
                    }
                    let load_helper = if crate::perf_mode_flags::enabled() {
                        "apjit_h_slot_i64_v"
                    } else {
                        "apjit_h_slot_smi_v"
                    };
                    let f = helpers[load_helper];
                    let a = fb.ins().iconst(types::I64, src.0 as i64);
                    let call = fb.ins().call(f, &[ctx_ptr, a]);
                    let v = fb.inst_results(call)[0];
                    let bad = fb.ins().icmp_imm_s(IntCC::Equal, v, GUARD_FAIL_SENTINEL);
                    guard_or_cont(fb, bad, deopt_tail, ctx_ptr, helpers, b, &flush_ctx);
                    store_ssa_temp(dst.0, v);
                }
                Inst::StoreLocal(src, dst) => {
                    if resident_homes.contains_key(&dst.0) {
                        let home = resident_homes[&dst.0];
                        let v = load_ssa_temp(src.0);
                        let addr = fb.ins().stack_addr(types::I64, home, 0);
                        let flags = cranelift::codegen::ir::MemFlagsData::new();
                        fb.ins().store(flags, v, addr, 0);
                        store_ssa_temp(dst.0, v);
                        continue;
                    }
                    let v = load_ssa_temp(src.0);
                    let f = helpers["apjit_h_store_smi"];
                    let a = fb.ins().iconst(types::I64, dst.0 as i64);
                    fb.ins().call(f, &[ctx_ptr, a, v]);
                }
                Inst::BinOp(op, a, b2, dst) | Inst::AugOp(op, a, b2, dst) => {
                    emit_typed_binop(
                        fb, *op, a.0, b2.0, dst.0, ctx_ptr, helpers, deopt_tail, b, &flush_ctx,
                    );
                }
                Inst::Compare(cop, a, b2, dst) => {
                    let va = load_ssa_temp(a.0);
                    let vb = load_ssa_temp(b2.0);
                    let cc = cmp_cc(*cop);
                    let bit = fb.ins().icmp(cc, va, vb);
                    let wide = fb.ins().uextend(types::I64, bit);
                    store_ssa_temp(dst.0, wide);
                }
                Inst::Truthy(a, dst) => {
                    let v = load_ssa_temp(a.0);
                    let bit = fb.ins().icmp_imm_s(IntCC::NotEqual, v, 0);
                    let wide = fb.ins().uextend(types::I64, bit);
                    store_ssa_temp(dst.0, wide);
                }
                // fused-loop leaf 5 (for-loop OSR heads): the for-shape's
                // region member is the HEAD block (OsrPoll + IterNext — the
                // fixed desugar shape the finder's for_head_chain rule
                // admits). The head rides the SAME typed seam the tier-1
                // fast path uses (h_iter_next_t): the raw classification
                // splits the block — fast (raw smi produced) → the rest of
                // the head (the st Branch, resolved to member/baseline
                // targets after the member loop); slow → the classification
                // block (EXC → status 1; EXH → the exhausted branch edge;
                // SENTINEL → boxed truthy(st) branch). Write-through
                // contract identical to the tier-1 head split (the helper
                // writes dst/st slots; the fast edge re-parks both in SSA).
                Inst::IterNext(it, val_t, st_t) => {
                    let f = helpers["apjit_h_iter_next_t"];
                    let a1 = fb.ins().iconst(types::I64, (func.num_locals + it.0) as i64);
                    let a2 = fb
                        .ins()
                        .iconst(types::I64, (func.num_locals + val_t.0) as i64);
                    let a3 = fb
                        .ins()
                        .iconst(types::I64, (func.num_locals + st_t.0) as i64);
                    let call = fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
                    let r = fb.inst_results(call)[0];
                    let exc_bit = fb.ins().iconst(types::I64, rt::ITER_EXC_BIT);
                    let exh_bit = fb.ins().iconst(types::I64, rt::ITER_EXH_BIT);
                    let has_exc = fb.ins().band(r, exc_bit);
                    let has_exh = fb.ins().band(r, exh_bit);
                    let sign = fb.ins().sshr_imm(r, 63);
                    let neg1 = fb.ins().iconst(types::I64, -1);
                    let has_sent = fb.ins().band(sign, neg1);
                    let slow_a = fb.ins().bor(has_exc, has_exh);
                    let slow_bits = fb.ins().bor(slow_a, has_sent);
                    let slow = fb.ins().icmp_imm_s(IntCC::NotEqual, slow_bits, 0);
                    let slow_b = fb.create_block();
                    let fast_b = fb.create_block();
                    fb.ins().brif(slow, slow_b, &[], fast_b, &[]);
                    // --- fast edge: raw smi produced ---
                    fb.switch_to_block(fast_b);
                    let zero_v = fb.ins().iconst(types::I64, 0);
                    store_ssa_temp(st_t.0, zero_v);
                    store_ssa_temp(val_t.0, r);
                    // gh #415 (fix/415-reosr-dict) — THE TRANSFER-POINT STORE
                    // LOSS, fixed byte-exact: on the EXTENDED route the
                    // header's Branch (emitted below, into fast_b) can target
                    // a NON-member block — the in-module BASELINE copy (the
                    // leaf-10 whitelist does not admit the loop body's
                    // StoreSubscript, so the build-shape region is
                    // header-only and member_target routes the body edge to
                    // baseline_blocks[body]). The baseline body re-loads the
                    // loop variable from its CTX SLOT — but the raw seam's
                    // contract drops the boxed val/st slot writes (the raw
                    // smi lives in SSA only), so the slot holds the PREVIOUS
                    // element. The baseline body then stored d[ks[i-1]] = ks[i-1]
                    // (a silent no-op overwrite) while element i was consumed
                    // and never stored: exactly ONE key lost per OSR'd loop,
                    // at the transfer point (the gh #415 '3000 2999' repro).
                    // Fix: on the extended route, write the produced value
                    // AND st through h_store_smi (the boxed write-through the
                    // non-raw h_iter_next face always performs) so ANY
                    // baseline continuation sees the exact slot state. The
                    // pure-typed route (all-member region) reads SSA and
                    // ignores the slots, so the extra stores are dead there —
                    // gated on extended_mode to keep the leaf-5/12 shapes'
                    // hot path free of the two boxed stores. h_store_smi is
                    // exact for every raw value the fast edge can carry
                    // (bits 0..60 smi — the canonical from_i64 mint).
                    if extended_mode {
                        let fs = helpers["apjit_h_store_smi"];
                        let sv = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + val_t.0) as i64);
                        fb.ins().call(fs, &[ctx_ptr, sv, r]);
                        let ss = fb
                            .ins()
                            .iconst(types::I64, (func.num_locals + st_t.0) as i64);
                        fb.ins().call(fs, &[ctx_ptr, ss, zero_v]);
                    }
                    if osr_head_rest.is_some() {
                        return Err(CodegenError::Verify(
                            "typed OSR region contains TWO IterNext head splits — finder bug"
                                .to_string(),
                        ));
                    }
                    osr_head_rest = Some(fast_b);
                    osr_head_slow = Some(slow_b);
                    osr_head_st_t = Some(*st_t);
                    osr_head_ret = Some(r);
                    osr_head_block = Some(b);
                }
                other => {
                    return Err(CodegenError::Verify(format!(
                        "typed OSR region contains non-admitted inst {other:?} — finder bug"
                    )))
                }
            }
        }
        // Terminator edges.
        // The split For-head's remainder (the st Branch) emitted into
        // fast_b — its BRANCH edge resolves member/baseline targets here,
        // after the full member map exists (a produced edge can target a
        // later member block).
        let member_target = |t: u32| -> Block {
            if member.contains_key(&t) {
                member[&t]
            } else {
                baseline_blocks[t as usize]
            }
        };
        // The split head: the cursor is ALREADY in fast_b (the IterNext
        // arm left it there — switch_to_block on the current partial
        // block would trap), so no re-switch. Non-head members: the
        // cursor is already in member[&b] (the loop-top switch above) —
        // equally no re-switch. take() only consumes the split marker.
        let _ = osr_head_rest.take();
        match &blk.term {
            Some(Terminator::Goto(t)) => {
                fb.ins().jump(member_target(t.0), &[]);
            }
            Some(Terminator::Branch(c, t, f)) => {
                let bit = load_ssa_temp(c.0);
                let t_clif = member_target(t.0);
                let f_clif = member_target(f.0);
                fb.ins().brif(bit, t_clif, &[], f_clif, &[]);
            }
            Some(Terminator::Return(v)) => {
                // Flush residents (the boxed caller may read the frame's
                // locals — the tier-1 Return contract, verbatim).
                {
                    let flags = cranelift::codegen::ir::MemFlagsData::new();
                    for &s in flush_ctx.slots {
                        let Some(&home) = flush_ctx.homes.get(&s) else {
                            continue;
                        };
                        let addr = fb.ins().stack_addr(types::I64, home, 0);
                        let fv = fb.ins().load(types::I64, flags, addr, 0);
                        let f = helpers["apjit_h_store_smi"];
                        let a = fb.ins().iconst(types::I64, s as i64);
                        fb.ins().call(f, &[ctx_ptr, a, fv]);
                    }
                }
                let val = load_ssa_temp(v.0);
                let f = helpers["apjit_h_return_smi"];
                fb.ins().call(f, &[ctx_ptr, val]);
                let zero = fb.ins().iconst(i32_t, 0);
                fb.ins().return_(&[zero]);
            }
            other => {
                return Err(CodegenError::Verify(format!(
                    "typed OSR region terminator {other:?} — finder bug"
                )))
            }
        }
    }
    // fused-loop leaf 5: the split For-head's SLOW-class block, byte-shape
    // identical to the tier-1 fast path's (clif.rs emit_fastpath_body):
    // EXC → return status 1 (already parked — exact propagation);
    // EXH → the head's own st Branch exhausted edge (baseline copy);
    // SENTINEL → boxed truthy(st): exhausted → baseline exit edge;
    // produced → deopt continuation AT THE BODY BLOCK (baseline copy —
    // the step consumed exactly one element; a restart would re-iterate).
    // The pre-jump resident flush is the tier-1 contract verbatim.
    if let (Some(slow_b), Some(st_t), Some(r), Some(hb)) =
        (osr_head_slow, osr_head_st_t, osr_head_ret, osr_head_block)
    {
        if let Some(Terminator::Branch(_, exhausted_t, produced_f)) =
            func.blocks[hb as usize].term.clone()
        {
            fb.switch_to_block(slow_b);
            // 1. exception parked? → status 1 (no continuation, no re-step).
            let exc_bit = fb.ins().iconst(types::I64, rt::ITER_EXC_BIT);
            let has_exc = fb.ins().band(r, exc_bit);
            let exc_b = fb.create_block();
            let next1 = fb.create_block();
            fb.ins().brif(has_exc, exc_b, &[], next1, &[]);
            fb.switch_to_block(exc_b);
            let one = fb.ins().iconst(i32_t, 1);
            fb.ins().return_(&[one]);
            // 2. exhausted (ITER_EXH_BIT)? → the st Branch's exhausted
            //    edge (the helper wrote st == True). The exhausted target
            //    is OUTSIDE the region (the else/after block) by the
            //    desugar's shape → the baseline's copy of it, with the
            //    slots the helper just wrote (st True) and the flush
            //    below serving the residents.
            fb.switch_to_block(next1);
            let exh_bit = fb.ins().iconst(types::I64, rt::ITER_EXH_BIT);
            let has_exh = fb.ins().band(r, exh_bit);
            let exh_b = fb.create_block();
            let next2 = fb.create_block();
            fb.ins().brif(has_exh, exh_b, &[], next2, &[]);
            fb.switch_to_block(exh_b);
            {
                let flags = cranelift::codegen::ir::MemFlagsData::new();
                for &s in flush_ctx.slots {
                    let Some(&home) = flush_ctx.homes.get(&s) else {
                        continue;
                    };
                    let addr = fb.ins().stack_addr(types::I64, home, 0);
                    let fv = fb.ins().load(types::I64, flags, addr, 0);
                    let f = helpers["apjit_h_store_smi"];
                    let a = fb.ins().iconst(types::I64, s as i64);
                    fb.ins().call(f, &[ctx_ptr, a, fv]);
                }
            }
            let exhausted_clif =
                member_target_block(region, &member, baseline_blocks, exhausted_t.0);
            fb.ins().jump(exhausted_clif, &[]);
            // 3. sentinel (sign bit): a NON-smi value was produced. The
            //    slots are already correct — branch BOXED on truthy(st).
            fb.switch_to_block(next2);
            let f = helpers["apjit_h_truthy_bit"];
            let a1 = fb
                .ins()
                .iconst(types::I64, (func.num_locals + st_t.0) as i64);
            let call = fb.ins().call(f, &[ctx_ptr, a1]);
            let bit_v = fb.inst_results(call)[0];
            let cont_b = fb.create_block();
            fb.ins().brif(bit_v, exhausted_clif, &[], cont_b, &[]);
            fb.switch_to_block(cont_b);
            // produced: flush residents, park the body block, deopt —
            // the baseline continues AT THE BODY BLOCK (never a restart:
            // the step already consumed exactly one element; the tier-1
            // twin-start seam contract, reused in-function).
            {
                let flags = cranelift::codegen::ir::MemFlagsData::new();
                for &s in flush_ctx.slots {
                    let Some(&home) = flush_ctx.homes.get(&s) else {
                        continue;
                    };
                    let addr = fb.ins().stack_addr(types::I64, home, 0);
                    let fv = fb.ins().load(types::I64, flags, addr, 0);
                    let f = helpers["apjit_h_store_smi"];
                    let a = fb.ins().iconst(types::I64, s as i64);
                    fb.ins().call(f, &[ctx_ptr, a, fv]);
                }
            }
            let f = helpers["apjit_h_set_twin_start"];
            let a = fb.ins().iconst(types::I64, produced_f.0 as i64);
            fb.ins().call(f, &[ctx_ptr, a]);
            fb.ins().jump(baseline_dispatch, &[]);
        } else {
            return Err(CodegenError::Verify(
                "split For-head block does not end in a Branch — finder bug".to_string(),
            ));
        }
    }
    // The deopt tail: jump the in-module baseline dispatcher. Every
    // arrival here already flushed the resident registers and parked
    // twin_start (guard_or_cont's fail edges: mid-region side-exits park
    // the failing block; the guard-chain failures park cfg block 0 — the
    // dispatcher routes to the parked block with the flushed slot state;
    // twin_start == 0 falls through into baseline block 0's own body, the
    // boxed-OSR-equivalent run from the top). No deopt thrash note in
    // slice 1 (leaf 4 wires it): an OSR body deopts at most once per
    // transfer, then the baseline runs the loop to completion with polls
    // disabled.
    fb.switch_to_block(deopt_tail);
    // Leaf 4 (fused-loop): the thrash note. Every arrival here is ONE deopt
    // of THIS typed OSR body (a guard/exactness edge the typed machinery
    // refused). h_deopt_note counts the side-exit into the per-function
    // deopt machine (deopt.rs): a body that guard-fails on EVERY transfer
    // accumulates notes, drops to Deferred, and finally pins Disabled —
    // the tierup/registry consults that state and stops handing out the
    // entry, so the shape stays boxed instead of paying transfer+guard per
    // re-entry. The baseline continuation below is unchanged (the note is
    // advisory: fail-open — a lost note costs one epoch of delay, never a
    // wrong value). APX_OSR_TYPED=0 disables the whole route upstream, so
    // no separate kill switch is needed here.
    {
        let f = helpers["apjit_h_deopt_note"];
        let a = fb.ins().iconst(types::I64, fn_key.max(0) as i64);
        fb.ins().call(f, &[ctx_ptr, a]);
    }
    fb.ins().jump(baseline_dispatch, &[]);
    Ok(())
}

/// The cfg block id the guard CHAIN parks on failure: block 0 for the
/// slice-1 admission (region entry == 0 — the dispatcher falls through
/// into baseline block 0's own body, running the boxed loop from the top
/// with the transferred slot state, which re-derives identical values),
/// else the header itself.
fn header_cont_block(_region: &crate::region::TypedRegion, header: crate::cfg::BlockId) -> u32 {
    // Admission guarantees region.entry == header: a guard-chain failure
    // continues at THE HEADER (the transferred slot state is exact there —
    // the transfer delivered the true mid-loop values; no prefix re-run
    // exists to restore from). Header 0 parks 0 (the dispatcher's
    // fall-through arm = run from the top = block 0 = the header).
    header.0
}

/// fused-loop leaf 5: the CLIF block for one cfg block id as seen from the
/// typed OSR body — the member copy when `t` is in the region, else the
/// in-module baseline's copy (the deopt target; identical convention to
/// the member-terminator `member_target` closure above).
fn member_target_block(
    region: &crate::region::TypedRegion,
    member: &HashMap<u32, Block>,
    baseline_blocks: &[Block],
    t: u32,
) -> Block {
    // The head's Branch targets CAN be members: the desugar's else/after
    // block (empty, a Goto fallthrough) rides the finder's maximal
    // eligible stretch (e.g. the range shape's block 4 → Goto return).
    // Member target → the member copy; otherwise the in-module baseline.
    if region.contains(t) {
        return member[&t];
    }
    baseline_blocks[t as usize]
}

//
// The OSR entry is a BASELINE compile of the SAME cfg::Func in the OSR
// ABI: `(ctx: *mut ExecCtx, buf: *const OsrTransferBuffer) -> i32`.
// Prologue: load the transfer (locals in LocalId order, then live-ins at
// the header, ascending — the SAME osr::OsrPlan table the tier-0 poll
// emitter filled) into ctx slot space via h_osr_load, then jump to the
// header's CLIF block. From there the ordinary emit_cfg machinery runs
// the loop body to the function's end; the boxed return/raise
// terminators park ret/pending_exc and exit with 0/1 exactly as a call
// would. OSR frames are never GC-map-registered: they share the
// baseline's empty declared set (the conservative-scan floor — pon
// discipline, osr.rs module docs).
//
// One entry per (function, loop header); a single JITModule per
// compilation (the poll's call is indirect through the registry pointer,
// so entries are independent blobs).
// ===========================================================================

/// A compiled OSR entry: raw pointer + owning blob (pin-until-retire on
/// the compiler thread — same ownership discipline as Tier1Func).
pub struct OsrEntryFunc {
    /// `extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer) -> i32`.
    pub ptr: *const u8,
    /// The entry header this compilation enters at.
    pub header: crate::cfg::BlockId,
    /// Owning blob (kept mapped for the process lifetime per the
    /// cranelift-jit leak-on-drop provider design).
    pub _blob: cranelift_jit::JITModule,
}

/// Compile one OSR entry for `func` entering at `header` (the loop
/// header whose poll will return this pointer). Fails closed on any
/// lowering error — the caller disables OSR for the header, never
/// mis-transfers.
pub fn compile_osr_entry(
    func: &Func,
    header: crate::cfg::BlockId,
) -> Result<OsrEntryFunc, CodegenError> {
    // The eligibility gate: refuse (report) over-cap live sets. The
    // registry arm treats Err as "no entry, stay tier-0" — documented,
    // never silent (the caller logs under APX_TIER_DEBUG).
    let plan = crate::osr::osr_plan_resolved(func, header).ok_or(CodegenError::Unsupported(
        "OSR: live set exceeds OSR_MAX_LIVE",
    ))?;
    if header.0 >= func.blocks.len() as u32 {
        return Err(CodegenError::Verify(format!(
            "OSR header {} out of range (blocks: {})",
            header.0,
            func.blocks.len()
        )));
    }

    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .expect("clif.rs:1300");
    flag_builder.set("is_pic", "false").expect("clif.rs:1302");
    let flags = settings::Flags::new(flag_builder);
    let isa = cranelift_native::builder()
        .map_err(|_| CodegenError::Unsupported("native ISA unavailable"))?
        .finish(flags)
        .map_err(|_| CodegenError::Unsupported("ISA finish failed"))?;

    let mut module =
        cranelift_jit::JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    for (name, ptr) in helper_symbols() {
        module.symbol(name, ptr);
    }
    let mut module = cranelift_jit::JITModule::new(module);

    // OSR ABI: (ctx, buf) -> i32.
    let sig = {
        let mut s = cranelift::codegen::ir::Signature::new(module.isa().default_call_conv());
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.params.push(cranelift::codegen::ir::AbiParam::new(
            module.isa().pointer_type(),
        ));
        s.returns
            .push(cranelift::codegen::ir::AbiParam::new(types::I32));
        s
    };
    let func_id = module
        .declare_function("apjit_fn_osr", cranelift_module::Linkage::Local, &sig)
        .map_err(|e| CodegenError::Verify(format!("declare_function osr: {e}")))?;

    let frontend_config = module.isa().frontend_config();
    let mut ctx = cranelift::codegen::Context::new();
    ctx.func = Function::with_name_signature(
        cranelift::codegen::ir::UserFuncName::user(2, func_id.as_u32()),
        sig,
    );
    let mut fb_ctx = FunctionBuilderContext::new();
    {
        let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);
        let abi_entry = fb.create_block();
        fb.append_block_params_for_function_params(abi_entry);
        fb.switch_to_block(abi_entry);
        fb.seal_block(abi_entry);
        let ctx_ptr = fb.block_params(abi_entry)[0];
        let buf_ptr = fb.block_params(abi_entry)[1];

        // Declare helpers.
        let mut helper_refs: HashMap<&'static str, FuncRef> = HashMap::new();
        for (name, _) in helper_symbols() {
            let hsig = helper_sig(module.isa(), name);
            let fid = module
                .declare_function(name, cranelift_module::Linkage::Import, &hsig)
                .map_err(|e| CodegenError::Verify(format!("declare helper {name}: {e}")))?;
            let fref = module.declare_func_in_func(fid, fb.func);
            helper_refs.insert(name, fref);
        }

        // Prologue: transfer load. Locals first (LocalId order), then
        // live-ins (ascending) — index arithmetic via the SAME OsrPlan
        // the tier-0 poll emitter used (the shared-table rule).
        let mut idx = 0usize;
        for l in &plan.locals {
            let f = helper_refs["apjit_h_osr_load"];
            let a1 = buf_ptr;
            let a2 = fb.ins().iconst(types::I64, idx as i64);
            let a3 = fb.ins().iconst(types::I64, l.0 as i64);
            fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
            idx += 1;
        }
        for t in &plan.live_in {
            let f = helper_refs["apjit_h_osr_load"];
            let a1 = buf_ptr;
            let a2 = fb.ins().iconst(types::I64, idx as i64);
            let a3 = fb
                .ins()
                .iconst(types::I64, func.num_locals as i64 + t.0 as i64);
            fb.ins().call(f, &[ctx_ptr, a1, a2, a3]);
            idx += 1;
        }

        // CFG blocks → CLIF blocks (same order as the baseline emit).
        let mut clif_blocks = Vec::with_capacity(func.blocks.len());
        for _ in 0..func.blocks.len() {
            clif_blocks.push(fb.create_block());
        }
        // Jump to the HEADER (not block 0) — that is the OSR entry point.
        // NO twin-start dispatcher here: OSR entries always run from the
        // top of the entry compile; ctx.twin_start is untouched.
        let name_table = Vec::new();
        fb.ins().jump(clif_blocks[header.0 as usize], &[]);
        let mut site_counter = SiteCounter {
            idx: 0,
            plan: &SlotPlan::assign(func),
        };
        let mut emit_state = EmitState {
            name_table: Box::leak(Box::new(name_table)),
            site_counter: &mut site_counter,
            aot_object_emit: false,
        };
        // The OSR body executes the full baseline lowering with the OSR
        // poll sites DISABLED (osr_fn_key = 0: an OSR-entry frame that
        // re-enters a loop never OSRs again — it already IS tier-1-grade
        // code for this loop, and a nested transfer would abandon THIS
        // frame's stack slot that the still-running prologue belongs to).
        emit_cfg_with_osr(
            &mut fb,
            func,
            &mut clif_blocks,
            ctx_ptr,
            &mut module,
            &helper_refs,
            &mut emit_state,
            0,
            &mut 0usize,
        )?;
        fb.seal_all_blocks();
        fb.finalize(frontend_config);
    }
    if let Err(e) = module.define_function(func_id, &mut ctx) {
        let detail = match &e {
            cranelift_module::ModuleError::Compilation(c) => format_codegen_error(c),
            other => format!("{other}"),
        };
        return Err(CodegenError::Verify(format!("define osr: {detail}")));
    }
    module
        .finalize_definitions()
        .map_err(|e| CodegenError::Verify(format!("finalize osr: {e}")))?;
    let ptr = module.get_finalized_function(func_id);
    Ok(OsrEntryFunc {
        ptr,
        header,
        _blob: module,
    })
}

/// Typed BinOp: native i64 where exact, guard-checked where Python
/// differs (div-zero → twin; mul wrap → twin; floor-sign fixup inline).
#[allow(clippy::too_many_arguments)]
fn emit_typed_binop(
    fb: &mut FunctionBuilder,
    op: ap_ir::expr::BinOp,
    a: u32,
    b: u32,
    dst: u32,
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
    tail: Block,
    fail_block: u32,
    flush: &FlushCtx<'_>,
) {
    use ap_ir::expr::BinOp;
    let va = load_ssa_temp(a);
    let vb = load_ssa_temp(b);
    // A-4 perf-mode (P1): machine-word i64 domain with exact overflow
    // detection — NO smi range check after each op. An overflowing op
    // side-exits to the twin (which recomputes boxed-exact); a value
    // inside i64 but outside the smi band KEEPS RUNNING on the machine
    // word. Values are never wrong: this is the "repr/promotion path
    // differs on overflow edges" relaxation, values preserved.
    let perf = crate::perf_mode_flags::enabled();
    let result = match op {
        BinOp::Add => {
            if perf {
                // Exact overflow detection (Cranelift sadd_overflow):
                // of=1 → side-exit, twin recomputes with bigint promote.
                // NEVER silent wrap (P1 contract).
                let (v, of) = fb.ins().sadd_overflow(va, vb);
                guard_or_cont(fb, of, tail, ctx_ptr, helpers, fail_block, flush);
                v
            } else {
                // Operands are ≤2^59 in magnitude, so |sum| ≤ 2^60 + 2^60 —
                // CANNOT wrap i64. Range check below handles smi exactness.
                fb.ins().iadd(va, vb)
            }
        }
        BinOp::Sub => {
            if perf {
                let (v, of) = fb.ins().ssub_overflow(va, vb);
                guard_or_cont(fb, of, tail, ctx_ptr, helpers, fail_block, flush);
                v
            } else {
                fb.ins().isub(va, vb)
            }
        }
        BinOp::Mul => {
            if perf {
                // Inline exact multiply (smul_overflow) — no helper call,
                // of=1 → side-exit (the strict path's checked helper does
                // the same promote via GUARD_FAIL_SENTINEL).
                let (v, of) = fb.ins().smul_overflow(va, vb);
                guard_or_cont(fb, of, tail, ctx_ptr, helpers, fail_block, flush);
                v
            } else {
                // Native imul CAN wrap (possibly back into the smi range = a
                // silent wrong answer) — typed mul is the exact checked helper.
                let f = helpers["apjit_h_mul_smi"];
                let call = fb.ins().call(f, &[va, vb]);
                let r = fb.inst_results(call)[0];
                let bad = fb.ins().icmp_imm_s(IntCC::Equal, r, GUARD_FAIL_SENTINEL);
                guard_or_cont(fb, bad, tail, ctx_ptr, helpers, fail_block, flush);
                r
            }
        }
        BinOp::BitOr => {
            // fused-loop leaf (osr-bitand): bitwise ops are CLOSED on i64 —
            // band/bor/bxor cannot overflow, and the two's-complement i64
            // result equals CPython's infinite-two's-complement result for
            // any i64 operands. Perf mode: plain band/bor/bxor, exact by
            // construction (no overflow op exists or is needed).
            // Strict mode: the common smi-range tail below catches any
            // out-of-band result → boxed twin recomputes bigint-exact.
            fb.ins().bor(va, vb)
        }
        BinOp::BitXor => {
            // Same closed-on-i64 argument as BitOr (see above).
            fb.ins().bxor(va, vb)
        }
        BinOp::BitAnd => {
            // Same closed-on-i64 argument as BitOr (see above). The
            // motivating shape: loop3d's `total += n & 255` accumulator
            // exit (leaf-2 honest negative).
            fb.ins().band(va, vb)
        }
        BinOp::FloorDiv => {
            // Zero divisor raises in Python — the TWIN owns that path.
            // Guard BEFORE dividing (sdiv would trap the process).
            // Issue #177: BinOp::Div is NOT here — Python `/` is true
            // division (7/2 == 3.5), which has no smi-exact i64 lowering.
            // The finder excludes OP_DIV (region.rs::typed_binop), and if
            // any other path ever mints Div into a region, the `_` arm
            // below fail-closes with an unconditional tail-jump to the
            // boxed twin (h_binop TrueDiv), never a silent truncation.
            let zero = fb.ins().iconst(types::I64, 0);
            let is_zero = fb.ins().icmp(IntCC::Equal, vb, zero);
            guard_or_cont(fb, is_zero, tail, ctx_ptr, helpers, fail_block, flush);
            if perf {
                // Perf mode: the register domain is FULL i64, so the strict
                // smi range gate no longer excludes i64::MIN / -1 — whose
                // sdiv TRAPS the process. Guard it explicitly (side-exit;
                // the twin's boxed floor-div is exact).
                let min = fb.ins().iconst(types::I64, i64::MIN);
                let minus_one = fb.ins().iconst(types::I64, -1);
                let a_is_min = fb.ins().icmp(IntCC::Equal, va, min);
                let b_is_minus_one = fb.ins().icmp(IntCC::Equal, vb, minus_one);
                let traps = fb.ins().band(a_is_min, b_is_minus_one);
                guard_or_cont(fb, traps, tail, ctx_ptr, helpers, fail_block, flush);
            }
            fb.ins().sdiv(va, vb)
        }
        BinOp::Mod => {
            let zero = fb.ins().iconst(types::I64, 0);
            let is_zero = fb.ins().icmp(IntCC::Equal, vb, zero);
            guard_or_cont(fb, is_zero, tail, ctx_ptr, helpers, fail_block, flush);
            if perf {
                // Same MIN/-1 sdiv-trap guard as FloorDiv (the remainder
                // lowering below also emits sdiv).
                let min = fb.ins().iconst(types::I64, i64::MIN);
                let minus_one = fb.ins().iconst(types::I64, -1);
                let a_is_min = fb.ins().icmp(IntCC::Equal, va, min);
                let b_is_minus_one = fb.ins().icmp(IntCC::Equal, vb, minus_one);
                let traps = fb.ins().band(a_is_min, b_is_minus_one);
                guard_or_cont(fb, traps, tail, ctx_ptr, helpers, fail_block, flush);
            }
            let q = fb.ins().sdiv(va, vb);
            let prod = fb.ins().imul(q, vb);
            fb.ins().isub(va, prod)
        }
        _ => {
            // Non-typed op inside a region: unreachable (finder filter);
            // fail-closed: unconditional deopt.
            fb.ins().jump(tail, &[]);
            return;
        }
    };
    if !perf {
        // Strict mode keeps the smi range gate on EVERY op result
        // (byte-exact contract). Perf mode dropped it — the overflow ops
        // above own the only edges that leave the word.
        check_smi_range_or_tail(fb, result, tail, ctx_ptr, helpers, fail_block, flush);
    }
    if matches!(op, BinOp::FloorDiv | BinOp::Mod) {
        // Python floor semantics: signs differ AND remainder nonzero ⇒
        // floordiv = trunc-1, mod = rem+divisor. The two edges merge
        // through a block param (proper SSA — the merged value feeds the
        // final store).
        // A-4 perf-mode note: `fixed` can reach the FULL i64 domain here
        // (e.g. i64::MIN floored by a positive divisor = i64::MAX). The
        // op is EXACT (checked above), so the value is correct; a later
        // arithmetic op catches any word edge via the overflow ops. The
        // store path boxes via Int::from_i64 (exact for all i64).
        let zero = fb.ins().iconst(types::I64, 0);
        let a_neg = fb.ins().icmp(IntCC::SignedLessThan, va, zero);
        let b_neg = fb.ins().icmp(IntCC::SignedLessThan, vb, zero);
        let signs_differ = fb.ins().bxor(a_neg, b_neg);
        let rem_val = if matches!(op, BinOp::Mod) {
            result // va - trunc_q*vb IS the truncated remainder
        } else {
            let prod = fb.ins().imul(result, vb);
            fb.ins().isub(va, prod)
        };
        let rem_nonzero = fb.ins().icmp(IntCC::NotEqual, rem_val, zero);
        let needs_fix = fb.ins().band(rem_nonzero, signs_differ);
        let fix_b = fb.create_block();
        let done_b = fb.create_block();
        let merged = fb.append_block_param(done_b, types::I64);
        fb.ins()
            .brif(needs_fix, fix_b, &[], done_b, &[BlockArg::Value(result)]);
        // Fix edge: store the corrected value.
        fb.switch_to_block(fix_b);
        let one = fb.ins().iconst(types::I64, 1);
        let fixed = if matches!(op, BinOp::FloorDiv) {
            fb.ins().isub(result, one)
        } else {
            fb.ins().iadd(result, vb)
        };
        if !perf {
            check_smi_range_or_tail(fb, fixed, tail, ctx_ptr, helpers, fail_block, flush);
        }
        fb.ins().jump(done_b, &[BlockArg::Value(fixed)]);
        // Merge: store whichever edge arrived.
        fb.switch_to_block(done_b);
        store_ssa_temp(dst, merged);
        return;
    }
    store_ssa_temp(dst, result);
}

/// Range-check `v` in the smi domain; out → twin continuation at
/// `fail_block` (bigint recomputation). All ops are explicitly i64-typed
/// (icmp picks its type from the first operand; the constants are iconst
/// i64 so the compare stays i64).
fn check_smi_range_or_tail(
    fb: &mut FunctionBuilder,
    v: Value,
    tail: Block,
    ctx_ptr: Value,
    helpers: &HashMap<&'static str, FuncRef>,
    fail_block: u32,
    flush: &FlushCtx<'_>,
) {
    let lo = fb.ins().iconst(types::I64, ap_obj::int::SMI_MIN);
    let hi = fb.ins().iconst(types::I64, ap_obj::int::SMI_MAX);
    let ge = fb.ins().icmp(IntCC::SignedGreaterThanOrEqual, v, lo);
    let le = fb.ins().icmp(IntCC::SignedLessThanOrEqual, v, hi);
    let in_range = fb.ins().band(ge, le);
    // bad = in_range == 0 (both operands i1/i8 — icmp on the band result
    // against a dynamically-typed zero; icmp_imm_s keeps the immediate
    // sign-extended and the type from the value operand).
    let bad = fb.ins().icmp_imm_s(IntCC::Equal, in_range, 0);
    guard_or_cont(fb, bad, tail, ctx_ptr, helpers, fail_block, flush);
}

fn cmp_cc(op: ap_ir::expr::CmpOp) -> IntCC {
    use ap_ir::expr::CmpOp;
    match op {
        CmpOp::Eq => IntCC::Equal,
        CmpOp::NotEq => IntCC::NotEqual,
        CmpOp::Lt => IntCC::SignedLessThan,
        CmpOp::LtE => IntCC::SignedLessThanOrEqual,
        CmpOp::Gt => IntCC::SignedGreaterThan,
        CmpOp::GtE => IntCC::SignedGreaterThanOrEqual,
        // Is/IsNot/In/NotIn are identity/membership (boxed protocol ops);
        // the finder excludes them from regions — unreachable here.
        CmpOp::Is | CmpOp::IsNot | CmpOp::In | CmpOp::NotIn => IntCC::Equal,
    }
}

/// Per-emit SSA temp storage, keyed by temp id within ONE
/// emit_fastpath_body pass. Sound here because temps are BLOCK-LOCAL in
/// this cfg (statement-tree lowering defines and consumes each temp inside
/// one block; locals are the cross-block vehicles). The emit order (member
/// blocks in region order) means each block's stores precede its loads;
/// the floor-div fixup merges through a block param, not this map.
#[allow(clippy::doc_markdown)]
mod ssa_temps {
    use cranelift::prelude::Value;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static SSA: RefCell<HashMap<u32, Value>> = RefCell::new(HashMap::new());
    }

    pub fn store(t: u32, v: Value) {
        SSA.with(|m| m.borrow_mut().insert(t, v));
    }

    /// 02.05d: clear the per-emit map (see `emit_typed_fastpath`).
    pub fn clear() {
        SSA.with(|m| m.borrow_mut().clear());
    }

    pub fn load(t: u32) -> Value {
        SSA.with(|m| {
            m.borrow()
                .get(&t)
                .copied()
                .expect("typed region reads an undefined SSA temp — emitter bug")
        })
    }
}

use ssa_temps::{load as load_ssa_temp, store as store_ssa_temp};

/// Placeholder to keep the SSA map type import used.
type Block = cranelift::prelude::Block;

type HashMap<K, V> = std::collections::HashMap<K, V>;
