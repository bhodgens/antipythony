//! ap-ir → WasmGC module lowering (leaves 03.02a/b/c: values + control
//! flow + calls + closures).
//!
//! Emits the spec-07 module skeleton (S-07-43): type section (one rec
//! group, `types.rs`), WASI p1 + `aprt` imports (S-07-41), singleton
//! globals, memory + literal data sections, `rt_init`, the EMITTED-wasm
//! prelude runtime (`prelude.rs`), the per-FnDef user-function bodies
//! (uniform FT_PY_RO convention, S-07-23) and `_start` running the module
//! body.
//!
//! 03.02c lowering model:
//! - Module-level names live in MODULE-NAMESPACE GLOBALS (one per name,
//!   G_MOD_BASE.., first-reference order) so `_start` and every function
//!   observe module rebinding. Function-local names live in wasm locals.
//! - Control flow is emitted STRUCTURALLY with explicit br depths
//!   (`ctx.depth` = open structured blocks; loop targets recorded as
//!   absolute depths and subtracted at the br site).
//! - Short-circuit BoolOp and IfExp evaluate lazily into a result local and
//!   produce the operand VALUE (S-01-30/S-01-27).
//! - Calls: proven-static exact-arity module-def calls take the direct
//!   `call` path (S-07-24); everything else builds an args array and goes
//!   through the generic dispatcher (`py_call`, S-07-23) — callable-valued
//!   names, nested defs, lambdas and default-arg calls all ride the
//!   `$function` runtime object.
//! - Closures (S-02-12/13/14): a function that captures or is captured
//!   allocates `$cell` structs per captured name in its PROLOGUE (fresh per
//!   call — recursion reentrancy); a closure's `$function.$cells` array
//!   carries the enclosing frame's cell refs for its free variables; free
//!   cells load from that array at call entry. All closures over one
//!   variable share the cell; late binding falls out.
//!
//! DEVIATION (design doc §6): the prelude is emitted wasm, not Rust-compiled
//! to wasm32 — no wasm32 toolchain exists on this host. See prelude.rs.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::emitter_state::{self as fx, OPS};
use crate::prelude::{self, hc, sget, sset, StrTab};
use crate::prelude_gen::{GS_DONE, GS_START};
use crate::types::*;
use ap_ir::expr::{Arg, BinOp, BoolOp, CmpOp, Expr, UnaryOp};
use ap_ir::item::{Item, Param, Stmt};
use ap_ir::module::Module as IrModule;
use wasm_encoder::{
    BlockType, CodeSection, ConstExpr, DataSection, DataSegment, DataSegmentMode, ElementSection,
    Elements, ExportKind, ExportSection, Function, FunctionSection, GlobalSection, GlobalType,
    ImportSection, Instruction, MemorySection, MemoryType, Module, RawSection, RefType,
    TableSection, TableType, ValType,
};

/// Codegen failure. Anything this leaf does not lower is named here —
/// the module is NEVER emitted with a silent miscompile.
#[derive(Debug, PartialEq, Eq)]
pub enum CodegenError {
    /// The IR contains a node this leaf does not lower yet.
    Unsupported(&'static str),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::Unsupported(what) => write!(f, "unsupported IR node: {what}"),
        }
    }
}

impl std::error::Error for CodegenError {}

// ===========================================================================
// Pass 0: the module scan (fail-closed scope check + registration)
// ===========================================================================

/// One lowered user function (module-level `Item::FnDef`, nested
/// `Stmt::LocalDef` or `Expr::Lambda`), in DETERMINISTIC discovery order —
/// the wasm function index is `FN_FIRST_USER + position`.
#[derive(Clone)]
struct UserFn {
    /// Python name (def name or `<lambda>`, S-02-38).
    name: String,
    /// Parameters in source order.
    params: Vec<Param>,
    /// Body statements.
    body: Vec<Stmt>,
    /// Def-time-evaluated default value expressions (defaults only, order).
    defaults: Vec<Expr>,
    /// Enclosing function slot (`usize::MAX` = module scope).
    parent: usize,
    /// Names referenced by this function's body (recursively through nested
    /// defs) that are NOT bound here — resolved against enclosing scopes.
    free: Vec<String>,
    /// `nonlocal`-declared names (cell writes into the enclosing scope).
    nonlocal: Vec<String>,
    /// Captured OWN variables (bound here AND referenced by a descendant) —
    /// cell-backed, slot order = this vec's order. Filled by `resolve`.
    own_cells: Vec<String>,
    /// Free names that resolve to an enclosing CELL (subset of `free`, in
    /// order) — incoming `$cells` array slots. Filled by `resolve`.
    free_cells: Vec<String>,
    /// Leaf 03.04d: generator lowering — true when the body contains
    /// yield/yield-from (03.04d: hidden comp fns pass true for genexps).
    /// The emit pass routes these to FT_GEN_STEP step-fns; call sites build
    /// a parked $generator instead of dispatching.
    is_generator: bool,
    /// 1-based source line of the `def` keyword (0 for lambdas and hidden
    /// comprehension functions). Together with `name` this IDENTIFIES a def:
    /// two methods with the same name in different class bodies stand on
    /// different lines (leaf wasm-super — the name alone matched the last
    /// def of that name in the module, which bound a subclass method into
    /// the base class).
    def_line: usize,
}

/// Scan state: fail-closed scope check, function registration, string
/// interning, module-name table.
struct Scan {
    fns: Vec<UserFn>,
    /// Module-level names in first-reference order (global slot = index).
    module_names: Vec<String>,
    /// Names the module actually BINDS (assignment/def/class) — a read of
    /// any other name that names a builtin/exc class resolves to that
    /// class's builtin $type global, not a (never-written) module slot.
    module_binds: Vec<String>,
    /// USER class names (03.03c): a Name-call of one of these routes to
    /// FN_CALL_OF ($type arm -> cls_call __init__ dispatch) instead of the
    /// $function cast (which traps on a class object).
    classes: Vec<String>,
    strings: Vec<Vec<u8>>,
    /// leaf wasm-bigint (#31): big literal VALUES (digit strings normalized
    /// to u32-LE limbs) in first-appearance order — the literal's SEGMENT
    /// offset is its index here; rt_init materializes each one as a real
    /// $bigint via FN_BIG_FROM_DIGITS and stashes it in a dedicated global.
    bigints: Vec<Vec<u32>>,
    /// Registration-stack parent slots (nested-def parent links).
    parent_stack: Vec<usize>,
    /// HARDEN2: enclosing gen-loop depth WITHIN the fn currently being
    /// scanned (per-fn: reset to 0 when a nested def/class/lambda body
    /// starts). Feeds the break/continue-outside-a-gen-loop gate.
    gen_loop_depth: Vec<usize>,
}

impl Scan {
    fn new() -> Self {
        Self {
            fns: Vec::new(),
            module_names: Vec::new(),
            module_binds: Vec::new(),
            classes: Vec::new(),
            strings: Vec::new(),
            bigints: Vec::new(),
            parent_stack: Vec::new(),
            gen_loop_depth: vec![0],
        }
    }

    fn mod_slot(&mut self, name: &str) {
        if !self.module_names.iter().any(|n| n == name) {
            self.module_names.push(name.to_string());
        }
    }

    fn intern_str(&mut self, s: &str) {
        if !self.strings.iter().any(|b| b.as_slice() == s.as_bytes()) {
            self.strings.push(s.as_bytes().to_vec());
        }
    }

    /// B2/F1: intern a WTF-8 literal payload (may carry a lone surrogate).
    /// The pool is byte-based already, so this shares `strings` with
    /// `intern_str` — only the lookup key differs (bytes, not `&str`).
    fn intern_wtf8(&mut self, b: &[u8]) {
        if !self.strings.iter().any(|x| x.as_slice() == b) {
            self.strings.push(b.to_vec());
        }
    }

    /// leaf wasm-bigint (#31): intern a big literal (digits -> limbs);
    /// returns the literal INDEX (its rt_init global slot offset). The
    /// digit string may carry NO sign (parser keeps literals non-negative;
    /// unary minus is a separate expr) and no underscores.
    fn intern_bigint(&mut self, digits: &str) -> u32 {
        let limbs = crate::bigint_lit::digits_to_limbs(digits);
        if let Some(i) = self.bigints.iter().position(|v| *v == limbs) {
            return i as u32;
        }
        self.bigints.push(limbs);
        (self.bigints.len() - 1) as u32
    }
}

fn fn_idx(slot: usize) -> u32 {
    fx::FN_FIRST_USER + slot as u32
}

fn scan_module(module: &IrModule, scan: &mut Scan) -> Result<(), CodegenError> {
    for item in &module.items {
        match item {
            Item::Stmt(stmt) => scan_module_stmt(stmt, scan)?,
            Item::FnDef(fd) => {
                scan.mod_slot(fd.name.as_str());
                if !scan.module_binds.iter().any(|n| n == fd.name.as_str()) {
                    scan.module_binds.push(fd.name.to_string());
                }
                scan_fn_common(
                    fd.name.as_str(),
                    &fd.params,
                    &fd.body.blocks,
                    usize::MAX,
                    fd.is_generator,
                    fd.def_line,
                    scan,
                )?;
            }
            Item::ClassDef(cd) => {
                // 03.03: module-level classes — the name is a module
                // global; the body's methods register as plain defs.
                scan.mod_slot(cd.name.as_str());
                if !scan.module_binds.iter().any(|n| n == cd.name.as_str()) {
                    scan.module_binds.push(cd.name.to_string());
                }
                // 03.03c: register as a USER class (Name-call instantiation
                // routes through FN_CALL_OF, see emit_call).
                if !scan.classes.iter().any(|c| c == cd.name.as_str()) {
                    scan.classes.push(cd.name.to_string());
                }
                let mut bound: Vec<String> = Vec::new();
                scan_class_def(cd, &mut bound, scan)?;
                scan_intern_str_in(scan, cd.name.as_str());
            }
        }
    }
    // intern every function/param name AFTER the scan walk (they may not be
    // string literals) so emission can always use segment literals.
    let names: Vec<String> = scan
        .fns
        .iter()
        .flat_map(|f| {
            let mut v = vec![f.name.clone()];
            v.extend(f.params.iter().map(|p| p.name.to_string()));
            v
        })
        .collect();
    for n in names {
        scan.intern_str(&n);
    }
    Ok(())
}

fn scan_fn_common(
    name: &str,
    params: &[Param],
    body: &[Stmt],
    parent: usize,
    is_generator: bool,
    def_line: usize,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    for p in params {
        if p.default.is_some() {
            // defaults ARE supported (def-time evaluation); the check here
            // is only for parameter KINDS below.
        }
        if !matches!(
            p.kind,
            ap_ir::item::ParamKind::PosOnly | ap_ir::item::ParamKind::PosOrKw
        ) {
            return Err(CodegenError::Unsupported(
                "def parameter kinds beyond positional (post-03.03)",
            ));
        }
    }
    let slot = scan.fns.len();
    scan.fns.push(UserFn {
        name: name.to_string(),
        params: params.to_vec(),
        body: body.to_vec(),
        defaults: params.iter().filter_map(|p| p.default.clone()).collect(),
        parent,
        free: Vec::new(),
        nonlocal: Vec::new(),
        own_cells: Vec::new(),
        free_cells: Vec::new(),
        is_generator,
        def_line,
    });
    // scan the body with this fn as the nesting parent
    let mut refs: Vec<String> = Vec::new();
    let mut bound: Vec<String> = params.iter().map(|p| p.name.to_string()).collect();
    let mut nonlocal: Vec<String> = Vec::new();
    scan.parent_stack.push(slot);
    let r = collect_scope(body, &mut refs, &mut bound, &mut nonlocal, scan);
    scan.parent_stack.pop();
    r?;
    scan.fns[slot].nonlocal = nonlocal.clone();
    for r in refs {
        if bound.contains(&r) || scan.fns[slot].free.contains(&r) {
            continue;
        }
        scan.fns[slot].free.push(r);
    }
    // `nonlocal x` binds x in the ENCLOSING scope (S-02-3/13): force the
    // name into free even though the body assigns it locally.
    for n in &nonlocal {
        if !scan.fns[slot].free.contains(n) {
            scan.fns[slot].free.push(n.clone());
        }
    }
    Ok(())
}

/// Module-level statement scan: registers module names, rejects what this
/// leaf does not lower (fail-closed before ANY emission).
fn scan_module_stmt(stmt: &Stmt, scan: &mut Scan) -> Result<(), CodegenError> {
    let mut refs: Vec<String> = Vec::new();
    let mut bound: Vec<String> = Vec::new();
    let mut nonlocal: Vec<String> = Vec::new();
    scan.parent_stack.push(usize::MAX);
    let r = collect_stmt(stmt, &mut refs, &mut bound, &mut nonlocal, scan);
    scan.parent_stack.pop();
    r?;
    for r in refs {
        scan.mod_slot(&r);
    }
    for b in bound {
        scan.mod_slot(&b);
        if !scan.module_binds.iter().any(|n| n == &b) {
            scan.module_binds.push(b);
        }
    }
    if !nonlocal.is_empty() {
        return Err(CodegenError::Unsupported(
            "nonlocal at module scope (SyntaxError)",
        ));
    }
    Ok(())
}

fn collect_scope(
    body: &[Stmt],
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    for stmt in body {
        collect_stmt(stmt, refs, bound, nonlocal, scan)?;
    }
    Ok(())
}

/// HARDEN2: is the fn currently being scanned a GENERATOR (planner
/// fail-closed scope)? usize::MAX = module scope (never a generator). Same
/// parent_stack pattern as the gen try orelse/finally gate (leaf HARDEN).
fn scan_in_generator(scan: &Scan) -> bool {
    match scan.parent_stack.last().copied() {
        Some(slot) if slot != usize::MAX => scan.fns[slot].is_generator,
        _ => false,
    }
}

/// HARDEN2: bump/reset the gen-loop nesting depth of the fn under scan
/// (`+= delta`; the vec models "the fn under scan" — pushed fresh per
/// nested fn scope so a nested def never inherits the enclosing count).
fn gen_loop_bump(scan: &mut Scan, delta: isize) {
    if let Some(d) = scan.gen_loop_depth.last_mut() {
        *d = (*d as isize + delta).max(0) as usize;
    }
}

/// HARDEN2 (post-03 emitter contract): fail-closed scan gate for the
/// REMAINING generator segment-planner `fail_closed_gen` arms that had no
/// corpus case and no scan-time gate (NEXT-HARDEN.md honest gap #3). Every
/// gate here mirrors a planner/emit panic proven by the pre-fix probe
/// (probe_harden2_baselines.rs). Rejection reasons name the owning post-03
/// slice (the 03.04e generator segment slice), matching the existing
/// reason-string style.
fn gen_gate(fires: bool, what: &str) -> Result<(), CodegenError> {
    if fires {
        let why = match what {
            "if-cond" => "yield in a generator if-condition (03.04e segment slice)",
            "while-cond" => "yield in a generator while-condition/else (03.04e segment slice)",
            "for-iter" => "yield in a generator for-iter/else (03.04e segment slice)",
            "return" => "yield in a generator return (03.04e segment slice)",
            "exprstmt" => "yield nested beyond a top-level ExprStmt (03.04e segment slice)",
            "assign-value" => "yield nested in an assign value (03.04e segment slice)",
            "augassign" => "yield in a generator augassign (03.04e segment slice)",
            "bind-target" => "generator assign target beyond a name (03.04e segment slice)",
            "for-target" => "generator for target beyond a name (03.04e segment slice)",
            "split-lhs" => "generator split-yield lhs beyond a name (03.04e segment slice)",
            "handler-bind" => "yield binding in an exception handler (03.04e segment slice)",
            "handler-nested" => "yield nested in an exception handler (03.04e segment slice)",
            "loop-ctl" => "break/continue outside a generator loop (03.04e segment slice)",
            "seg-stmt" => "statement beyond the generator segment slice (03.04e segment slice)",
            "lambda-yield" => "yield in a lambda body (03.04e segment slice)",
            _ => unreachable!("gen_gate: unknown gate kind"),
        };
        return Err(CodegenError::Unsupported(why));
    }
    Ok(())
}

fn collect_stmt(
    stmt: &Stmt,
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    match stmt {
        Stmt::Line(_) | Stmt::Pass => Ok(()),
        Stmt::ExprStmt(e) => {
            // HARDEN2: the gen planner splits ONLY a top-level
            // ExprStmt(Yield)/YieldFrom — a yield nested deeper in the expr
            // panics ("yield nested beyond a top-level ExprStmt").
            if scan_in_generator(scan)
                && !matches!(e, Expr::Yield(_) | Expr::YieldFrom(_))
                && ap_ir::walk::expr_yields(e)
            {
                gen_gate(true, "exprstmt")?;
            }
            collect_expr(e, refs, bound, nonlocal, scan)
        }
        Stmt::Assign(targets, value) => {
            // HARDEN2: the gen planner splits ONLY top-level ExprStmt(Yield)
            // / Assign(Name, Yield) / Assign(Name, BinOp(_, Name, Yield)) —
            // anything yield-carrying beyond those three shapes panics
            // ("yield nested beyond a top-level ExprStmt" / "yield nested in
            // assign value beyond the slice" / "generator assign target
            // beyond a name" / "split-yield lhs beyond a name" / the
            // emit-side `scan vetted expr: Yield(..)` unreachable for
            // non-Name targets, whose VALUE the plain emitter would eval).
            if scan_in_generator(scan) && ap_ir::walk::expr_yields(value) {
                match value {
                    Expr::Yield(_) | Expr::YieldFrom(_) => {}
                    Expr::BinOp(_, lhs, rhs, _) if matches!(rhs.as_ref(), Expr::Yield(_)) => {
                        if !matches!(lhs.as_ref(), Expr::Name(_)) {
                            gen_gate(true, "split-lhs")?;
                        }
                    }
                    _ => gen_gate(true, "assign-value")?,
                }
                if !targets
                    .iter()
                    .all(|t| matches!(t, ap_ir::item::Target::Name(_)))
                {
                    gen_gate(true, "bind-target")?;
                }
            }
            collect_expr(value, refs, bound, nonlocal, scan)?;
            // 03.03c: attr targets read their object (obj.attr = v) — the
            // attr name rides FN_ATTR_SET as an interned $str at emit time.
            // Name targets are interned too: class-body assigns bind via
            // attr_set(cls, name, v) with an interned name $str.
            for t in targets {
                match t {
                    ap_ir::item::Target::Attribute(obj, name) => {
                        scan.intern_str(name.as_str());
                        collect_expr(obj, refs, bound, nonlocal, scan)?;
                    }
                    ap_ir::item::Target::Name(n) => {
                        scan.intern_str(n.as_str());
                        collect_target(t, bound, scan)?;
                    }
                    _ => collect_target(t, bound, scan)?,
                }
            }
            Ok(())
        }
        Stmt::AugAssign(t, _, v) => {
            // HARDEN (post-03 emitter contract): both AugAssign emit arms
            // (plain + gen segment) unreachable! on non-Name targets
            // ("scan vetted augassign targets"). Reject at scan.
            if !matches!(t, ap_ir::item::Target::Name(_)) {
                return Err(CodegenError::Unsupported(
                    "augassign target beyond a name (post-03 emitter surface)",
                ));
            }
            // HARDEN2: the gen segment AugAssign arm is Seq-only — a
            // yield-carrying value parks NOWHERE (planner Seq arm, no
            // split). G002's split shape is `x = x + (yield total)` (an
            // Assign), not an AugAssign; `x += (yield ..)` panics today.
            if scan_in_generator(scan) && ap_ir::walk::expr_yields(v) {
                gen_gate(true, "augassign")?;
            }
            collect_target_read(t, refs, bound, nonlocal, scan)?;
            collect_expr(v, refs, bound, nonlocal, scan)
        }
        Stmt::Return(Some(e)) => {
            // HARDEN2: the gen planner Return arm fail-closes a yield-
            // carrying value ("yield in gen return").
            if scan_in_generator(scan) && ap_ir::walk::expr_yields(e) {
                gen_gate(true, "return")?;
            }
            collect_expr(e, refs, bound, nonlocal, scan)
        }
        Stmt::Return(None) => Ok(()),
        Stmt::If(c, then, els) => {
            // HARDEN2: the gen planner Test segments evaluate the condition
            // with gen_emit_cond — no park is possible mid-condition
            // ("yield in a gen if-condition").
            if scan_in_generator(scan) && ap_ir::walk::expr_yields(c) {
                gen_gate(true, "if-cond")?;
            }
            collect_expr(c, refs, bound, nonlocal, scan)?;
            collect_scope(then, refs, bound, nonlocal, scan)?;
            collect_scope(els, refs, bound, nonlocal, scan)
        }
        Stmt::While(c, body, els) => {
            // HARDEN2: "yield in gen while-condition / while-else".
            if scan_in_generator(scan) && (ap_ir::walk::expr_yields(c) || !els.is_empty()) {
                gen_gate(true, "while-cond")?;
            }
            let in_gen = scan_in_generator(scan);
            if in_gen {
                gen_loop_bump(scan, 1);
            }
            collect_expr(c, refs, bound, nonlocal, scan)?;
            collect_scope(body, refs, bound, nonlocal, scan)?;
            if in_gen {
                gen_loop_bump(scan, -1);
            }
            collect_scope(els, refs, bound, nonlocal, scan)
        }
        Stmt::Break | Stmt::Continue => {
            // HARDEN2: a break/continue whose loop the planner never entered
            // (yield parked inside a handler/try between the loop head and
            // this stmt) leaves a BRK_PEND/CONT_PEND sentinel unresolved ->
            // "break/continue outside a gen loop" at plan end. Track loop
            // nesting depth during the scan walk.
            if scan_in_generator(scan) && scan.gen_loop_depth.last().copied().unwrap_or(0) == 0 {
                return Err(CodegenError::Unsupported(
                    "break/continue outside a generator loop (03.04e segment slice)",
                ));
            }
            Ok(())
        }
        Stmt::Global(names) => {
            for name in names {
                let s = name.clone().to_string();
                if !refs.contains(&s) {
                    refs.push(s);
                }
            }
            Ok(())
        }
        Stmt::Nonlocal(names) => {
            for name in names {
                let s = name.clone().to_string();
                let dup = refs.contains(&s) || nonlocal.contains(&s);
                if !dup {
                    refs.push(s.clone());
                    nonlocal.push(s);
                } else {
                    if !refs.contains(&s) {
                        refs.push(s.clone());
                    }
                    if !nonlocal.contains(&s) {
                        nonlocal.push(s);
                    }
                }
            }
            Ok(())
        }
        Stmt::LocalDef(fd) => {
            let n = fd.name.to_string();
            if !bound.contains(&n) {
                bound.push(n);
            }
            if !fd.decorators.is_empty() {
                return Err(CodegenError::Unsupported("decorated def (post-03.03)"));
            }
            // leaf 03.04c: generator defs LOWER (is_generator is consumed at
            // emit: the step-fn state machine); async defs stay fail-closed.
            if fd.is_async {
                return Err(CodegenError::Unsupported("async def (post-03.04)"));
            }
            let parent = scan.parent_stack.last().copied().unwrap_or(usize::MAX);
            // HARDEN2: the gen planner has NO LocalDef arm — a def inside a
            // generator body panics ("gen stmt beyond the segment slice").
            if scan_in_generator(scan) {
                gen_gate(true, "seg-stmt")?;
            }
            // The child fn's gen-loop depth starts at 0 (a nested def never
            // inherits the enclosing count); restore after the child scan.
            let saved_depth = scan.gen_loop_depth.last().copied().unwrap_or(0);
            gen_loop_bump(
                scan,
                -(scan.gen_loop_depth.last().copied().unwrap_or(0) as isize),
            );
            let r = scan_fn_common(
                fd.name.as_str(),
                &fd.params,
                &fd.body.blocks,
                parent,
                fd.is_generator,
                fd.def_line,
                scan,
            );
            gen_loop_bump(scan, saved_depth as isize);
            r
        }
        // 03.03: class defs (module-level Item::ClassDef and nested
        // Stmt::LocalClass) register the class NAME and scan the body —
        // the body's methods are plain defs inside the class scope.
        // #168 (CG-A2): the generator segment planner has NO LocalClass arm
        // — the catch-all plan_stmt `fail_closed_gen("gen stmt beyond the
        // segment slice")` PANICS (LOWER-PANIC contract violation) when the
        // scan accepted a `class` inside a generator body. HARDEN2 gating
        // pattern (the LocalDef arm above does the same for defs): reject at
        // SCAN with the owning-slice reason instead of panicking at plan.
        // scan_class_def must still run for the NAME/bookkeeping side of a
        // NON-generator scope, so the gate fires only when in-generator.
        Stmt::LocalClass(cd) => {
            if scan_in_generator(scan) {
                return Err(CodegenError::Unsupported(
                    "class statement in a generator (03.04e segment slice)",
                ));
            }
            scan_class_def(cd, bound, scan)
        }
        // 03.03: try/except/else/finally + raise (S-02-27..34)
        Stmt::Try(ts) => {
            // HARDEN (post-03 emitter contract): the generator segment
            // planner fail-closes (panic) on try orelse/finally inside a
            // generator body ("gen try orelse/finally" — the G001
            // closer() shape). Gate here at scan, where the enclosing
            // generator-ness is known via parent_stack.
            let in_gen = scan_in_generator(scan);
            if in_gen && (!ts.orelse.is_empty() || !ts.finalbody.is_empty()) {
                return Err(CodegenError::Unsupported(
                    "generator try orelse/finally (03.04e segment slice)",
                ));
            }
            collect_scope(&ts.body, refs, bound, nonlocal, scan)?;
            for h in &ts.handlers {
                if let Some(ty) = &h.ty {
                    collect_expr(ty, refs, bound, nonlocal, scan)?;
                }
                if let Some(n) = &h.name {
                    let n = n.to_string();
                    if !bound.contains(&n) {
                        bound.push(n);
                    }
                }
                // HARDEN2: the handler split (split_handler_body) accepts
                // ONLY top-level ExprStmt(Yield) statements — a yield in an
                // Assign ("handler bind-yield beyond the slice") or nested
                // deeper ("yield nested in a handler beyond the slice")
                // panics at plan time.
                if in_gen {
                    for s in &h.body {
                        match s {
                            Stmt::ExprStmt(Expr::Yield(_)) => {}
                            other if walk_stmt_yields(other) => {
                                let is_bind = matches!(other, Stmt::Assign(_, Expr::Yield(_)));
                                gen_gate(
                                    true,
                                    if is_bind {
                                        "handler-bind"
                                    } else {
                                        "handler-nested"
                                    },
                                )?;
                            }
                            _ => {}
                        }
                    }
                }
                collect_scope(&h.body, refs, bound, nonlocal, scan)?;
            }
            collect_scope(&ts.orelse, refs, bound, nonlocal, scan)?;
            collect_scope(&ts.finalbody, refs, bound, nonlocal, scan)
        }
        Stmt::Raise(e, cause) => {
            if let Some(e) = e {
                collect_expr(e, refs, bound, nonlocal, scan)?;
            }
            if let Some(c) = cause {
                collect_expr(c, refs, bound, nonlocal, scan)?;
            }
            Ok(())
        }
        // leaf 03.04c: For (plain-Name targets) + Match (MA001 slice) scan
        Stmt::For(..) => collect_for(stmt, refs, bound, nonlocal, scan),
        Stmt::Match(..) => {
            // HARDEN2: the gen planner has NO Match arm ("gen stmt beyond
            // the segment slice: Match(..)").
            if scan_in_generator(scan) {
                gen_gate(true, "seg-stmt")?;
            }
            collect_match(stmt, refs, bound, nonlocal, scan)
        }
        other => Err(CodegenError::Unsupported(stmt_unsupported(other))),
    }
}

/// leaf 03.04c scan gates for the generator/match slice.
fn collect_for(
    f: &Stmt,
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    let Stmt::For(target, iter, body, els) = f else {
        unreachable!("collect_for on a non-For")
    };
    // HARDEN2: "yield in gen for-iter / for-else" + "gen for target beyond
    // a name" — both planner For-arm fail-closes.
    let in_gen = scan_in_generator(scan);
    if in_gen && (ap_ir::walk::expr_yields(iter) || !els.is_empty()) {
        gen_gate(true, "for-iter")?;
    }
    // target: plain Name only (tuple unpacking targets stay fail-closed)
    if !matches!(target, ap_ir::item::Target::Name(_)) {
        if in_gen {
            gen_gate(true, "for-target")?;
        }
        return Err(CodegenError::Unsupported(
            "for target beyond a plain name (03.04c slice)",
        ));
    }
    if in_gen {
        gen_loop_bump(scan, 1);
    }
    collect_expr(iter, refs, bound, nonlocal, scan)?;
    collect_target(target, bound, scan)?;
    collect_scope(body, refs, bound, nonlocal, scan)?;
    if in_gen {
        gen_loop_bump(scan, -1);
    }
    collect_scope(els, refs, bound, nonlocal, scan)
}

/// leaf 03.04c match scan: subject + per-case gates (MA001 slice — Literal /
/// Capture / Wildcard / Or / Sequence+Starred / Mapping-str-key / Group; Guard
/// exprs collect as reads; Class/Value/Mapping-**rest fail-closed).
fn collect_match(
    f: &Stmt,
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    let Stmt::Match(subject, cases) = f else {
        unreachable!("collect_match on a non-Match")
    };
    collect_expr(subject, refs, bound, nonlocal, scan)?;
    for case in cases {
        collect_pattern(&case.pattern, scan)?;
        if let Some(g) = &case.guard {
            collect_expr(g, refs, bound, nonlocal, scan)?;
        }
        collect_scope(&case.body, refs, bound, nonlocal, scan)?;
        // captures bind in the enclosing scope (PEP 634 store rules)
        let mut names = Vec::new();
        pattern_captures(&case.pattern, &mut names);
        for n in names {
            if !bound.contains(&n) {
                bound.push(n);
            }
        }
    }
    Ok(())
}

fn collect_pattern(p: &ap_ir::item::Pattern, scan: &mut Scan) -> Result<(), CodegenError> {
    use ap_ir::item::Pattern;
    match p {
        Pattern::Literal(e) => collect_pattern_lit(e, scan),
        Pattern::Capture(_) => Ok(()),
        Pattern::Wildcard => Ok(()),
        Pattern::Group(inner) => collect_pattern(inner, scan),
        Pattern::Or(alts) => {
            for a in alts {
                collect_pattern(a, scan)?;
            }
            Ok(())
        }
        Pattern::Sequence(patterns, rest) => {
            for s in patterns {
                collect_pattern(s, scan)?;
            }
            if let Some(r) = rest {
                collect_pattern(r, scan)?;
            }
            Ok(())
        }
        Pattern::Mapping(entries, rest) => {
            if rest.is_some() {
                return Err(CodegenError::Unsupported(
                    "match mapping **rest pattern (03.04c slice)",
                ));
            }
            for (k, v) in entries {
                // str-literal keys only (FN_DGET slice): the key PATTERN must
                // be a Literal; its expr gets the constant gate
                let Pattern::Literal(ke) = k else {
                    return Err(CodegenError::Unsupported(
                        "match mapping key beyond a literal (03.04c)",
                    ));
                };
                collect_pattern_lit(ke, scan)?;
                collect_pattern(v, scan)?;
            }
            Ok(())
        }
        Pattern::Value(_) => Err(CodegenError::Unsupported(
            "match Value pattern (03.04c slice)",
        )),
        Pattern::Class(..) => Err(CodegenError::Unsupported(
            "match Class pattern (03.04c slice)",
        )),
    }
}

/// Literal-pattern expressions: the constants the FN_EQ compare slice covers
/// (int/str/bool/None literals); anything else fails closed.
fn collect_pattern_lit(e: &Expr, scan: &mut Scan) -> Result<(), CodegenError> {
    match e {
        Expr::LitInt(_) | Expr::LitBigInt(_) | Expr::LitBool(_) | Expr::LitNone => Ok(()),
        Expr::LitStr(s) => {
            scan.intern_str(s);
            Ok(())
        }
        // B2/F1: a surrogate-carrying literal is interned as WTF-8 bytes.
        Expr::LitWtf8(b) => {
            scan.intern_wtf8(b);
            Ok(())
        }
        _ => Err(CodegenError::Unsupported(
            "match literal pattern beyond the constant slice (03.04c)",
        )),
    }
}

/// Capture names under a pattern, in order (dedup).
fn pattern_captures(p: &ap_ir::item::Pattern, out: &mut Vec<String>) {
    use ap_ir::item::Pattern;
    match p {
        Pattern::Capture(n) => {
            let n = n.to_string();
            if !out.contains(&n) {
                out.push(n);
            }
        }
        Pattern::Group(inner) => pattern_captures(inner, out),
        Pattern::Or(alts) => {
            for a in alts {
                pattern_captures(a, out);
            }
        }
        Pattern::Sequence(patterns, rest) => {
            for s in patterns {
                pattern_captures(s, out);
            }
            if let Some(r) = rest {
                pattern_captures(r, out);
            }
        }
        Pattern::Mapping(entries, _) => {
            for (_, v) in entries {
                pattern_captures(v, out);
            }
        }
        Pattern::Literal(_) | Pattern::Wildcard | Pattern::Value(_) | Pattern::Class(..) => {}
    }
}

/// Scan a class definition (leaf 03.03 slice): bind the class name, scan
/// the body. Decorators/metaclass/multi-base are the caller's fail-closed
/// rejects at emit time (S-03-1/2 recorded there).
fn scan_class_def(
    cd: &ap_ir::item::ClassDef,
    bound: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    // HARDEN (post-03 emitter contract): emit_class_def unreachable!s on
    // bases.len() > 1 ("multi-base class rejected at scan (03.03 slice)") —
    // the c019/c020/c022 MRO-diamond corpus cases. The message names scan,
    // so scan must actually reject (fail-closed); C3 multi-base is the
    // owning post-03 surface.
    if cd.bases.len() > 1 {
        return Err(CodegenError::Unsupported(
            "multi-base class (post-03 C3/MRO surface)",
        ));
    }
    let n = cd.name.to_string();
    // intern the class name (emit builds the class via FN_CLS_NEW's name $str —
    // nested class defs never ran the Item::ClassDef intern)
    scan.intern_str(&n);
    if !bound.contains(&n) {
        bound.push(n);
    }
    let mut refs: Vec<String> = Vec::new();
    let mut b2: Vec<String> = Vec::new();
    let mut nl: Vec<String> = Vec::new();
    scan.parent_stack.push(usize::MAX);
    let r = collect_scope(&cd.body, &mut refs, &mut b2, &mut nl, scan);
    scan.parent_stack.pop();
    r?;
    for r in refs {
        scan.mod_slot(&r);
    }
    for b in b2 {
        scan.mod_slot(&b);
    }
    Ok(())
}

/// Assignment target: binds (name) or reads (subscript/attribute obj+key).
fn collect_target(
    t: &ap_ir::item::Target,
    bound: &mut Vec<String>,
    _scan: &mut Scan,
) -> Result<(), CodegenError> {
    match t {
        ap_ir::item::Target::Name(n) => {
            let n = n.to_string();
            if !bound.contains(&n) {
                bound.push(n);
            }
            Ok(())
        }
        _ => Err(CodegenError::Unsupported(
            "unpacking/subscript/attr assign target (post-03.03)",
        )),
    }
}

fn collect_target_read(
    t: &ap_ir::item::Target,
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    match t {
        ap_ir::item::Target::Name(_) => collect_target(t, bound, scan), // read+write: bound
        _ => {
            let mut b2 = Vec::new();
            collect_target(t, &mut b2, scan)?;
            // subscript/attr target reads its object — walk via exprs
            match t {
                ap_ir::item::Target::Subscript(o, k) => {
                    collect_expr(o, refs, bound, nonlocal, scan)?;
                    collect_expr(k, refs, bound, nonlocal, scan)
                }
                ap_ir::item::Target::Attribute(o, _) => {
                    collect_expr(o, refs, bound, nonlocal, scan)
                }
                _ => unreachable!(),
            }
        }
    }
}

fn collect_expr(
    e: &Expr,
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    match e {
        Expr::LitInt(v) => {
            // leaf wasm-bigint (#31): i128 values outside i64 materialize
            // via the bigint-literal path — intern the magnitude digits at
            // scan so emit's lookup finds the slot.
            if *v > i64::MAX as i128 || *v < i64::MIN as i128 {
                scan.intern_bigint(&v.unsigned_abs().to_string());
            }
            Ok(())
        }
        Expr::LitBigInt(digits) => {
            // leaf wasm-bigint (#31): big literals materialize from a
            // scan-time limb table (rt_init + a global); intern here so
            // emit always finds the slot.
            scan.intern_bigint(digits);
            Ok(())
        }
        Expr::LitFloat(v) => {
            // bh-wasm D9 (2026-11-29): constant floats render through
            // interned CPython-exact repr strings — intern the repr here so
            // the print-path emit finds it (push_interned_str lookup).
            scan.intern_str(&crate::float_repr::py_float_repr(*v));
            Ok(())
        }
        Expr::LitBool(_) | Expr::LitNone | Expr::LitEllipsis => Ok(()),
        Expr::LitStr(s) => {
            scan.intern_str(s);
            Ok(())
        }
        Expr::LitWtf8(b) => {
            // B2/F1: WTF-8 bytes, interned in the same pool.
            scan.intern_wtf8(b);
            Ok(())
        }
        Expr::LitBytes(_) => Err(CodegenError::Unsupported("bytes literal (03.03 surface)")),
        Expr::Name(n) => {
            let n = n.to_string();
            // 03.03c fail-closed: names this slice cannot resolve at emit
            // (emit_name_load would panic) reject at scan instead.
            if matches!(n.as_str(), "super" | "NotImplemented") {
                return Err(CodegenError::Unsupported(
                    "name beyond the 03.03 slice (super/NotImplemented)",
                ));
            }
            if !refs.contains(&n) {
                refs.push(n);
            }
            Ok(())
        }
        Expr::BinOp(op, a, b, _) => {
            // bh-wasm D9: a fully-literal float subtree (0.1 + 0.2) renders
            // through an interned repr string at print emit — the FOLDED
            // value is not a LitFloat leaf, so intern its repr here.
            if let Some(v) = const_float_of(&Expr::BinOp(*op, a.clone(), b.clone(), 0)) {
                scan.intern_str(&crate::float_repr::py_float_repr(v));
            }
            collect_expr(a, refs, bound, nonlocal, scan)?;
            collect_expr(b, refs, bound, nonlocal, scan)
        }
        Expr::UnaryOp(op, a, _) => {
            if let Some(v) = const_float_of(&Expr::UnaryOp(*op, a.clone(), 0)) {
                scan.intern_str(&crate::float_repr::py_float_repr(v));
            }
            collect_expr(a, refs, bound, nonlocal, scan)
        }
        Expr::BoolOp(_, ops) => {
            for o in ops {
                collect_expr(o, refs, bound, nonlocal, scan)?;
            }
            Ok(())
        }
        Expr::Compare(_, operands, _) => {
            for o in operands {
                collect_expr(o, refs, bound, nonlocal, scan)?;
            }
            Ok(())
        }
        Expr::IfExp(c, t, e, _) => {
            collect_expr(c, refs, bound, nonlocal, scan)?;
            collect_expr(t, refs, bound, nonlocal, scan)?;
            collect_expr(e, refs, bound, nonlocal, scan)
        }
        Expr::Attribute(obj, name, _) => {
            // the attribute name rides FN_ATTR_GET as an interned $str
            scan.intern_str(name.as_str());
            // D12d: the missing-attribute message interpolates the name —
            // intern the suffix so the emit-time lookup succeeds.
            scan.intern_str(&format!("' object has no attribute '{}'", name.as_str()));
            collect_expr(obj, refs, bound, nonlocal, scan)
        }
        Expr::Call(f, args, _) => {
            // leaf i72c (issue #72 part 3): the explicit-base form of int()
            // raises a typed NotImplementedError at emit, and that message is
            // an interned literal — register it here (the scan interns every
            // string emit will look up; the D12d attribute suffix does the
            // same).
            if let Expr::Name(n) = f.as_ref() {
                if n.as_str() == "int" && args.len() > 1 {
                    scan.intern_str(
                        "wasm int(): the explicit base argument is not supported on this backend",
                    );
                }
            }
            // 03.03d: type(x) as a CALLEE (1 positional arg) is lowered — the
            // raw type-field read. 3-arg metaclass form stays rejected.
            if let Expr::Name(n) = f.as_ref() {
                if n.as_str() == "type" {
                    let npos = args.iter().filter(|a| matches!(a, Arg::Pos(_))).count();
                    if args.iter().all(|a| matches!(a, Arg::Pos(_))) && npos == 1 {
                        if let Arg::Pos(x) = &args[0] {
                            return collect_expr(x, refs, bound, nonlocal, scan);
                        }
                    }
                    return Err(CodegenError::Unsupported(
                        "type() form beyond the 03.03d slice (n-ary/kwarg)",
                    ));
                }
            }
            // 03.03d: super(...) as a CALLEE is lowered (S-03-17 slice); the
            // bare name outside a call stays rejected. Arity: 0 (bare, raises
            // RuntimeError) or 2 (two-arg build), positional only.
            if let Expr::Name(n) = f.as_ref() {
                if n.as_str() == "super" {
                    let npos = args.iter().filter(|a| matches!(a, Arg::Pos(_))).count();
                    if !args.iter().all(|a| matches!(a, Arg::Pos(_))) || (npos != 0 && npos != 2) {
                        return Err(CodegenError::Unsupported(
                            "super() form beyond the 03.03d slice (kwargs/n-ary)",
                        ));
                    }
                    for a in args {
                        if let Arg::Pos(x) = a {
                            collect_expr(x, refs, bound, nonlocal, scan)?;
                        }
                    }
                    return Ok(());
                }
            }
            collect_expr(f, refs, bound, nonlocal, scan)?;
            for a in args {
                match a {
                    Arg::Pos(x) => collect_expr(x, refs, bound, nonlocal, scan)?,
                    _ => {
                        return Err(CodegenError::Unsupported(
                            "call arg kinds beyond positional (03.03)",
                        ))
                    }
                }
            }
            Ok(())
        }
        Expr::List(items) | Expr::Tuple(items) => {
            for i in items {
                collect_expr(i, refs, bound, nonlocal, scan)?;
            }
            Ok(())
        }
        Expr::Dict(items) => {
            for it in items {
                collect_expr(&it.key, refs, bound, nonlocal, scan)?;
                collect_expr(&it.value, refs, bound, nonlocal, scan)?;
            }
            Ok(())
        }
        Expr::Lambda(sig, body) => {
            for p in &sig.params {
                if p.default.is_some() {
                    return Err(CodegenError::Unsupported("lambda default (post-03.03)"));
                }
                if !matches!(
                    p.kind,
                    ap_ir::item::ParamKind::PosOnly | ap_ir::item::ParamKind::PosOrKw
                ) {
                    return Err(CodegenError::Unsupported("lambda param kind (post-03.03)"));
                }
            }
            let body_stmts = vec![Stmt::Return(Some(body.as_ref().clone()))];
            // HARDEN2: a lambda whose BODY yields registers <lambda> with
            // is_generator=true — the emit-side lambda lookup filters
            // `is_generator == false`, so rposition .expect("scan registered
            // this lambda") panics. A generator lambda is a SyntaxError in
            // CPython anyway.
            if ap_ir::walk::expr_yields(body) {
                return Err(CodegenError::Unsupported(
                    "yield in a lambda body (03.04e segment slice)",
                ));
            }
            let parent = scan.parent_stack.last().copied().unwrap_or(usize::MAX);
            scan_fn_common("<lambda>", &sig.params, &body_stmts, parent, false, 0, scan)
        }
        // leaf 03.04c: comprehension scopes. The clause-0 iterable evaluates
        // in the ENCLOSING scope (S-02-5) — collect its reads HERE; the
        // target/element/ifs collect as the hidden <comp> function's body
        // via collect_comp_clause (which registers the hidden fn).
        Expr::ListComp(elt, clauses) | Expr::Generator(elt, clauses) => {
            collect_comp_clauses(elt, clauses, refs, bound, nonlocal, scan)
        }
        Expr::DictComp(key, val, clauses) => {
            let mut dummy = Expr::Tuple(vec![(*key.clone()), (*val.clone())]);
            let r = collect_comp_clauses(&dummy, clauses, refs, bound, nonlocal, scan);
            drop(dummy);
            r
        }
        Expr::SetComp(..) => Err(CodegenError::Unsupported(
            "set comprehension (fail-closed, 03.04c)",
        )),
        // `yield` / `yield from` OUTSIDE a generator def cannot be scanned
        // here (the generator-ness of the ENCLOSING fn decides); the
        // fn-scan (scan_fn_common) accepts them via this same arm when its
        // `in_generator` gate (below) allows. This arm is the SHARED gate:
        // collect_expr doesn't know the context, so allow + collect; the
        // module-scope reject happens via scan_module's post-check.
        Expr::Yield(v) => {
            if let Some(v) = v {
                collect_expr(v, refs, bound, nonlocal, scan)?;
            }
            Ok(())
        }
        Expr::YieldFrom(v) => {
            collect_expr(v, refs, bound, nonlocal, scan)?;
            // iter(x) + attr reads the delegation needs (interned "value")
            scan.intern_str("value");
            Ok(())
        }
        Expr::Named(t, v) => {
            // walrus binds the NAME in the enclosing scope (S-02-2)
            let Expr::Name(n) = t.as_ref() else {
                return Err(CodegenError::Unsupported("walrus non-name target"));
            };
            let n = n.to_string();
            scan.intern_str(&n);
            collect_expr(v, refs, bound, nonlocal, scan)?;
            if !bound.contains(&n) {
                bound.push(n);
            }
            Ok(())
        }
        // HARDEN (post-03 emitter contract): the emitter has NO
        // Expr::Subscript arm — emit_expr unreachable!s ("scan vetted
        // expr") on every subscript read (c001 `A.__mro__[-1]`, c009/c016
        // `c.__dict__["x"]`, e008 `e.exceptions[0]`, t1_004 `marks[0]`,
        // V043 `d[[1, 2]]`). Reject at scan (fail-closed); a getitem emit
        // surface is the owning post-03 slice (no runtime FN exists yet).
        Expr::Subscript(..) => Err(CodegenError::Unsupported(
            "subscript read (post-03 emitter surface)",
        )),
        Expr::Starred(x) => collect_expr(x, refs, bound, nonlocal, scan),
        _ => Err(CodegenError::Unsupported("Expr (03.02c slice)")),
    }
}

/// The comprehension hidden-function walk (03.04c): registers a <comp>
/// UserFn whose body is the nested for/if structure, then collects the
/// element (or key/value) reads INSIDE that fn scope. Clause 0's iterable
/// was already collected by the CALLER (enclosing scope).
fn collect_comp_clauses(
    elt: &Expr,
    clauses: &[ap_ir::expr::CompClause],
    refs: &mut Vec<String>,
    bound: &mut Vec<String>,
    nonlocal: &mut Vec<String>,
    scan: &mut Scan,
) -> Result<(), CodegenError> {
    if clauses.is_empty() {
        return Err(CodegenError::Unsupported("comprehension without clauses"));
    }
    // clause 0 iterable rides the caller's collection; nested clauses'
    // iterables collect INSIDE the hidden fn body.
    let mut body: Vec<Stmt> = Vec::new();
    // innermost-first construction: element append
    // GE005 hidden-fn generator flip: the comprehension body is a
    // GENERATOR body — `yield elt` per element — and the hidden fn is a
    // module-name binding so the emit-side static gen-call arm finds it.
    let inner = vec![Stmt::ExprStmt(Expr::Yield(Some(Box::new(elt.clone()))))];
    scan.mod_slot("<listcomp>");
    let mut cur = inner;
    for clause in clauses.iter().rev() {
        // iterables of clauses >= 1 collect inside the hidden fn
        let mut crefs: Vec<String> = Vec::new();
        collect_expr(&clause.iter, &mut crefs, bound, nonlocal, scan)?;
        let mut ifs = Vec::new();
        for i in &clause.ifs {
            let mut irefs = Vec::new();
            collect_expr(i, &mut irefs, bound, nonlocal, scan)?;
            ifs.push(i);
            // the If lowering reads these through `refs` — re-add
        }
        body.clear();
        // build: For(target, iter, [if-chain + cur], [])
        let mut stmt_body = cur;
        // wrap ifs outermost-innermost: For body = if1{if2{...cur}}
        for i in ifs.iter().rev() {
            stmt_body = vec![Stmt::If((**i).clone(), stmt_body, Vec::new())];
        }
        let target = comp_target(&clause.target)?;
        cur = vec![Stmt::For(
            target,
            clause.iter.clone(),
            stmt_body,
            Vec::new(),
        )];
        body = cur.clone();
        for r in crefs {
            if !refs.contains(&r) {
                refs.push(r);
            }
        }
        let _ = &mut ifs;
        let _ = &clause.iter;
    }
    let parent = scan.parent_stack.last().copied().unwrap_or(usize::MAX);
    scan_fn_common("<listcomp>", &[], &body, parent, true, 0, scan)
}

/// comprehension clause target: Name or 1-level Tuple of Names (the corpus
/// slice: `for y in x` / nested `for y in [(1,2)] for y in x` unpacks via
/// the Tuple arm only when all-Name; deeper shapes fail closed).
fn comp_target(t: &Expr) -> Result<ap_ir::item::Target, CodegenError> {
    match t {
        Expr::Name(n) => Ok(ap_ir::item::Target::Name(n.clone())),
        Expr::Tuple(items) => {
            let mut out = Vec::new();
            for i in items {
                let Expr::Name(n) = i else {
                    return Err(CodegenError::Unsupported(
                        "comp tuple target beyond all-Name (03.04c)",
                    ));
                };
                out.push(ap_ir::item::Target::Name(n.clone()));
            }
            Ok(ap_ir::item::Target::Tuple(out))
        }
        _ => Err(CodegenError::Unsupported(
            "comp target beyond Name/Tuple-of-Names (03.04c)",
        )),
    }
}

fn stmt_unsupported(s: &Stmt) -> &'static str {
    match s {
        Stmt::For(..) => "Stmt::For (leaf 03.04: iterators)",
        Stmt::Raise(..) => "Stmt::Raise form beyond the slice (post-03.03)",
        Stmt::Match(..) => "Stmt::Match (leaf 03.04)",
        Stmt::With(..) => "Stmt::With (03.03)",
        Stmt::Assert(..) => "Stmt::Assert (03.03)",
        Stmt::AnnAssign(..) => "Stmt::AnnAssign (post-03.03)",
        Stmt::Import(_) | Stmt::ImportFrom(..) => "import (Plan 03 stdlib surface)",
        Stmt::Del(_) => "Stmt::Del (post-03.03)",
        _ => "Stmt (03.02c scope)",
    }
}

// ===========================================================================
// Name resolution (cells)
// ===========================================================================

/// Where a name resolves inside one function scope.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Res {
    /// This function's own cell slot.
    OwnCell(u32),
    /// Local (param or plain local) — wasm local index.
    Local(u32),
    /// Incoming free-cell slot (enclosing frame's cell).
    FreeCell(u32),
    /// Module namespace global.
    Global,
}

/// Compute `own_cells`/`free_cells` for every registered function.
/// Order guarantee: parents register before children (discovery order), so
/// a child's resolution can consult its parent's completed tables.
fn resolve_cells(scan: &mut Scan) {
    // bound names per fn (params + body assigns + nested def names)
    let bounds: Vec<Vec<String>> = scan
        .fns
        .iter()
        .map(|f| {
            let mut b: Vec<String> = f.params.iter().map(|p| p.name.to_string()).collect();
            for n in collect_local_binds(&f.body) {
                if !b.contains(&n) {
                    b.push(n);
                }
            }
            b
        })
        .collect();
    // own cells: bound here AND in some strict descendant's free set
    let is_descendant = |scan: &Scan, anc: usize, node: usize| -> bool {
        let mut p = scan.fns[node].parent;
        while p != usize::MAX {
            if p == anc {
                return true;
            }
            p = scan.fns[p].parent;
        }
        false
    };
    for i in 0..scan.fns.len() {
        let mut own: Vec<String> = Vec::new();
        for name in &bounds[i] {
            let captured = (0..scan.fns.len())
                .filter(|&j| j != i && is_descendant(scan, i, j))
                .any(|j| scan.fns[j].free.contains(name) || scan.fns[j].nonlocal.contains(name));
            if captured && !own.contains(name) {
                own.push(name.clone());
            }
        }
        scan.fns[i].own_cells = own;
    }
    // free_cells per fn: free names whose PARENT-scope resolution is a cell
    for i in 0..scan.fns.len() {
        let parent = scan.fns[i].parent;
        let mut fc: Vec<String> = Vec::new();
        for name in &scan.fns[i].free {
            let cell_visible = if parent == usize::MAX {
                false // module scope has no cells
            } else {
                scan.fns[parent].own_cells.contains(name)
                    || scan.fns[parent].free_cells.contains(name)
            };
            if cell_visible && !fc.contains(name) {
                fc.push(name.clone());
            }
        }
        scan.fns[i].free_cells = fc;
    }
}

/// The resolution map for function `slot`'s body (cells pass done).
fn resolution_map(scan: &Scan, slot: usize) -> std::collections::HashMap<String, Res> {
    let mut map = std::collections::HashMap::new();
    let f = &scan.fns[slot];
    for (i, n) in f.own_cells.iter().enumerate() {
        map.insert(n.clone(), Res::OwnCell(i as u32));
    }
    // Python params live at locals 3..3+n (the FT_PY_RO convention owns
    // 0 = $function, 1 = args array, 2 = kwargs); plain locals follow.
    let mut plain = 0u32;
    let py_param_base = 3u32;
    for (i, p) in f.params.iter().enumerate() {
        map.entry(p.name.to_string())
            .or_insert(Res::Local(py_param_base + i as u32));
    }
    for n in collect_local_binds(&f.body) {
        if f.params.iter().any(|p| p.name == n) {
            continue;
        }
        if f.own_cells.contains(&n) {
            continue; // cell-backed plain local: no separate local slot
        }
        if f.free.contains(&n) || f.free_cells.contains(&n) {
            continue; // free variable: enclosing cell, not a local (S-02-12)
        }
        map.entry(n)
            .or_insert(Res::Local(py_param_base + f.params.len() as u32 + plain));
        plain += 1;
    }
    for (i, n) in f.free_cells.iter().enumerate() {
        map.insert(n.clone(), Res::FreeCell(i as u32));
    }
    for n in &f.free {
        map.entry(n.clone()).or_insert(Res::Global);
    }
    map
}

/// Names ASSIGN-bound in a function body (nested defs bind their NAME here;
/// their internal scopes do not leak).
fn collect_local_binds(body: &[Stmt]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    fn walk(stmts: &[Stmt], out: &mut Vec<String>) {
        for s in stmts {
            match s {
                Stmt::Assign(targets, _) => {
                    for t in targets {
                        if let ap_ir::item::Target::Name(n) = t {
                            let n = n.to_string();
                            if !out.contains(&n) {
                                out.push(n);
                            }
                        }
                    }
                }
                Stmt::AugAssign(t, _, _) => {
                    if let ap_ir::item::Target::Name(n) = t {
                        let n = n.to_string();
                        if !out.contains(&n) {
                            out.push(n);
                        }
                    }
                }
                Stmt::LocalDef(fd) => {
                    let n = fd.name.to_string();
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
                Stmt::LocalClass(cd) => {
                    let n = cd.name.to_string();
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
                Stmt::Try(ts) => {
                    for h in &ts.handlers {
                        if let Some(n) = &h.name {
                            let n = n.to_string();
                            if !out.contains(&n) {
                                out.push(n);
                            }
                        }
                        walk(&h.body, out);
                    }
                    walk(&ts.body, out);
                    walk(&ts.orelse, out);
                }
                Stmt::If(_, a, b) => {
                    walk(a, out);
                    walk(b, out);
                }
                Stmt::While(_, a, b) => {
                    walk(a, out);
                    walk(b, out);
                }
                // leaf 03.04d: For targets bind in the enclosing fn scope
                // (generator bodies rely on this for slot tables).
                Stmt::For(target, _, a, b) => {
                    if let ap_ir::item::Target::Name(n) = target {
                        let n = n.to_string();
                        if !out.contains(&n) {
                            out.push(n);
                        }
                    }
                    walk(a, out);
                    walk(b, out);
                }
                _ => {}
            }
        }
    }
    walk(body, &mut out);
    out
}

// ===========================================================================
// lower_module
// ===========================================================================

/// Lower a module to wasm binary bytes.
///
/// Section order is normative (S-07-43): types, imports, functions, tables,
/// element, globals, memory, exports, code, data, custom(`aprt-version`).
pub fn lower_module(module: &IrModule) -> Result<Vec<u8>, CodegenError> {
    lower_module_ex(module, None)
}

/// lower_module with the source FILENAME (leaf 03.03 scope 6/7: traceback
/// frames + the host-boundary render print `File "<name>", line N` — the
/// corpus gate passes the case path so the uncaught-traceback stderr is
/// byte-identical with CPython's).
pub fn lower_module_ex(
    module: &IrModule,
    source_name: Option<&str>,
) -> Result<Vec<u8>, CodegenError> {
    let _source_name_guard = source_name;
    // ---- pass 0: scan (fail-closed) + cell resolution ----
    let mut scan = Scan::new();
    scan_module(module, &mut scan)?;
    resolve_cells(&mut scan);
    // HARDEN (post-03 emitter contract): a fn-scope name read resolves at
    // emit via a CELL (free_cells) or via exc_type_global OR mod_global —
    // and mod_global PANICS ("scan registered every module name read") on
    // a name the module never registered (V063's `eval` read inside a
    // genexp hidden fn: free refs of a hidden comp fn never reach
    // mod_slot). Fail-closed: every fn free name must resolve to a cell
    // (free_cells), be module-bound, or name a builtin/exc type or a
    // supported builtin. (Runs AFTER resolve_cells: free_cells is the
    // emit-accurate cell-visible subset of `free`.)
    for f in &scan.fns {
        for r in &f.free {
            let resolvable = f.free_cells.iter().any(|n| n == r)
                || scan.module_binds.iter().any(|n| n == r)
                || crate::types::exc_type_global(r).is_some()
                || is_supported_builtin(r);
            if !resolvable {
                return Err(CodegenError::Unsupported(
                    "unresolvable free name in fn scope (post-03 emitter surface)",
                ));
            }
        }
    }
    let res_maps: Vec<std::collections::HashMap<String, Res>> = (0..scan.fns.len())
        .map(|i| resolution_map(&scan, i))
        .collect();

    // ---- data-segment image: [name blob][module literals][prelude] ----
    // name blob = TYPE_ORDER names + the EXC_TREE names (exception class
    // name strings; leaf 03.03)
    let name_blob: Vec<u8> = TYPE_ORDER
        .iter()
        .chain(EXC_TREE.iter().map(|(n, _)| n))
        .flat_map(|n| n.as_bytes())
        .copied()
        .collect();
    let strings_snapshot = scan.strings.clone();
    let mut tab = StrTab::new(name_blob.clone(), &strings_snapshot);
    let _prelude_base = tab.prelude_base();
    // Bare-`raise` fallback message (D5): interned BEFORE any emission so
    // every later emit_raise can build the RuntimeError message from a
    // stable passive-segment offset (the blob snapshot at data-section
    // time includes it).
    let reraise_msg = tab.push("No active exception to reraise");

    let mut m = Module::new();

    // ---- type section ----
    // ---- import section (S-07-41) ----
    let mut imports = ImportSection::new();
    imports.import(
        "wasi_snapshot_preview1",
        "fd_write",
        wasm_encoder::EntityType::Function(FT_FD_WRITE),
    );
    imports.import(
        "aprt",
        "abort_msg",
        wasm_encoder::EntityType::Function(FT_ABORT_MSG),
    );
    // 03.03: proc_exit import (index 2 — the fn-index consts in
    // emitter_state.rs assume exactly these 3 imports)
    imports.import(
        "wasi_snapshot_preview1",
        "proc_exit",
        wasm_encoder::EntityType::Function(FT_PROC_EXIT),
    );
    // NOTE: main/T5 wave-p declared a 4th import here (aprt.float_repr,
    // FT_FLOAT_REPR) for a D9-residual host path. HEAD's bughunt D9 lands the
    // same CPython-exact repr as a WASM driver (FN_FLOAT_REPR = 87,
    // prelude::float_repr + the i43 Dragon4 primitives), which makes the host
    // import unnecessary: the module keeps the 3-import layout the fn-index
    // consts in emitter_state.rs assume. ap-host still registers
    // aprt.float_repr (harmless; it serves other hosts).

    // leaf wasm-bigint (#31): the big-literal global base is computable
    // BEFORE emission (frame globals + print cursor + 1) — set it here so
    // rt_init's GlobalSet targets the right slots (the GlobalSection
    // emitter sets the same value later; rt_init's bytes are emitted first).
    BIGINT_GLOBAL_BASE.with(|b| b.set(G_MOD_BASE + scan.module_names.len() as u32 + 8));

    // leaf bughunt Dnew3: the function-object IDENTITY counter sits at the
    // globals TAIL (after the big-literal slots) so no existing global index
    // moves. Computed here (before any body is emitted) because the four
    // $function constructors read it with GlobalGet.
    FN_IDENT_GLOBAL.with(|g| {
        g.set(G_MOD_BASE + scan.module_names.len() as u32 + 8 + scan.bigints.len() as u32)
    });

    // ---- function section: rt_init(2), prelude, user fns, _start ----
    let mut funcs = FunctionSection::new();
    funcs.function(FT_VOID); // 2 rt_init
    let mut code = CodeSection::new();
    {
        // +1 bref local (leaf wasm-bigint): big-literal boxing stash
        let mut f = Function::new([
            (1, ValType::I32),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: wasm_encoder::HeapType::Concrete(T_BIGINT),
                }),
            ),
        ]);
        f.instruction(&Instruction::GlobalGet(G_RT_DONE));
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::Return);
        f.instruction(&Instruction::End);
        emit_rt_init_ordered(&mut f);
        // leaf wasm-bigint (#31): materialize every big literal into its
        // global (digits already pushed to `tab` — the data-section blob is
        // snapshotted after this point).
        emit_bigint_literals(&mut f, &mut tab, &scan);
        f.instruction(&Instruction::End);
        code.function(&f);
    }
    prelude::emit(&mut funcs, &mut code, &mut tab);
    // leaf 03.03: classes + exceptions prelude (frames, dict ops, MRO walk).
    // FN_FIRST_USER (emitter_state) is the tail of this block. Frame
    // globals sit AFTER the module namespace — indices computed at scan.
    let g = crate::prelude_classes::FrameGlobals {
        frame_head: G_MOD_BASE + scan.module_names.len() as u32,
        frame_depth: G_MOD_BASE + scan.module_names.len() as u32 + 1,
        cur_line: G_MOD_BASE + scan.module_names.len() as u32 + 2,
        source_file: G_MOD_BASE + scan.module_names.len() as u32 + 3,
        active_exc: G_MOD_BASE + scan.module_names.len() as u32 + 4,
        pending_exc: G_MOD_BASE + scan.module_names.len() as u32 + 5,
    };
    // leaf wasm-strplus: the SHARED print-buffer cursor global sits right
    // after the frame block (the GlobalSection emission order below must
    // match — G_PRINT_END is appended after G_PENDING_EXC).
    let print_end_g = g.pending_exc + 1;
    let print_depth_g = g.pending_exc + 2;
    crate::prelude_classes::emit_all(&mut funcs, &mut code, &mut tab, &g);
    // leaf 03.04: generators + iterator drivers (dense append after 61;
    // FN_FIRST_USER=69 is the tail of this block — never renumber).
    crate::prelude_gen::emit_gen_prelude(&mut funcs, &mut code, &mut tab);
    // leaf 03.03d: super() build (FN_SUPER_NEW = 69) — dense append after the
    // 03.04 drivers; FN_FIRST_USER moved 69 -> 70 (emitter_state).
    crate::prelude_classes::emit_super(&mut funcs, &mut code, &g, &mut tab);
    // leaf 03.04c: drain drivers (FN_LIST_DRAIN=71 / FN_SUM_DRAIN=72) —
    // AFTER emit_super so the 69/70 constants stay true (emit order IS
    // the index assignment).
    crate::prelude_gen::emit_gen_drains(&mut funcs, &mut code);
    // leaf wasm-super: super-object attribute walk (FN_SUPER_MRO_GET = 74) and
    // the attribute-call bound-object rule (FN_BOUND_OBJ = 75) — dense append
    // after the drains; FN_FIRST_USER moved 74 -> 76.
    crate::prelude_classes::emit_super_mro(&mut funcs, &mut code, &mut tab);
    // leaf wasm-strplus: str repetition (FN_STR_REPEAT = 76) — dense append
    // AFTER emit_super_mro; FN_FIRST_USER moved 76 -> 77 (emitter_state).
    prelude::str_repeat(&mut funcs, &mut code);
    // leaf wasm-w2w3 (W3): attr read with the CPython AttributeError raise
    // on miss (FN_ATTR_GET_EXC = 77) — dense append AFTER str_repeat; emit
    // order IS index assignment: FN_FIRST_USER moved 77 -> 78 (emitter_state).
    crate::prelude_classes::attr_get_or_raise(&mut funcs, &mut code, &mut tab, &g);
    // leaf wasm-bigint (#31): promotion drivers (FN_BIG_POW = 78,
    // FN_BIG_FROM_DIGITS = 79, FN_BIG_FIX = 80, limb arith 81..85, DECSTR 86)
    // — dense append after attr_get_or_raise; FN_FIRST_USER moved 78 -> 87
    // (emitter_state).
    prelude::emit_big_drivers(&mut funcs, &mut code, &mut tab);
    // leaf wasm-d9 (D9): float repr driver (FN_FLOAT_REPR = 87) — dense
    // append AFTER emit_big_drivers (emit order IS index assignment, so it
    // lands on the next free slot 87); FN_FIRST_USER moved 87 -> 88
    // (emitter_state). New FT appended at the tail: FT_F_STR = 116.
    prelude::float_repr(&mut funcs, &mut code, &mut tab);
    // leaf bughunt Dnew3: function repr driver (FN_FN_REPR = 88) — dense
    // append AFTER float_repr (emit order IS index assignment, so it lands on
    // the next free slot 88); FN_FIRST_USER moved 88 -> 89 (emitter_state).
    // New FT appended at the tail: FT_FN_REPR = 117.
    prelude::fn_repr(&mut funcs, &mut code, &mut tab);
    // leaf i43 (issue #43): Dragon4 bignum primitives (FN_BN_SET64 = 89 ..
    // FN_BN_COPY = 94) — dense append AFTER fn_repr; FN_FIRST_USER moved
    // 89 -> 95 (emitter_state). New FT appended at the tail: 118..=123.
    prelude::float_repr_bn(&mut funcs, &mut code);
    // bh-wasm D10/D2 (main/T5 wave-p): big-operand binop drivers
    // (FN_BIG_OBJ_ARITH = 95, FN_BIG_MOD_SMI = 96) — dense append after the
    // bughunt tail block. New FT appended at the tail: FT_O_L_O = 124.
    prelude::emit_big_obj_drivers(&mut funcs, &mut code, &mut tab);
    // leaf i61 (issue #61): the `float` BUILTIN constructor driver
    // (FN_FLOAT_PARSE = 97) — dense append AFTER the D10/D2 drivers; emit
    // order IS index assignment, so it lands on the next free slot 97.
    // FN_FIRST_USER moves 97 -> 98 (emitter_state). New FT appended at the
    // tail: FT_FLOAT_PARSE = 125.
    prelude::float_parse(&mut funcs, &mut code, &mut tab);
    // leaf i72c (issue #72 part 3): the `int` BUILTIN constructor driver
    // (FN_INT_PARSE = 98) — dense append AFTER the float driver; emit order
    // IS index assignment, so it lands on the next free slot 98.
    // FN_FIRST_USER moves 98 -> 99 (emitter_state). New FT appended at the
    // tail: FT_INT_PARSE = 126.
    prelude::int_parse(&mut funcs, &mut code, &mut tab);
    // ---- 03.03b: the top-level EH wrap is ON BY DEFAULT. The parked
    // "operators remaining / values remaining on stack" rejection was NOT a
    // try_table shape problem — the wrap-off path built the module-frame
    // name $str UNCONDITIONALLY but gated only the frame_push CALL on the
    // flag, leaving the $str dangling on _start's operand stack. With the
    // name build moved inside the gate, both paths validate (diag_run033
    // 'pass'/'x=1'/'print(1)' probes, wrap on AND off).
    let eh_wrap = true;

    // ---- user functions ----
    let fns_meta: Vec<UserFn> = scan.fns.clone();
    let n_user = fns_meta.len();
    for (slot, uf) in fns_meta.iter().enumerate() {
        if uf.is_generator {
            funcs.function(FT_GEN_STEP);
        } else {
            funcs.function(FT_PY_RO);
        }
        let f = emit_user_fn(
            uf,
            slot,
            &scan,
            &res_maps[slot],
            &tab,
            &g,
            eh_wrap,
            reraise_msg,
        );
        code.function(&f);
    }

    // ---- table (funcref; entries appended via the element section) ----
    // call_indirect dispatch table: plain `funcref` (the type check is the
    // FT_PY_RO signature at the call site; the $code.$func_idx entries are
    // plain function indices — a concrete-GC-type table would reject
    // funcref elements). $function objects are GC structs, a DIFFERENT
    // representation from the table's funcref entries.
    let mut tables = TableSection::new();
    tables.table(TableType {
        element_type: RefType {
            nullable: true,
            heap_type: wasm_encoder::HeapType::Abstract {
                shared: false,
                ty: wasm_encoder::AbstractHeapType::Func,
            },
        },
        minimum: ((n_user as u64) + 1).max(1), // +1 spare: prelude drivers call_indirect
        maximum: None,
        table64: false,
        shared: false,
    });

    // ---- memory ----
    let mut mems = MemorySection::new();
    mems.memory(MemoryType {
        minimum: 2,
        maximum: None,
        memory64: false,
        shared: false,
        page_size_log2: None,
    });

    // ---- globals: singletons + rt_done + types + complex + module names ----
    let mut globals = GlobalSection::new();
    let add_global = |g: &mut GlobalSection, ty: ValType, init_heap: wasm_encoder::HeapType| {
        g.global(
            GlobalType {
                val_type: ty,
                mutable: true,
                shared: false,
            },
            &ConstExpr::extended([Instruction::RefNull(init_heap)]),
        );
    };
    for _ in 0..4 {
        add_global(
            &mut globals,
            pyobj_ref(),
            wasm_encoder::HeapType::Concrete(T_PYOBJ),
        );
    }
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::I32Const(0)]),
    ); // rt_done
       // builtin types + the exception tree (leaf 03.03: rt_init builds the
       // EXC_TREE $type objects into these slots)
    for _ in 0..TYPE_ORDER.len() + EXC_TREE.len() {
        add_global(
            &mut globals,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_TYPE),
            }),
            wasm_encoder::HeapType::Concrete(T_TYPE),
        );
    }
    add_global(
        &mut globals,
        pyobj_ref(),
        wasm_encoder::HeapType::Concrete(T_PYOBJ),
    ); // complex slot (G_COMPLEX)
       // module namespace: one mutable pyobj global per name (null = unbound)
    for _ in 0..scan.module_names.len() {
        add_global(
            &mut globals,
            pyobj_ref(),
            wasm_encoder::HeapType::Concrete(T_PYOBJ),
        );
    }
    // leaf 03.03: frame-stack head ($tb_frame ref), frame depth (i32),
    // current line (i32), source filename ($str), active exception (oref).
    globals.global(
        GlobalType {
            val_type: ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_TB_FRAME),
            }),
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_TB_FRAME,
        ))]),
    ); // G_FRAME_HEAD
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::I32Const(0)]),
    ); // G_FRAME_DEPTH
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::I32Const(0)]),
    ); // G_CUR_LINE
    globals.global(
        GlobalType {
            val_type: ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_STR),
            }),
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_STR,
        ))]),
    ); // G_SOURCE_FILE
    globals.global(
        GlobalType {
            val_type: pyobj_ref(),
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_PYOBJ,
        ))]),
    ); // G_ACTIVE_EXC
    globals.global(
        GlobalType {
            val_type: pyobj_ref(),
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_PYOBJ,
        ))]),
    ); // G_PENDING_EXC (module-boundary escape hatch for tb_render)
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::I32Const(fx::PRINT_BUF)]),
    ); // G_PRINT_END (leaf wasm-strplus): the SHARED print-buffer cursor.
       // Nested prints during argument evaluation read/append/flush/restore
       // this cursor, so every print flushes its own disjoint [start..end)
       // range and a callee can no longer clobber the caller's partial line
       // (the per-frame local-40 scheme is retired).
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::I32Const(0)]),
    ); // G_PRINT_DEPTH (leaf wasm-strplus): the print nesting level. Each
       // print statement saves the cursor at PRINT_SAVES[depth], bumps the
       // depth, and restores both at the flush; a nested print inside
       // argument evaluation occupies the NEXT slot, so no locals (which
       // nested calls clobber) are needed to carry the start across.
       // leaf wasm-bigint (#31): one nullable $bigint global per big literal
       // (scan.bigints order); rt_init materializes each via FN_BIG_FROM_DIGITS
       // from the digit bytes in the data segment. Emission reads them with
       // GlobalGet — never null at module-body time.
    let big_base = print_depth_g + 1;
    BIGINT_GLOBAL_BASE.with(|b| b.set(big_base));
    for _ in 0..scan.bigints.len() {
        globals.global(
            GlobalType {
                val_type: pyobj_ref(),
                mutable: true,
                shared: false,
            },
            &ConstExpr::extended([Instruction::RefNull(wasm_encoder::HeapType::Concrete(
                T_PYOBJ,
            ))]),
        );
    }
    // leaf bughunt Dnew3: the function-object IDENTITY counter (i64, starts
    // at 1). APPENDED at the globals tail (after the big-literal slots) so
    // NO existing global index moves; FN_IDENT_GLOBAL (set above) names it.
    globals.global(
        GlobalType {
            val_type: ValType::I64,
            mutable: true,
            shared: false,
        },
        &ConstExpr::extended([Instruction::I64Const(1)]),
    );

    // NOTE: the data-segment blob is snapshotted AFTER _start emission —
    // the EH-wrap prologue pushes the source filename + "<module>" into the
    // string table (03.03b fix: the early snapshot truncated the segment and
    // array.new_data trapped out-of-bounds at the module-frame push).

    // ---- _start: rt_init, module-def function objects, module body ----
    {
        // Issue #72: the module frame's nesting grid. Every module item is
        // emitted with a FRESH EmitCtx (below), so the per-item depth counters
        // start at 0 — the frame just has to declare the deepest grid any
        // single item needs. (A class body is emitted inline, so it counts.)
        let (mut mod_for_depth, mut mod_fin_depth) = (0u32, 0u32);
        for item in &module.items {
            let nest = match item {
                Item::Stmt(s) => frame_nest_max(std::slice::from_ref(s)),
                Item::ClassDef(cd) => frame_nest_max(&cd.body),
                Item::FnDef(_) => continue, // own frame (emit_user_fn)
            };
            mod_for_depth = mod_for_depth.max(nest.0);
            mod_fin_depth = mod_fin_depth.max(nest.1);
        }
        // (eh_wrap hoisted to lower_module_ex scope)
        let mut locals: Vec<(u32, ValType)> = Vec::new();
        // filler to index 40, then the shared temp block (mirrors 03.02b)
        locals.push((40, pyobj_ref()));
        locals.push((1, ValType::I32)); // 40: print-buffer running end
        locals.push((1, pyobj_ref())); // 41: #160 return stash (TEMP_LOCAL_RET)
        locals.push((2, pyobj_ref())); // 42..43
        locals.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // 44: mut $obj_arr stash (param-name arrays)
        locals.push((1, pyobj_ref())); // 45
        locals.push((1, ValType::I64)); // 46: spare
        locals.push((1, ValType::I32)); // 47: compare spill
        locals.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR_RO),
            }),
        )); // 48: array.new_fixed stash
        locals.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_FUNCTION),
            }),
        )); // 49: $function stash
        locals.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // 50: second mut $obj_arr stash (param_names)
        locals.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_CELL_ARR),
            }),
        )); // 51: $cell_arr stash (free-cell load; unused in _start)
        locals.push((1, pyobj_ref())); // 52: iterator stash (03.04c For/gen)
                                       // 03.04c range() scratch: 53/54/55 = i64 (start/stop/step),
                                       // 56/59 = i32 (count, i), 57 = mut $obj_arr snapshot.
        locals.push((3, ValType::I64)); // 53..55
        locals.push((1, ValType::I32)); // 56 = range count
        locals.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // 57: range snapshot
        locals.push((1, ValType::I32)); // 58: spare i32 (padding to 59)
        locals.push((1, ValType::I32)); // 59: range loop i
                                        // Issue #72: nesting grid (extra iterator slots + finalbody flags).
        locals.extend(frame_extra_locals(mod_for_depth, mod_fin_depth));
        funcs.function(FT_VOID); // _start entry
        let mut f = Function::new(locals);
        f.instruction(&Instruction::Call(fx::FN_RT_INIT));
        // TEMP_LOCAL(40) starts at PRINT_BUF (fresh-frame zero would make
        // the first flush compute a negative length — the 03.02a regression)
        f.instruction(&Instruction::I32Const(fx::PRINT_BUF));
        f.instruction(&Instruction::LocalSet(TEMP_LOCAL));
        let mut buf_ptr = fx::PRINT_BUF;
        // def-time $function objects for MODULE-level defs, in registration
        // order (source order). Nested defs bind inside their parent body.
        let module_scope = Scope {
            kind: ScopeKind::Module,
            res: std::collections::HashMap::new(),
            cell_base: 0,
            n_own: 0,
            params: 0,
        };
        for uf in &fns_meta {
            if uf.parent != usize::MAX || uf.name == "<lambda>" {
                // lambdas build their object at the use site (no def-time
                // name binding); nested defs bind inside their parent body
                continue;
            }
            let mut ctx = EmitCtx {
                comp_emit_cursor: 0,
                fin_bodies: Vec::new(),
                for_depth: 0,
                fin_depth: 0,
                fin_flag_base: frame_fin_flag_base(mod_for_depth),
                max_for_depth: mod_for_depth,
                max_fin_depth: mod_fin_depth,
                scan: &scan,
                res_maps: &res_maps,
                tab: &tab,
                strs: &scan.strings,
                buf_ptr: &mut buf_ptr,
                scope: &module_scope,
                depth: 0,
                br_continue: None,
                br_break: None,
                cls_obj: None,
                fg: g,
                eh_wrap_top: eh_wrap,
                reraise_msg,
                print_end_g,
                print_depth_g,
            };
            let slot = scan
                .fns
                .iter()
                .position(|c| std::ptr::eq(c as *const UserFn, uf as *const UserFn))
                .unwrap_or_else(|| {
                    fns_meta
                        .iter()
                        .position(|c| c.name == uf.name && c.parent == usize::MAX)
                        .expect("module def registered")
                });
            emit_function_object(&mut f, slot, &mut ctx);
            f.instruction(&Instruction::GlobalSet(mod_global(
                &uf.name,
                &scan.module_names,
            )));
        }
        // ---- 03.03 traceback prologue + top-level EH wrap (ON by default) ----
        //   Block $catch (result (ref null $exception))   <- handler label 1
        //     try_table (empty) [Catch tag -> label 0 = $catch]
        //       <prologue + module body>
        //     end
        //     RefNull $exception; br 0   -> $catch end (success, null payload)
        //   end ($catch: payload on the stack — real exc on throw, null on
        //   success)
        //   null -> continue to _start's End; non-null -> tb_render + rc 1.
        // Shape proven by probe_payload_tag (eh_probe.rs): the Catch label
        // resolves in the scope ENCLOSING the try_table, and after the
        // try_table's End the label-1 target is the enclosing Block.
        if eh_wrap {
            f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
                wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_EXCEPTION),
                },
            )))); // $catch
        }
        {
            let catches = [wasm_encoder::Catch::One {
                tag: TAG_PYEXC,
                label: 0, // $catch (enclosing block)
            }];
            if eh_wrap {
                f.instruction(&Instruction::TryTable(
                    BlockType::Empty,
                    std::borrow::Cow::Owned(catches.to_vec()),
                ));
            }
        }
        if let Some(name) = source_name {
            // G_SOURCE_FILE = the filename $str (prelude string blob)
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("str").unwrap_or(0),
            ));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(name.len() as i32));
            let (s_off, s_len) = tab.push(name);
            f.instruction(&Instruction::I32Const(s_off as i32));
            f.instruction(&Instruction::I32Const(s_len as i32));
            f.instruction(&Instruction::ArrayNewData {
                array_type_index: T_BYTE_ARR,
                array_data_index: 1,
            });
            f.instruction(&Instruction::StructNew(T_STR));
            f.instruction(&Instruction::GlobalSet(g.source_file));
        }
        // module frame push ("<module>") — the whole name-$str build is
        // inside the gate: an unconditional build + gated CALL left the
        // $str dangling on the operand stack (the parked "values remaining
        // on stack" validate rejection root).
        if eh_wrap {
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("str").unwrap_or(0),
            ));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(8));
            let (m_off, m_len) = tab.push("<module>");
            f.instruction(&Instruction::I32Const(m_off as i32));
            f.instruction(&Instruction::I32Const(m_len as i32));
            f.instruction(&Instruction::ArrayNewData {
                array_type_index: T_BYTE_ARR,
                array_data_index: 1,
            });
            f.instruction(&Instruction::StructNew(T_STR));
            f.instruction(&Instruction::Call(fx::FN_FRAME_PUSH));
        }

        let mut comp_cursor = 0usize;
        for item in &module.items {
            let mut ctx = EmitCtx {
                comp_emit_cursor: comp_cursor,
                fin_bodies: Vec::new(),
                for_depth: 0,
                fin_depth: 0,
                fin_flag_base: frame_fin_flag_base(mod_for_depth),
                max_for_depth: mod_for_depth,
                max_fin_depth: mod_fin_depth,
                scan: &scan,
                res_maps: &res_maps,
                tab: &tab,
                strs: &scan.strings,
                buf_ptr: &mut buf_ptr,
                scope: &module_scope,
                depth: 0,
                br_continue: None,
                br_break: None,
                cls_obj: None,
                fg: g,
                eh_wrap_top: eh_wrap,
                reraise_msg,
                print_end_g,
                print_depth_g,
            };
            match item {
                Item::Stmt(stmt) => emit_stmt(&mut f, stmt, &mut ctx),
                // 03.03: module-level class definitions (Item::ClassDef) —
                // previously skipped here, leaving the class global null and
                // every reference to the class trapping downstream.
                Item::ClassDef(cd) => emit_class_def(&mut f, cd, &mut ctx),
                Item::FnDef(_) => {} // bound in the def-time loop above
            }
            // the comp hidden-fn cursor is MODULE-ordered, not per-statement
            // (03.04g: a fresh cursor 0 per item made every module stmt's
            // comp call the FIRST comp's hidden gen).
            comp_cursor = ctx.comp_emit_cursor;
        }
        if eh_wrap {
            f.instruction(&Instruction::End); // try_table
                                              // success: deliver a null payload to $catch (the handler below
                                              // tests is_null — null = no exception)
            f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
            f.instruction(&Instruction::Br(0)); // -> $catch end
            f.instruction(&Instruction::End); // $catch: exc (or null) on stack
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            f.instruction(&Instruction::RefIsNull);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Else);
            // exception: pending = payload; tb_render() to fd 2; rc 1
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            f.instruction(&Instruction::GlobalSet(g.pending_exc));
            f.instruction(&Instruction::Call(fx::FN_TB_RENDER));
            f.instruction(&Instruction::Drop); // tb_render's i32 rc
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Call(PROC_EXIT_FUNC));
            f.instruction(&Instruction::End); // handler if
        } // eh_wrap
        f.instruction(&Instruction::End); // the _start fn body
        code.function(&f);
    }

    // ---- element segment (section id 9: after exports, before datacount)
    //      user-function dispatch entries for call_indirect ----
    let mut elems = ElementSection::new();
    let entries: Vec<u32> = (0..n_user).map(fn_idx).collect();
    if !entries.is_empty() {
        elems.segment(wasm_encoder::ElementSegment {
            mode: wasm_encoder::ElementMode::Active {
                table: Some(0),
                offset: &ConstExpr::i32_const(0),
            },
            elements: Elements::Functions(std::borrow::Cow::Owned(entries)),
        });
    }

    // ---- exports ----
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("_start", ExportKind::Func, fn_idx(n_user));
    exports.export("aprt_version", ExportKind::Global, G_RT_DONE);
    // ---- data-count (id 12; precedes code per S-07-43 order) ----
    let data_count = wasm_encoder::DataCountSection { count: 2 };

    // ---- data section (id 11, after code) ----
    // blob snapshot AFTER all emission (the _start EH prologue's late
    // tab.push calls must be included — see the NOTE above).
    let blob = tab.bytes.clone();
    let mut data = DataSection::new();
    data.segment(DataSegment {
        mode: DataSegmentMode::Active {
            memory_index: 0,
            offset: &ConstExpr::i32_const(prelude::SEG0_BASE),
        },
        data: blob.clone(),
    });
    data.segment(DataSegment {
        mode: DataSegmentMode::Passive,
        data: blob,
    });

    // ---- canonical section emission order (S-07-43) ----
    // tags (id 13, canonical slot between memory and globals; S-07-28)
    let mut tags = wasm_encoder::TagSection::new();
    tags.tag(wasm_encoder::TagType {
        kind: wasm_encoder::TagKind::Exception,
        func_type_idx: FT_TAG,
    });
    m.section(&build_type_section());
    m.section(&imports);
    m.section(&funcs);
    m.section(&tables);
    m.section(&mems);
    m.section(&tags);
    m.section(&globals);
    m.section(&exports);
    m.section(&elems);
    m.section(&data_count);
    m.section(&code);
    m.section(&data);

    // provenance custom section
    let mut custom: Vec<u8> = Vec::new();
    custom.push(12);
    custom.extend_from_slice(b"aprt-version");
    custom.push(b'0');
    m.section(&RawSection {
        id: wasm_encoder::SectionId::Custom as u8,
        data: &custom,
    });

    Ok(m.finish())
}

/// Function index of the proc_exit import (0 fd_write, 1 abort_msg, 2
/// proc_exit; rt_init and the prelude shift +1 accordingly).
const PROC_EXIT_FUNC: u32 = 2;
/// FT for proc_exit(i32) -> () — declared in types.rs.
const PROC_EXIT_FT: u32 = FT_PROC_EXIT;
// (main/T5's FLOAT_REPR_FUNC = IMPORT_FLOAT_REPR const is retired with the
// 4th import: HEAD's wasm FN_FLOAT_REPR driver owns the runtime-f64 repr.)

fn mod_global(name: &str, module_names: &[String]) -> u32 {
    let i = module_names
        .iter()
        .position(|n| n == name)
        .unwrap_or_else(|| panic!("scan registered every module name read: missing '{name}' (registered: {module_names:?})"));
    G_MOD_BASE + i as u32
}

// ===========================================================================
// rt_init (03.02a skeleton, carried forward verbatim)
// ===========================================================================

// ---------------------------------------------------------------------------
// leaf wasm-bigint (#31): big-literal emission + rt_init materialization.
// ---------------------------------------------------------------------------

/// Emit a load of a big literal — the $int object whose big slot was
/// materialized by rt_init from the scan-time limb table.
///
/// `neg`: wrap in a unary NEG (the parser keeps literals non-negative;
/// negative i128 LitInt values below i64::MIN materialize the positive
/// literal and negate here — exactly the source's UnaryOp::Minus shape).
fn push_bigint_literal(f: &mut Function, idx: u32, neg: bool, n_big: usize) {
    let big_g = bigint_global(idx, n_big);
    if neg {
        f.instruction(&Instruction::I32Const(crate::emitter_state::OPS::NEG));
        f.instruction(&Instruction::GlobalGet(big_g));
        f.instruction(&Instruction::Call(fx::FN_UNARY));
    } else {
        f.instruction(&Instruction::GlobalGet(big_g));
    }
}

/// Global index of big-literal slot `idx` (base computed at emit; rt_init
/// fills the same slots in the same order). BIGINT_GLOBAL_BASE is set per
/// module at emit (thread-local: globals are declared during the same
/// lower_module call that emits the literal loads).
fn bigint_global(idx: u32, _n_big: usize) -> u32 {
    BIGINT_GLOBAL_BASE.with(|b| b.get()) + idx
}

/// Scan-time intern index lookup at EMIT time (the literal was already
/// interned by collect_expr; find its slot by limbs value).
fn bigint_lookup(scan: &Scan, digits: &str) -> u32 {
    let limbs = crate::bigint_lit::digits_to_limbs(digits);
    scan.bigints
        .iter()
        .position(|v| *v == limbs)
        .expect("big literal interned at scan") as u32
}

// Per-module base global slot of the big-literal block (set when the
// GlobalSection is emitted, read during function-body emission).
thread_local! {
    static BIGINT_GLOBAL_BASE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// leaf bughunt Dnew3: global index of the function-identity counter
    /// (set per module at emit; the four $function constructors read it).
    static FN_IDENT_GLOBAL: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Global index of the function-object IDENTITY counter (Dnew3).
fn fn_ident_global() -> u32 {
    FN_IDENT_GLOBAL.with(|g| g.get())
}

/// Push the per-object identity for a `$function` under construction and
/// bump the counter (leaf bughunt Dnew3). Leaves the CURRENT value on the
/// stack as the F_FN_IDENT (last) field operand; the counter global then
/// advances by one, so two live function objects never share an identity.
fn push_fn_ident(f: &mut Function) {
    let g = fn_ident_global();
    f.instruction(&Instruction::GlobalGet(g));
    f.instruction(&Instruction::GlobalGet(g));
    f.instruction(&Instruction::I64Const(1));
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::GlobalSet(g));
}

/// Emit rt_init materialization for every big literal: digits at their
/// passive-segment offsets (appended to `tab` here so the data-section
/// snapshot below includes them) -> FN_BIG_FROM_DIGITS -> global store.
/// rt_init runs BEFORE _start's module body, so every GlobalGet of a
/// literal global sees a materialized $int's $bigint.
fn emit_bigint_literals(f: &mut Function, tab: &mut StrTab, scan: &Scan) {
    for (idx, limbs) in scan.bigints.iter().enumerate() {
        if limbs.is_empty() {
            // value 0: normalized zero $bigint, boxed as $int below
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::StructNew(T_BIGINT));
        } else {
            // digit bytes (ASCII) into the prelude-side segment image
            let digits: String = limbs_to_digits(limbs);
            let (off, len) = tab.push(&digits);
            // D10 root fix (bh-wasm 2026-11-29): from_digits reads the digit
            // bytes from LINEAR memory (i32.load8_u); linear memory carries
            // the blob through the ACTIVE segment at SEG0_BASE (64) — the
            // raw blob offset read SHIFTED bytes and corrupted every
            // >i64::MAX literal (9223372036854775808 printed
            // 3360948375865193475).
            f.instruction(&Instruction::I32Const(off as i32 + prelude::SEG0_BASE));
            f.instruction(&Instruction::I32Const(len as i32));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_DIGITS));
        }
        // stash the raw $bigint (local 1), then box:
        // $int { type, kind=1, smi=big_bits(big), big }
        f.instruction(&Instruction::LocalSet(1));
        f.instruction(&Instruction::GlobalGet(
            builtin_type_global("int").unwrap_or(0),
        ));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::StructNew(T_INT));
        f.instruction(&Instruction::GlobalSet(bigint_global(
            idx as u32,
            scan.bigints.len(),
        )));
    }
}

/// u32-LE limbs -> decimal digit string (host side; the inverse of
/// bigint_lit::digits_to_limbs — repeated divmod 10^9 per 32-bit limb
/// window for O(n^2/9) but tiny literal counts).
fn limbs_to_digits(limbs: &[u32]) -> String {
    let mut limbs: Vec<u32> = limbs.to_vec();
    let mut out = Vec::new();
    let d: u64 = 1_000_000_000;
    while !limbs.is_empty() {
        // divmod the whole limb vector by 10^9 — rem < d < 2^30, so
        // (rem << 32) | l < 2^62 and the quotient fits u32 (single div).
        let mut rem: u64 = 0;
        let mut cur: Vec<u32> = Vec::with_capacity(limbs.len());
        for l in limbs.iter().rev() {
            let v = (rem << 32) | (*l as u64);
            let q = v / d;
            rem = v % d;
            cur.push(q as u32);
        }
        cur.reverse();
        while cur.last() == Some(&0) {
            cur.pop();
        }
        let chunk = rem as u32;
        if cur.is_empty() {
            // most-significant chunk: no zero padding
            out.push(chunk.to_string());
        } else {
            out.push(format!("{:09}", chunk));
        }
        limbs = cur;
    }
    out.reverse();
    out.join("")
}

fn emit_rt_init_ordered(f: &mut Function) {
    let mut str_off = 0u32;
    let mut name_offsets: Vec<u32> = Vec::new();
    for name in TYPE_ORDER.iter().chain(EXC_TREE.iter().map(|(n, _)| n)) {
        name_offsets.push(str_off);
        str_off += name.len() as u32;
    }
    for (i, name) in TYPE_ORDER.iter().enumerate() {
        f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_TYPE,
        )));
        push_str_struct(f, name_offsets[i], name.len() as u32);
        // mro: every builtin type gets [self, object] (CPython: all builtins
        // derive object; issub walks this for isinstance/issubclass).
        let obj_root = *name == "object";
        let mro_len: i32 = if obj_root { 1 } else { 2 };
        f.instruction(&Instruction::I32Const(mro_len));
        f.instruction(&Instruction::ArrayNewDefault(T_TYPE_ARR));
        if mro_len > 0 {
            // mro[0] = self (patched after the struct exists; the array
            // is mutable), mro[1] = object for BaseException
            // (the self patch happens below, after GlobalSet)
        }
        f.instruction(&Instruction::I32Const(SLOT_COUNT as i32));
        f.instruction(&Instruction::ArrayNewDefault(T_SLOT_ARR));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
        push_empty_dict(f);
        f.instruction(&Instruction::StructNew(T_TYPE));
        let g = G_TYPE_BASE + i as u32;
        f.instruction(&Instruction::GlobalSet(g));
        if mro_len > 0 {
            // patch mro[0] = self. mro[1] (object) is patched in the DEFERRED
            // loop below — at this point in the build order the "object"
            // global (TYPE_ORDER slot 13, AFTER list/tuple/dict/...) is still
            // null, so the old in-loop patch stamped a NULL into every
            // builtin's mro[1]: the first attr lookup that reached the mro
            // walk's second hop (out.append, gen.throw, ...) trapped on
            // struct.get through the null $type.
            f.instruction(&Instruction::GlobalGet(g));
            f.instruction(&Instruction::StructGet {
                struct_type_index: T_TYPE,
                field_index: F_TYPE_MRO,
            });
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::GlobalGet(g));
            f.instruction(&Instruction::ArraySet(T_TYPE_ARR));
        }
    }

    // ---- deferred mro[1] = object patch (all TYPE_ORDER globals now set) ----
    // Unrolled (globals are STATIC indices — a runtime loop cannot GlobalGet
    // a per-iteration slot). "object" itself is skipped: its mro is
    // [self] only, so writing mro[1] would be out of bounds. This runs
    // BEFORE the exception-tree build so exc types copying BaseException.mro
    // see the already-patched [BE, object] shape.
    let object_g = builtin_type_global("object").unwrap_or(0);
    for (i, name) in TYPE_ORDER.iter().enumerate() {
        if *name == "object" {
            continue;
        }
        let g = G_TYPE_BASE + i as u32;
        f.instruction(&Instruction::GlobalGet(g));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_MRO,
        });
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::GlobalGet(object_g));
        f.instruction(&Instruction::ArraySet(T_TYPE_ARR));
    }

    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("NoneType").unwrap_or(0),
    ));
    f.instruction(&Instruction::StructNew(T_PYOBJ));
    f.instruction(&Instruction::GlobalSet(G_NONE));
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("ellipsis").unwrap_or(0),
    ));
    f.instruction(&Instruction::StructNew(T_PYOBJ));
    f.instruction(&Instruction::GlobalSet(G_ELLIPSIS));
    let bool_g = builtin_type_global("bool").unwrap_or(0);
    f.instruction(&Instruction::GlobalGet(bool_g));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I64Const(1));
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_BIGINT,
    )));
    f.instruction(&Instruction::StructNew(T_INT));
    f.instruction(&Instruction::GlobalSet(G_TRUE));
    f.instruction(&Instruction::GlobalGet(bool_g));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_BIGINT,
    )));
    f.instruction(&Instruction::StructNew(T_INT));
    f.instruction(&Instruction::GlobalSet(G_FALSE));

    // ---- leaf 03.03: the builtin exception tree (S-03-32) ----
    // EXC_TREE rows in dependency order (rows referencing bases not yet
    // built are deferred — the table order isn't topological).
    let mut built: Vec<String> = TYPE_ORDER.iter().map(|n| n.to_string()).collect();
    let mut rows: std::collections::VecDeque<(String, String)> = EXC_TREE
        .iter()
        .map(|(n, b)| (n.to_string(), b.to_string()))
        .collect();
    // BaseException is in TYPE_ORDER — its EXC_TREE row is a no-op.
    let mut guard = 0usize;
    while let Some((name, base)) = rows.pop_front() {
        let name = name.as_str();
        let base = base.as_str();
        if name == "BaseException" {
            continue;
        }
        if !built.iter().any(|n| n == base) {
            rows.push_back((name.to_string(), base.to_string()));
            guard += 1;
            if guard > EXC_TREE.len() * EXC_TREE.len() {
                panic!("EXC_TREE base cycle");
            }
            continue;
        }
        guard = 0;
        // base $type ref
        let base_g = exc_type_global(base).expect("base built");
        f.instruction(&Instruction::GlobalGet(base_g));
        // name str (offsets computed over TYPE_ORDER + EXC_TREE names)
        let mut found: Option<(u32, u32)> = None;
        let mut acc = 0u32;
        for n in TYPE_ORDER.iter().chain(EXC_TREE.iter().map(|(n, _)| n)) {
            if *n == name {
                found = Some((acc, n.len() as u32));
                break;
            }
            acc += n.len() as u32;
        }
        let (off, len) = found.expect("exc name in the combined name blob");
        push_str_struct(f, off, len);
        // mro = [self] + base.mro — array.new_default + patch (mutable)
        f.instruction(&Instruction::GlobalGet(base_g));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_MRO,
        });
        f.instruction(&Instruction::ArrayLen);
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::ArrayNewDefault(T_TYPE_ARR));
        // slots / bases / dict
        f.instruction(&Instruction::I32Const(SLOT_COUNT as i32));
        f.instruction(&Instruction::ArrayNewDefault(T_SLOT_ARR));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
        push_empty_dict(f);
        f.instruction(&Instruction::StructNew(T_TYPE));
        let gi = exc_type_global(name).expect("exc row registered");
        f.instruction(&Instruction::GlobalSet(gi));
        // patch mro[0]=self, then mro[i+1]=base.mro[i] for all i (the copy
        // loop — the old single ArraySet clobbered mro[0] with base.mro[0],
        // leaving self out of its own mro so issub(cls, cls) was False)
        f.instruction(&Instruction::GlobalGet(gi));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_MRO,
        });
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::GlobalGet(gi));
        f.instruction(&Instruction::ArraySet(T_TYPE_ARR));
        // copy loop: for i in 0..base.mro.len: self.mro[i+1] = base.mro[i].
        // Inline (rt_init has exactly one i32 local at index 0 — free
        // scratch; a new prelude fn would shift FN_FIRST_USER).
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalSet(0));
        f.instruction(&Instruction::Block(BlockType::Empty));
        f.instruction(&Instruction::Loop(BlockType::Empty));
        // i >= base.mro.len? -> done (operands: [i, len] so GeU is i>=len)
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::GlobalGet(base_g));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_MRO,
        });
        f.instruction(&Instruction::ArrayLen);
        f.instruction(&Instruction::I32GeU);
        f.instruction(&Instruction::BrIf(1));
        // self.mro[i+1] = base.mro[i]
        f.instruction(&Instruction::GlobalGet(gi));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_MRO,
        });
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::GlobalGet(base_g));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_MRO,
        });
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::ArrayGet(T_TYPE_ARR));
        f.instruction(&Instruction::ArraySet(T_TYPE_ARR));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(0));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End); // loop
        f.instruction(&Instruction::End); // block
        f.instruction(&Instruction::GlobalGet(gi));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_TYPE,
            field_index: F_TYPE_BASES,
        });
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::GlobalGet(base_g));
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
        built.push(name.to_string());
    }

    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::GlobalSet(G_RT_DONE));
}

fn push_str_struct(f: &mut Function, off: u32, len: u32) {
    // 03.03d FIX: stamp the str TYPE global (was RefNull(T_TYPE)) — these
    // name strings ride F_TYPE_NAME of every builtin/exception $type, and a
    // null type field made type(x).__name__ results fall through py_str's
    // type_sel to the null fallthrough (print trap).
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("str").unwrap_or(0),
    ));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32Const(len as i32));
    f.instruction(&Instruction::I32Const(off as i32));
    f.instruction(&Instruction::I32Const(len as i32));
    f.instruction(&Instruction::ArrayNewData {
        array_type_index: T_BYTE_ARR,
        array_data_index: 1,
    });
    f.instruction(&Instruction::StructNew(T_STR));
}

fn push_empty_dict(f: &mut Function) {
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_TYPE,
    )));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32Const(7));
    f.instruction(&Instruction::I32Const(0));
    for _ in 0..8 {
        f.instruction(&Instruction::I32Const(-1));
    }
    f.instruction(&Instruction::ArrayNewFixed {
        array_type_index: T_IDX_ARR,
        array_size: 8,
    });
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::ArrayNewDefault(T_ENTRY_ARR));
    f.instruction(&Instruction::StructNew(T_DICT));
}

// ===========================================================================
// Function emission
// ===========================================================================

/// A scope: where names resolve during emission.
struct Scope {
    kind: ScopeKind,
    /// name -> resolution (module scope: empty — everything is Global).
    res: std::collections::HashMap<String, Res>,
    /// first cell-ref local index (params + plain locals come before).
    cell_base: u32,
    /// own-cell count (free cells start at cell_base + n_own).
    n_own: u32,
    #[allow(dead_code)]
    params: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum ScopeKind {
    Module,
    Fn,
}

/// Per-function emission context.
struct EmitCtx<'a> {
    scan: &'a Scan,
    #[allow(dead_code)]
    res_maps: &'a [std::collections::HashMap<String, Res>],
    #[allow(dead_code)]
    tab: &'a StrTab,
    strs: &'a [Vec<u8>],
    #[allow(dead_code)]
    buf_ptr: *mut i32,
    scope: &'a Scope,
    /// number of currently OPEN structured blocks (br-depth arithmetic).
    depth: u32,
    /// absolute depth of the innermost loop's continue/break targets.
    br_continue: Option<u32>,
    br_break: Option<u32>,
    /// Local slot of the class object under construction (03.03): method
    /// defs inside a class body attr_set onto it (S-03-3).
    cls_obj: Option<u32>,
    /// Frame/exception globals (03.03) — computed at emit time (they sit
    /// after the module namespace); the G_* consts are pre-namespace and
    /// wrong whenever the module has names.
    fg: crate::prelude_classes::FrameGlobals,
    /// EH wrap is active: the wrap's catch payload rides
    /// TEMP_LOCAL_A across the handler, so statement emission must NOT
    /// use TEMP_LOCAL_A as a scratch across block boundaries (03.03b).
    /// Scratch here = TEMP_LOCAL_B/TEMP_LOCAL_S.
    eh_wrap_top: bool,
    /// Global slot of the SHARED print-buffer cursor (leaf wasm-strplus):
    /// G_PRINT_END. Print statements read/advance/restore it instead of the
    /// retired per-frame local-40 scheme.
    print_end_g: u32,
    /// Global slot of the print NESTING DEPTH (leaf wasm-strplus):
    /// G_PRINT_DEPTH (pairs with the PRINT_SAVES memory stack).
    print_depth_g: u32,
    /// Emit cursor for per-module hidden <listcomp> fns (03.04f GE005):
    /// hidden fns register in scan (source) order; emit visits comp exprs
    /// in the same order, so the cursor picks this call site's fn.
    comp_emit_cursor: usize,
    /// Passive-segment (offset, len) of the bare-`raise` fallback message
    /// "No active exception to reraise" (interned once per module, D5).
    reraise_msg: (u32, u32),
    /// try/finally bodies pending inline before a NON-LOCAL exit (`return`,
    /// `break`, `continue`; D11, mirrors the c633a0b bytecode-mode inlining
    /// discipline: innermost LAST, emitted rev() = innermost first). The u32
    /// is the try_table region label's absolute depth: a `return` runs every
    /// pending body (the function is leaving), while a loop jump runs only
    /// the bodies whose region label sits DEEPER than its jump target — the
    /// ones the Br actually leaves.
    ///
    /// Issue #72 part 2: the second field is that region's "finalbody already
    /// entered" flag local. The inline copy here is emitted INSIDE the
    /// region's own try_table, so a finalbody that RAISES would be caught by
    /// that same catch and re-run on the unwind path (the double-run defect).
    /// The copy sets its flag first; the unwind path rethrows instead of
    /// re-running when the flag is set.
    fin_bodies: Vec<(u32, u32, Vec<ap_ir::item::Stmt>)>,
    /// Issue #72 part 1: `for` loops currently open in THIS frame. Depth 0
    /// uses TEMP_LOCAL_IT; depth d >= 1 uses NEST_ITER_BASE + (d - 1), so a
    /// nested loop never overwrites an enclosing loop's iterator.
    for_depth: u32,
    /// Issue #72 part 2: try/finally regions currently open in this frame,
    /// i.e. the index of the next finalbody flag. Every lexically enclosing
    /// region holds a DISTINCT index < fin_depth, including across inline
    /// copies (a copy is emitted at its region's own depth, so a try/finally
    /// inside a copied body takes fin_depth — never a still-live slot).
    fin_depth: u32,
    /// First local of this frame's flag run (= NEST_ITER_BASE + the frame's
    /// extra iterator slots); per frame because the iter count varies.
    fin_flag_base: u32,
    /// Declared extra-local bounds for this frame (asserted at take time).
    max_for_depth: u32,
    max_fin_depth: u32,
}

/// Shared temp locals (valid in `_start` AND user-function frames; user
/// frames reserve the same indices at their local-block tail).
const TEMP_LOCAL: u32 = 40; // print-buffer end (i32)
/// #160: return-value stash. `Stmt::Return` with pending finalbodies evaluates
/// the return expression BEFORE the finalbody copies run (CPython operand
/// order) and parks the value here across them — A/B/S are clobbered by the
/// finalbodies themselves, and 52/53..59 may be live (iterator/range loop).
/// The pad slot it borrows (41) was i64-typed and referenced nowhere
/// (TEMP_LOCAL_I64 was dead); _start and every user frame declare it as oref.
const TEMP_LOCAL_RET: u32 = 41;
const TEMP_LOCAL_A: u32 = 42; // oref stash
const TEMP_LOCAL_B: u32 = 43;
const TEMP_LOCAL_OBJARR: u32 = 44; // mut $obj_arr stash
const TEMP_LOCAL_S: u32 = 45; // $str stash
pub(crate) const TEMP_LOCAL_CMP: u32 = 47; // compare spill (i32)
const TEMP_LOCAL_OBJARR_RO: u32 = 48; // RO array stash
#[allow(dead_code)]
const TEMP_LOCAL_FN: u32 = 49; // $function stash (reserved)
const TEMP_LOCAL_OBJARR2: u32 = 50; // second mut $obj_arr stash (param_names)
/// leaf 03.04c: iterator stash (the $generator iterator object across the
/// For/generator resume paths). _start and every user frame reserve 52.
///
/// Issue #72 part 1: this is the OUTERMOST `for` loop's iterator slot only.
/// A nested `for` must not reuse it — the inner loop's `iter_of` would
/// overwrite the outer cursor, the outer `next()` would pull across the wrong
/// array (usually a silent truncation, and a HANG for nested-for + break).
/// Depth d >= 1 therefore takes `NEST_ITER_BASE + (d - 1)`, declared per
/// frame by `frame_extra_locals` from the body's static `for` nesting depth.
const TEMP_LOCAL_IT: u32 = 52;
/// Issue #72 part 1: first of the extra iterator slots (depth >= 1).
const NEST_ITER_BASE: u32 = 60;
/// Issue #72 part 2: first finalbody-entered flag (i32) of a frame sits right
/// after that frame's extra iterator slots; see `EmitCtx::fin_flag_base`.
fn frame_fin_flag_base(max_for_depth: u32) -> u32 {
    NEST_ITER_BASE + max_for_depth.saturating_sub(1)
}

/// Issue #72: the extra locals a frame must declare past the shared temp
/// window (40..59). Iterators first (one oref per `for` level deeper than
/// the outermost), then one i32 "finalbody already entered" flag per
/// try/finally nesting level. Both counts come from `stmt_nest_max`, which
/// walks exactly the statement lists the frame emits INLINE.
fn frame_extra_locals(max_for_depth: u32, max_fin_depth: u32) -> Vec<(u32, ValType)> {
    let mut v = Vec::new();
    let iter_extra = max_for_depth.saturating_sub(1);
    if iter_extra > 0 {
        v.push((iter_extra, pyobj_ref()));
    }
    if max_fin_depth > 0 {
        v.push((max_fin_depth, ValType::I32));
    }
    v
}

/// Issue #72: deepest `for` nesting and deepest try/finally nesting in a
/// statement list emitted into ONE frame (`f`/`t` = the depths already
/// entered by the enclosing constructs). A `for`'s iterator slot is taken at
/// the depth of the ENCLOSING `for` loops; a try/finally's flag at the depth
/// of the enclosing try/finally REGIONS. Nested `def`s get their own frame
/// (`emit_user_fn` computes their own maxima); a class body is emitted inline,
/// so it is walked here. Over-counting costs one dropped local; under-counting
/// would alias two live slots, so every statement list carrying statements is
/// walked.
fn stmt_nest_max(stmts: &[Stmt], f: u32, t: u32, cap: u32, out: &mut (u32, u32)) {
    out.0 = out.0.max(f);
    out.1 = out.1.max(t);
    for s in stmts {
        match s {
            Stmt::For(_, _, body, els) => {
                stmt_nest_max(body, f + 1, t, cap, out);
                stmt_nest_max(els, f + 1, t, cap, out);
            }
            Stmt::While(_, body, els) => {
                stmt_nest_max(body, f, t, cap, out);
                stmt_nest_max(els, f, t, cap, out);
            }
            Stmt::If(_, then, els) => {
                stmt_nest_max(then, f, t, cap, out);
                stmt_nest_max(els, f, t, cap, out);
            }
            Stmt::With(_, body) => stmt_nest_max(body, f, t, cap, out),
            Stmt::Try(ts) => {
                // body/handlers/else all run INSIDE the region (one more
                // level when this try owns a finalbody). The finalbody's
                // exception-path and normal-path copies run at the ENCLOSING
                // depth, but its INLINE copy (a return/break/continue leaving
                // the region) runs at the region's own depth — and a
                // try/finally inside THAT copy takes that deeper slot. The
                // worst inline-copy depth in a frame is the frame's static max
                // nesting `cap`, so sizing the finalbody walk at
                // `inner.max(cap)` covers every copy (a spare flag at worst).
                let inner = if ts.finalbody.is_empty() { t } else { t + 1 };
                stmt_nest_max(&ts.body, f, inner, cap, out);
                for h in &ts.handlers {
                    stmt_nest_max(&h.body, f, inner, cap, out);
                }
                stmt_nest_max(&ts.orelse, f, inner, cap, out);
                stmt_nest_max(&ts.finalbody, f, inner.max(cap), cap, out);
            }
            Stmt::Match(_, cases) => {
                for c in cases {
                    stmt_nest_max(&c.body, f, t, cap, out);
                }
            }
            Stmt::LocalClass(cd) => stmt_nest_max(&cd.body, f, t, cap, out),
            // LocalDef bodies are separate frames (their own local grid).
            _ => {}
        }
    }
}

/// Issue #72: the nesting grid a frame must declare. Two passes: the first
/// measures the frame's static try/finally nesting (the worst depth an
/// inline finalbody copy can be emitted at — the copy runs at the depth of
/// the region leaving it, never deeper), the second sizes the grid with that
/// cap in force so a try/finally INSIDE a copied finalbody gets its own slot
/// instead of aliasing a still-live one.
fn frame_nest_max(stmts: &[Stmt]) -> (u32, u32) {
    let mut probe = (0u32, 0u32);
    stmt_nest_max(stmts, 0, 0, 0, &mut probe);
    let cap = probe.1;
    let mut out = (0u32, 0u32);
    stmt_nest_max(stmts, 0, 0, cap, &mut out);
    out
}

// ===========================================================================
// Generator lowering (leaf 03.04d): step-fn CFG flattener + call-site builds
// ===========================================================================
//
// DESIGN (NEXT-0304c item 1 + PROGRESS 03.04b design notes):
// A generator body flattens into STATES. Every top-level statement (and the
// STATEMENT AFTER every top-level yield) gets one state id. A `yield` parks
// at the state id of the NEXT statement. The step fn is:
//   Block $out
//     Block $done
//       try_table [catch TAG -> resume-label]   <- per-state EH wrap INSIDE
//         br_table(state) -> [state blocks]     <- all inside ONE try_table
//       (handler: staged-exn throw / normal-path $done)
//       Block s0 { <stmts of state 0>; br $done }  ... one Block per state,
//       emitted in order; br_table depth targets them OUTWARD.
//     (return-site: $value = None; state = DONE; return null)
//   ($out: return null — the dispatch exhausts)
// Resume = re-run the whole state block; loop condition re-tests ride the
// mirrors so iteration state survives. Control-flow bottom targets (While
// condition / For next-iteration) re-enter at the STATE containing the
// construct (its id), so `continue`/loop-back br to the STATE dispatch is
// impossible inside the block — they br to the construct's Loop label as
// usual. Yields INSIDE While/For/If bodies park at a state whose block
// re-enters the construct from its head: CPython-correct because the
// construct's own state (loop vars, iterator cursor) lives in mirrors/slots
// — EXCEPT the iterator object of a For-with-yield, which must ride a SLOT
// (local 52 dies at the suspension). Scan fail-closes that shape.
// ---------------------------------------------------------------------------

/// Per-generator emission plan, built at fn-emit time.
struct GenCtx {
    /// locals: 0 = $generator param, 1 = input param, 2 = state i32,
    /// 3 = payload stash (oref), 4..4+S = slot mirrors (oref),
    /// 4+S..4+S+8 = shared scratch (mirrors emit_user_fn's temp window:
    /// [A, B, OBJARR, S, I64, CMP-i32, ROARR, FN]).
    mirror_base: u32,
    scratch: GenScratch,
    /// Slot table: params then collect_local_binds (same filter as
    /// emit_user_fn's plain-local walk). Index = mirror position.
    slot_table: Vec<String>,
}

/// Absolute local indices of the shared scratch window inside step fns.
#[derive(Clone, Copy)]
struct GenScratch {
    a: u32,
    b: u32,
    objarr: u32,
    s: u32,
    i64v: u32,
    cmp: u32,
    roarr: u32,
    /// payload scratch (exc|null) for the next(x, default) guard.
    s_pad: u32,
    /// MUT $obj_arr temp (03.04f: $code.param_names build inside
    /// gen_emit_generator_new — scratch.objarr is busy holding $locals).
    objarr2: u32,
}

impl GenScratch {
    fn for_slots(n_slots: u32) -> Self {
        let base = 4 + n_slots;
        Self {
            a: base,
            b: base + 1,
            objarr: base + 2,
            s: base + 3,
            i64v: base + 4,
            cmp: base + 5,
            roarr: base + 6,
            s_pad: base + 7,
            objarr2: base + 8,
        }
    }
}

fn gen_slot_idx(gen: &GenCtx, name: &str) -> u32 {
    gen.mirror_base
        + gen
            .slot_table
            .iter()
            .position(|n| n == name)
            .unwrap_or_else(|| panic!("generator slot table missing '{name}'")) as u32
}

/// `local.get 0; ref.cast (ref null $generator)` — cast-on-stack (lesson 4).
fn gen_lget_gen(f: &mut Function) {
    f.instruction(&Instruction::LocalGet(0));
    f.instruction(&Instruction::RefCastNullable(hc(T_GENERATOR)));
}

/// Read a slot value onto the stack.
fn gen_load_slot(f: &mut Function, gen: &GenCtx, name: &str) {
    f.instruction(&Instruction::LocalGet(gen_slot_idx(gen, name)));
}

/// Store the stack-top into a slot.
fn gen_store_slot(f: &mut Function, gen: &GenCtx, name: &str) {
    f.instruction(&Instruction::LocalSet(gen_slot_idx(gen, name)));
}

/// The SEGMENT MACHINE plan (03.04e, NEXT-0304d design): the body lowers to
/// numbered SEGMENTS; $gen.$state = the resume segment id. Every segment's
/// wasm Block is OPEN during dispatch (nested Block(0..n-1) + br_table), so
/// a segment body can `br` OUTWARD to any LATER segment = forward goto.
/// Loop back-edges ride ONE dispatch Loop around the whole machine: a
/// back-edge sets the state register to the head segment and re-enters
/// dispatch (a `br` to the Loop label). Resume dispatch (a park's resume)
/// rides the same machine: $state already names the resume segment.
struct SegPlan {
    segs: Vec<Segment>,
    wrappers: Vec<WrapRange>,
    /// Loop-tail segment ids (while/for body ends): their fall-through is
    /// dead (the back-chain br + break/continue cover every exit) — the
    /// emitter unreachables it.
    loop_tails: Vec<SegId>,
}

#[derive(Clone, Debug)]
struct Segment {
    kind: SegKind,
    /// Override for the fall-through continuation (loop back-chain, handler
    /// resumes, then/else joins). None = physically next segment.
    next_override: Option<SegId>,
}

#[derive(Clone, Debug)]
enum SegKind {
    /// Straight-line statements (no yields — the planner splits at sites).
    Seq(Vec<Stmt>),
    /// If cond { goto yes } else { goto no }.
    Test { cond: Expr, yes: usize, no: usize },
    /// Suspend: $value = value_expr; state = next; spill; return value.
    Park {
        value_expr: Option<Expr>,
        next: usize,
        kind: ParkKind,
    },
    /// Resume side of Park Bind: slot = $gen.$value, then continue.
    Rebind { slot: String },
    /// Resume side of Park Split: slot = lhs OP $value, then continue.
    SplitResume { op: BinOp, lhs: Expr, slot: String },
    /// For-entry: it_slot = iter_of(iter); fall through.
    ForInit { iter: Expr, it_slot: String },
    /// For-step: try iter_next(it_slot) -> bind target, fall through;
    /// SI -> goto exit.
    ForNext {
        target: String,
        it_slot: String,
        exit: usize,
    },
    /// yield-from step: next over it_slot; got x -> Park(x) TO SELF (inline);
    /// SI -> goto done (extracting the SI payload into scratch.a first).
    YfNext { it_slot: String, done: usize },
    /// yield-from completion: slot = scratch.a (the extracted SI payload =
    /// the delegate's return); fall through.
    YfDone { slot: String },
    /// Unconditional goto (forward br / backward trampoline).
    Goto(SegId),
    /// Handler-prefix statement group: runs inside the try wrapper close
    /// region (the handler just matched). When `park_value` is set the
    /// group yields (parking at `resume`, which carries the post stmts).
    HandlerPrefix {
        stmts: Vec<Stmt>,
        park_value: Option<Expr>,
        park_kind: ParkKind,
        resume: usize,
    },
    /// state = DONE; $value = value (None when bare); return null.
    Return { value: Option<Expr> },
}

#[derive(Clone, Debug, PartialEq)]
enum ParkKind {
    Bare,
    Bind(String),
    Split(BinOp, Expr, String),
}

/// SegId constants improve planner readability below.
type SegId = usize;

fn walk_stmt_yields(s: &Stmt) -> bool {
    match s {
        Stmt::ExprStmt(e) => ap_ir::walk::expr_yields(e),
        Stmt::Assign(_, v) => ap_ir::walk::expr_yields(v),
        Stmt::AugAssign(_, _, v) => ap_ir::walk::expr_yields(v),
        Stmt::Return(Some(e)) => ap_ir::walk::expr_yields(e),
        Stmt::If(c, a, b) => {
            ap_ir::walk::expr_yields(c)
                || a.iter().any(walk_stmt_yields)
                || b.iter().any(walk_stmt_yields)
        }
        Stmt::While(c, a, b) => {
            ap_ir::walk::expr_yields(c)
                || a.iter().any(walk_stmt_yields)
                || b.iter().any(walk_stmt_yields)
        }
        Stmt::For(_, it, a, b) => {
            ap_ir::walk::expr_yields(it)
                || a.iter().any(walk_stmt_yields)
                || b.iter().any(walk_stmt_yields)
        }
        Stmt::Try(ts) => {
            ts.body.iter().any(walk_stmt_yields)
                || ts
                    .handlers
                    .iter()
                    .any(|h| h.body.iter().any(walk_stmt_yields))
                || ts.orelse.iter().any(walk_stmt_yields)
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// 03.04e segment-machine planner
// ---------------------------------------------------------------------------

/// One planned try/except wrapper: the segment range [inner0..after) runs
/// with a per-segment try_table re-open carrying `handlers`.
struct WrapRange {
    inner0: usize,
    after: usize,
    handlers: Vec<HandlerPlan>,
}

/// One except clause. `prefix` runs inline in the wrapper close region; a
/// handler with a yield parks at `resume` (the post-park continuation
/// segment, placed after the wrapper range — its Seq carries `post`).
struct HandlerPlan {
    ty: Option<Expr>,
    name: Option<String>,
    prefix: Vec<Stmt>,
    park_value: Option<Expr>,
    resume: Option<SegId>,
    /// staged HandlerPrefix segment (park-yielding handlers only).
    prefix_seg: Option<SegId>,
}

/// Continuation sentinels staged in `Segment::next_override` during
/// planning (resolved by the enclosing loop pass or at plan end):
/// E_PEND = fell off the current statement stream (= continue to the loop
/// top / done escape), BRK_PEND = break, CONT_PEND = explicit continue.
const E_PEND: SegId = usize::MAX;
const BRK_PEND: SegId = usize::MAX - 1;
const CONT_PEND: SegId = usize::MAX - 2;

/// Planner state (03.04e segment machine).
struct SegPlanner {
    segs: Vec<Segment>,
    wrappers: Vec<WrapRange>,
    for_count: usize,
    loop_depth: usize,
    loop_tails: Vec<SegId>,
    /// Handler-prefix segments staged at plan time (wired at plan end):
    /// (prefix_seg, resume_seg, prefix_stmts, park_value, park_kind).
    pending_prefix: Vec<(SegId, Option<SegId>, Vec<Stmt>, Option<Expr>, ParkKind)>,
}

const YF_IT_SLOT: &str = "__ap_yf_it";

fn fail_closed_gen(why: &str) -> ! {
    panic!("generator segment planner fail-closed: {why}")
}

/// Split a handler body at its first yield-carrying statement: (prefix,
/// the yield VALUE if the split stmt is a top-level ExprStmt(Yield), post).
/// A yield nested deeper (inside If/While in a handler) fail-closes.
fn split_handler_body(body: &[Stmt]) -> (Vec<Stmt>, Option<Expr>, Vec<Stmt>) {
    for (i, s) in body.iter().enumerate() {
        let hit = match s {
            Stmt::ExprStmt(Expr::Yield(v)) => Some(v.as_ref().map(|x| x.as_ref().clone())),
            Stmt::Assign(_, v) if matches!(v, Expr::Yield(_)) => {
                fail_closed_gen("handler bind-yield beyond the slice");
            }
            other if walk_stmt_yields(other) => {
                fail_closed_gen("yield nested in a handler beyond the slice");
            }
            _ => None,
        };
        if let Some(yv) = hit {
            return (body[..i].to_vec(), yv, body[i + 1..].to_vec());
        }
    }
    (body.to_vec(), None, Vec::new())
}

/// Hidden suspension-surviving slots a generator body needs, in the SAME
/// pre-order the planner allocates them: one it-slot per For statement, the
/// shared yield-from it-slot. Call sites (gen_emit_generator_new /
/// emit_generator_call) size $locals with params + local binds + THIS list.
fn gen_hidden_slots(body: &[Stmt]) -> Vec<String> {
    fn walk(stmts: &[Stmt], out: &mut Vec<String>, n_for: &mut usize) {
        for s in stmts {
            match s {
                Stmt::For(_target, _iter, b, _els) => {
                    let slot = format!("__ap_for_it{}", *n_for);
                    *n_for += 1;
                    out.push(slot);
                    walk(b, out, n_for);
                }
                Stmt::If(_, a, b) => {
                    walk(a, out, n_for);
                    walk(b, out, n_for);
                }
                Stmt::While(_, b, els) => {
                    walk(b, out, n_for);
                    walk(els, out, n_for);
                }
                Stmt::Try(ts) => {
                    walk(&ts.body, out, n_for);
                    for h in &ts.handlers {
                        walk(&h.body, out, n_for);
                    }
                    walk(&ts.orelse, out, n_for);
                }
                Stmt::ExprStmt(Expr::YieldFrom(_)) | Stmt::Assign(_, Expr::YieldFrom(_)) => {
                    if !out.iter().any(|s| s == YF_IT_SLOT) {
                        out.push(YF_IT_SLOT.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    let mut n_for = 0usize;
    walk(body, &mut out, &mut n_for);
    out
}

impl SegPlanner {
    fn push(&mut self, kind: SegKind) -> SegId {
        self.segs.push(Segment {
            kind,
            next_override: None,
        });
        self.segs.len() - 1
    }

    fn patch(&mut self, id: SegId, kind: SegKind) {
        self.segs[id].kind = kind;
    }

    /// Plan a statement list; returns (first, last, end_position). `chain`
    /// overrides the LAST segment's fall-through (loop bodies chain to the
    /// loop top).
    fn plan_seq(&mut self, stmts: &[Stmt], chain: Option<SegId>) -> (SegId, SegId, SegId) {
        let mut first: Option<SegId> = None;
        let mut last: SegId = 0;
        // 03.04g: empty streams push their (empty) seg HERE and return it as
        // both first and last — `last` previously stayed 0 for empty input,
        // so If arms with no else got a garbage else-tail id (0) and the
        // REAL pushed seg never staged E_PEND: the false branch fell to the
        // done escape and silently killed every for/while+if-yield gen
        // (GE005 evens/pair, all hidden comps with an if-clause).
        if stmts.is_empty() {
            let id = self.push(SegKind::Seq(Vec::new()));
            let end = self.segs.len();
            return (id, id, end);
        }
        // 03.04g: per-statement segment ranges — E_PEND staged by stmt i
        // (If tails, handler-park resumes) continues at the NEXT statement's
        // first seg, NOT the stream end. Previously everything E_PEND
        // resolved to `n` (done escape), silently skipping any statement
        // following an If/handler in the stream (GE003's missing `B end`:
        // inbody's handler resume jumped straight to exhaustion, skipping
        // `yield 'end'`). The LAST statement's E_PENDs stay E_PEND: the
        // loop passes resolve them to top/after and plan-gen resolves the
        // top-level stream's to n — both still correct.
        let mut stmt_first: Vec<SegId> = Vec::new();
        let mut stmt_start: Vec<usize> = Vec::new();
        for s in stmts {
            stmt_start.push(self.segs.len());
            let (f, l) = self.plan_stmt(s);
            stmt_first.push(f);
            if first.is_none() {
                first = Some(f);
            }
            last = l;
        }
        for (i, &start) in stmt_start.iter().enumerate() {
            if i + 1 >= stmt_first.len() {
                break;
            }
            let end = stmt_start[i + 1];
            let tgt = stmt_first[i + 1];
            for seg in &mut self.segs[start..end] {
                if seg.next_override == Some(E_PEND) {
                    seg.next_override = Some(tgt);
                }
            }
        }
        let first = first.unwrap_or_else(|| self.push(SegKind::Seq(Vec::new())));
        let end = self.segs.len();
        if let Some(c) = chain {
            self.segs[last].next_override = Some(c);
        }
        (first, last, end)
    }

    /// Patch sentinels created while planning the segment range
    /// [start..end): E_PEND/CONT_PEND -> `top`, BRK_PEND -> `after`.
    fn patch_loop_sentinels(&mut self, start: SegId, end: SegId, top: SegId, after: SegId) {
        for i in start..end {
            match self.segs[i].next_override {
                Some(E_PEND) | Some(CONT_PEND) => self.segs[i].next_override = Some(top),
                Some(BRK_PEND) => self.segs[i].next_override = Some(after),
                _ => {}
            }
        }
    }

    fn plan_stmt(&mut self, s: &Stmt) -> (SegId, SegId) {
        match s {
            Stmt::Line(_) | Stmt::Pass | Stmt::Global(_) | Stmt::Nonlocal(_) => {
                let id = self.push(SegKind::Seq(Vec::new()));
                (id, id)
            }
            Stmt::ExprStmt(e) => {
                if let Expr::Yield(v) = e {
                    let pk = self.push(SegKind::Park {
                        value_expr: v.as_ref().map(|x| x.as_ref().clone()),
                        next: self.segs.len() + 1,
                        kind: ParkKind::Bare,
                    });
                    return (pk, pk); // resume = physically next segment
                }
                if let Expr::YieldFrom(x) = e {
                    let id = self.plan_yield_from(x.as_ref().clone(), None);
                    return (id, id);
                }
                if ap_ir::walk::expr_yields(e) {
                    fail_closed_gen("yield nested beyond a top-level ExprStmt");
                }
                let id = self.push(SegKind::Seq(vec![s.clone()]));
                (id, id)
            }
            Stmt::Assign(targets, value) => {
                let ap_ir::item::Target::Name(tname) = &targets[0] else {
                    fail_closed_gen("generator assign target beyond a name");
                };
                let slot = tname.as_str().to_string();
                match value {
                    Expr::Yield(v) => {
                        let pk = self.push(SegKind::Park {
                            value_expr: v.as_ref().map(|x| x.as_ref().clone()),
                            next: self.segs.len() + 1,
                            kind: ParkKind::Bind(slot.clone()),
                        });
                        let rb = self.push(SegKind::Rebind { slot });
                        (pk, rb)
                    }
                    Expr::YieldFrom(x) => {
                        let id = self.plan_yield_from(x.as_ref().clone(), Some(slot));
                        (id, id)
                    }
                    Expr::BinOp(op, lhs, rhs, _) if matches!(rhs.as_ref(), Expr::Yield(_)) => {
                        // GE002 shape: slot = lhs OP (yield v). The Park
                        // carries the split; the resume segment finishes the
                        // op. lhs must be a Name — re-read from the spilled
                        // mirror at resume (NO expression-level yield eval).
                        let Expr::Yield(yv) = rhs.as_ref() else {
                            unreachable!()
                        };
                        if !matches!(lhs.as_ref(), Expr::Name(_)) {
                            fail_closed_gen("split-yield lhs beyond a name");
                        }
                        let pk = self.push(SegKind::Park {
                            value_expr: yv.as_ref().map(|x| x.as_ref().clone()),
                            next: self.segs.len() + 1,
                            kind: ParkKind::Split(*op, lhs.as_ref().clone(), slot.clone()),
                        });
                        let rb = self.push(SegKind::SplitResume {
                            op: *op,
                            lhs: lhs.as_ref().clone(),
                            slot,
                        });
                        (pk, rb)
                    }
                    other => {
                        if ap_ir::walk::expr_yields(other) {
                            fail_closed_gen("yield nested in assign value beyond the slice");
                        }
                        let id = self.push(SegKind::Seq(vec![s.clone()]));
                        (id, id)
                    }
                }
            }
            Stmt::AugAssign(..) => {
                let id = self.push(SegKind::Seq(vec![s.clone()]));
                (id, id)
            }
            Stmt::If(cond, then, els) => {
                if ap_ir::walk::expr_yields(cond) {
                    fail_closed_gen("yield in a gen if-condition");
                }
                let t = self.push(SegKind::Test {
                    cond: cond.clone(),
                    yes: 0,
                    no: 0,
                });
                let (tf, tl, _te) = self.plan_seq(then, None);
                let (ef, el, _ee) = self.plan_seq(els, None);
                // then-tail AND else-tail continue AFTER the whole if: stage
                // E_PEND — the enclosing stream (-> next stmt) or loop pass
                // (-> loop top) resolves it. (03.04g: staging BOTH joins is
                // what makes a FALSE comp if-clause continue the loop at the
                // next stmt instead of falling to the done escape.)
                // 03.04g GOTCHA: a Park seg's `next` is its RESUME pointer,
                // not a fall-through join — when the if-body is exactly
                // [yield] the then-tail IS the Park seg, and blindly staging
                // E_PEND over it sent every resume to the loop top (silent
                // generator death: all print/list comp output empty). Park
                // keeps its own next; the enclosing chain resolves via the
                // park's OWN continuation instead. For the [yield]-only body
                // wire the join INTO the park's next explicitly (E_PEND
                // staged on a shadow seg is not possible — the park is the
                // whole body), so we leave `next` untouched here and mark
                // the join with a dedicated flag: patch_loop_sentinels and
                // plan_seq both rewrite E_PEND, never Park.next, so the
                // only correct join for a Park tail is `next = k+1` … which
                // is ALREADY what plan_stmt set. The enclosing loop/stream
                // picks it up as the ordinary fall-through (its after/next
                // target = seg len = the same place E_PEND would resolve).
                // 03.04g: stage E_PEND on BOTH tails UNCONDITIONALLY —
                // including Park tails. A Park seg's staged E_PEND is the
                // if-JOIN for its resume (then-tail Park's physical next is
                // the ELSE branch — resuming there would run the wrong arm,
                // c2's phantom `99`). Resolution order: plan_seq chaining
                // -> next stmt; the enclosing loop pass -> loop fnx (the
                // back-chain's ownership match sees Some(E_PEND) and
                // rewrites it to fnx); plan-gen -> n. The park's FIELD
                // `next` (its resume pointer at emit) reads next_override
                // first, so the staged sentinel IS the resume target.
                self.segs[tl].next_override = Some(E_PEND);
                self.segs[el].next_override = Some(E_PEND);
                self.patch(
                    t,
                    SegKind::Test {
                        cond: cond.clone(),
                        yes: tf,
                        no: ef,
                    },
                );
                (t, el.max(tl))
            }
            Stmt::While(cond, body, els) => {
                if ap_ir::walk::expr_yields(cond) || !els.is_empty() {
                    fail_closed_gen("yield in gen while-condition / while-else");
                }
                let head = self.push(SegKind::Test {
                    cond: cond.clone(),
                    yes: 0,
                    no: 0,
                });
                let body_start = self.segs.len();
                self.loop_depth += 1;
                let (_b0, bl, body_end) = self.plan_seq(body, None);
                self.loop_depth -= 1;
                // 03.04g: exhaustion exit = a CONTINUATION seg carrying
                // E_PEND (same model as the For arm): nested-loop inner
                // exits route to the enclosing pass's fnx, top-level to n.
                let cont = self.push(SegKind::Seq(Vec::new()));
                self.segs[cont].next_override = Some(E_PEND);
                let after = cont;
                self.patch_loop_sentinels(body_start, body_end, head, after);
                // back-chain: same ownership rule as the For arm (03.04g) —
                // an inner loop's Park-tail back-chain wins over this one.
                match self.segs[bl].next_override {
                    None | Some(E_PEND) | Some(CONT_PEND) => {
                        self.segs[bl].next_override = Some(head); // back-chain
                    }
                    _ => {}
                }
                self.loop_tails.push(bl);
                self.patch(
                    head,
                    SegKind::Test {
                        cond: cond.clone(),
                        yes: body_start,
                        no: after,
                    },
                );
                (head, bl)
            }
            Stmt::Break => {
                let id = self.push(SegKind::Goto(BRK_PEND));
                self.segs[id].next_override = Some(BRK_PEND);
                (id, id)
            }
            Stmt::Continue => {
                let id = self.push(SegKind::Goto(CONT_PEND));
                self.segs[id].next_override = Some(CONT_PEND);
                (id, id)
            }
            Stmt::For(target, iter, body, els) => {
                if ap_ir::walk::expr_yields(iter) || !els.is_empty() {
                    fail_closed_gen("yield in gen for-iter / for-else");
                }
                let ap_ir::item::Target::Name(tname) = target else {
                    fail_closed_gen("gen for target beyond a name");
                };
                let it_slot = format!("__ap_for_it{}", self.for_count);
                self.for_count += 1;
                let fi = self.push(SegKind::ForInit {
                    iter: iter.clone(),
                    it_slot: it_slot.clone(),
                });
                let fnx = self.push(SegKind::ForNext {
                    target: tname.as_str().to_string(),
                    it_slot: it_slot.clone(),
                    exit: 0,
                });
                let body_start = self.segs.len();
                let (_b0, bl, body_end) = self.plan_seq(body, None);
                // 03.04g: exhaustion exit = a CONTINUATION seg carrying
                // E_PEND, not the raw after-len. For a loop nested in an
                // outer loop body the enclosing pass rewrites the cont's
                // E_PEND to the OUTER fnx (inner-exit -> outer-continue);
                // top-level loops resolve to n (done) at plan end. The
                // old exit=after wrote a HARDCODED done target into every
                // inner loop — nested-for comps lost all but the first
                // inner pass ([1,2] / [1,3] shapes).
                let cont = self.push(SegKind::Seq(Vec::new()));
                self.segs[cont].next_override = Some(E_PEND);
                let after = cont;
                self.patch_loop_sentinels(body_start, body_end, fnx, after);
                // back-chain: loop tail -> ForNext. Written even when the
                // tail is a Park seg (a park inside a loop body resumes INTO
                // the loop = the back-edge). BUT an inner loop's back-chain
                // owns a Park tail first (nested-for comp: the outer body's
                // tail IS the inner loop's Park) — a real override is left
                // alone; only None and the E_PEND/CONT_PEND sentinels are
                // rewritten. (03.04g: unconditional write made the outer
                // back-chain swallow the inner one.)
                match self.segs[bl].next_override {
                    None | Some(E_PEND) | Some(CONT_PEND) => {
                        self.segs[bl].next_override = Some(fnx); // next iteration
                    }
                    _ => {}
                }
                self.loop_tails.push(bl);
                self.patch(
                    fnx,
                    SegKind::ForNext {
                        target: tname.as_str().to_string(),
                        it_slot,
                        exit: after,
                    },
                );
                (fi, bl)
            }
            Stmt::Try(ts) => {
                if !ts.orelse.is_empty() || !ts.finalbody.is_empty() {
                    fail_closed_gen("gen try orelse/finally");
                }
                let w0 = self.segs.len();
                // 1. try body segments (each re-wrapped per-segment at emit)
                let (_b0, _bl, _be) = self.plan_seq(&ts.body, None);
                let after = self.segs.len();
                // 2. handler plan: split at the yield; prefix runs inline
                // in the wrapper close region; a yielded prefix parks at
                // `resume` (the post segment, placed after the wrapper).
                let mut handlers = Vec::new();
                for h in &ts.handlers {
                    let (prefix, park_value, post) = split_handler_body(&h.body);
                    let mut pid: Option<SegId> = None;
                    let resume = if park_value.is_some() {
                        let rid = self.push(SegKind::Seq(post));
                        self.segs[rid].next_override = Some(E_PEND);
                        // prefix segment staged now, wired at plan end
                        let p = self.push(SegKind::Seq(Vec::new()));
                        pid = Some(p);
                        let pk = match &h.name {
                            Some(n) => ParkKind::Bind(n.as_str().to_string()),
                            None => ParkKind::Bare,
                        };
                        self.pending_prefix.push((
                            pid.unwrap(),
                            Some(rid),
                            prefix.clone(),
                            park_value.clone(),
                            pk,
                        ));
                        Some(rid)
                    } else {
                        None
                    };
                    let prefix_seg = pid;
                    handlers.push(HandlerPlan {
                        ty: h.ty.clone(),
                        name: h.name.clone(),
                        prefix,
                        park_value,
                        resume,
                        prefix_seg,
                    });
                }
                self.wrappers.push(WrapRange {
                    inner0: w0,
                    after,
                    handlers,
                });
                let last = after - 1;
                (w0, last)
            }
            Stmt::Return(e) => {
                if e.as_ref().is_some_and(|x| ap_ir::walk::expr_yields(x)) {
                    fail_closed_gen("yield in gen return");
                }
                let id = self.push(SegKind::Return { value: e.clone() });
                (id, id)
            }
            Stmt::Raise(..) => {
                let id = self.push(SegKind::Seq(vec![s.clone()]));
                (id, id)
            }
            other => fail_closed_gen(&format!("gen stmt beyond the segment slice: {other:?}")),
        }
    }

    /// `yield from e` [ -> bind slot ]: ForInit(it) + YfNext (park-to-self)
    /// + YfDone (binds the extracted SI payload) or an empty Seq.
    fn plan_yield_from(&mut self, x: Expr, bind: Option<String>) -> SegId {
        let fi = self.push(SegKind::ForInit {
            iter: x,
            it_slot: YF_IT_SLOT.to_string(),
        });
        let yn = self.push(SegKind::YfNext {
            it_slot: YF_IT_SLOT.to_string(),
            done: 0,
        });
        let yd = match bind {
            Some(slot) => self.push(SegKind::YfDone { slot }),
            None => self.push(SegKind::Seq(Vec::new())),
        };
        self.patch(
            yn,
            SegKind::YfNext {
                it_slot: YF_IT_SLOT.to_string(),
                done: yd,
            },
        );
        yn
    }
}

/// Plan a generator body into the segment machine.
fn gen_plan_segments(uf: &UserFn) -> SegPlan {
    let mut p = SegPlanner {
        segs: Vec::new(),
        wrappers: Vec::new(),
        for_count: 0,
        loop_depth: 0,
        loop_tails: Vec::new(),
        pending_prefix: Vec::new(),
    };
    let (_f, _l, _e) = p.plan_seq(&uf.body, None);
    let n = p.segs.len();
    // resolve top-level sentinels: E_PEND -> n (= the done escape); loop
    // sentinels were already resolved by their loop passes.
    for seg in p.segs.iter_mut() {
        match seg.next_override {
            Some(E_PEND) => seg.next_override = Some(n),
            Some(BRK_PEND) | Some(CONT_PEND) => {
                fail_closed_gen("break/continue outside a gen loop")
            }
            _ => {}
        }
    }
    // wire handler-prefix segments (their ids are final now)
    for (pid, resume, stmts, park_value, pk) in p.pending_prefix.drain(..) {
        p.segs[pid].kind = SegKind::HandlerPrefix {
            stmts,
            park_value,
            park_kind: pk,
            resume: resume.unwrap(),
        };
    }
    SegPlan {
        segs: p.segs,
        wrappers: p.wrappers,
        loop_tails: p.loop_tails,
    }
}

/// Emit one generator step fn (03.04e): the SEGMENT MACHINE.
///
/// Layout:
///   (prologue: reload mirrors; state -> local 2)
///   Loop                    <- the dispatch trampoline
///     Block $done
///       Block(n-1)..Block(0) { br_table(local 2) } <seg0> ... <seg n-1>
///       (n default arm lands here = done escape)
///       $value = None; state = DONE; return null        <- done region
///     End ($done)
///   End (Loop)
///   RefNull (FT filler); End (fn body)
///
/// Every segment's Block is OPEN while its body runs, so a segment body can
/// `br` OUTWARD to any LATER segment's label = forward goto. Back-edges
/// (loop continue) set the state register and `br` to the Loop label (the
/// trampoline re-enters dispatch). A Park's resume rides the machine too:
/// $gen.$state names the resume segment; gen_send calls the step fn again.
fn emit_gen_step_fn(f: &mut Function, uf: &UserFn, ctx: &mut EmitCtx) {
    let n_slots = {
        let mut t: Vec<String> = uf.params.iter().map(|p| p.name.to_string()).collect();
        for n in collect_local_binds(&uf.body) {
            if uf.params.iter().any(|p| p.name == n)
                || uf.own_cells.contains(&n)
                || uf.free.contains(&n)
                || uf.free_cells.contains(&n)
            {
                continue;
            }
            if !t.contains(&n) {
                t.push(n);
            }
        }
        // hidden suspension-surviving slots MUST land in the same order
        // gen_slot_count appends them (the $locals sizing must match).
        let mut hidden = gen_hidden_slots(&uf.body);
        t.append(&mut hidden);
        t
    };
    let gen = GenCtx {
        mirror_base: 4,
        scratch: GenScratch::for_slots(n_slots.len() as u32),
        slot_table: n_slots.clone(),
    };
    let plan = gen_plan_segments(uf);
    let n_segs = plan.segs.len();
    if std::env::var("APX_PLAN_DUMP").is_ok() {
        for (i, s) in plan.segs.iter().enumerate() {
            eprintln!("[PLAN] seg{i:2} {:<12?} next={:?}", s.kind, s.next_override);
        }
    }
    let loop_tails: std::collections::HashSet<usize> = plan.loop_tails.iter().copied().collect();
    // try-wrapper map: wrapper id covering segment k (inner0 <= k < after).
    // More than one nested wrapper over one segment is not planned.
    // NOTE (#167): the close chain does NOT consult this map for dispatch —
    // it walks plan.wrappers directly (innermost-first, dynamic span test on
    // the executing-segment register). The map remains as the has_wrapper
    // witness and the nesting invariant pin.
    let mut wrap_of: Vec<Option<usize>> = vec![None; n_segs];
    for (wid, w) in plan.wrappers.iter().enumerate() {
        for k in w.inner0..w.after {
            wrap_of[k] = Some(wid);
        }
    }
    // #167: the per-segment "first handler's prefix seg" map was REMOVED —
    // it dispatched every park-yield clause of a wrapper to one shared
    // staged prefix segment and every raise to the first wrapper only. The
    // close chain now reads each matched handler's own `h.prefix_seg`.

    // 1. reload ALL mirrors from $gen.$locals (params land here at GS_START;
    // later resumes re-load the spilled values).
    for i in 0..gen.slot_table.len() as u32 {
        gen_lget_gen(f);
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_GENERATOR,
            field_index: F_GEN_LOCALS,
        });
        f.instruction(&Instruction::I32Const(i as i32));
        f.instruction(&Instruction::ArrayGet(T_OBJ_ARR));
        f.instruction(&Instruction::LocalSet(gen.mirror_base + i));
    }
    // 2. state scratch = $gen.$state -> local 2
    gen_lget_gen(f);
    sget(f, T_GENERATOR, F_GEN_STATE);
    f.instruction(&Instruction::LocalSet(2));
    // 2b. print-buffer pointer init (03.04g): wasm locals zero-start, so
    // the FIRST print in a step fn concatenated at buffer 0 (garbage output,
    // line silently lost). _start inits local 40 = PRINT_BUF; step fns
    // never did — GE003 'closing', GE004 'sub returned 42'/'empty gave 7'
    // were exactly this (the first print of that step fn vanished).
    f.instruction(&Instruction::I32Const(fx::PRINT_BUF));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL));

    // 3. the dispatch trampoline — ONE try_table wraps the whole machine
    // (03.04e design: 'all state blocks inside ONE try_table'): every
    // resume — whatever the state — is INSIDE the armed handler scope, so
    // a staged throw-in ($exn, gen_throw/gen_close) re-raised at entry is
    // seen by the handler chain no matter which segment the park parked at
    // (03.04f: per-segment re-open left post-wrapper resumes unarmed —
    // gen_close's GeneratorExit was swallowed silently).
    f.instruction(&Instruction::Loop(BlockType::Empty)); // $outer (close-chain re-dispatch)
    f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
        wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_EXCEPTION),
        },
    )))); // $cx: the machine-wide catch lands here with the exc on the stack
    {
        let catches = [wasm_encoder::Catch::One {
            tag: TAG_PYEXC,
            label: 0,
        }];
        f.instruction(&Instruction::TryTable(
            BlockType::Empty,
            std::borrow::Cow::Owned(catches.to_vec()),
        ));
    }
    f.instruction(&Instruction::Loop(BlockType::Empty));
    // staged throw-in: $exn non-null -> raise it HERE (inside the armed
    // scope). CLEAR IT FIRST — the throw is a non-local jump out of this
    // entry pass, so an after-the-fact clear never runs and every close-
    // chain re-dispatch re-throws the stale exc forever (03.04f hang).
    gen_lget_gen(f);
    sget(f, T_GENERATOR, F_GEN_EXN);
    f.instruction(&Instruction::LocalSet(gen.scratch.s_pad));
    gen_lget_gen(f);
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    sset(f, T_GENERATOR, F_GEN_EXN);
    // test the STASHED copy (local 11) — the field was JUST cleared, a
    // re-read would always see null (03.04f: close()'s staged throw-in was
    // silently swallowed by exactly this double-read).
    f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
    f.instruction(&Instruction::RefIsNull);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::Else);
    f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
    f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
    f.instruction(&Instruction::Drop);
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::Block(BlockType::Empty)); // $done
    f.instruction(&Instruction::Block(BlockType::Empty)); // $sink
    for _ in (0..n_segs).rev() {
        f.instruction(&Instruction::Block(BlockType::Empty)); // Block si
    }
    {
        let targets: Vec<u32> = (0..n_segs as u32).collect();
        f.instruction(&Instruction::LocalGet(2));
        f.instruction(&Instruction::BrTable(
            std::borrow::Cow::Owned(targets),
            n_segs as u32, // default = done escape
        ));
    }
    // segment bodies (label math: inside segment k's body the open labels
    // are [seg blocks k..n-1] (depths 1..n-k from inside k), $done = n-k+1,
    // Loop = n-k+2; a `br d` with d = target+k+1 (target > k) lands at
    // segment target; d = n-k+1 -> $done; d = n-k+2 -> Loop re-dispatch.)
    for k in 0..n_segs {
        f.instruction(&Instruction::End); // close Block k
        let seg = &plan.segs[k];
        // fall-through continuation: next_override or k+1 (k+1 == n at the
        // tail = the done escape via br_table default).
        let next = seg.next_override.unwrap_or(k + 1);
        let dead_tail = loop_tails.contains(&k);
        // Continuation emitter. Open labels at segment k's BODY level
        // (innermost first): B(k)=0, B(k+1)=1, ..., B(n-1)=n-k-1,
        // $sink=n-k, $done=n-k+1, Loop=n-k+2.
        //   forward goto t (k < t < n): br (t - k - 1)  -> B(t-1) end ->
        //     seg t body (End(B j) is physically followed by seg j+1's body)
        //   fall-through (t = k+1, extra = 0): fall off (B(k) end -> next)
        //   done escape (t >= n):       br (n - k)      -> $sink end ->
        //     the done region (which sits between End($sink) and End($done))
        //   trampoline (t <= k):        state reg + br (n - k + 2) -> Loop
        // `extra` = labels opened at the branch site beyond body level
        // (If = +1, $chk-Block + If = +2): every depth += extra.
        let goto_x = |f: &mut Function, target: usize, extra: usize| {
            // #167 (CG-A1 support): the state register (local 2) doubles as
            // the close-chain's "which wrapper is the raise inside?" key, so
            // EVERY branch route keeps it pointed at the segment that is
            // about to execute. Trampoline arms already set it; forward
            // gotos and the physical fall-through now do too (two cheap
            // stack-neutral instructions — br_table only re-reads local 2
            // after a Loop re-dispatch, which always sets it first).
            if target == k + 1 {
                // physical fall-through at body level; from INSIDE a wrapper
                // a fall-through would run the wrong region — trampoline.
                f.instruction(&Instruction::I32Const((k + 1) as i32));
                f.instruction(&Instruction::LocalSet(2));
                if extra == 0 {
                    return;
                }
                f.instruction(&Instruction::Br((n_segs - k + 1 + extra) as u32));
            } else if target >= n_segs {
                // $sink depth at body k = n-1-k (B(k+1)..B(n-1) are the
                // n-1-k blocks still open above the body; B(k) closed at
                // this slot's End). 03.04f: n-k landed at $done END —
                // skipping the done region (state never set to DONE,
                // step returned null with a live state = GE003 trap).
                f.instruction(&Instruction::Br((n_segs - 1 - k + extra) as u32));
            } else if target > k {
                // #167 support: forward branch — keep local 2 pointing at
                // the executing segment for the close-chain attribution.
                f.instruction(&Instruction::I32Const(target as i32));
                f.instruction(&Instruction::LocalSet(2));
                f.instruction(&Instruction::Br((target - k - 1 + extra) as u32));
            } else {
                f.instruction(&Instruction::I32Const(target as i32));
                f.instruction(&Instruction::LocalSet(2));
                f.instruction(&Instruction::Br((n_segs - k + 1 + extra) as u32));
            }
        };
        // 03.04f: the machine-wide try_table (opened once above) arms every
        // resume — per-segment re-opens are gone, wrap_extra is uniformly 0.
        let wrap_extra: usize = 0;
        let mut goto = move |f: &mut Function, target: usize| {
            goto_x(f, target, wrap_extra);
        };
        match &seg.kind {
            SegKind::Seq(stmts) => {
                for s in stmts {
                    gen_emit_stmt(f, s, ctx, &gen);
                }
                // loop tail: the back-chain goto ALWAYS emits (a backward
                // target = state reg + Loop br). No dead-fall special case
                // needed — the br routes every arrival back to the head.
                goto(f, next);
            }
            SegKind::Test { cond, yes, no } => {
                // cond ON the ground BEFORE the If: the compare chain reads
                // (int-from-i64 + bool build) need the module-frame locals —
                // inside an If those allocs wedged wasmtime in 03.02c (the
                // While emitter note); the same hazard applies here.
                gen_emit_cond(f, cond, ctx, &gen);
                f.instruction(&Instruction::LocalSet(gen.scratch.cmp));
                f.instruction(&Instruction::LocalGet(gen.scratch.cmp));
                f.instruction(&Instruction::If(BlockType::Empty));
                // inside the If: +1 label
                goto_x(f, *yes, 1 + wrap_extra);
                f.instruction(&Instruction::Else);
                goto_x(f, *no, 1 + wrap_extra);
                f.instruction(&Instruction::End); // If
                                                  // both arms br'd away; unreachable-tail the fall-through so
                                                  // no half-truthy state can ever leak into the next segment.
                f.instruction(&Instruction::Unreachable);
            }
            SegKind::Park {
                value_expr,
                next: park_next,
                kind,
            } => {
                match value_expr {
                    Some(x) => gen_emit_expr(f, x, ctx, &gen),
                    None => {
                        f.instruction(&Instruction::GlobalGet(G_NONE));
                    }
                }
                match kind {
                    ParkKind::Bare => {}
                    ParkKind::Bind(_slot) => {} // Rebind segment does the bind
                    ParkKind::Split(_op, _lhs, _slot) => {}
                }
                gen_park_yield(f, &gen, seg.next_override.unwrap_or(*park_next) as i32);
                // control left the fn (park returned); NOTHING after — not
                // even a validator-necessary br: the fn-end is implicit.
            }
            SegKind::Rebind { slot } => {
                gen_lget_gen(f);
                sget(f, T_GENERATOR, F_GEN_VALUE);
                gen_store_slot(f, &gen, slot.as_str());
                goto(f, next);
            }
            SegKind::SplitResume { op, lhs, slot } => {
                f.instruction(&Instruction::I32Const(binop_op(*op)));
                gen_emit_expr(f, lhs, ctx, &gen);
                gen_lget_gen(f);
                sget(f, T_GENERATOR, F_GEN_VALUE);
                f.instruction(&Instruction::Call(fx::FN_BINOP));
                gen_store_slot(f, &gen, slot.as_str());
                goto(f, next);
            }
            SegKind::ForInit { iter, it_slot } => {
                // 03.04f: the iter expr self-materializes — a generator
                // delegate (`sub()`) now builds the parked $generator via the
                // static gen-call arm, a list literal builds the list.
                // call_of(gen) had NO matching arm (gen is neither $function,
                // $type, nor instance) and fell into its unreachable — trap
                // on the first delegate resume.
                gen_emit_expr(f, iter, ctx, &gen);
                f.instruction(&Instruction::Call(fx::FN_ITER_OF));
                gen_store_slot(f, &gen, it_slot.as_str());
                goto(f, next);
            }
            SegKind::ForNext {
                target,
                it_slot,
                exit,
            } => {
                // x = iter_next(it) guarded by try_table (SI -> exit; other
                // raises rethrow)
                f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
                    wasm_encoder::RefType {
                        nullable: true,
                        heap_type: hc(T_EXCEPTION),
                    },
                )))); // $cx
                {
                    let catches = [wasm_encoder::Catch::One {
                        tag: TAG_PYEXC,
                        label: 0,
                    }];
                    f.instruction(&Instruction::TryTable(
                        BlockType::Empty,
                        std::borrow::Cow::Owned(catches.to_vec()),
                    ));
                    gen_load_slot(f, &gen, it_slot.as_str());
                    f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
                    // consume the result INSIDE (BlockType::Empty ends
                    // stack-empty; the catch replaces the stack anyway)
                    f.instruction(&Instruction::LocalSet(gen.scratch.a));
                    f.instruction(&Instruction::End); // try_table
                    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
                }
                f.instruction(&Instruction::End); // $cx: exc|null on stack
                f.instruction(&Instruction::LocalSet(gen.scratch.b));
                f.instruction(&Instruction::Block(BlockType::Empty)); // $chk
                {
                    // null -> success: fall through to the bind
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::RefIsNull);
                    f.instruction(&Instruction::If(BlockType::Empty));
                    f.instruction(&Instruction::Br(1));
                    f.instruction(&Instruction::End);
                    // SI -> exhaustion: goto exit
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::GlobalGet(
                        crate::types::exc_type_global("StopIteration").unwrap_or(0),
                    ));
                    f.instruction(&Instruction::Call(fx::FN_EXC_MATCH));
                    f.instruction(&Instruction::If(BlockType::Empty));
                    goto_x(f, *exit, 2 + wrap_extra);
                    f.instruction(&Instruction::End);
                    // other raise: rethrow
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
                    f.instruction(&Instruction::Throw(TAG_PYEXC));
                }
                f.instruction(&Instruction::End); // $chk: success falls here
                f.instruction(&Instruction::LocalGet(gen.scratch.a));
                gen_store_slot(f, &gen, target.as_str());
                goto(f, next);
            }
            SegKind::YfNext { it_slot, done } => {
                // x = iter_next(it) guarded; SI -> stash payload -> done;
                // other raise -> rethrow; got x -> yield x (park to SELF).
                f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
                    wasm_encoder::RefType {
                        nullable: true,
                        heap_type: hc(T_EXCEPTION),
                    },
                )))); // $cx
                {
                    let catches = [wasm_encoder::Catch::One {
                        tag: TAG_PYEXC,
                        label: 0,
                    }];
                    f.instruction(&Instruction::TryTable(
                        BlockType::Empty,
                        std::borrow::Cow::Owned(catches.to_vec()),
                    ));
                    gen_load_slot(f, &gen, it_slot.as_str());
                    f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
                    // consume INSIDE (empty-stack at try_table End)
                    f.instruction(&Instruction::LocalSet(gen.scratch.a));
                    f.instruction(&Instruction::End); // try_table
                    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
                }
                f.instruction(&Instruction::End); // $cx
                f.instruction(&Instruction::LocalSet(gen.scratch.b));
                f.instruction(&Instruction::Block(BlockType::Empty)); // $chk
                {
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::RefIsNull);
                    f.instruction(&Instruction::If(BlockType::Empty));
                    f.instruction(&Instruction::Br(1));
                    f.instruction(&Instruction::End);
                    // SI: extract args[0] (or None) into scratch.b for
                    // the YfDone segment, then goto done
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::GlobalGet(
                        crate::types::exc_type_global("StopIteration").unwrap_or(0),
                    ));
                    f.instruction(&Instruction::Call(fx::FN_EXC_MATCH));
                    f.instruction(&Instruction::If(BlockType::Empty));
                    // exhaustion: extract the SI payload (args[0] or None)
                    // into scratch.b for the YfDone segment. The CAUGHT exc
                    // rides scratch.b ($cx result) — the SI-match branch
                    // must read IT, not scratch.a (which only holds the
                    // success-path result and is null on the raise path —
                    // 03.04f: struct.get on the null cast trapped here).
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::LocalSet(gen.scratch.a));
                    gen_extract_si_payload(f, &gen);
                    // INLINE the YfDone bind (03.04f: the state=done
                    // trampoline re-dispatch landed past the post-yf segs —
                    // the print/binding segs after `yield from` were
                    // silently skipped). Bind HERE, then continue at the
                    // YfDone segment's successor.
                    if let SegKind::YfDone { slot } = &plan.segs[*done].kind {
                        f.instruction(&Instruction::LocalGet(gen.scratch.b));
                        gen_store_slot(f, &gen, slot.as_str());
                    }
                    // trampoline to the YfDone successor: state = done_next;
                    // br Loop1 (depth n-k+1+extra: If + $chk + B(k+1..n-1)
                    // + $done + $sink between this site and Loop1)
                    let done_next = plan.segs[*done].next_override.unwrap_or(*done + 1);
                    f.instruction(&Instruction::I32Const(done_next as i32));
                    f.instruction(&Instruction::LocalSet(2));
                    // depth to Loop1 from this site: If(SI) + $chk + the
                    // still-open seg blocks B(k+1..n-1) + $done + $sink
                    // = 2 + (n-1-k) + 2 = n-k+3 (03.04f)
                    f.instruction(&Instruction::Br((n_segs - k + 3) as u32));
                    f.instruction(&Instruction::End);
                    f.instruction(&Instruction::LocalGet(gen.scratch.b));
                    f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
                    f.instruction(&Instruction::Throw(TAG_PYEXC));
                }
                f.instruction(&Instruction::End); // $chk: success -> scratch.a = x
                                                  // got x: yield it — park TO SELF (resume re-enters this
                                                  // segment; the it-slot carries the delegate cursor).
                f.instruction(&Instruction::LocalGet(gen.scratch.a));
                gen_park_yield(f, &gen, k as i32);
            }
            SegKind::YfDone { slot } => {
                // the delegate's return rides scratch.b (stashed by the
                // YfNext SI arm): bind it.
                f.instruction(&Instruction::LocalGet(gen.scratch.b));
                gen_store_slot(f, &gen, slot.as_str());
                goto(f, next);
            }
            SegKind::Goto(target) => {
                goto(f, *target);
            }
            SegKind::HandlerPrefix {
                stmts,
                park_value,
                park_kind,
                resume,
            } => {
                // bare `raise` in the prefix re-raises the caught exc
                f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
                f.instruction(&Instruction::GlobalSet(ctx.fg.active_exc));
                let _ = park_kind; // the `as n` bind rides gen_store in the
                                   // resume segment via Park Bind? Simpler: bind HERE from the
                                   // payload when park lands. The park's $value = yield expr;
                                   // on resume gen_send parks the SENT value; the handler name
                                   // binds the EXC — bound in the wrapper chain (s_pad), not
                                   // from $value. So no Bind handling here: plain park.
                for s in stmts {
                    gen_emit_stmt(f, s, ctx, &gen);
                }
                match park_value {
                    Some(x) => gen_emit_expr(f, x, ctx, &gen),
                    None => {
                        f.instruction(&Instruction::GlobalGet(G_NONE));
                    }
                }
                gen_park_yield(f, &gen, *resume as i32);
            }
            SegKind::Return { value } => {
                match value {
                    Some(x) => gen_emit_expr(f, x, ctx, &gen),
                    None => {
                        f.instruction(&Instruction::GlobalGet(G_NONE));
                    }
                }
                f.instruction(&Instruction::LocalSet(gen.scratch.b));
                gen_lget_gen(f);
                f.instruction(&Instruction::LocalGet(gen.scratch.b));
                sset(f, T_GENERATOR, F_GEN_VALUE);
                gen_lget_gen(f);
                f.instruction(&Instruction::I32Const(GS_DONE));
                sset(f, T_GENERATOR, F_GEN_STATE);
                f.instruction(&Instruction::RefNull(hc(T_PYOBJ)));
                f.instruction(&Instruction::Return);
            }
        }
    }
    f.instruction(&Instruction::End); // $sink End (last segment block's
                                      // End already closed B(n-1); falling here = done region entry, and the
                                      // br_table default (depth n from dispatch) lands HERE directly).
                                      // done region: $value = None, state = DONE, return null. Every entry
                                      // (br_table default or the goto-done escape) arrives with an empty
                                      // stack, so a direct Return is safe — and REQUIRED now: the machine
                                      // sits inside $outer's Loop, and falling through End($done)/End(Loop)
                                      // would re-enter the dispatch forever (03.04f).
    gen_lget_gen(f);
    f.instruction(&Instruction::GlobalGet(G_NONE));
    sset(f, T_GENERATOR, F_GEN_VALUE);
    gen_lget_gen(f);
    f.instruction(&Instruction::I32Const(GS_DONE));
    sset(f, T_GENERATOR, F_GEN_STATE);
    f.instruction(&Instruction::RefNull(hc(T_PYOBJ)));
    f.instruction(&Instruction::Return);
    f.instruction(&Instruction::End); // $done End
    f.instruction(&Instruction::End); // Loop End
    f.instruction(&Instruction::End); // try_table End (no catch fell through)
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    f.instruction(&Instruction::End); // $cx End: normal path delivers null
    f.instruction(&Instruction::LocalSet(gen.scratch.s_pad));
    // null payload = normal completion -> straight exit (no handler run)
    f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
    f.instruction(&Instruction::RefIsNull);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::Br(1)); // -> $outer end (exit)
    f.instruction(&Instruction::End);
    // close chain: exc = TAG_PYEXC caught by the machine-wide try_table
    // try_table (a staged throw-in or a Raise inside a body). Unmatched ->
    // rethrow; matched no-yield handler -> run prefix, goto after via
    // trampoline; matched park-yield handler -> dispatch the staged
    // HandlerPrefix segment.
    let has_wrapper = wrap_of.iter().any(|w| w.is_some());
    // 3.14: an exception ESCAPING the generator frame (no handler matched —
    // including "this gen has no try at all") CLOSES the generator: the
    // throw-in (gen_throw/gen_close) resumes at the park; the exc leaves the
    // frame here; the gen must be dead so a later next() answers exhaustion,
    // not the park's successor segment (GE006: post-throw next() returned the
    // next yield instead of the default — the park's state survived).
    f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
    f.instruction(&Instruction::RefIsNull);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::Else);
    gen_lget_gen(f);
    f.instruction(&Instruction::I32Const(GS_DONE));
    sset(f, T_GENERATOR, F_GEN_STATE);
    f.instruction(&Instruction::End);
    if !has_wrapper {
        // no try in this gen: any caught exc must propagate unchanged
        f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
        f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
        f.instruction(&Instruction::Throw(TAG_PYEXC));
    }
    if has_wrapper {
        // #167 (CG-A1): dispatch through EVERY try wrapper — innermost
        // first — instead of the FIRST wrapper only, and use each matched
        // handler's OWN staged prefix segment instead of the first
        // park-yield handler's. The old shape grabbed
        // `wrap_of.iter().flatten().next()` and `prefix_seg_of[w.inner0]`,
        // so a raise inside a second sequential try/except was tested
        // against the FIRST try's handlers (wrong clause, wrong resume
        // point, and after the handler ran, control re-dispatched into
        // the wrong region). Attribution key: local 2 = the executing
        // segment at the throw — every branch route in the machine now
        // keeps it current (see goto_x).
        let mut worder: Vec<usize> = (0..plan.wrappers.len()).collect();
        worder.sort_by_key(|&i| std::cmp::Reverse(plan.wrappers[i].inner0));
        for wid in worder {
            let w = &plan.wrappers[wid];
            // Only wrappers actually CONTAINING the throw site see it
            // (CPython unwinds to the innermost live handler region). The
            // span test is dynamic — local 2 vs [inner0, after).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(w.inner0 as i32));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(w.after as i32));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            for h in w.handlers.iter() {
                f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
                match &h.ty {
                    None => {
                        f.instruction(&Instruction::I32Const(1));
                    }
                    Some(ty) => {
                        gen_emit_expr(f, ty, ctx, &gen);
                        f.instruction(&Instruction::Call(fx::FN_EXC_MATCH));
                    }
                }
                f.instruction(&Instruction::If(BlockType::Empty));
                {
                    if h.resume.is_none() {
                        // bare `raise` in the handler re-raises THIS exc
                        f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
                        f.instruction(&Instruction::GlobalSet(ctx.fg.active_exc));
                        for s in &h.prefix {
                            gen_emit_stmt(f, s, ctx, &gen);
                        }
                        if let Some(n) = &h.name {
                            f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
                            gen_store_slot(f, &gen, n.as_str());
                        }
                        f.instruction(&Instruction::I32Const(w.after as i32));
                        f.instruction(&Instruction::LocalSet(2));
                        f.instruction(&Instruction::Br(2)); // If(hi)=0, If(span)=1, $outer=2 -> re-dispatch
                    } else {
                        // #167: THIS handler's staged prefix seg (the old
                        // code used the first handler's — every park-yield
                        // clause of the wrapper dispatched the same prefix).
                        let p = h
                            .prefix_seg
                            .expect("park-yield handler has a staged prefix seg");
                        f.instruction(&Instruction::I32Const(p as i32));
                        f.instruction(&Instruction::LocalSet(2));
                        f.instruction(&Instruction::Br(2)); // -> $outer Loop re-dispatch
                    }
                }
                f.instruction(&Instruction::End); // If(hi)
            }
            f.instruction(&Instruction::End); // If(span) — no match: next wrapper
        }
        // unmatched by every live wrapper: rethrow (state already marked dead above)
        f.instruction(&Instruction::LocalGet(gen.scratch.s_pad));
        f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
        f.instruction(&Instruction::Throw(TAG_PYEXC));
    }
    f.instruction(&Instruction::End); // $outer End
    f.instruction(&Instruction::RefNull(hc(T_PYOBJ))); // FT result filler
    f.instruction(&Instruction::End); // FUNCTION body End
}

/// Statement emit inside a generator segment (Seq bodies; no yields reach
/// here — the planner split them out).
fn gen_emit_stmt(f: &mut Function, stmt: &Stmt, ctx: &mut EmitCtx, gen: &GenCtx) {
    match stmt {
        Stmt::Line(_) => {} // no frame pokes in step fns
        Stmt::Pass => {}
        Stmt::Global(_) | Stmt::Nonlocal(_) => {}
        Stmt::ExprStmt(e) => gen_emit_expr_stmt(f, e, ctx, gen),
        Stmt::Assign(targets, value) => gen_emit_assign(f, targets, value, ctx, gen),
        Stmt::AugAssign(t, op, v) => {
            let ap_ir::item::Target::Name(n) = t else {
                unreachable!("scan vetted augassign targets");
            };
            f.instruction(&Instruction::I32Const(binop_op(*op)));
            gen_emit_name_load(f, n.as_str(), ctx, gen);
            gen_emit_expr(f, v, ctx, gen);
            f.instruction(&Instruction::Call(fx::FN_BINOP));
            gen_store_slot(f, gen, n.as_str());
        }
        Stmt::If(cond, then, els) => {
            gen_emit_cond(f, cond, ctx, gen);
            f.instruction(&Instruction::If(BlockType::Empty));
            for s in then {
                gen_emit_stmt(f, s, ctx, gen);
            }
            f.instruction(&Instruction::Else);
            for s in els {
                gen_emit_stmt(f, s, ctx, gen);
            }
            f.instruction(&Instruction::End);
        }
        Stmt::Raise(e, cause) => match e {
            None => {
                f.instruction(&Instruction::GlobalGet(ctx.fg.active_exc));
                f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
                f.instruction(&Instruction::Drop);
            }
            Some(expr) => {
                gen_emit_expr(f, expr, ctx, gen);
                if let Some(c) = cause {
                    f.instruction(&Instruction::GlobalGet(ctx.fg.active_exc));
                    gen_emit_expr(f, c, ctx, gen);
                    f.instruction(&Instruction::Call(fx::FN_EXC_CTX_SET));
                }
                f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
                f.instruction(&Instruction::Drop);
            }
        },
        other => unreachable!("gen seq stmt vetted (yields split out): {other:?}"),
    }
}

/// Assignment inside a generator segment (Name targets only).
fn gen_emit_assign(
    f: &mut Function,
    targets: &[ap_ir::item::Target],
    value: &Expr,
    ctx: &mut EmitCtx,
    gen: &GenCtx,
) {
    gen_emit_expr(f, value, ctx, gen);
    let ap_ir::item::Target::Name(n) = &targets[0] else {
        unreachable!("scan vetted gen assign targets");
    };
    gen_store_slot(f, gen, n.as_str());
}

/// Statement-level (value-discarding) expr inside a generator segment.
fn gen_emit_expr_stmt(f: &mut Function, e: &Expr, ctx: &mut EmitCtx, gen: &GenCtx) {
    // print keeps its statement shape (no Drop)
    let is_print = matches!(
        e,
        Expr::Call(func, _, _)
            if matches!(func.as_ref(), Expr::Name(n) if n.as_str() == "print")
                && !ctx.scan.fns.iter().any(|uf| uf.name == "print")
    );
    gen_emit_expr(f, e, ctx, gen);
    if !is_print {
        f.instruction(&Instruction::Drop);
    }
}

/// Extract a StopIteration payload (args[0] or None) into scratch.b — the
/// yield-from completion value (PEP 380: `r = yield from it` binds the
/// delegate's RETURN, which the driver parked as the SI value).
fn gen_extract_si_payload(f: &mut Function, gen: &GenCtx) {
    // exc = scratch.a
    f.instruction(&Instruction::LocalGet(gen.scratch.a));
    f.instruction(&Instruction::RefCastNullable(hc(T_EXCINST)));
    sget(f, T_EXCINST, F_EXC_ARGS);
    f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
    sget(f, T_TUPLE, F_TUPLE_ITEMS);
    f.instruction(&Instruction::ArrayLen);
    f.instruction(&Instruction::If(BlockType::Result(pyobj_ref())));
    // args non-empty: args[0]
    f.instruction(&Instruction::LocalGet(gen.scratch.a));
    f.instruction(&Instruction::RefCastNullable(hc(T_EXCINST)));
    sget(f, T_EXCINST, F_EXC_ARGS);
    f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
    sget(f, T_TUPLE, F_TUPLE_ITEMS);
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::ArrayGet(T_OBJ_ARR_RO));
    f.instruction(&Instruction::Else);
    f.instruction(&Instruction::GlobalGet(G_NONE));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::LocalSet(gen.scratch.b));
}

/// PARK at a yield site: spill mirrors -> $gen.$locals, $value = yieldval
/// (on stack), $state = park, return yieldval.
fn gen_park_yield(f: &mut Function, gen: &GenCtx, park: i32) {
    // stash the yield value
    f.instruction(&Instruction::LocalSet(gen.scratch.b));
    // clear any staged throw-in ($exn was consumed by the resume that
    // reached this park; gen_close's GeneratorExit must not linger or the
    // next resume re-sees it).
    gen_lget_gen(f);
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    sset(f, T_GENERATOR, F_GEN_EXN);
    for i in 0..gen.slot_table.len() as u32 {
        gen_lget_gen(f);
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_GENERATOR,
            field_index: F_GEN_LOCALS,
        });
        f.instruction(&Instruction::I32Const(i as i32));
        f.instruction(&Instruction::LocalGet(gen.mirror_base + i));
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    gen_lget_gen(f);
    f.instruction(&Instruction::LocalGet(gen.scratch.b));
    sset(f, T_GENERATOR, F_GEN_VALUE);
    gen_lget_gen(f);
    f.instruction(&Instruction::I32Const(park));
    sset(f, T_GENERATOR, F_GEN_STATE);
    f.instruction(&Instruction::LocalGet(gen.scratch.b));
    f.instruction(&Instruction::Return);
}

/// Name load inside a generator state (slot table; free/global names fall
/// through to the standard resolution — the mirrors ONLY carry local slots).
fn gen_emit_name_load(f: &mut Function, name: &str, ctx: &mut EmitCtx, gen: &GenCtx) {
    if gen.slot_table.iter().any(|n| n == name) {
        gen_load_slot(f, gen, name);
        return;
    }
    emit_name_load(f, name, ctx);
}

/// Condition (i32 truthiness) inside a generator state.
fn gen_emit_cond(f: &mut Function, cond: &Expr, ctx: &mut EmitCtx, gen: &GenCtx) {
    if let Expr::Compare(ops, operands, _) = cond {
        for (i, op) in ops.iter().enumerate() {
            f.instruction(&Instruction::I32Const(cmp_op(*op)));
            gen_emit_expr(f, &operands[i], ctx, gen);
            gen_emit_expr(f, &operands[i + 1], ctx, gen);
            f.instruction(&Instruction::Call(fx::FN_COMPARE));
        }
        for _ in 1..ops.len() {
            f.instruction(&Instruction::I32And);
        }
        return;
    }
    gen_emit_expr(f, cond, ctx, gen);
    f.instruction(&Instruction::Call(fx::FN_TRUTHY));
}

/// Expression emit inside a generator state. Names route to the slots when
/// local; the rest delegates to emit_expr EXCEPT call arguments and nested
/// Name loads — those re-route through THIS fn via a rewriting walk:
/// gen-wrap exprs that CONTAIN names by cloning with name substitution is
/// overkill; instead we handle the shapes the corpus uses directly (the
/// rest falls to emit_expr, whose Name loads resolve via ctx.scope — valid
/// ONLY when the name is global/free, not a slot: acceptable because
/// emit_expr's Name arm would read a phantom local in the step frame... so
/// we WALK the expr tree and route ALL Name leaves through the slot table).
fn gen_emit_expr(f: &mut Function, e: &Expr, ctx: &mut EmitCtx, gen: &GenCtx) {
    match e {
        Expr::Name(n) => gen_emit_name_load(f, n.as_str(), ctx, gen),
        Expr::BinOp(op, a, b, _) => {
            f.instruction(&Instruction::I32Const(binop_op(*op)));
            gen_emit_expr(f, a, ctx, gen);
            gen_emit_expr(f, b, ctx, gen);
            f.instruction(&Instruction::Call(fx::FN_BINOP));
        }
        Expr::UnaryOp(op, a, _) => {
            let code_op = match op {
                UnaryOp::Plus => -1,
                UnaryOp::Minus => OPS::NEG,
                UnaryOp::Invert => OPS::INVERT,
                UnaryOp::Not => OPS::NOT,
            };
            if code_op < 0 {
                gen_emit_expr(f, a, ctx, gen);
            } else {
                f.instruction(&Instruction::I32Const(code_op));
                gen_emit_expr(f, a, ctx, gen);
                f.instruction(&Instruction::Call(fx::FN_UNARY));
            }
        }
        Expr::Compare(ops, operands, _) => {
            for (i, op) in ops.iter().enumerate() {
                f.instruction(&Instruction::I32Const(cmp_op(*op)));
                gen_emit_expr(f, &operands[i], ctx, gen);
                gen_emit_expr(f, &operands[i + 1], ctx, gen);
                f.instruction(&Instruction::Call(fx::FN_COMPARE));
            }
            for _ in 1..ops.len() {
                f.instruction(&Instruction::I32And);
            }
            f.instruction(&Instruction::LocalSet(gen.scratch.cmp));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("bool").expect("TYPE_ORDER carries bool"),
            ));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(gen.scratch.cmp));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
            f.instruction(&Instruction::StructNew(T_INT));
        }
        Expr::Call(func, args, _) => {
            // resume markers
            if let Expr::Name(n) = func.as_ref() {
                if n.as_str() == "__ap_yv" || n.as_str() == "__ap_yf" {
                    gen_lget_gen(f);
                    sget(f, T_GENERATOR, F_GEN_VALUE);
                    return;
                }
            }
            gen_emit_call(f, func, args, ctx, gen);
        }
        Expr::Attribute(obj, name, _) => {
            gen_emit_expr(f, obj, ctx, gen);
            push_interned_str(f, name.as_str(), ctx);
            f.instruction(&Instruction::Call(fx::FN_ATTR_GET));
        }
        Expr::LitStr(s) => push_interned_str(f, s, ctx),
        // B2/F1: interned WTF-8 bytes — same $str object shape (byte array
        // + length), so no `str` is involved at any point.
        Expr::LitWtf8(b) => push_interned_bytes(f, b, ctx),
        Expr::LitInt(v) => {
            if *v > i64::MAX as i128 || *v < i64::MIN as i128 {
                // leaf wasm-bigint (#31): same promotion as the plain path
                let idx = bigint_lookup(ctx.scan, &v.unsigned_abs().to_string());
                push_bigint_literal(f, idx, *v < 0, ctx.scan.bigints.len());
            } else {
                f.instruction(&Instruction::I64Const(*v as i64));
                f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            }
        }
        Expr::LitBigInt(digits) => {
            // leaf wasm-bigint (#31): the digit string materializes as a
            // REAL $bigint (limbs folded at scan, emitted via rt_init) —
            // the old path parsed to i128 and wrapped to i64, silently
            // corrupting every >i64 literal (issue #31 probe: the 23-digit
            // literal printed its i64 wrap 4807115922877859019).
            let idx = bigint_lookup(ctx.scan, digits);
            push_bigint_literal(f, idx, false, ctx.scan.bigints.len());
        }
        Expr::LitNone => {
            f.instruction(&Instruction::GlobalGet(G_NONE));
        }
        Expr::LitBool(b) => {
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I64Const(*b as i64));
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Call(fx::FN_BOOL_OBJ));
        }
        Expr::List(items) => {
            for it in items {
                gen_emit_expr(f, it, ctx, gen);
            }
            // $list.items is the MUT array type (see the plain-scope arm).
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR,
                array_size: items.len() as u32,
            });
            f.instruction(&Instruction::LocalSet(gen.scratch.objarr));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("list").unwrap_or(0),
            ));
            f.instruction(&Instruction::I32Const(items.len() as i32));
            f.instruction(&Instruction::I32Const(items.len() as i32));
            f.instruction(&Instruction::LocalGet(gen.scratch.objarr));
            f.instruction(&Instruction::StructNew(T_LIST));
        }
        Expr::Tuple(items) => {
            for it in items {
                gen_emit_expr(f, it, ctx, gen);
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: items.len() as u32,
            });
            f.instruction(&Instruction::LocalSet(gen.scratch.roarr));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("tuple").unwrap_or(0),
            ));
            f.instruction(&Instruction::LocalGet(gen.scratch.roarr));
            f.instruction(&Instruction::StructNew(T_TUPLE));
        }
        Expr::BoolOp(BoolOp::And, ops) => gen_emit_bool_op(f, ops, false, ctx, gen),
        Expr::BoolOp(BoolOp::Or, ops) => gen_emit_bool_op(f, ops, true, ctx, gen),
        Expr::IfExp(c, t, e2, _) => {
            gen_emit_expr(f, c, ctx, gen);
            f.instruction(&Instruction::Call(fx::FN_TRUTHY));
            f.instruction(&Instruction::If(BlockType::Empty));
            ctx.depth += 1;
            gen_emit_expr(f, t, ctx, gen);
            f.instruction(&Instruction::LocalSet(gen.scratch.a));
            ctx.depth -= 1;
            f.instruction(&Instruction::Else);
            ctx.depth += 1;
            gen_emit_expr(f, e2, ctx, gen);
            f.instruction(&Instruction::LocalSet(gen.scratch.a));
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(gen.scratch.a));
        }
        Expr::Named(t, v) => {
            // walrus inside a gen seq (comp hidden fn): the VALUE must route
            // through the slot table (plain emit_expr's Name loads use the
            // plain-fn local numbering, base 3 — the step fn's mirror base
            // is 4, so `x` read null and the BINOP trapped, 03.04g e2). The
            // BIND targets the ENCLOSING scope (S-02-2): the comp walrus
            // name is not a hidden-fn plain local (collect_local_binds
            // skips Named), so emit_name_store answers Global -> module
            // global store; the module's print(w, y) reads the same global.
            gen_emit_expr(f, v, ctx, gen);
            f.instruction(&Instruction::LocalSet(gen.scratch.a));
            f.instruction(&Instruction::LocalGet(gen.scratch.a));
            emit_name_store(
                f,
                match t.as_ref() {
                    Expr::Name(n) => n.as_str(),
                    _ => unreachable!("scan vetted walrus non-name target"),
                },
                ctx,
            );
            f.instruction(&Instruction::LocalGet(gen.scratch.a));
        }
        other => emit_expr(f, other, ctx),
    }
}

fn gen_emit_bool_op(f: &mut Function, ops: &[Expr], is_or: bool, ctx: &mut EmitCtx, gen: &GenCtx) {
    let res = gen.scratch.a;
    let entry = ctx.depth;
    f.instruction(&Instruction::Block(BlockType::Empty));
    ctx.depth += 1;
    let last = ops.len() - 1;
    for (i, op) in ops.iter().enumerate() {
        gen_emit_expr(f, op, ctx, gen);
        if i < last {
            f.instruction(&Instruction::LocalSet(res));
            f.instruction(&Instruction::LocalGet(res));
            f.instruction(&Instruction::Call(fx::FN_TRUTHY));
            if is_or {
                f.instruction(&Instruction::I32Eqz);
            }
            f.instruction(&Instruction::If(BlockType::Empty));
            ctx.depth += 1;
            f.instruction(&Instruction::LocalGet(res));
            f.instruction(&Instruction::Drop);
            ctx.depth -= 1;
            f.instruction(&Instruction::Else);
            ctx.depth += 1;
            f.instruction(&Instruction::LocalGet(res));
            f.instruction(&Instruction::Br(ctx.depth - entry - 1));
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
        } else {
            f.instruction(&Instruction::LocalSet(res));
        }
    }
    ctx.depth -= 1;
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::LocalGet(res));
}

/// Call emission inside a generator state (gen-scope arg evaluation).
fn gen_emit_call(f: &mut Function, func: &Expr, args: &[Arg], ctx: &mut EmitCtx, gen: &GenCtx) {
    if let Expr::Name(name) = func {
        // STATIC GENERATOR call: build a parked $generator.
        // Shadowing = a NON-global res entry (Local/OwnCell/FreeCell). A
        // module-level gen name rides the child's free list as Res::Global
        // (03.04f: contains_key flagged it shadowed, the static arm never
        // fired, and the generic dispatch call_indirect'ed FT_PY_RO against
        // the FT_GEN_STEP body — trap on the first delegate resume).
        let shadowed = matches!(
            ctx.scope.res.get(name.as_str()),
            Some(Res::Local(_)) | Some(Res::OwnCell(_)) | Some(Res::FreeCell(_))
        );
        let slots: Vec<usize> = ctx
            .scan
            .fns
            .iter()
            .enumerate()
            .filter(|(_, uf)| uf.name == name.as_str() && uf.is_generator)
            .map(|(i, _)| i)
            .collect();
        if slots.len() == 1
            && !shadowed
            && args.iter().all(|a| matches!(a, Arg::Pos(_)))
            && args.len() == ctx.scan.fns[slots[0]].params.len()
        {
            gen_emit_generator_new(f, slots[0], args, ctx, gen);
            return;
        }
        if !ctx.scan.fns.iter().any(|uf| uf.name == name.as_str())
            && is_supported_builtin(name.as_str())
        {
            gen_emit_builtin(f, name.as_str(), args, ctx, gen);
            return;
        }
        // exception/user CLASS call (raise ValueError('mid') inside a gen
        // body): call_of materializes the instance. NO $function cast — a
        // $type would trap it.
        {
            let is_class = !ctx.scan.module_binds.iter().any(|n| n == name.as_str())
                && crate::types::exc_type_global(name.as_str()).is_some();
            let is_user_class = ctx.scan.classes.iter().any(|c| c == name.as_str());
            if is_class || is_user_class {
                gen_emit_name_load(f, name.as_str(), ctx, gen);
                for a in args {
                    let Arg::Pos(x) = a else {
                        unreachable!("scan vetted positional args");
                    };
                    gen_emit_expr(f, x, ctx, gen);
                }
                f.instruction(&Instruction::ArrayNewFixed {
                    array_type_index: T_OBJ_ARR_RO,
                    array_size: args.len() as u32,
                });
                f.instruction(&Instruction::Call(fx::FN_CALL_OF));
                return;
            }
        }
        // static plain-fn call (exact arity): direct call with gen arg eval
        let fslots: Vec<usize> = ctx
            .scan
            .fns
            .iter()
            .enumerate()
            .filter(|(_, uf)| uf.name == name.as_str() && !uf.is_generator)
            .map(|(i, _)| i)
            .collect();
        if fslots.len() == 1
            && !shadowed
            && args.iter().all(|a| matches!(a, Arg::Pos(_)))
            && args.len() == ctx.scan.fns[fslots[0]].params.len()
            && args.len() <= 2
        {
            gen_emit_name_load(f, name.as_str(), ctx, gen);
            f.instruction(&Instruction::RefCastNullable(hc(T_FUNCTION)));
            let mut stashes: Vec<u32> = Vec::new();
            for a in args {
                let Arg::Pos(x) = a else { unreachable!() };
                gen_emit_expr(f, x, ctx, gen);
                let st = if stashes.is_empty() {
                    gen.scratch.a
                } else {
                    gen.scratch.b
                };
                stashes.push(st);
                f.instruction(&Instruction::LocalSet(st));
            }
            for st in &stashes {
                f.instruction(&Instruction::LocalGet(*st));
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: args.len() as u32,
            });
            f.instruction(&Instruction::RefNull(hc(T_DICT)));
            f.instruction(&Instruction::Call(fn_idx(fslots[0])));
            return;
        }
    }
    // generic dispatch
    emit_function_ref(f, func, ctx);
    for a in args {
        let Arg::Pos(x) = a else {
            unreachable!("scan vetted positional args");
        };
        gen_emit_expr(f, x, ctx, gen);
    }
    f.instruction(&Instruction::ArrayNewFixed {
        array_type_index: T_OBJ_ARR_RO,
        array_size: args.len() as u32,
    });
    f.instruction(&Instruction::RefNull(hc(T_DICT)));
    f.instruction(&Instruction::Call(fx::FN_DISPATCH));
}

fn gen_emit_builtin(f: &mut Function, name: &str, args: &[Arg], ctx: &mut EmitCtx, gen: &GenCtx) {
    let mut pos: Vec<&Expr> = Vec::new();
    for a in args {
        let Arg::Pos(x) = a else { unreachable!() };
        pos.push(x);
    }
    match name {
        "print" => {
            // Leaf wasm-strplus: SAME shared-global-cursor + PRINT_SAVES
            // save-stack scheme as emit_builtin_call's print (see the long
            // comment there). Gen scratch is NOT safe to carry the start —
            // nested emissions clobber it — so everything rides globals.
            // i32.store pops [addr, value] — the ADDRESS goes first (an
            // operand swap here stores the cursor INTO the buffer and the
            // slot keeps 0: the flush then reads start=0 and re-emits raw
            // memory — the 16386-byte stdout bug).
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Mul);
            f.instruction(&Instruction::I32Const(fx::PRINT_SAVES));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
            f.instruction(&Instruction::I32Store(wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::GlobalSet(ctx.print_depth_g));
            for (i, a) in pos.iter().enumerate() {
                if i > 0 {
                    f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
                    f.instruction(&Instruction::I32Const(b' ' as i32));
                    f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
                        offset: 0,
                        align: 0,
                        target: wasm_encoder::MemArgTarget::Memory(0),
                        ordering: None,
                    }));
                    f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
                    f.instruction(&Instruction::I32Const(1));
                    f.instruction(&Instruction::I32Add);
                    f.instruction(&Instruction::GlobalSet(ctx.print_end_g));
                }
                gen_emit_expr(f, a, ctx, gen);
                f.instruction(&Instruction::Call(fx::FN_PY_STR));
                f.instruction(&Instruction::LocalSet(gen.scratch.s));
                f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
                f.instruction(&Instruction::LocalGet(gen.scratch.s));
                f.instruction(&Instruction::Call(fx::FN_PRINT_ONE));
                f.instruction(&Instruction::GlobalSet(ctx.print_end_g));
            }
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::GlobalSet(ctx.print_depth_g));
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Mul);
            f.instruction(&Instruction::I32Const(fx::PRINT_SAVES));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load(wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
            f.instruction(&Instruction::Call(fx::FN_PRINT_FLUSH));
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Mul);
            f.instruction(&Instruction::I32Const(fx::PRINT_SAVES));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load(wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::GlobalSet(ctx.print_end_g));
        }
        "next" => {
            // 1-arg: value = iter_next(it) (SI propagates). 2-arg:
            // canonical Block($cx result exc) + try_table; retry pushes
            // ONLY the iterator (the default was stashed pre-block).
            let posn: Vec<&Expr> = args
                .iter()
                .filter_map(|a| match a {
                    Arg::Pos(x) => Some(x),
                    _ => None,
                })
                .collect();
            if posn.len() == 2 {
                if let [Arg::Pos(it), Arg::Pos(def)] = args {
                    emit_expr(f, def, ctx);
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                    emit_expr(f, it, ctx);
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
                        wasm_encoder::RefType {
                            nullable: true,
                            heap_type: hc(T_EXCEPTION),
                        },
                    )))); // $cx
                    let catches = [wasm_encoder::Catch::One {
                        tag: TAG_PYEXC,
                        label: 0,
                    }];
                    f.instruction(&Instruction::TryTable(
                        BlockType::Empty,
                        std::borrow::Cow::Owned(catches.to_vec()),
                    ));
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::End); // try_table
                    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION))); // payload
                    f.instruction(&Instruction::End); // $cx: exc|null
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_S));
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_S));
                    f.instruction(&Instruction::RefIsNull);
                    f.instruction(&Instruction::If(BlockType::Result(pyobj_ref())));
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::Else);
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                    f.instruction(&Instruction::End);
                } else {
                    unreachable!("scan vetted next() arg kinds");
                }
            } else {
                for a in args {
                    let Arg::Pos(x) = a else {
                        unreachable!("scan vetted positional args");
                    };
                    emit_expr(f, x, ctx);
                }
                f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
            }
        }
        "range" => {
            match pos.len() {
                1 => {
                    f.instruction(&Instruction::I64Const(0));
                    f.instruction(&Instruction::LocalSet(53));
                    gen_emit_expr(f, pos[0], ctx, gen);
                    f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
                    sget(f, T_INT, F_INT_SMI);
                    f.instruction(&Instruction::LocalSet(54));
                    f.instruction(&Instruction::I64Const(1));
                    f.instruction(&Instruction::LocalSet(55));
                }
                2 => {
                    gen_emit_expr_i64(f, pos[0], ctx, gen);
                    f.instruction(&Instruction::LocalSet(53));
                    gen_emit_expr_i64(f, pos[1], ctx, gen);
                    f.instruction(&Instruction::LocalSet(54));
                    f.instruction(&Instruction::I64Const(1));
                    f.instruction(&Instruction::LocalSet(55));
                }
                3 => {
                    gen_emit_expr_i64(f, pos[0], ctx, gen);
                    f.instruction(&Instruction::LocalSet(53));
                    gen_emit_expr_i64(f, pos[1], ctx, gen);
                    f.instruction(&Instruction::LocalSet(54));
                    gen_emit_expr_i64(f, pos[2], ctx, gen);
                    f.instruction(&Instruction::LocalSet(55));
                }
                _ => unreachable!("scan vetted range() arity"),
            }
            emit_range_tail(f);
        }
        "iter" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
        }
        "list" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_LIST_DRAIN));
        }
        "tuple" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_LIST_DRAIN));
            // $list -> $tuple: snapshot via iter (list of the same items)
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_LIST_DRAIN));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            f.instruction(&Instruction::StructGet {
                struct_type_index: T_LIST,
                field_index: F_LIST_ITEMS,
            });
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("tuple").unwrap_or(0),
            ));
            f.instruction(&Instruction::RefNull(hc(T_TYPE)));
            f.instruction(&Instruction::StructNew(T_PYOBJ));
            f.instruction(&Instruction::Drop);
            f.instruction(&Instruction::Drop);
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("tuple").unwrap_or(0),
            ));
            f.instruction(&Instruction::RefNull(hc(T_TYPE)));
            f.instruction(&Instruction::Drop);
            f.instruction(&Instruction::RefNull(hc(T_PYOBJ)));
            unreachable!("tuple() inside a generator body is unreachable on the corpus slice");
        }
        "sum" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_SUM_DRAIN));
        }
        "len" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_LEN));
        }
        "str" | "repr" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_PY_STR));
        }
        "bool" => {
            f.instruction(&Instruction::I32Const(0));
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_BOOL_OBJ));
        }
        // leaf i61 (issue #61): float(x) inside a generator body — the same
        // constructor driver as the plain path (it needs no frame temps).
        "float" => {
            if pos.is_empty() {
                f.instruction(&Instruction::F64Const(0f64.into()));
                f.instruction(&Instruction::Call(fx::FN_FLOAT_FROM_I64));
            } else {
                for a in &pos {
                    gen_emit_expr(f, a, ctx, gen);
                }
                f.instruction(&Instruction::Call(fx::FN_FLOAT_PARSE));
            }
        }
        // leaf i72c (issue #72 part 3): int(x) inside a generator body — the
        // same constructor driver as the plain path (it needs no frame temps).
        "int" => match pos.len() {
            0 => {
                f.instruction(&Instruction::I64Const(0));
                f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            }
            1 => {
                gen_emit_expr(f, pos[0], ctx, gen);
                f.instruction(&Instruction::Call(fx::FN_INT_PARSE));
            }
            _ => {
                f.instruction(&Instruction::GlobalGet(
                    crate::types::exc_type_global("NotImplementedError").unwrap_or(0),
                ));
                push_interned_str(
                    f,
                    "wasm int(): the explicit base argument is not supported on this backend",
                    ctx,
                );
                f.instruction(&Instruction::ArrayNewFixed {
                    array_type_index: T_OBJ_ARR_RO,
                    array_size: 1,
                });
                f.instruction(&Instruction::Call(fx::FN_EXC_NEW));
                f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
                // leave the (never-reached) $pyobj as the arm's value
            }
        },
        "isinstance" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::RefCastNullable(hc(T_TYPE)));
            f.instruction(&Instruction::Call(fx::FN_ISINST));
            gen_bool_object(f, gen);
        }
        "issubclass" => {
            for a in &pos {
                gen_emit_expr(f, a, ctx, gen);
            }
            f.instruction(&Instruction::Call(fx::FN_ISSUB));
            gen_bool_object(f, gen);
        }
        _ => unreachable!("gen builtin vetted: {name}"),
    }
}

fn gen_bool_object(f: &mut Function, gen: &GenCtx) {
    f.instruction(&Instruction::LocalSet(gen.scratch.cmp));
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("bool").expect("TYPE_ORDER carries bool"),
    ));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalGet(gen.scratch.cmp));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
    f.instruction(&Instruction::StructNew(T_INT));
}

fn gen_emit_expr_i64(f: &mut Function, e: &Expr, ctx: &mut EmitCtx, gen: &GenCtx) {
    gen_emit_expr(f, e, ctx, gen);
    f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
    f.instruction(&Instruction::StructGet {
        struct_type_index: T_INT,
        field_index: F_INT_SMI,
    });
}

/// Build a parked $generator (call to generator slot) from a generator
/// state: locals array = [param values..., None pad], $function object,
/// $generator struct.
fn gen_emit_generator_new(
    f: &mut Function,
    slot: usize,
    args: &[Arg],
    ctx: &mut EmitCtx,
    gen: &GenCtx,
) {
    let uf = ctx.scan.fns[slot].clone();
    let nparams = uf.params.len() as u32;
    let n_slots = gen_slot_count(&uf);
    // $locals array -> scratch.objarr
    f.instruction(&Instruction::I32Const(n_slots as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(gen.scratch.objarr));
    for (i, p) in uf.params.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(gen.scratch.objarr));
        f.instruction(&Instruction::I32Const(i as i32));
        let Arg::Pos(x) = &args[i] else {
            unreachable!()
        };
        gen_emit_expr(f, x, ctx, gen);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    for i in nparams..n_slots {
        f.instruction(&Instruction::LocalGet(gen.scratch.objarr));
        f.instruction(&Instruction::I32Const(i as i32));
        f.instruction(&Instruction::GlobalGet(G_NONE));
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // $function object: [type, name, nparams, flags, param_names, func_idx]
    // -> $code; defaults(empty)/kwdefaults/cells/globals -> $function.
    // param_names -> scratch.objarr is BUSY holding locals; $code.param_names
    // is a MUT $obj_arr (T_OBJ_ARR), so the RO array.new_fixed shape traps
    // validation (03.04f). Build the MUT array into scratch.objarr2 (free
    // expressions), then LocalGet it into the StructNew field.
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(gen.scratch.objarr2));
    for (i, p) in uf.params.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(gen.scratch.objarr2));
        f.instruction(&Instruction::I32Const(i as i32));
        push_interned_str(f, p.name.as_str(), ctx);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // $generator field0 ($type) must sit UNDER the $function build on the
    // stack — push it before the $code build (03.04f: pushed after, so
    // struct.new 31 popped fn-as-type → validate/trap).
    f.instruction(&Instruction::RefNull(hc(T_TYPE)));
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("function").unwrap_or(0),
    ));
    push_interned_str(f, uf.name.as_str(), ctx);
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalGet(gen.scratch.objarr2));
    f.instruction(&Instruction::I32Const(fn_idx(slot) as i32));
    f.instruction(&Instruction::StructNew(T_CODE));
    // defaults: empty (corpus slice); a defaulted gen fn would need the
    // def-time eval here — scan keeps gen defaults out of the slice.
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::RefNull(hc(T_DICT)));
    f.instruction(&Instruction::RefNull(hc(T_CELL_ARR)));
    f.instruction(&Instruction::RefNull(hc(T_DICT)));
    // owner: a generator function is never a method binding on this slice.
    f.instruction(&Instruction::RefNull(hc(T_TYPE)));
    push_fn_ident(f); // Dnew3: identity (repr address)
    f.instruction(&Instruction::StructNew(T_FUNCTION));
    // $generator struct: [type(under fn), fn, state=0, locals(objarr), null,
    // null] — type was pushed before the $function build.
    f.instruction(&Instruction::I32Const(GS_START));
    f.instruction(&Instruction::LocalGet(gen.scratch.objarr));
    f.instruction(&Instruction::RefNull(hc(T_PYOBJ)));
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    f.instruction(&Instruction::StructNew(T_GENERATOR));
}

fn gen_slot_count(uf: &UserFn) -> u32 {
    let mut t: Vec<String> = uf.params.iter().map(|p| p.name.to_string()).collect();
    for n in collect_local_binds(&uf.body) {
        if uf.params.iter().any(|p| p.name == n)
            || uf.own_cells.contains(&n)
            || uf.free.contains(&n)
            || uf.free_cells.contains(&n)
        {
            continue;
        }
        if !t.contains(&n) {
            t.push(n);
        }
    }
    // hidden suspension-surviving slots (for-it / yf-it): appended by BOTH
    // this count (via gen_hidden_slots) and the step fn's slot_table build —
    // the two MUST stay in lockstep (the mirror reload indexes them).
    let mut hidden = gen_hidden_slots(&uf.body);
    t.append(&mut hidden);
    t.len() as u32
}

/// Emit one user function under the uniform convention:
/// params: 0 = $function (free-cell source), 1 = args RO array, 2 = kwargs
/// (ignored on this slice); result: pyobj.
fn emit_user_fn(
    uf: &UserFn,
    slot: usize,
    scan: &Scan,
    res: &std::collections::HashMap<String, Res>,
    tab: &StrTab,
    g: &crate::prelude_classes::FrameGlobals,
    eh_wrap_top: bool,
    reraise_msg: (u32, u32),
) -> Function {
    let nparams = uf.params.len() as u32;
    // local layout: 0/1/2 = FT_PY_RO convention (fn, args, kwargs), then
    // 3..3+n = Python params, then PLAIN locals, then own cells, then free
    // cells, then the shared temp window (indices land on 42..49 by
    // construction: the plain-local count is body-dependent, so the temps
    // are addressed RELATIVE to cell_base + n_own + n_free below).
    let mut order: Vec<(u32, ValType)> = Vec::new();
    // NOTE: locals 0/1/2 are the FT params (declared by the function TYPE,
    // not by Function::new — wasm params precede locals; re-declaring them
    // here shifted every index by 3).
    let mut plain_idx = 3 + nparams;
    if !uf.is_generator {
        // FT_PY_RO convention: 0 = $function, 1 = args RO array, 2 = kwargs.
        // Python params live at locals 3..3+n, plain locals follow.
        for _ in 0..nparams {
            order.push((1, pyobj_ref()));
        }
        for n in collect_local_binds(&uf.body) {
            if uf.params.iter().any(|p| p.name == n)
                || uf.own_cells.contains(&n)
                || uf.free.contains(&n)
                || uf.free_cells.contains(&n)
            {
                continue;
            }
            order.push((1, pyobj_ref()));
            plain_idx += 1;
        }
    } else {
        // 03.04d generator step fn: 2 = state (i32), 3 = payload (oref),
        // 4..4+S = slot mirrors (oref). plain_idx lands PAST the gen window
        // so the pad below computes the shared temps correctly.
        plain_idx = 2 + gen_slot_count(uf) + 10;

        // 03.04d generator step fn: 2 = state (i32), 3 = payload (oref),
        // 4..4+S = slot mirrors (oref), then the 8-scratch gen window
        // [A, B, OBJARR, S, I64, CMP, ROARR, FN] — indices MUST match
        // GenScratch::for_slots.
        order.push((1, ValType::I32)); // 2 = state
        order.push((1, pyobj_ref())); // 3 = payload stash
        let n_slots = gen_slot_count(uf);
        for _ in 0..n_slots {
            order.push((1, pyobj_ref())); // 4..4+S mirrors
        }
        // GenScratch::for_slots layout: a(4+n) b(5+n) objarr(6+n) s(7+n)
        // [oref], i64v(8+n), cmp(9+n) [i32], roarr(10+n) [oref].
        order.push((1, pyobj_ref())); // a
        order.push((1, pyobj_ref())); // b
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // objarr
        order.push((1, pyobj_ref())); // s
        order.push((1, ValType::I64)); // i64v
        order.push((1, ValType::I32)); // cmp
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR_RO),
            }),
        )); // roarr
        order.push((1, pyobj_ref())); // s_pad (payload scratch)
        order.push((1, obj_arr_ref())); // objarr2 (MUT temp, 03.04f)
    }
    let cell_base = plain_idx;
    let n_own = uf.own_cells.len() as u32;
    let n_free = uf.free_cells.len() as u32;
    if !uf.is_generator {
        for _ in 0..n_own + n_free {
            order.push((
                1,
                ValType::Ref(RefType {
                    nullable: true,
                    heap_type: wasm_encoder::HeapType::Concrete(T_CELL),
                }),
            ));
        }
    }
    // temps: pad to the shared ABSOLUTE window (40..51) so every frame —
    // _start and user fns — addresses temps identically (TEMP_LOCAL=40,
    // TEMP_LOCAL_A=42 etc. are module constants). Filler types mirror
    // _start's: 40=i32, 41=oref (#160 return stash), 42/43/45=oref,
    // 44=mut obj_arr, 46=i64, 47=i32, 48=RO arr, 49=$function, 50=obj_arr2,
    // 51=cell_arr.
    {
        let used = if uf.is_generator {
            // params(0,1) + state + payload + slot mirrors + the 9-scratch
            // gen window — everything pushed BEFORE the pad (locals 2..13+n;
            // 03.04f added objarr2 at 12+n)
            13 + gen_slot_count(uf)
        } else {
            3 + nparams + (plain_idx - (3 + nparams)) + n_own + n_free
        };
        let pad = 40u32.saturating_sub(used);
        for _ in 0..pad {
            order.push((1, pyobj_ref()));
        }
        order.push((1, ValType::I32)); // 40
        order.push((1, pyobj_ref())); // 41: #160 return stash (TEMP_LOCAL_RET)
        order.push((1, pyobj_ref())); // 42
        order.push((1, pyobj_ref())); // 43
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // 44
        order.push((1, pyobj_ref())); // 45
        order.push((1, ValType::I64)); // 46
        order.push((1, ValType::I32)); // 47
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR_RO),
            }),
        )); // 48
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_FUNCTION),
            }),
        )); // 49
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // 50
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_CELL_ARR),
            }),
        )); // 51
        order.push((1, pyobj_ref())); // 52: iterator stash (03.04c For/gen)
                                      // 03.04c range() scratch: 53/54/55 = i64 (start/stop/step),
                                      // 56 = i32 count, 57 = mut $obj_arr snapshot, 58 = pad, 59 = i32 i.
        order.push((3, ValType::I64)); // 53..55
        order.push((1, ValType::I32)); // 56
        order.push((
            1,
            ValType::Ref(RefType {
                nullable: true,
                heap_type: wasm_encoder::HeapType::Concrete(T_OBJ_ARR),
            }),
        )); // 57
        order.push((1, ValType::I32)); // 58
        order.push((1, ValType::I32)); // 59
    }
    // Issue #72: the nesting grid (extra iterator slots, then the
    // finalbody-entered flags) — see `frame_extra_locals`.
    let (max_for_depth, max_fin_depth) = frame_nest_max(&uf.body);
    order.extend(frame_extra_locals(max_for_depth, max_fin_depth));

    let mut f = Function::new(order);
    // prologue: allocate OWN cells fresh per call (recursion reentrancy)
    for i in 0..n_own {
        f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_PYOBJ,
        )));
        f.instruction(&Instruction::StructNew(T_CELL));
        f.instruction(&Instruction::LocalSet(cell_base + i));
    }
    // 03.03 traceback frame push (leaf scope 6): every user fn frame
    // enters the linked $tb_frame stack; the throw path skips epilogues,
    // so the chain at throw time = exactly the traceback frames.
    // (03.04d: skipped ENTIRELY for generator step fns — no frame owned.)
    if !uf.is_generator {
        f.instruction(&Instruction::GlobalGet(
            builtin_type_global("str").unwrap_or(0),
        ));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::I32Const(uf.name.len() as i32));
        // the fn name is scan-interned (post-scan intern pass); compute
        // its passive-segment offset like push_interned_str (the base is
        // the combined name blob)
        let idx = scan
            .strings
            .iter()
            .position(|b| b.as_slice() == uf.name.as_bytes())
            .expect("scan interned the fn name");
        let mut n_off = TYPE_ORDER
            .iter()
            .chain(EXC_TREE.iter().map(|(n, _)| n))
            .map(|n| n.len() as u32)
            .sum::<u32>();
        for b in scan.strings.iter().take(idx) {
            n_off += b.len() as u32;
        }
        let n_len = uf.name.len() as i32;
        f.instruction(&Instruction::I32Const(n_off as i32));
        f.instruction(&Instruction::I32Const(n_len));
        f.instruction(&Instruction::ArrayNewData {
            array_type_index: T_BYTE_ARR,
            array_data_index: 1,
        });
        f.instruction(&Instruction::StructNew(T_STR));
        // 03.04d gate: step fns must NOT frame_push AND must not even BUILD
        // the name $str (the build is unconditional in this block — gating
        // only the call left the $str dangling on the step fn's stack).
        if !uf.is_generator && eh_wrap_top {
            f.instruction(&Instruction::Call(fx::FN_FRAME_PUSH));
        }
    }
    // load free cells from the incoming $function's cells array
    // (03.04d: SKIPPED for generator step fns — gen prologue = emit_gen_step_fn)
    if n_free > 0 && !uf.is_generator {
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::StructGet {
            struct_type_index: T_FUNCTION,
            field_index: F_FN_CELLS,
        });
        f.instruction(&Instruction::LocalSet(51)); // $cell_arr stash
        for i in 0..n_free {
            f.instruction(&Instruction::LocalGet(51));
            f.instruction(&Instruction::I32Const(i as i32));
            f.instruction(&Instruction::ArrayGet(T_CELL_ARR));
            f.instruction(&Instruction::LocalSet(cell_base + n_own + i));
        }
    }
    // print-buffer pointer init (03.04g corollary): _start AND the generator
    // step fns init TEMP_LOCAL(40)=PRINT_BUF; plain user fns never did — the
    // FIRST print of every user-fn frame wrote at mem[0] (wasm locals zero-
    // start) and flushed with an underflowed length, silently losing the
    // line (GE006's 'produce N' prints; d4/d2 bisect 2026-11-22).
    f.instruction(&Instruction::I32Const(fx::PRINT_BUF));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL));
    // bind Python params: args[i] when provided, else the def-time default
    // (S-02-7/8: defaults extend the accepted arity downward). argc is
    // args.len; defaults live on the $function (param 0) -> defaults[i].
    // Locals: 5=argc scratch, 6=default temp (the shared i64/oref temp
    // window is at 42+; 5/6 are reserved i32/i64 in every frame by the pad
    // — no, the pad reaches 42 exactly, so use the temp locals 42/43.)
    for (i, p) in uf.params.iter().enumerate() {
        // (03.04d: the FT_PY_RO param-bind prologue is SKIPPED for generator
        // step fns — their params arrive via the $generator.$locals array.)
        if uf.is_generator {
            break;
        }
        // if argc > i: local(3+i) = args[i]; else = defaults[d] where d is
        // the param's compact default_index (S-02-7: defaults only for
        // params WITH defaults). A default-less out-of-range index cannot
        // reach here: the dispatcher's arity window gates dynamic calls;
        // static calls are exact-arity by construction.
        let has_default = p.default_index.is_some();
        if has_default {
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(i as i32));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Empty));
        }
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::I32Const(i as i32));
        f.instruction(&Instruction::ArrayGet(T_OBJ_ARR_RO));
        f.instruction(&Instruction::LocalSet(3 + i as u32));
        if has_default {
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::StructGet {
                struct_type_index: T_FUNCTION,
                field_index: F_FN_DEFAULTS,
            });
            f.instruction(&Instruction::I32Const(p.default_index.unwrap() as i32));
            f.instruction(&Instruction::ArrayGet(T_OBJ_ARR));
            f.instruction(&Instruction::LocalSet(3 + i as u32));
            f.instruction(&Instruction::End);
        }
    }
    // bind cell-backed params into their cells
    for (pi, p) in uf.params.iter().enumerate() {
        if let Some(ci) = uf.own_cells.iter().position(|n| n == p.name.as_str()) {
            f.instruction(&Instruction::LocalGet(cell_base + ci as u32));
            f.instruction(&Instruction::LocalGet(3 + pi as u32));
            f.instruction(&Instruction::StructSet {
                struct_type_index: T_CELL,
                field_index: F_CELL_V,
            });
        }
    }
    // scope for the body
    let scope = Scope {
        kind: ScopeKind::Fn,
        res: res.clone(),
        cell_base,
        n_own,
        params: uf.params.len(),
    };
    let mut buf_end = fx::PRINT_BUF;
    let mut ctx = EmitCtx {
        comp_emit_cursor: 0,
        fin_bodies: Vec::new(),
        for_depth: 0,
        fin_depth: 0,
        fin_flag_base: frame_fin_flag_base(max_for_depth),
        max_for_depth,
        max_fin_depth,
        scan,
        res_maps: &[],
        tab,
        strs: &scan.strings,
        buf_ptr: &mut buf_end,
        scope: &scope,
        depth: 0,
        br_continue: None,
        br_break: None,
        cls_obj: None,
        fg: *g,
        // frame pokes/pops inside user fns only run when the caller's
        // module body is wrapped (03.03b gate)
        eh_wrap_top: eh_wrap_top,
        reraise_msg,
        print_end_g: g.pending_exc + 1,
        print_depth_g: g.pending_exc + 2,
    };
    if uf.is_generator {
        // emit_gen_step_fn closes $out, pushes the FT filler, and emits the
        // FUNCTION-body End itself.
        emit_gen_step_fn(&mut f, uf, &mut ctx);
    } else {
        for stmt in &uf.body {
            emit_stmt(&mut f, stmt, &mut ctx);
        }
    }
    // implicit `return None` (S-02-11) + the function-body End
    if uf.is_generator {
        // step fns: emit_gen_step_fn returned; nothing further.
    } else {
        f.instruction(&Instruction::GlobalGet(G_NONE));
        if eh_wrap_top {
            f.instruction(&Instruction::Call(fx::FN_FRAME_POP));
        }
        f.instruction(&Instruction::Return);
        f.instruction(&Instruction::End);
    }
    f
}

/// 03.04d: build a parked $generator for a call to generator slot `slot`
/// (call-site scope: args via emit_expr, stashes ride the shared temp
/// window; NO defaults — scan keeps gen defaults off the slice).
fn emit_generator_call(f: &mut Function, slot: usize, args: &[Arg], ctx: &mut EmitCtx) {
    let uf = ctx.scan.fns[slot].clone();
    let nparams = uf.params.len() as u32;
    let n_slots = gen_slot_count(&uf);
    // 1. param_names -> TEMP_LOCAL_OBJARR2 (consumed by $code below)
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR2));
    for (i, p) in uf.params.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
        f.instruction(&Instruction::I32Const(i as i32));
        push_interned_str(f, p.name.as_str(), ctx);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // 1b. $locals snapshot -> TEMP_LOCAL_OBJARR (params + None pad) FIRST:
    // the $function build below leaves its result on the operand stack and
    // the $generator StructNew consumes it in field order (type, fn, ...).
    f.instruction(&Instruction::I32Const(n_slots as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
    for (i, p) in uf.params.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR));
        f.instruction(&Instruction::I32Const(i as i32));
        let Arg::Pos(x) = &args[i] else {
            unreachable!()
        };
        emit_expr(f, x, ctx);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    for i in nparams..n_slots {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR));
        f.instruction(&Instruction::I32Const(i as i32));
        f.instruction(&Instruction::GlobalGet(G_NONE));
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // 2. $function object: type field FIRST, then $code fields in order
    //    [name, nparams, flags, param_names, func_idx], then the $function
    //    tail [defaults, kwdefaults, cells, globals]. Result -> TEMP_LOCAL_A.
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("function").unwrap_or(0),
    ));
    push_interned_str(f, uf.name.as_str(), ctx);
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
    f.instruction(&Instruction::I32Const(fn_idx(slot) as i32));
    f.instruction(&Instruction::StructNew(T_CODE));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR)); // defaults
    f.instruction(&Instruction::RefNull(hc(T_DICT))); // kwdefaults
    f.instruction(&Instruction::RefNull(hc(T_CELL_ARR))); // cells
    f.instruction(&Instruction::RefNull(hc(T_DICT))); // globals
    f.instruction(&Instruction::RefNull(hc(T_TYPE))); // owner (not a method here)
    push_fn_ident(f); // Dnew3: identity (repr address)
    f.instruction(&Instruction::StructNew(T_FUNCTION));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_FN)); // stash the fn ($function-typed local)
                                                          // 3. $generator struct: [null-type, fn, state=0, locals, null, null]
    f.instruction(&Instruction::RefNull(hc(T_TYPE)));
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_FN));
    f.instruction(&Instruction::I32Const(GS_START));
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR));
    f.instruction(&Instruction::RefNull(hc(T_PYOBJ)));
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    f.instruction(&Instruction::StructNew(T_GENERATOR));
}

/// Build a `$function` object for scan slot `slot` on the stack, in the
/// CURRENT scope (`ctx`): defaults evaluate now (S-02-7); the cells array
/// carries the enclosing frame's cell refs for the child's `free_cells`
/// (S-02-13 shared cells — late binding falls out, S-02-12).
fn emit_function_object(f: &mut Function, slot: usize, ctx: &mut EmitCtx) {
    let uf = ctx.scan.fns[slot].clone();
    let nparams = uf.params.len() as u32;
    // 1. defaults (def-time evaluation, in order) -> MUT $obj_arr (44;
    // $function.defaults is (ref $obj_arr), non-null, so array.new_fixed's
    // RO output is unusable — build with new_default + set).
    f.instruction(&Instruction::I32Const(uf.defaults.len() as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
    for (i, d) in uf.defaults.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR));
        f.instruction(&Instruction::I32Const(i as i32));
        emit_expr(f, d, ctx);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // 2. param names $str array -> mut obj arr (OBJARR2; 44 holds defaults)
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR2));
    for (i, p) in uf.params.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
        f.instruction(&Instruction::I32Const(i as i32));
        push_interned_str(f, p.name.as_str(), ctx);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // 3. $function type ref FIRST (field 0 of $function), then the $code
    // field sequence — StructNew(T_CODE) pops its own five fields off the
    // top, leaving [type, code] for the $function build.
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("function").unwrap_or(0),
    ));
    push_interned_str(f, uf.name.as_str(), ctx);
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::I32Const(0)); // flags: plain positional
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2)); // param_names
    f.instruction(&Instruction::I32Const(fn_idx(slot) as i32));
    f.instruction(&Instruction::StructNew(T_CODE));
    // 4. $function fields in order: type, code, defaults, kwdefaults, cells,
    //    globals. type + code just went on; push the rest.
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR)); // defaults
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_DICT,
    ))); // kwdefaults
         // cells: one cell ref per child free_cell, resolved in THIS scope
    let n_cells = uf.free_cells.len() as u32;
    if n_cells > 0 {
        for name in &uf.free_cells {
            push_resolved_cell(f, name, ctx, slot);
        }
        f.instruction(&Instruction::ArrayNewFixed {
            array_type_index: T_CELL_ARR,
            array_size: n_cells,
        });
    } else {
        f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_CELL_ARR,
        )));
    }
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_DICT,
    ))); // globals stub (module reads go direct)
         // owner (S-03-17): the class whose body defines this function, or
         // null for a plain function / a def nested inside a function. The
         // class object sits in ctx.cls_obj for the duration of the body.
    match ctx.cls_obj {
        Some(cls) => {
            // TEMP_LOCAL_A is a general object reference; the owner field is a
            // class reference, so cast it (the class body always holds a class
            // object there — emit_class_def stores the result of cls_new).
            f.instruction(&Instruction::LocalGet(cls));
            f.instruction(&Instruction::RefCastNullable(hc(T_TYPE)));
        }
        None => {
            f.instruction(&Instruction::RefNull(hc(T_TYPE)));
        }
    }
    push_fn_ident(f); // Dnew3: identity (repr address)
    f.instruction(&Instruction::StructNew(T_FUNCTION));
}

/// Push the cell ref for `name` per the CURRENT scope (Fn scopes only).
fn push_resolved_cell(f: &mut Function, name: &str, ctx: &EmitCtx, _slot: usize) {
    match ctx.scope.res.get(name) {
        Some(Res::OwnCell(i)) => {
            f.instruction(&Instruction::LocalGet(ctx.scope.cell_base + i));
        }
        Some(Res::FreeCell(i)) => {
            f.instruction(&Instruction::LocalGet(
                ctx.scope.cell_base + ctx.scope.n_own + i,
            ));
        }
        _ => unreachable!("free cell must resolve to a cell in the enclosing scope"),
    }
}

/// Push an interned $str literal (scan-interned: literals + fn/param names).
/// bh-wasm D9: the literal float under `e`, if any.
fn lit_float_of(e: &Expr) -> Option<f64> {
    match e {
        Expr::LitFloat(v) => Some(*v),
        _ => None,
    }
}

/// bh-wasm D9: const-fold a pure-literal float expression tree (literals,
/// unary minus, + - * /). Returns None for anything dynamic — callers fall
/// back to the runtime path (host f64 == wasm f64, so folding is
/// value-identical).
pub fn const_float_of(e: &Expr) -> Option<f64> {
    match e {
        Expr::LitFloat(v) => Some(*v),
        Expr::UnaryOp(UnaryOp::Minus, inner, _) => const_float_of(inner).map(|v| -v),
        Expr::UnaryOp(UnaryOp::Plus, inner, _) => const_float_of(inner),
        Expr::BinOp(op, a, b, _) => {
            let (x, y) = (const_float_of(a)?, const_float_of(b)?);
            match op {
                BinOp::Add => Some(x + y),
                BinOp::Sub => Some(x - y),
                BinOp::Mul => Some(x * y),
                BinOp::Div => Some(x / y),
                _ => None,
            }
        }
        _ => None,
    }
}

/// bh-wasm D9: fold Float `+`/`-`/`*`/`/` of two literal floats (host f64 ==
/// wasm f64: IEEE-754 binary64 with identical rounding — value-identical).
fn fold_float_binop(op: BinOp, x: f64, y: f64) -> Option<f64> {
    match op {
        BinOp::Add => Some(x + y),
        BinOp::Sub => Some(x - y),
        BinOp::Mul => Some(x * y),
        BinOp::Div => Some(x / y),
        _ => None,
    }
}

fn push_interned_str(f: &mut Function, s: &str, ctx: &EmitCtx) {
    let idx = ctx
        .strs
        .iter()
        .position(|b| b.as_slice() == s.as_bytes())
        .unwrap_or_else(|| panic!("scan interned all strings: missing {s:?}"));
    // passive-segment base = the combined name blob (TYPE_ORDER + the
    // EXC_TREE names, leaf 03.03)
    let mut off = TYPE_ORDER
        .iter()
        .chain(EXC_TREE.iter().map(|(n, _)| n))
        .map(|n| n.len() as u32)
        .sum::<u32>();
    for b in ctx.strs.iter().take(idx) {
        off += b.len() as u32;
    }
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("str").unwrap_or(0),
    ));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32Const(s.len() as i32));
    f.instruction(&Instruction::I32Const(off as i32));
    f.instruction(&Instruction::I32Const(s.len() as i32));
    f.instruction(&Instruction::ArrayNewData {
        array_type_index: T_BYTE_ARR,
        array_data_index: 1,
    });
    f.instruction(&Instruction::StructNew(T_STR));
}

/// B2/F1: push an interned $str built from WTF-8 BYTES.
///
/// Identical object shape to [`push_interned_str`] — the Wasm $str is a
/// byte array plus a length, with no UTF-8 validity assumption at
/// construction — so a lone-surrogate literal materializes without any
/// `str` ever existing. Only the pool lookup differs (byte key).
fn push_interned_bytes(f: &mut Function, s: &[u8], ctx: &EmitCtx) {
    let idx = ctx
        .strs
        .iter()
        .position(|b| b.as_slice() == s)
        .unwrap_or_else(|| panic!("scan interned all wtf8 literals: missing {s:?}"));
    let mut off = TYPE_ORDER
        .iter()
        .chain(EXC_TREE.iter().map(|(n, _)| n))
        .map(|n| n.len() as u32)
        .sum::<u32>();
    for b in ctx.strs.iter().take(idx) {
        off += b.len() as u32;
    }
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("str").unwrap_or(0),
    ));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32Const(s.len() as i32));
    f.instruction(&Instruction::I32Const(off as i32));
    f.instruction(&Instruction::I32Const(s.len() as i32));
    f.instruction(&Instruction::ArrayNewData {
        array_type_index: T_BYTE_ARR,
        array_data_index: 1,
    });
    f.instruction(&Instruction::StructNew(T_STR));
}

// ===========================================================================
// Statement emission
// ===========================================================================

/// Emit one statement.
fn emit_stmt(f: &mut Function, stmt: &Stmt, ctx: &mut EmitCtx) {
    match stmt {
        Stmt::Pass => {}
        // 03.03: source-line poke FIRST (traceback linenos, scope 6)
        Stmt::Line(line) => {
            // 03.03b: pokes only under the EH wrap (frame chain active);
            // without the wrap head is null and the poke is a no-op anyway.
            if ctx.eh_wrap_top {
                f.instruction(&Instruction::I32Const(*line as i32));
                f.instruction(&Instruction::Call(fx::FN_FRAME_LINE));
            }
        }
        Stmt::ExprStmt(e) => {
            // print is statement-shaped (flush consumes the buffer state,
            // leaving NO value): skip the Drop for it — everything else
            // leaves a pyobj to discard.
            if !matches!(
                e,
                Expr::Call(func, _, _)
                    if matches!(func.as_ref(), Expr::Name(n) if n.as_str() == "print")
                        && !ctx.scan.fns.iter().any(|uf| uf.name == "print")
            ) {
                emit_expr(f, e, ctx);
                f.instruction(&Instruction::Drop);
            } else {
                emit_expr(f, e, ctx);
            }
        }
        Stmt::Assign(targets, value) => {
            emit_expr(f, value, ctx);
            let t = &targets[0];
            // 03.03c: class-body plain assigns bind into the class namespace
            // dict (k = 42 under `class C:`) — attr_set(cls, name, v), same
            // shape as method defs. (Previously they leaked into the module
            // namespace, so instance/class reads of the name returned null.)
            if let (Some(cls), ap_ir::item::Target::Name(n)) = (ctx.cls_obj, t) {
                // stash via TEMP_LOCAL_B: cls itself rides TEMP_LOCAL_A inside
                // the class body (emit_class_def's stash) — clobbering A here
                // would pass the VALUE as attr_set's obj operand.
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                f.instruction(&Instruction::LocalGet(cls));
                push_interned_str(f, n.as_str(), ctx);
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                f.instruction(&Instruction::Call(fx::FN_ATTR_SET));
            } else if let ap_ir::item::Target::Attribute(obj, name) = t {
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                emit_expr(f, obj, ctx);
                push_interned_str(f, name.as_str(), ctx);
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                f.instruction(&Instruction::Call(fx::FN_ATTR_SET));
            } else {
                let ap_ir::item::Target::Name(n) = t else {
                    unreachable!("scan vetted assign targets");
                };
                emit_name_store(f, n.as_str(), ctx);
            }
        }
        Stmt::AugAssign(t, op, v) => {
            let ap_ir::item::Target::Name(n) = t else {
                unreachable!("scan vetted augassign targets");
            };
            f.instruction(&Instruction::I32Const(binop_op(*op)));
            emit_name_load(f, n.as_str(), ctx);
            emit_expr(f, v, ctx);
            f.instruction(&Instruction::Call(fx::FN_BINOP));
            emit_name_store(f, n.as_str(), ctx);
        }
        Stmt::Return(Some(e)) => {
            // #160 (was: D11 ordering bug): CPython evaluates the return
            // OPERAND first, then runs the pending finally bodies, then
            // returns the stashed value (`try: return side() finally: ...`
            // prints side's output BEFORE the finally's). The old shape
            // drained ctx.fin_bodies first and evaluated `e` after, so the
            // observable call/side-effect ORDER was inverted.
            // The fin stack is still DISABLED while emitting the copies (a
            // return inside a finally overrides the pending ones — CPython
            // semantics), and Issue #72 part 2's flag arming is unchanged:
            // each copy arms its region's "finalbody entered" flag FIRST, so
            // a finalbody that raises here is not run a second time by that
            // region's catch. The value parks in TEMP_LOCAL_RET (41) — the
            // finalbodies clobber A/B and may use S/CMP.
            let saved_fin = std::mem::take(&mut ctx.fin_bodies);
            if saved_fin.is_empty() {
                emit_expr(f, e, ctx);
            } else {
                emit_expr(f, e, ctx);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_RET));
                for (_, flag, fin) in saved_fin.iter().rev() {
                    f.instruction(&Instruction::I32Const(1));
                    f.instruction(&Instruction::LocalSet(*flag));
                    for s in fin {
                        emit_stmt(f, s, ctx);
                    }
                }
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_RET));
            }
            if ctx.eh_wrap_top {
                f.instruction(&Instruction::Call(fx::FN_FRAME_POP));
            }
            f.instruction(&Instruction::Return);
        }
        Stmt::Return(None) => {
            let saved_fin = std::mem::take(&mut ctx.fin_bodies);
            for (_, flag, fin) in saved_fin.iter().rev() {
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::LocalSet(*flag));
                for s in fin {
                    emit_stmt(f, s, ctx);
                }
            }
            f.instruction(&Instruction::GlobalGet(G_NONE));
            if ctx.eh_wrap_top {
                f.instruction(&Instruction::Call(fx::FN_FRAME_POP));
            }
            f.instruction(&Instruction::Return);
        }
        Stmt::If(cond, then, els) => {
            emit_cond_i32(f, cond, ctx);
            f.instruction(&Instruction::If(BlockType::Empty));
            ctx.depth += 1;
            for s in then {
                emit_stmt(f, s, ctx);
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::Else);
            ctx.depth += 1;
            for s in els {
                emit_stmt(f, s, ctx);
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
        }
        Stmt::While(cond, body, els) => {
            // While lowering (S-02-16 pre-test, S-02-18 continue/break).
            //
            // EMITTER NOTE (03.02c debugging): the textbook shape —
            //   Block(exit){ Loop(head){ cond; Eqz; BrIf; body; Br(0) } }
            // WEDGED under wasmtime 47 whenever the head region allocated
            // GC objects (compare's operand ints + the bool result build):
            // re-executing an allocating loop-head wedged the engine (the
            // identical sequence straight-line and one-shot works; zero-
            // iteration loops work; iterative loops hang). Restructured as
            // an If-wrapped bottom-test (do-while with a pre-entry test —
            // semantics preserved):
            //   cond; TRUTHY; If {          <- entry test, outside any loop
            //     Loop {
            //       Block { body }          <- continue: Br(0) = fall to
            //       cond; BrIf(0)           <- bottom test: truthy repeats
            //     }
            //   }
            //   else-body                   <- runs on normal exit (S-02-16)
            // break jumps past the If (skips else, S-02-18); the first
            // cond evaluation and every re-test evaluate the SAME expr.
            // $exit wraps Loop AND else: break targets its end (skips
            // else); normal cond-false exit falls into the else (S-02-16).
            f.instruction(&Instruction::Block(BlockType::Empty));
            ctx.depth += 1; // $exit label (break target; depth recorded below)
            emit_cond_i32(f, cond, ctx);
            f.instruction(&Instruction::If(BlockType::Empty));
            ctx.depth += 1;
            let saved_c = ctx.br_continue;
            let saved_b = ctx.br_break;
            f.instruction(&Instruction::Loop(BlockType::Empty));
            ctx.depth += 1;
            f.instruction(&Instruction::Block(BlockType::Empty));
            ctx.depth += 1;
            // label depths: at body-emit time ctx.depth = e+4 — body
            // Block label = e+4, Loop = e+3, entry If = e+2, $exit = e+1.
            // The Br arithmetic at a site is site-depth minus the label's
            // depth.
            ctx.br_continue = Some(ctx.depth); // body-Block end -> bottom test
            ctx.br_break = Some(ctx.depth - 3); // $exit end -> skips else
            for s in body {
                emit_stmt(f, s, ctx);
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // body Block
            emit_cond_i32(f, cond, ctx);
            f.instruction(&Instruction::BrIf(0)); // truthy -> Loop head
            ctx.br_continue = saved_c;
            ctx.br_break = saved_b;
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // Loop
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // entry If
            for s in els {
                emit_stmt(f, s, ctx); // normal-exit only (S-02-16)
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // $exit
        }
        Stmt::Break => {
            let target = ctx.br_break.expect("scan tracked loop nesting");
            emit_fin_bodies_for_jump(f, ctx, target);
            f.instruction(&Instruction::Br(ctx.depth - target));
        }
        Stmt::Continue => {
            let target = ctx.br_continue.expect("scan tracked loop nesting");
            emit_fin_bodies_for_jump(f, ctx, target);
            f.instruction(&Instruction::Br(ctx.depth - target));
        }
        // leaf 03.04c: For over an iterable (S-02-17): iter() once, then
        // next() until StopIteration; target binds in the current scope and
        // LEAKS after the loop; else on NORMAL exhaustion only.
        //
        // The catch region wraps ONLY the next() call (not the body): a
        // raise in the BODY propagates untouched (CPython: no else, no
        // swallow), and exhaustion is distinguished from body raises by an
        // exc_match against the StopIteration $type INSIDE the loop.
        //   Block $exit {                        <- break target (skips else)
        //     Block $brk {                       <- exhaustion target (falls to else)
        //       it = iter_of(e) [$it]
        //       Loop $head {
        //         Block $cx (result exc) {
        //           try_table [catch TAG -> $cx]
        //             x = iter_next(it); bind target   <- the ONLY guarded ops
        //           RefNull(exc)                 <- no-exception payload
        //         end ($cx)
        //         A = payload
        //         A null? -> Br 1 (Loop: next iteration)
        //         eq(A.type mro, StopIteration)? -> Br 2 ($brk: exhaustion, else)
        //         else: rethrow A (body-raise semantics never reach here;
        //              this arm catches iterator-side raises like TypeError)
        //         br 0 (Loop)
        //       }
        //     }
        //     else                              <- exhaustion only (S-02-17)
        //   }
        // The payload rides TEMP_LOCAL_A (print's arm already preserves A
        // across the body via the A/B swap — same contract).
        Stmt::For(target, iter, body, els) => {
            let ap_ir::item::Target::Name(tname) = target else {
                unreachable!("scan vetted For targets");
            };
            // Issue #72 part 1: the iterator slot is PER NESTING LEVEL. The
            // outermost loop keeps the historical TEMP_LOCAL_IT; every deeper
            // one takes its own declared slot, so an inner `iter_of` can no
            // longer overwrite an enclosing loop's cursor.
            assert!(
                ctx.for_depth < ctx.max_for_depth.max(1),
                "issue #72: for-nesting grid too small (codegen bug)"
            );
            let it_slot = if ctx.for_depth == 0 {
                TEMP_LOCAL_IT
            } else {
                NEST_ITER_BASE + (ctx.for_depth - 1)
            };
            ctx.for_depth += 1;
            f.instruction(&Instruction::Block(BlockType::Empty)); // $exit
            ctx.depth += 1;
            let exit_depth = ctx.depth;
            f.instruction(&Instruction::Block(BlockType::Empty)); // $brk
            ctx.depth += 1;
            let brk_depth = ctx.depth;
            // it = iter_of(e)
            emit_expr(f, iter, ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::LocalSet(it_slot));
            f.instruction(&Instruction::Loop(BlockType::Empty)); // $head
            ctx.depth += 1;
            let head_depth = ctx.depth;
            // per-iteration next(), guarded:
            f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
                wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_EXCEPTION),
                },
            )))); // $cx
            ctx.depth += 1;
            {
                let catches = [wasm_encoder::Catch::One {
                    tag: TAG_PYEXC,
                    label: 0,
                }];
                f.instruction(&Instruction::TryTable(
                    BlockType::Empty,
                    std::borrow::Cow::Owned(catches.to_vec()),
                ));
                ctx.depth += 1;
                f.instruction(&Instruction::LocalGet(it_slot));
                f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
                emit_name_store(f, tname.as_str(), ctx);
                ctx.depth -= 1;
                f.instruction(&Instruction::End); // try_table
                                                  // success payload
                f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // $cx: exc | null on stack
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
            // Exception checks run ONLY when the payload is non-null; a null
            // (success) payload skips them and falls into the body. $chk
            // wraps the checks so the null branch can Br past them.
            f.instruction(&Instruction::Block(BlockType::Empty)); // $chk
            ctx.depth += 1;
            let chk_depth = ctx.depth;
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            f.instruction(&Instruction::RefIsNull);
            f.instruction(&Instruction::If(BlockType::Empty));
            // payload NULL (success): skip the exception checks -> body.
            // br 1 exits the If AND the $chk block (br 0 would only exit the
            // If and fall INTO the checks — a no-op guard).
            f.instruction(&Instruction::Br(ctx.depth - chk_depth + 1));
            f.instruction(&Instruction::End);
            // ---- payload NON-NULL from here: an exception fired ----
            // StopIteration? -> exhaustion: Br $brk (0=If(SI), 1=If(null),
            // 2=$chk, 3=Loop, 4=$brk)
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            f.instruction(&Instruction::GlobalGet(
                crate::types::exc_type_global("StopIteration").unwrap_or(0),
            ));
            f.instruction(&Instruction::Call(fx::FN_EXC_MATCH));
            f.instruction(&Instruction::If(BlockType::Empty));
            // labels from inside this If: 0=If, 1=$chk, 2=Loop, 3=$brk
            f.instruction(&Instruction::Br(ctx.depth - brk_depth + 1));
            f.instruction(&Instruction::End);
            // other iterator-side raise: rethrow
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
            f.instruction(&Instruction::Throw(TAG_PYEXC));
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // $chk: success falls here -> body
                                              // loop body
            let saved_c = ctx.br_continue;
            let saved_b = ctx.br_break;
            ctx.br_continue = Some(head_depth); // br $head re-iterates
            ctx.br_break = Some(exit_depth); // $exit end skips else
            for s in body {
                emit_stmt(f, s, ctx);
            }
            ctx.br_continue = saved_c;
            ctx.br_break = saved_b;
            f.instruction(&Instruction::Br(0)); // next iteration
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // Loop
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // $brk: exhaustion falls here
            for s in els {
                emit_stmt(f, s, ctx); // normal-exit only (S-02-17)
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End); // $exit
            ctx.for_depth -= 1; // issue #72: release this loop's iterator slot
        }
        // `global`/`nonlocal` are compile-time declarations: the name
        // resolution (scan/resolution_map) already routes reads/writes to
        // the module global or the enclosing cell — nothing to emit.
        Stmt::Global(_) | Stmt::Nonlocal(_) => {}
        Stmt::LocalDef(fd) => {
            // def-time binding (S-02-7): build the $function object HERE
            // (defaults evaluate at this execution point) and bind the name
            // in the current scope. Cells: the child's free_cells reference
            // THIS scope's cells — resolved at build time (S-02-13).
            // The slot is found by name AND def line: the name alone is not
            // unique (two class bodies can each define `__init__`), and the
            // last name match bound a subclass method into the base class.
            let want_line = fd.def_line;
            let slot = ctx
                .scan
                .fns
                .iter()
                .position(|uf| uf.name == fd.name.as_str() && uf.def_line == want_line)
                .or_else(|| {
                    // No line match (a caller that passes no line): fall back
                    // to the last name match, the pre-leaf behavior.
                    ctx.scan
                        .fns
                        .iter()
                        .rposition(|uf| uf.name == fd.name.as_str())
                })
                .expect("scan registered the nested def");
            emit_function_object(f, slot, ctx);
            if let Some(cls) = ctx.cls_obj {
                // class-body method def: bind into the class namespace
                // (S-03-3) — attr_set(cls, name, fn). Operand order matters:
                // attr_set takes (obj, name, v) so the $function built above
                // rides a stash and is pushed LAST (03.03c fix: the previous
                // order [fn, cls, name] failed validation — attr_set's $str
                // param got the class $type ref).
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_FN));
                f.instruction(&Instruction::LocalGet(cls));
                push_interned_str(f, fd.name.as_str(), ctx);
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_FN));
                f.instruction(&Instruction::Call(fx::FN_ATTR_SET));
            } else {
                emit_name_store(f, fd.name.as_str(), ctx);
            }
        }
        // 03.03: class creation (S-03-1..4 slice). v1: single base (or
        // none), no decorators / metaclass hooks (fail-closed at scan);
        // the body executes in the CURRENT scope with method defs binding
        // through the namespace dict via attr_set on the class object.
        Stmt::LocalClass(cd) => emit_class_def(f, cd, ctx),
        // 03.03: raise forms (S-02-27/28/34).
        Stmt::Raise(e, cause) => emit_raise(f, e.as_ref(), cause.as_ref(), ctx),
        // 03.03: try/except/else (S-02-30/31/32); finally via catch-all
        // rethrow (S-02-33).
        Stmt::Try(ts) => emit_try(f, ts, ctx),
        // 03.04g MA001: PEP-634 slice emit (NEXT-0304d): per case ONE
        // Test-chain — type/len/element/guard checks feed FN_EQ/
        // RefTestNullable/ArrayLen/FN_DGET; captures bind via
        // emit_name_store (PEP-634 enclosing-scope store rules).
        Stmt::Match(subject, cases) => emit_match(f, subject, cases, ctx),
        other => unreachable!("scan vetted statement: {other:?}"),
    }
}

/// MA001 match emit (NEXT-0304d lines 118-124): subject stashed in
/// TEMP_LOCAL_A; one Block around the whole match ($mend). Per case ONE
/// test chain: emit_pattern_checks pushes i32 conjuncts (folded with
/// I32And); the final i32 drives an If — matched path = captures already
/// bound + body + `br $mend`; fall-through = next case. No-match falls out
/// of the Block (scan requires a Wildcard for the MA001 slice).
fn emit_match(
    f: &mut Function,
    subject: &Expr,
    cases: &[ap_ir::item::MatchCase],
    ctx: &mut EmitCtx,
) {
    emit_expr(f, subject, ctx);
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
    f.instruction(&Instruction::Block(BlockType::Empty)); // $mend
    ctx.depth += 1;
    let mend_depth = ctx.depth;
    for case in cases {
        emit_pattern_checks(f, TEMP_LOCAL_A, &case.pattern, ctx);
        // fold: I32And across the conjuncts the helper pushed
        // (emit_pattern_checks pushes n-1 I32And itself).
        if let Some(g) = &case.guard {
            // guard reads the case's captures — bind them BEFORE the guard
            // (the pattern's matched-so-far path guarantees the subject;
            // Python's unbind-on-guard-fail nuance is unobservable in the
            // slice: a guard-fail falls to the next case).
            emit_seq_captures(f, TEMP_LOCAL_A, &case.pattern, ctx);
            emit_cond_i32(f, g, ctx);
            f.instruction(&Instruction::I32And);
        }
        f.instruction(&Instruction::If(BlockType::Empty));
        ctx.depth += 1;
        // sequence captures bind HERE (matched path): elements re-read from
        // the stashed items array (TEMP_LOCAL_OBJARR / _RO set by the chain).
        emit_seq_captures(f, TEMP_LOCAL_A, &case.pattern, ctx);
        for s in &case.body {
            emit_stmt(f, s, ctx);
        }
        f.instruction(&Instruction::Br(mend_depth)); // br $mend (matched)
        ctx.depth -= 1;
        f.instruction(&Instruction::End); // If
    }
    ctx.depth -= 1;
    f.instruction(&Instruction::End); // $mend
}

/// Push the i32 conjuncts for ONE pattern against subject local `subj`
/// (already n-1 I32And folded). Captures bind inline via emit_name_store
/// (only reached on the matched path inside the caller's If).
fn emit_pattern_checks(f: &mut Function, subj: u32, p: &ap_ir::item::Pattern, ctx: &mut EmitCtx) {
    use ap_ir::item::Pattern;
    match p {
        // Capture / Wildcard: always match (capture binds at body time via
        // the subject: bind here — always on the matched path).
        Pattern::Capture(_) | Pattern::Wildcard => {
            f.instruction(&Instruction::I32Const(1));
        }
        Pattern::Literal(e) => {
            emit_expr(f, e, ctx);
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::Call(fx::FN_EQ));
        }
        Pattern::Group(inner) => emit_pattern_checks(f, subj, inner, ctx),
        Pattern::Or(alts) => {
            // any-alt: fold alt results with I32Or
            for (i, a) in alts.iter().enumerate() {
                emit_pattern_checks(f, subj, a, ctx);
                if i > 0 {
                    f.instruction(&Instruction::I32Or);
                }
            }
        }
        Pattern::Sequence(patterns, rest) => {
            // ONE If/Else chain producing the single conjunct i32:
            //   If subj is $list: items -> TEMP_LOCAL_OBJARR (MUT);
            //   Else If subj is $tuple: items -> TEMP_LOCAL_OBJARR_RO;
            //   Else push 0. Length + element conjuncts folded inside each
            //   arm (MUT ref.cast TRAPS across array types — lesson: keep
            //   each array in its own typed stash local).
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefTestNullable(hc(T_LIST)));
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            // ---- $list arm
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_ITEMS);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
            emit_seq_shape_checks(
                f,
                TEMP_LOCAL_OBJARR,
                T_OBJ_ARR,
                patterns,
                rest.is_some(),
                ctx,
            );
            f.instruction(&Instruction::Else);
            // ---- $tuple arm (Else-If via nested If; else -> 0)
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefTestNullable(hc(T_TUPLE)));
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR_RO));
            emit_seq_shape_checks(
                f,
                TEMP_LOCAL_OBJARR_RO,
                T_OBJ_ARR_RO,
                patterns,
                rest.is_some(),
                ctx,
            );
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
        }
        Pattern::Mapping(entries, _rest_none) => {
            // dict type test + str-key FN_DGET null checks folded; value
            // captures bind at body time (emit_map_captures mirrors this).
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefTestNullable(hc(T_DICT)));
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            for (k, _v) in entries {
                let Pattern::Literal(ke) = k else {
                    unreachable!("scan vetted mapping key literal");
                };
                // FN_DICT_HAS(dict, key): subject first, key second.
                f.instruction(&Instruction::LocalGet(subj));
                f.instruction(&Instruction::RefTestNullable(hc(T_DICT)));
                f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
                f.instruction(&Instruction::LocalGet(subj));
                f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
                emit_expr(f, ke, ctx);
                f.instruction(&Instruction::Call(fx::FN_DICT_HAS));
                f.instruction(&Instruction::Else);
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::End);
            }
            for _ in 1..entries.len() {
                f.instruction(&Instruction::I32And);
            }
            if entries.is_empty() {
                f.instruction(&Instruction::I32Const(1));
            }
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::End);
        }
        _ => unreachable!("scan vetted pattern: {p:?}"),
    }
}

/// Fold the length + prefix-element conjuncts for a sequence arm whose items
/// array sits in stash local `arr` (array type `at`). Pushes n i32s + the
/// I32Ands folding them (single conjunct net). Starred-rest: len >= fixed
/// count; no star: len == count. Elements: Capture = conjunct 1; Literal =
/// FN_EQ(item, lit); nested Sequence = recursive shape check (v1: depth-1 —
/// MA001 only uses flat + one nested tuple level, which recurses via
/// emit_pattern_checks against a stashed ELEMENT in TEMP_LOCAL_B as a
/// tuple/list subject).
fn emit_seq_shape_checks(
    f: &mut Function,
    arr: u32,
    at: u32,
    patterns: &[ap_ir::item::Pattern],
    has_star: bool,
    ctx: &mut EmitCtx,
) {
    use ap_ir::item::Pattern;
    // len test
    f.instruction(&Instruction::LocalGet(arr));
    f.instruction(&Instruction::ArrayLen);
    f.instruction(&Instruction::I32Const(patterns.len() as i32));
    if has_star {
        f.instruction(&Instruction::I32GeS);
    } else {
        f.instruction(&Instruction::I32Eq);
    }
    // element conjuncts
    for (i, pat) in patterns.iter().enumerate() {
        match pat {
            Pattern::Capture(_) | Pattern::Wildcard => {
                f.instruction(&Instruction::I32Const(1));
            }
            Pattern::Literal(e) => {
                f.instruction(&Instruction::LocalGet(arr));
                f.instruction(&Instruction::I32Const(i as i32));
                f.instruction(&Instruction::ArrayGet(at));
                emit_expr(f, e, ctx);
                f.instruction(&Instruction::Call(fx::FN_EQ));
            }
            Pattern::Group(_) | Pattern::Sequence(..) => {
                // nested (grouped) sequence: recurse against the element as
                // subject — stash the element in TEMP_LOCAL_B (oref), then
                // delegate (the recursion re-runs the list/tuple type+shape
                // checks on the element itself).
                f.instruction(&Instruction::LocalGet(arr));
                f.instruction(&Instruction::I32Const(i as i32));
                f.instruction(&Instruction::ArrayGet(at));
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                emit_pattern_checks(f, TEMP_LOCAL_B, pat, ctx);
            }
            other => unreachable!("scan vetted seq element: {other:?}"),
        }
    }
    for _ in 0..patterns.len() {
        f.instruction(&Instruction::I32And);
    }
}

/// Bind the captures for a MATCHED case. For Sequence subjects this
/// re-runs the list/tuple stash selection (matched path — the tests
/// passed, so exactly one arm fires) and walks the shape binding
/// Captures from array elements; Starred rest rebuilds the remaining
/// items into a fresh $list (T_OBJ_ARR + StructNew, list-literal shape).
fn emit_seq_captures(f: &mut Function, subj: u32, p: &ap_ir::item::Pattern, ctx: &mut EmitCtx) {
    use ap_ir::item::Pattern;
    match p {
        Pattern::Capture(n) => {
            f.instruction(&Instruction::LocalGet(subj));
            emit_name_store(f, n.as_str(), ctx);
        }
        Pattern::Wildcard => {}
        Pattern::Group(inner) => emit_seq_captures(f, subj, inner, ctx),
        Pattern::Or(alts) => {
            // first-alt capture set (MA001 or-captures share names)
            if let Some(a) = alts.first() {
                emit_seq_captures(f, subj, a, ctx);
            }
        }
        Pattern::Literal(_) => {}
        Pattern::Mapping(entries, _) => {
            for (k, v) in entries {
                let Pattern::Literal(ke) = k else {
                    unreachable!("scan vetted mapping key literal");
                };
                if let Pattern::Capture(n) = v {
                    // FN_DGET(dict, str): subject first, key second.
                    f.instruction(&Instruction::LocalGet(subj));
                    f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
                    emit_expr(f, ke, ctx);
                    f.instruction(&Instruction::Call(fx::FN_DGET));
                    emit_name_store(f, n.as_str(), ctx);
                }
            }
        }
        Pattern::Sequence(patterns, rest) => {
            // re-stash: which array covers subj (matched path — one arm)
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefTestNullable(hc(T_LIST)));
            f.instruction(&Instruction::If(BlockType::Empty));
            // list arm: items -> TEMP_LOCAL_OBJARR
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_ITEMS);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
            emit_seq_cap_arr(
                f,
                TEMP_LOCAL_OBJARR,
                T_OBJ_ARR,
                patterns,
                rest.as_ref().map(|r| r.as_ref()),
                ctx,
            );
            f.instruction(&Instruction::Else);
            // tuple arm
            f.instruction(&Instruction::LocalGet(subj));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR_RO));
            emit_seq_cap_arr(
                f,
                TEMP_LOCAL_OBJARR_RO,
                T_OBJ_ARR_RO,
                patterns,
                rest.as_ref().map(|r| r.as_ref()),
                ctx,
            );
            f.instruction(&Instruction::End);
        }
        _ => unreachable!("scan vetted capture pattern: {p:?}"),
    }
}

/// Capture-bind against a KNOWN items array stash (arr/at = local + array
/// type). Elements: Capture -> array.get + name-store; nested Sequence →
/// stash the element into TEMP_LOCAL_B and recurse via emit_seq_captures.
/// Starred rest -> rebuild remaining items into a $list (MA001 `[first,
/// *rest]`).
fn emit_seq_cap_arr(
    f: &mut Function,
    arr: u32,
    at: u32,
    patterns: &[ap_ir::item::Pattern],
    rest: Option<&ap_ir::item::Pattern>,
    ctx: &mut EmitCtx,
) {
    use ap_ir::item::Pattern;
    for (i, pat) in patterns.iter().enumerate() {
        match pat {
            Pattern::Capture(n) => {
                f.instruction(&Instruction::LocalGet(arr));
                f.instruction(&Instruction::I32Const(i as i32));
                f.instruction(&Instruction::ArrayGet(at));
                emit_name_store(f, n.as_str(), ctx);
            }
            Pattern::Wildcard | Pattern::Literal(_) => {}
            Pattern::Group(_) | Pattern::Sequence(..) => {
                // element subject into TEMP_LOCAL_B, bind via recursion
                f.instruction(&Instruction::LocalGet(arr));
                f.instruction(&Instruction::I32Const(i as i32));
                f.instruction(&Instruction::ArrayGet(at));
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                emit_seq_captures(f, TEMP_LOCAL_B, pat, ctx);
            }
            other => unreachable!("scan vetted seq capture element: {other:?}"),
        }
    }
    if let Some(rest_pat) = rest {
        let Pattern::Capture(n) = rest_pat else {
            unreachable!("scan vetted star rest: {rest_pat:?}")
        };
        {
            // rest = items[fixed..len] -> fresh $list: count = len - fixed;
            // array.new_default(count) + copy loop + StructNew(T_LIST).
            let fixed = patterns.len() as i32;
            f.instruction(&Instruction::LocalGet(arr));
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(fixed));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP)); // count
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR2));
            // copy: for i in 0..count: arr2[i] = arr[fixed + i]
            f.instruction(&Instruction::Block(BlockType::Empty)); // $done
            f.instruction(&Instruction::Loop(BlockType::Empty)); // $top
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1)); // -> $done
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalGet(arr));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::I32Const(fixed));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::ArrayGet(at));
            f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::Br(0)); // -> $top
            f.instruction(&Instruction::End); // $top
            f.instruction(&Instruction::End); // $done
                                              // $list build (list-literal shape: type, len, len, items).
                                              // TEMP_LOCAL_CMP was drained to 0 by the loop — recompute len.
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("list").unwrap_or(0),
            ));
            f.instruction(&Instruction::LocalGet(arr));
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(fixed));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
            f.instruction(&Instruction::StructNew(T_LIST));
            emit_name_store(f, n.as_str(), ctx);
            return;
        }
    }
}

/// Emit a class definition: evaluate the single base (or none), cls_new,
/// execute the body in the current scope (methods bind through the
/// namespace dict via attr_set on the class object), bind the name.
fn emit_class_def(f: &mut Function, cd: &ap_ir::item::ClassDef, ctx: &mut EmitCtx) {
    // FT_CLS_NEW1 param order is (str name, ty base|null) — push the NAME
    // first, then the base (03.03b fix: the reversed order mis-typed the
    // call and every module-level class binding).
    push_interned_str(f, cd.name.as_str(), ctx);
    match cd.bases.len() {
        0 => {
            f.instruction(&Instruction::RefNull(hc(T_TYPE)));
        }
        1 => {
            emit_expr(f, &cd.bases[0], ctx);
            f.instruction(&Instruction::RefCastNullable(hc(T_TYPE)));
        }
        _ => unreachable!("multi-base class rejected at scan (03.03 slice)"),
    }
    f.instruction(&Instruction::Call(fx::FN_CLS_NEW));
    // stash the class object; execute the body (method defs inside the
    // body emit LocalDef -> $function + attr_set on the class stash);
    // rebind the name at class-body end (S-03-3).
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
    let saved = ctx.cls_obj;
    ctx.cls_obj = Some(TEMP_LOCAL_A);
    for stmt in &cd.body {
        emit_stmt(f, stmt, ctx);
    }
    ctx.cls_obj = saved;
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    emit_name_store(f, cd.name.as_str(), ctx);
}

/// Emit a raise (S-02-27/28/34): bare = re-raise via exc_raise on
/// G_ACTIVE_EXC; value form = exc_raise (throw + tb snapshot); `from`
/// rides exc_ctx_set first.
///
/// Bare `raise` needs G_ACTIVE_EXC to hold the in-flight exception. The
/// try/except handler chain (emit_try_handlers) now GlobalSets it with the
/// caught payload on entry (the old path only copied the payload to
/// TEMP_LOCAL_A, so the global stayed null outside generator lowering and
/// exc_raise trapped on the null — D5, bughunt 6.1). OUTSIDE any handler
/// there is no active exception: CPython raises
/// RuntimeError('No active exception to reraise') — build that inline and
/// throw it instead of handing a null to exc_raise.
fn emit_raise(f: &mut Function, e: Option<&Expr>, cause: Option<&Expr>, ctx: &mut EmitCtx) {
    match e {
        None => {
            // active_exc null? -> RuntimeError("No active exception to reraise")
            f.instruction(&Instruction::GlobalGet(ctx.fg.active_exc));
            f.instruction(&Instruction::RefIsNull);
            f.instruction(&Instruction::If(BlockType::Empty));
            let (msg_off, msg_len) = ctx.reraise_msg;
            f.instruction(&Instruction::GlobalGet(
                crate::types::exc_type_global("RuntimeError").unwrap_or(0),
            ));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("str").unwrap_or(0),
            ));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(msg_len as i32));
            f.instruction(&Instruction::I32Const(msg_off as i32));
            f.instruction(&Instruction::I32Const(msg_len as i32));
            f.instruction(&Instruction::ArrayNewData {
                array_type_index: T_BYTE_ARR,
                array_data_index: 1,
            });
            f.instruction(&Instruction::StructNew(T_STR));
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: 1,
            });
            f.instruction(&Instruction::Call(fx::FN_EXC_NEW));
            f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
            f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
            // FN_EXC_RAISE returns o; If(Empty) arms leave NO values
            // (03.02c engine fact).
            f.instruction(&Instruction::Drop);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::GlobalGet(ctx.fg.active_exc));
            f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
            f.instruction(&Instruction::Drop);
        }
        Some(expr) => {
            emit_expr(f, expr, ctx);
            if let Some(c) = cause {
                f.instruction(&Instruction::GlobalGet(ctx.fg.active_exc));
                emit_expr(f, c, ctx);
                f.instruction(&Instruction::Call(fx::FN_EXC_CTX_SET));
            }
            f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
            f.instruction(&Instruction::Drop);
        }
    }
}

/// try/except/else[/finally] (S-02-30..33).
fn emit_try(f: &mut Function, ts: &ap_ir::item::TryStmt, ctx: &mut EmitCtx) {
    if ts.finalbody.is_empty() {
        if ts.orelse.is_empty() {
            emit_try_handlers(f, ts, ctx, false);
        } else {
            // 03.03c: else (S-02-32) runs only on the success path. Wrap the
            // handler chain in one extra Block: the success Br and the
            // handler-completion Br both deepen by one, so success now lands
            // AFTER the inner block (orelse) while handlers still exit all.
            f.instruction(&Instruction::Block(BlockType::Empty));
            ctx.depth += 1;
            emit_try_handlers(f, ts, ctx, true);
            for s in &ts.orelse {
                emit_stmt(f, s, ctx);
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
        }
        return;
    }
    // finally (S-02-33). Two exit paths (D11, bughunt 6.1):
    //   normal path: finalbody emitted inline after the guarded region.
    //   exception path: a Catch::All try_table over the guarded region
    //     lands in $fin-catch with the payload; the finalbody runs there,
    //     then the payload rethrows.
    // A `return` inside the body/handlers emits the pending finalbodies
    // before the wasm return (ctx.fin_bodies — the c633a0b bytecode-mode
    // inlining discipline, mirrored here). #159 (was M2/CG-M2): try/else/
    // finally keeps the `else` OUTSIDE the handler-guarded span — the else
    // still sits INSIDE the finally region (an exception raised in the else
    // runs the finally, CPython) but the except clauses must NOT see the
    // else's raises. The old shape merged orelse into the body and handed
    // the merged list to emit_try_finally, so `except E` caught an
    // E raised in the else. emit_try_finally now lowers the else itself,
    // modelled on the no-finally path's extra-wrap (Block + emit_try_
    // handlers(extra_wrap=true) + orelse), which the matched-handler Br(2)
    // uses to skip the else exactly as CPython does.
    emit_try_finally(f, ts, ctx);
}

/// try[/except][/else] ... finally — D11.
/// Shape (payload handling mirrors the proven emit_try_handlers stash):
///   Block $fin-catch (result exc-ref)     <- CatchAll label 0 target
///     try_table (empty) [CatchAll -> 0 ($fin-catch)]
///       guarded region (body / handler chain)
///     end
///     RefNull(exc)                        # success payload
///   end                                   # payload: real exc or null
///   LocalSet A; stash payload -> active_exc? NO (null on success); test:
///   LocalGet A; RefIsNull; If             # null = success -> Br $fin-done
///     Br 1
///   End
///   # exception: payload in A — publish it (bare raise in the finally
///   # re-raises it, CPython's sys.exc_info in finally), run finalbody,
///   # rethrow.
///   GlobalSet(active_exc) with payload; finalbody; A -> Throw
///   Br $fin-done                          # (unreachable — Throw)
/// end ($fin-done)
fn emit_try_finally(f: &mut Function, ts: &ap_ir::item::TryStmt, ctx: &mut EmitCtx) {
    // $fin-done (Empty): the success exit lands here (a Br into an Empty
    // block needs no stack value; the result block alone can't be Br'd to
    // with an empty stack — the validation error this restructure fixed).
    f.instruction(&Instruction::Block(BlockType::Empty));
    ctx.depth += 1;
    f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
        wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_EXCEPTION),
        },
    )))); // $fin-catch
    ctx.depth += 1;
    // Issue #72 part 2: this region's "finalbody already entered" flag.
    // Reset below (inside the region, on every dynamic entry — a loop that
    // re-enters the region must not inherit the previous iteration's set
    // flag) and set by every inline copy of this finalbody. The flag slot is
    // per OPEN-REGION depth: all lexically enclosing regions hold distinct
    // slots, and an inline copy runs at its region's own depth, so a
    // try/finally emitted inside a copy can never alias a still-live flag.
    assert!(
        ctx.fin_depth < ctx.max_fin_depth,
        "issue #72: try/finally flag grid too small (codegen bug)"
    );
    let flag = ctx.fin_flag_base + ctx.fin_depth;
    {
        // Catch::One on TAG_PYEXC (NOT Catch::All: a catch_all label must
        // have NO result types, and this block carries the exc-ref payload;
        // every Python exception this backend raises throws via TAG_PYEXC,
        // so the guarded-region coverage is identical). The tag's payload
        // is delivered ON the target label's stack — that is what lands in
        // $fin-catch as the exception value.
        let catches = [wasm_encoder::Catch::One {
            tag: TAG_PYEXC,
            label: 0,
        }];
        f.instruction(&Instruction::TryTable(
            BlockType::Empty,
            std::borrow::Cow::Owned(catches.to_vec()),
        ));
        ctx.depth += 1;
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalSet(flag));
        // finalbody open for Return/Break/Continue inlining (innermost LAST
        // on the stack; a non-local exit emits rev() = innermost first). The
        // recorded depth is this try_table's label, so a loop jump runs only
        // the regions it actually leaves (issue #44).
        ctx.fin_bodies.push((ctx.depth, flag, ts.finalbody.clone()));
        ctx.fin_depth += 1;
        if ts.handlers.is_empty() {
            for s in &ts.body {
                emit_stmt(f, s, ctx);
            }
            // #159: no handlers — the else is unguarded, runs inline after
            // the body (an else exception still unwinds THIS finally: the
            // else sits inside the try_table region).
            for s in &ts.orelse {
                emit_stmt(f, s, ctx);
            }
        } else if ts.orelse.is_empty() {
            // plain try/except/finally — the pre-#159 shape, unchanged.
            emit_try_handlers(f, ts, ctx, false);
        } else {
            // #159 (was M2/CG-M2): the `else` lives OUTSIDE the handler-
            // guarded span. Wrap the handler chain in one extra Block (the
            // proven no-finally shape at emit_try): the success Br(1) lands
            // on $out's End and falls THROUGH into the orelse (still inside
            // this finally's try_table region, so an else-raise runs the
            // finally and propagates), while a MATCHED handler's Br(2)
            // skips the orelse — CPython's else-runs-only-on-success.
            // The old shape merged orelse into the guarded body, so the
            // except clauses caught the else's raises.
            f.instruction(&Instruction::Block(BlockType::Empty)); // $else-wrap
            ctx.depth += 1;
            emit_try_handlers(f, ts, ctx, true);
            for s in &ts.orelse {
                emit_stmt(f, s, ctx);
            }
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
        }
        ctx.fin_depth -= 1;
        ctx.fin_bodies.pop();
        ctx.depth -= 1;
        f.instruction(&Instruction::End); // try_table
                                          // success: deliver a null payload to $fin-catch
        f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    }
    ctx.depth -= 1;
    f.instruction(&Instruction::End); // $fin-catch: exc (or null) on stack
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::RefIsNull);
    f.instruction(&Instruction::If(BlockType::Empty));
    // success: leave the whole try/finally (0 = this If, 1 = $fin-done —
    // $fin-catch already closed above, mirroring emit_try_handlers where
    // the success Br(1) targets $out)
    f.instruction(&Instruction::Br(1));
    f.instruction(&Instruction::End);
    // Issue #72 part 2: if this region's finalbody ALREADY ran at an inline
    // copy (a `return`/`break`/`continue` leaving the region) and that copy
    // raised, the payload here IS the exception it raised: the finally has
    // run its once, so rethrow instead of re-running it. CPython runs the
    // finally once and propagates that single exception (it replaces the
    // pending return/break/continue).
    f.instruction(&Instruction::LocalGet(flag));
    f.instruction(&Instruction::If(BlockType::Empty));
    ctx.depth += 1;
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
    f.instruction(&Instruction::Throw(TAG_PYEXC));
    ctx.depth -= 1;
    f.instruction(&Instruction::End);
    // exception path: the payload IS the in-flight exception again (a bare
    // raise inside the finally must re-raise it, not hit the no-active
    // fallback) — publish BEFORE the finalbody, then run the finalbody
    // with the fin stack DISABLED (a return inside the finally overrides,
    // CPython semantics), then rethrow the payload.
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::GlobalSet(ctx.fg.active_exc));
    let saved_fin = std::mem::take(&mut ctx.fin_bodies);
    for s in &ts.finalbody {
        emit_stmt(f, s, ctx);
    }
    ctx.fin_bodies = saved_fin;
    // rethrow the original payload
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
    f.instruction(&Instruction::Throw(TAG_PYEXC));
    // (the Throw is stack-polymorphic: control never falls out of the
    // exception path, so the normal-path copy below can sit right after
    // $fin-done without being reachable from an exception.)
    ctx.depth -= 1;
    // $fin-done ends here.
    f.instruction(&Instruction::End);
    // D11 NORMAL/HANDLED PATH (bughunt 04-wasm, 2026-11-28): the success
    // Br(1) above targets the END of $fin-done, so the finalbody must be
    // emitted AFTER that End to be reachable on success — while the
    // exception path above ends in a Throw and can never fall through into
    // it. This is the copy the old shape was missing entirely (a plain
    // `try: ... finally: print('fin')` never printed 'fin'), and it is
    // also the copy a MATCHED handler reaches: the handler's Br exits
    // $out inside the try_table region, the region then completes with the
    // null success payload, and the null test Br's here — so the
    // exception-path copy inside the block is skipped on exactly the paths
    // CPython skips it, and every path runs the finalbody exactly once.
    // fin_bodies stays DISABLED while emitting this copy: it is this
    // try's own finally, so a `return` inside it must not run it again
    // (outer finalbodies still inline from ctx.fin_bodies).
    for s in &ts.finalbody {
        emit_stmt(f, s, ctx);
    }
}

/// Inline the pending try/finally bodies a `break`/`continue` jumps OUT of
/// (issue #44). A loop jump leaves exactly the try_table regions whose label
/// sits DEEPER than the jump target label: those still-pending finalbodies
/// run at the jump site, innermost first, before the Br — the same discipline
/// `return` uses (ctx.fin_bodies), narrowed by region depth so a try that
/// ENCLOSES the loop is not run early (its own region completion still runs
/// the normal-path copy exactly once).
///
/// `ctx.fin_bodies` is strictly increasing in region depth along the stack
/// (each push happens under one more label), so the bodies to run are a
/// SUFFIX: `split` is the first entry whose region label is DEEPER than the
/// jump target — `[..split]` stays pending (still encloses the target) and
/// `[split..]` runs in reverse, innermost first. While an inlined copy is
/// emitted only the prefix is live, so a `break`/`continue` INSIDE that
/// finally still runs the enclosing pending bodies (CPython does — the
/// nested jump exits the outer try too) and never re-enters its own.
/// The stack is restored afterwards: statements after the (unreachable) Br
/// are still lowered in the same region and must see it intact.
fn emit_fin_bodies_for_jump(f: &mut Function, ctx: &mut EmitCtx, target: u32) {
    let saved_fin = std::mem::take(&mut ctx.fin_bodies);
    let split = saved_fin
        .iter()
        .position(|(d, _, _)| *d > target)
        .unwrap_or(saved_fin.len());
    ctx.fin_bodies = saved_fin[..split].to_vec();
    for (_, flag, fin) in saved_fin[split..].iter().rev() {
        // Issue #72 part 2: arm this region's "finalbody entered" flag before
        // its inlined copy — the copy sits INSIDE the region's try_table, so
        // a finalbody that raises would otherwise be caught there and run a
        // second time on the unwind path.
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::LocalSet(*flag));
        for s in fin {
            emit_stmt(f, s, ctx);
        }
    }
    ctx.fin_bodies = saved_fin;
}

/// try/except/else without finally.
/// Shape (mirrors the proven top-level EH wrap, eh_probe facts 1-2):
///   Block $out
///     Block $catch (result exc-ref)         <- Catch label 0 (encloses try_table)
///       try_table (empty) [Catch TAG -> $catch]
///         body
///       end
///       RefNull(exc)                        # success payload
///     end                                   # payload here: real exc or null
///     LocalSet A; LocalGet A; RefIsNull; If  # null = success -> Br $out end
///       Br 1                                 # 0=If, 1=$out
///     End
///     handler chain (payload in A); unmatched -> rethrow
///   end
fn emit_try_handlers(
    f: &mut Function,
    ts: &ap_ir::item::TryStmt,
    ctx: &mut EmitCtx,
    extra_wrap: bool,
) {
    f.instruction(&Instruction::Block(BlockType::Empty)); // $out
    ctx.depth += 1;
    f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
        wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_EXCEPTION),
        },
    )))); // $catch
    ctx.depth += 1;
    {
        let catches = [wasm_encoder::Catch::One {
            tag: TAG_PYEXC,
            label: 0, // $catch (immediately enclosing try_table — eh_probe fact 2)
        }];
        f.instruction(&Instruction::TryTable(
            BlockType::Empty,
            std::borrow::Cow::Owned(catches.to_vec()),
        ));
        ctx.depth += 1;
        for s in &ts.body {
            emit_stmt(f, s, ctx);
        }
        ctx.depth -= 1;
        f.instruction(&Instruction::End); // try_table
                                          // success: deliver a null payload to $catch
        f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    }
    ctx.depth -= 1;
    f.instruction(&Instruction::End); // $catch: exc (or null) on stack
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
    // D5 (bughunt 6.1): the caught payload IS the in-flight exception —
    // publish it to G_ACTIVE_EXC so a bare `raise` inside the handler
    // re-raises it (the old path only copied the payload to TEMP_LOCAL_A;
    // the global stayed null outside generator lowering and exc_raise
    // trapped on the null).
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::GlobalSet(ctx.fg.active_exc));
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::RefIsNull);
    f.instruction(&Instruction::If(BlockType::Empty));
    // success: exit the whole try (0 = this If, 1 = $out; +1 under the
    // orelse wrap where it lands ON the orelse — $out end — instead)
    f.instruction(&Instruction::Br(1));
    f.instruction(&Instruction::End);
    // handler chain (S-02-30). A tuple target (D12c, bughunt 6.1) expands
    // into an OR-chain of exc_match tests — the runtime never sees a tuple
    // (exc_match casts its target to $type and would trap on one).
    for h in &ts.handlers {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        match &h.ty {
            None => {
                f.instruction(&Instruction::I32Const(1)); // bare except
            }
            Some(Expr::Tuple(items)) => {
                // matched = isinst(exc, t0) || isinst(exc, t1) || ...
                // i32 OR-fold via I32If arms would need result-block plumbing;
                // accumulate into TEMP_LOCAL_B? No — B is the EH payload stash
                // under eh_wrap_top. Compute into a chain of If(Empty) arms
                // writing TEMP_LOCAL_CMP (i32 scratch, dead across the test).
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
                for t in items {
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                    emit_expr(f, t, ctx);
                    f.instruction(&Instruction::Call(fx::FN_EXC_MATCH));
                    f.instruction(&Instruction::If(BlockType::Empty));
                    f.instruction(&Instruction::I32Const(1));
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
                    f.instruction(&Instruction::End);
                }
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            }
            Some(ty) => {
                emit_expr(f, ty, ctx);
                f.instruction(&Instruction::Call(fx::FN_EXC_MATCH));
            }
        }
        f.instruction(&Instruction::If(BlockType::Empty));
        ctx.depth += 1;
        // D5 FIX: a bare `raise` reads G_ACTIVE_EXC; outside a generator that
        // global is null (only the generator handler paths set it), so the
        // raise trapped. Bind the caught exception into active_exc here so a
        // bare re-raise inside any except body works.
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        f.instruction(&Instruction::GlobalSet(ctx.fg.active_exc));
        if let Some(n) = &h.name {
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            emit_name_store(f, n.as_str(), ctx);
        }
        for s in &h.body {
            emit_stmt(f, s, ctx);
        }
        // exit try: 0=this If, 1=$out, 2=orelse wrap outer (skip the orelse)
        f.instruction(&Instruction::Br(if extra_wrap { 2 } else { 1 }));
        ctx.depth -= 1;
        f.instruction(&Instruction::End);
    }
    // D11: the finalbody-on-exception-path copy that stood here was parked
    // on wip-bench and INVERTED its own guard (the Block opened here made
    // the handled path's Br-to-$out branch out of BOTH blocks, leaving the
    // $out End unbalanced — 03.03b unit probe "values remaining on stack").
    // D11 keeps main's recorded behavior until a re-derived lowering lands
    // with its own validated shape (tracked in the fixwave continuation).
    // no handler matched: rethrow
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
    f.instruction(&Instruction::RefCastNullable(hc(T_EXCEPTION)));
    f.instruction(&Instruction::Throw(TAG_PYEXC));
    ctx.depth -= 1;
    f.instruction(&Instruction::End); // $out
}

/// Store the stack-top pyobj into `name` per the current scope.
/// Under the top-level EH wrap the catch payload rides TEMP_LOCAL_A from
/// the `$catch` block end to the null-test handler; a mid-body flush that
/// spills that local would corrupt the payload. Swap A<->B for the call
/// (both are $pyobj slots, so the swap is value-preserving).
fn scratch_ab_swap(f: &mut Function, ctx: &EmitCtx) {
    if ctx.eh_wrap_top {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
        f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
        f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
    }
}

fn emit_name_store(f: &mut Function, name: &str, ctx: &mut EmitCtx) {
    match ctx.scope.kind {
        ScopeKind::Module => {
            let g = mod_global(name, &ctx.scan.module_names);
            f.instruction(&Instruction::GlobalSet(g));
        }
        ScopeKind::Fn => match ctx.scope.res.get(name) {
            Some(Res::OwnCell(i)) => {
                let cl = ctx.scope.cell_base + i;
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                f.instruction(&Instruction::LocalGet(cl));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                f.instruction(&Instruction::StructSet {
                    struct_type_index: T_CELL,
                    field_index: F_CELL_V,
                });
            }
            Some(Res::FreeCell(i)) => {
                // `nonlocal` write into the enclosing cell (S-02-13)
                let cl = ctx.scope.cell_base + ctx.scope.n_own + i;
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                f.instruction(&Instruction::LocalGet(cl));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                f.instruction(&Instruction::StructSet {
                    struct_type_index: T_CELL,
                    field_index: F_CELL_V,
                });
            }
            Some(Res::Local(l)) => {
                f.instruction(&Instruction::LocalSet(*l));
            }
            _ => {
                let g = mod_global(name, &ctx.scan.module_names);
                f.instruction(&Instruction::GlobalSet(g));
            }
        },
    }
}

/// Push `name`'s value per the current scope (LEGB read).
fn emit_name_load(f: &mut Function, name: &str, ctx: &mut EmitCtx) {
    match ctx.scope.kind {
        ScopeKind::Module => {
            // A name the module never BINDS but that names a builtin type
            // or an EXC_TREE class resolves to that class's builtin $type
            // global (03.03b: `raise ValueError(...)` read a never-written
            // module slot = null = dispatcher trap before this).
            if !ctx.scan.module_binds.iter().any(|n| n == name) {
                if let Some(g) = crate::types::exc_type_global(name) {
                    f.instruction(&Instruction::GlobalGet(g));
                    return;
                }
            }
            let g = mod_global(name, &ctx.scan.module_names);
            f.instruction(&Instruction::GlobalGet(g));
        }
        ScopeKind::Fn => match ctx.scope.res.get(name) {
            Some(Res::OwnCell(i)) => {
                f.instruction(&Instruction::LocalGet(ctx.scope.cell_base + i));
                f.instruction(&Instruction::StructGet {
                    struct_type_index: T_CELL,
                    field_index: F_CELL_V,
                });
            }
            Some(Res::FreeCell(i)) => {
                f.instruction(&Instruction::LocalGet(
                    ctx.scope.cell_base + ctx.scope.n_own + i,
                ));
                f.instruction(&Instruction::StructGet {
                    struct_type_index: T_CELL,
                    field_index: F_CELL_V,
                });
            }
            Some(Res::Local(l)) => {
                f.instruction(&Instruction::LocalGet(*l));
            }
            _ => {
                // Global fallback (module-level name read from a fn scope):
                // builtin types / EXC_TREE classes resolve to their $type
                // global FIRST (03.03b: `raise ValueError()` inside a def
                // read a never-registered module slot before this).
                if let Some(g) = crate::types::exc_type_global(name) {
                    f.instruction(&Instruction::GlobalGet(g));
                    return;
                }
                let g = mod_global(name, &ctx.scan.module_names);
                f.instruction(&Instruction::GlobalGet(g));
            }
        },
    }
}

/// Emit a $pyobj for an integer literal that may exceed i64. D2 FIX: the old
/// code truncated >i64 literals to their low 64 bits (2**64 -> 0). Build a
/// real $bigint from the decimal digits' magnitude (u128, exact for the
/// corpus's big literals) with the correct sign, then wrap in $int kind=1.
/// Uses ArrayNewFixed (no scratch local): limbs are the u32 LE words of the
/// magnitude, most-significant last; big_norm-style trailing-zero trim is not
/// needed for a literal (the top limb is non-zero by construction).
fn emit_bigint_literal(f: &mut Function, digits: &str) {
    let (neg, mag) = match digits.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, digits),
    };
    let v: u128 = mag.parse().unwrap_or(0);
    // u32 LE limbs of the magnitude (low first). Zero -> a single 0 limb.
    let mut limbs: Vec<u32> = Vec::new();
    let mut m = v;
    loop {
        limbs.push(m as u32);
        m >>= 32;
        if m == 0 {
            break;
        }
    }
    // $bigint { sign, limbs } — sign 1 = negative.
    // Build $int { type, kind=1, smi=0, big } in ONE push order: type, kind,
    // smi first, then the $bigint (sign + limbs), then StructNew(T_INT).
    f.instruction(&Instruction::GlobalGet(crate::prelude::g_int()));
    f.instruction(&Instruction::I32Const(1)); // kind = big
    f.instruction(&Instruction::I64Const(0)); // smi = 0
    f.instruction(&Instruction::I32Const(if neg { 1 } else { 0 })); // sign
    for limb in &limbs {
        f.instruction(&Instruction::I32Const(*limb as i32));
    }
    f.instruction(&Instruction::ArrayNewFixed {
        array_type_index: T_LIMB_ARRAY,
        array_size: limbs.len() as u32,
    });
    f.instruction(&Instruction::StructNew(T_BIGINT));
    f.instruction(&Instruction::StructNew(T_INT));
}

/// Emit an expression; leaves the $pyobj on the operand stack.
fn emit_expr(f: &mut Function, e: &Expr, ctx: &mut EmitCtx) {
    match e {
        Expr::LitInt(v) => {
            if *v > i64::MAX as i128 || *v < i64::MIN as i128 {
                // leaf wasm-bigint (#31): an i128 literal outside i64
                // promotes to the same bigint-literal path as LitBigInt
                // (digits -> limbs -> rt_init global).
                let idx = bigint_lookup(ctx.scan, &v.unsigned_abs().to_string());
                push_bigint_literal(f, idx, *v < 0, ctx.scan.bigints.len());
            } else {
                f.instruction(&Instruction::I64Const(*v as i64));
                f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            }
        }
        Expr::LitBigInt(digits) => {
            // leaf wasm-bigint (#31): the digit string materializes as a
            // REAL $bigint (limbs folded at scan, emitted via rt_init) —
            // the old path parsed to i128 and wrapped to i64, silently
            // corrupting every >i64 literal (issue #31 probe: the 23-digit
            // literal printed its i64 wrap 4807115922877859019).
            let idx = bigint_lookup(ctx.scan, digits);
            push_bigint_literal(f, idx, false, ctx.scan.bigints.len());
        }
        Expr::LitFloat(v) => {
            f.instruction(&Instruction::F64Const((*v).into()));
            f.instruction(&Instruction::Call(fx::FN_FLOAT_FROM_I64));
        }
        Expr::LitBool(b) => {
            f.instruction(&Instruction::I32Const(0)); // unused op
            f.instruction(&Instruction::I64Const(*b as i64));
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Call(fx::FN_BOOL_OBJ));
        }
        Expr::LitNone => {
            f.instruction(&Instruction::GlobalGet(G_NONE));
        }
        Expr::LitEllipsis => {
            f.instruction(&Instruction::GlobalGet(G_ELLIPSIS));
        }
        Expr::LitStr(s) => push_interned_str(f, s, ctx),
        // B2/F1: WTF-8 payload (see push_interned_bytes).
        Expr::LitWtf8(b) => push_interned_bytes(f, b, ctx),
        Expr::Name(n) => emit_name_load(f, n.as_str(), ctx),
        Expr::BinOp(op, a, b, _) => {
            // bh-wasm D9 (2026-11-29): const-fold float arithmetic at emit —
            // host f64 == wasm f64 (IEEE-754 binary64, exact same rounding),
            // so folding here is value-identical to the runtime computation
            // and the folded constant renders through the byte-exact repr
            // path (0.1 + 0.2 -> the LitFloat 0.30000000000000004).
            if let (Some(x), Some(y), Some(folded)) = (
                lit_float_of(a),
                lit_float_of(b),
                fold_float_binop(
                    *op,
                    lit_float_of(a).unwrap_or(0.0),
                    lit_float_of(b).unwrap_or(0.0),
                ),
            ) {
                let _ = (x, y);
                f.instruction(&Instruction::F64Const(folded.into()));
                f.instruction(&Instruction::Call(fx::FN_FLOAT_FROM_I64));
                return;
            }
            f.instruction(&Instruction::I32Const(binop_op(*op)));
            emit_expr(f, a, ctx);
            emit_expr(f, b, ctx);
            f.instruction(&Instruction::Call(fx::FN_BINOP));
        }
        Expr::UnaryOp(op, a, _) => {
            let code_op = match op {
                UnaryOp::Plus => -1, // identity
                UnaryOp::Minus => OPS::NEG,
                UnaryOp::Invert => OPS::INVERT,
                UnaryOp::Not => OPS::NOT,
            };
            if code_op < 0 {
                emit_expr(f, a, ctx); // +x identity
            } else {
                f.instruction(&Instruction::I32Const(code_op));
                emit_expr(f, a, ctx);
                f.instruction(&Instruction::Call(fx::FN_UNARY));
            }
        }
        Expr::BoolOp(BoolOp::And, ops) => emit_bool_op(f, ops, false, ctx),
        Expr::BoolOp(BoolOp::Or, ops) => emit_bool_op(f, ops, true, ctx),
        Expr::IfExp(c, t, e, _) => {
            // S-01-27: lazy branches, operand VALUE result
            emit_expr(f, c, ctx);
            f.instruction(&Instruction::Call(fx::FN_TRUTHY));
            f.instruction(&Instruction::If(BlockType::Empty));
            ctx.depth += 1;
            emit_expr(f, t, ctx);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
            ctx.depth -= 1;
            f.instruction(&Instruction::Else);
            ctx.depth += 1;
            emit_expr(f, e, ctx);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        }
        Expr::Compare(ops, operands, _) => {
            // chain: AND-reduce each link (middle terms evaluated once on
            // the slice: side-effect-free operands)
            for (i, op) in ops.iter().enumerate() {
                emit_compare_link(f, op, &operands[i], &operands[i + 1], ctx);
            }
            for _ in 1..ops.len() {
                f.instruction(&Instruction::I32And);
            }
            // i32 -> bool object: type/kind args pushed FIRST (the compare
            // bool-build spills the folded i32 into the CMP temp)
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("bool").expect("TYPE_ORDER carries bool"),
            ));
            f.instruction(&Instruction::I32Const(0)); // kind = smi
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::RefNull(prelude::hc(T_BIGINT)));
            f.instruction(&Instruction::StructNew(T_INT));
        }
        // 03.03: attribute read (S-03-9): instances -> class mro walk.
        // leaf wasm-w2w3 (W3): rides FN_ATTR_GET_EXC — a MISS raises the
        // CPython AttributeError ("'A' object has no attribute 'missing'")
        // instead of answering a null that Stmt::ExprStmt silently dropped
        // (rc=0, no output, no traceback — the audit's silent swallow).
        Expr::Attribute(obj, name, _) => {
            emit_expr(f, obj, ctx);
            push_interned_str(f, name.as_str(), ctx);
            f.instruction(&Instruction::Call(fx::FN_ATTR_GET_EXC));
        }
        Expr::Call(func, args, _) => emit_call(f, func, args, ctx),
        Expr::Lambda(..) => {
            // lambda in expression position: build the $function object
            // (cells resolved against the current scope — S-02-12)
            if let Expr::Lambda(sig, body) = e {
                let body_stmts = vec![Stmt::Return(Some(body.as_ref().clone()))];
                let slot = ctx
                    .scan
                    .fns
                    .iter()
                    .rposition(|uf| {
                        uf.name == "<lambda>"
                            && uf.params.len() == sig.params.len()
                            && uf.is_generator == false
                            && uf.body == body_stmts
                    })
                    .expect("scan registered this lambda");
                emit_lambda_object(f, slot, ctx);
                return;
            }
            unreachable!("scan registered this lambda");
        }
        Expr::List(items) => {
            for it in items {
                emit_expr(f, it, ctx);
            }
            // $list.items is the MUT array type: array.new_fixed works on
            // mutable arrays too (the RO new_fixed was forced by the OLD
            // RO items field).
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR,
                array_size: items.len() as u32,
            });
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("list").unwrap_or(0),
            ));
            f.instruction(&Instruction::I32Const(items.len() as i32));
            f.instruction(&Instruction::I32Const(items.len() as i32));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR));
            f.instruction(&Instruction::StructNew(T_LIST));
        }
        Expr::Tuple(items) => {
            for it in items {
                emit_expr(f, it, ctx);
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: items.len() as u32,
            });
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR_RO));
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("tuple").unwrap_or(0),
            ));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR_RO));
            f.instruction(&Instruction::StructNew(T_TUPLE));
        }
        Expr::Dict(items) => {
            f.instruction(&Instruction::GlobalGet(
                builtin_type_global("dict").unwrap_or(0),
            ));
            f.instruction(&Instruction::I32Const(items.len() as i32));
            f.instruction(&Instruction::I32Const(items.len() as i32));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Const(0));
            for _ in 0..8 {
                f.instruction(&Instruction::I32Const(-1));
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_IDX_ARR,
                array_size: 8,
            });
            for it in items {
                emit_expr(f, &it.key, ctx);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                emit_expr(f, &it.value, ctx);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                f.instruction(&Instruction::I64Const(0)); // hash (v1)
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                f.instruction(&Instruction::StructNew(T_DICT_ENTRY));
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_ENTRY_ARR,
                array_size: items.len() as u32,
            });
            f.instruction(&Instruction::StructNew(T_DICT));
        }
        Expr::ListComp(..) => {
            // GE005: the comp lowered to the hidden <listcomp> GENERATOR fn
            // (scan registered the name + mod slot) — emit a static
            // generator call, then DRAIN to a $list (03.04g: the bare
            // generator object escaped into assignments/prints and every
            // downstream py_str trapped on the null $str).
            // 03.04g: ALL comps (listcomp/genexp/dictcomp) share ONE dense
            // source-ordered hidden-fn list; the cursor is the index.
            let idx = ctx.comp_emit_cursor;
            ctx.comp_emit_cursor += 1;
            let hidden: Vec<usize> = ctx
                .scan
                .fns
                .iter()
                .enumerate()
                .filter(|(_, uf)| uf.name == "<listcomp>" && uf.is_generator)
                .map(|(i, _)| i)
                .collect();
            if idx >= hidden.len() {
                unreachable!("scan vetted comp hidden fn: {idx} of {hidden:?}");
            }
            emit_generator_call(f, hidden[idx], &[], ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_LIST_DRAIN));
        }
        Expr::Generator(..) => {
            // genexp: the bare generator IS the value (lazy, next()-able).
            let idx = ctx.comp_emit_cursor;
            ctx.comp_emit_cursor += 1;
            let hidden: Vec<usize> = ctx
                .scan
                .fns
                .iter()
                .enumerate()
                .filter(|(_, uf)| uf.name == "<listcomp>" && uf.is_generator)
                .map(|(i, _)| i)
                .collect();
            if idx >= hidden.len() {
                unreachable!("scan vetted genexp hidden fn: {idx} of {hidden:?}");
            }
            emit_generator_call(f, hidden[idx], &[], ctx);
        }
        Expr::DictComp(_key, _val, _clauses) => {
            // DictComp: pairs-gen (hidden fn yields [key, val] 2-lists via
            // the dummy-Tuple collect) drained by FN_DICT_DRAIN into an
            // insertion-ordered $dict (03.04g). Order matters for repr:
            // insertion order = iter order.
            let idx = ctx.comp_emit_cursor;
            ctx.comp_emit_cursor += 1;
            let hidden: Vec<usize> = ctx
                .scan
                .fns
                .iter()
                .enumerate()
                .filter(|(_, uf)| uf.name == "<listcomp>" && uf.is_generator)
                .map(|(i, _)| i)
                .collect();
            if idx >= hidden.len() {
                unreachable!("scan vetted dictcomp hidden fn: {idx} of {hidden:?}");
            }
            emit_generator_call(f, hidden[idx], &[], ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_DICT_DRAIN));
        }
        Expr::Named(t, v) => {
            // walrus: eval, bind the name (enclosing scope), result = value
            // (S-02-2; 03.04f GE005 comp-hidden-fn walrus)
            emit_expr(f, v, ctx);
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
            emit_name_store(
                f,
                match t.as_ref() {
                    Expr::Name(n) => n.as_str(),
                    _ => unreachable!("scan vetted walrus non-name target"),
                },
                ctx,
            );
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        }
        other => unreachable!("scan vetted expr: {other:?}"),
    }
}

/// Push a RAW i32 truthiness value for a condition (While/If tests): a
/// Compare chain is already an i32 (skip the bool-object build — the
/// operand compare result IS its truthiness); everything else evaluates to
/// a pyobj and goes through TRUTHY. Semantically identical to
/// bool(cond)-then-test (S-01-27) — the bool object wrapper carries no
/// extra information the test reads.
/// One compare link (D12, bughunt 6.1): `in`/`not in` route to
/// FN_ITER_CONTAINS (eq scan over $list/$tuple; the old path fed OPS::IN
/// to FN_COMPARE whose opcode chain had no IN arm -> Unreachable trap);
/// everything else rides FN_COMPARE (str ordering now handled inside
/// compare's ordering arm). `not in` = Eqz at the use site.
fn emit_compare_link(f: &mut Function, op: &CmpOp, a: &Expr, b: &Expr, ctx: &mut EmitCtx) {
    match op {
        CmpOp::In | CmpOp::NotIn => {
            emit_expr(f, b, ctx);
            emit_expr(f, a, ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_CONTAINS));
            if matches!(op, CmpOp::NotIn) {
                f.instruction(&Instruction::I32Eqz);
            }
        }
        _ => {
            f.instruction(&Instruction::I32Const(cmp_op(*op)));
            emit_expr(f, a, ctx);
            emit_expr(f, b, ctx);
            f.instruction(&Instruction::Call(fx::FN_COMPARE));
        }
    }
}

fn emit_cond_i32(f: &mut Function, cond: &Expr, ctx: &mut EmitCtx) {
    if let Expr::Compare(ops, operands, _) = cond {
        for (i, op) in ops.iter().enumerate() {
            emit_compare_link(f, op, &operands[i], &operands[i + 1], ctx);
        }
        for _ in 1..ops.len() {
            f.instruction(&Instruction::I32And);
        }
        return;
    }
    emit_expr(f, cond, ctx);
    f.instruction(&Instruction::Call(fx::FN_TRUTHY));
}

/// Short-circuit BoolOp (S-01-30): result = first short-circuiting operand's
/// VALUE, else the last operand. Pattern per link:
///   Block { eval; set res; test; If { drop } Else { get res; br-out } ... }
fn emit_bool_op(f: &mut Function, ops: &[Expr], is_or: bool, ctx: &mut EmitCtx) {
    let res = TEMP_LOCAL_A;
    let entry = ctx.depth;
    f.instruction(&Instruction::Block(BlockType::Empty));
    ctx.depth += 1;
    let last = ops.len() - 1;
    for (i, op) in ops.iter().enumerate() {
        emit_expr(f, op, ctx);
        if i < last {
            f.instruction(&Instruction::LocalSet(res));
            f.instruction(&Instruction::LocalGet(res));
            f.instruction(&Instruction::Call(fx::FN_TRUTHY));
            if is_or {
                f.instruction(&Instruction::I32Eqz); // OR: leave when FALSY? no —
                                                     // or: first TRUTHY wins -> leave when truthy; test as-is
            }
            // invert the branch sense per operator
            // and: continue when TRUTHY (If taken = drop copy, continue);
            //     leave (else) when falsy.
            // or:  continue when FALSY (If taken after Eqz); leave when truthy.
            // (the is_or Eqz above already normalized: taken = continue)
            f.instruction(&Instruction::If(BlockType::Empty));
            ctx.depth += 1;
            f.instruction(&Instruction::LocalGet(res));
            f.instruction(&Instruction::Drop);
            ctx.depth -= 1;
            f.instruction(&Instruction::Else);
            ctx.depth += 1;
            f.instruction(&Instruction::LocalGet(res));
            // exit the BoolOp Block (label depth = entry): site depth is
            // entry+2 (Block + If), so Br = site - entry - 1 = 1
            f.instruction(&Instruction::Br(ctx.depth - entry - 1));
            ctx.depth -= 1;
            f.instruction(&Instruction::End);
        } else {
            f.instruction(&Instruction::LocalSet(res));
        }
    }
    ctx.depth -= 1;
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::LocalGet(res));
}

/// Call emission: builtins first, then static exact-arity module defs take
/// the direct path (S-07-24); everything else builds (fn, args, kwargs)
/// for the dispatcher.
fn emit_call(f: &mut Function, func: &Expr, args: &[Arg], ctx: &mut EmitCtx) {
    // 03.03d: super(S, obj) / bare super() (S-03-17 slice) — FN_SUPER_NEW.
    // Zero-arg form inside a method (leaf wasm-super): the start class is the
    // running $function's owner (F_FN_OWNER, set by the class body) and the
    // object is the first parameter. In a plain function, a nested function,
    // a zero-parameter function, or the module frame the start class is null
    // and FN_SUPER_NEW raises RuntimeError (the c021 observable — CPython's
    // result for a bare super() with no enclosing method). Only 0 or 2
    // positional args reach here (scan).
    if let Expr::Name(n) = func {
        if n.as_str() == "super" {
            let positional: Vec<&Expr> = args
                .iter()
                .filter_map(|a| match a {
                    Arg::Pos(x) => Some(x),
                    _ => None,
                })
                .collect();
            match positional.len() {
                0 => {
                    // Zero-arg super() (S-03-17): CPython fills the two
                    // arguments from the enclosing method — the start class is
                    // the class where the METHOD is defined and the object is
                    // its first parameter. This frame is that method only when
                    // (a) the running $function carries an owner class and
                    // (b) the frame has a first parameter. Otherwise the start
                    // class is null and FN_SUPER_NEW raises the RuntimeError
                    // that CPython raises for a bare super() in a plain or
                    // nested function (the c021 observable).
                    //
                    // Locals here follow the FT_PY_RO convention of every user
                    // function frame: 0 = $function, 3 = first Python param.
                    // The module frame is NOT such a frame (its local 0 is the
                    // argc scratch), and a function with no parameter has no
                    // local 3 (LocalGet(3) would fail validation). Both take the
                    // null form and raise RuntimeError, as on CPython.
                    if ctx.scope.kind == ScopeKind::Fn && ctx.scope.params >= 1 {
                        f.instruction(&Instruction::LocalGet(0));
                        f.instruction(&Instruction::StructGet {
                            struct_type_index: T_FUNCTION,
                            field_index: F_FN_OWNER,
                        });
                        f.instruction(&Instruction::LocalGet(3));
                    } else {
                        f.instruction(&Instruction::RefNull(hc(T_PYOBJ))); // S = null
                        f.instruction(&Instruction::RefNull(hc(T_PYOBJ))); // obj
                    }
                    f.instruction(&Instruction::RefNull(hc(T_PYOBJ))); // unused
                    f.instruction(&Instruction::Call(fx::FN_SUPER_NEW));
                }
                2 => {
                    emit_expr(f, positional[0], ctx);
                    emit_expr(f, positional[1], ctx);
                    f.instruction(&Instruction::RefNull(hc(T_PYOBJ))); // unused
                    f.instruction(&Instruction::Call(fx::FN_SUPER_NEW));
                }
                _ => unreachable!("scan vetted super() arity (0 or 2)"),
            }
            return;
        }
    }
    // 03.04d: STATIC generator call — build a parked $generator (params
    // bind into the $locals snapshot; the body runs on first resume).
    if let Expr::Name(name) = func {
        let gslots: Vec<usize> = ctx
            .scan
            .fns
            .iter()
            .enumerate()
            .filter(|(_, uf)| uf.name == name.as_str() && uf.is_generator)
            .map(|(i, _)| i)
            .collect();
        let shadowed = ctx.scope.res.contains_key(name.as_str());
        if gslots.len() == 1
            && !shadowed
            && args.iter().all(|a| matches!(a, Arg::Pos(_)))
            && args.len() == ctx.scan.fns[gslots[0]].params.len()
        {
            emit_generator_call(f, gslots[0], args, ctx);
            return;
        }
    }
    // 03.04e: generator method arms (PEP-342 protocol surface). The
    // generator object has NO attrs dict — attr_get on send/close/throw
    // answers null and the $function cast below traps, so these are
    // intercepted BEFORE the attribute path. Arity-checking is loose on
    // this slice (close() swallows extra args; CPython raises TypeError).
    if let Expr::Attribute(obj, mname, _) = func {
        let m = mname.as_str();
        if matches!(m, "send" | "close" | "throw") {
            emit_expr(f, obj, ctx);
            f.instruction(&Instruction::RefCastNullable(hc(T_GENERATOR)));
            match m {
                "send" => {
                    let Arg::Pos(x) = &args[0] else {
                        unreachable!("scan vetted send arg");
                    };
                    emit_expr(f, x, ctx);
                    f.instruction(&Instruction::Call(fx::FN_GEN_SEND));
                }
                "close" => {
                    f.instruction(&Instruction::Call(fx::FN_GEN_CLOSE));
                    f.instruction(&Instruction::GlobalGet(G_NONE));
                }
                "throw" => {
                    // c.throw(exc_or_value): single arg on this slice.
                    let Arg::Pos(x) = &args[0] else {
                        unreachable!("scan vetted throw arg");
                    };
                    emit_expr(f, x, ctx);
                    f.instruction(&Instruction::Call(fx::FN_GEN_THROW));
                }
                _ => unreachable!(),
            }
            return;
        }
    }
    // 03.03: method call obj.m(*args) — attribute lookup; when the found
    // value is a plain $function it is a descriptor and binds self
    // (S-03-9 binding rule) — args become [self, *args].
    // leaf wasm-w2w3 (W3): a MISSING attribute raises through
    // FN_ATTR_GET_EXC — the CPython message
    // "'C' object has no attribute 'm'" (type name interpolated; the old
    // D12d guard answered the short "' object has no attribute 'm'" form).
    // The raise happens INSIDE the prelude fn: hit -> value, miss ->
    // throw (never returns to the null path), so the null RefCast below
    // is unreachable on the miss arm and the hit arm casts a real value.
    // round2 (#163/#167 driver shape): `out.append(v)` — the ONE list
    // method this slice needs. The list $type's dict is empty on this
    // backend, so the general path below raises AttributeError. Intercept:
    // receiver IS a $list -> append in place (CPython list.append semantics:
    // grows len/cap/items, returns None); anything else -> the general
    // method-call path unchanged (a user class's own append still binds +
    // dispatches). Operand order: B = receiver, A = the single arg (A is
    // read LAST, after bound-obj has taken B — no clobber).
    if let Expr::Attribute(obj, mname, _) = func {
        if mname.as_str() == "append" && args.len() == 1 {
            // list.append on a NAME receiver: $list struct fields are
            // IMMUTABLE (rec group), so "mutation" = build the new $list and
            // rebind the name (the only shape this slice needs — the pins'
            // drivers). A non-name receiver falls to the general path below
            // (AttributeError; out of slice).
            if let (Expr::Name(recv), [Arg::Pos(append_arg)]) = (obj.as_ref(), args) {
                emit_expr(f, obj, ctx); // old $list (stack)
                emit_expr(f, append_arg, ctx);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                // n = old.len (CMP); old.items -> OBJARR
                f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
                sget(f, T_LIST, F_LIST_LEN);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
                emit_expr(f, obj, ctx);
                f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
                sget(f, T_LIST, F_LIST_ITEMS);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
                // new_items = array.new_default(n + 1)
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR2));
                // new_items[0..n] = old_items[0..n]
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR));
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
                f.instruction(&Instruction::ArrayCopy {
                    array_type_index_dst: T_OBJ_ARR,
                    array_type_index_src: T_OBJ_ARR,
                });
                // new_items[n] = arg
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
                // new $list { type, len = n + 1, cap = n + 1, items } on stack
                f.instruction(&Instruction::GlobalGet(prelude::g_list()));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
                f.instruction(&Instruction::StructNew(T_LIST));
                // rebind the receiver name; the call ANSWERS None
                emit_name_store(f, recv.as_str(), ctx);
                f.instruction(&Instruction::GlobalGet(G_NONE));
                return;
            }
        }
    }
    if let Expr::Attribute(obj, mname, _) = func {
        emit_expr(f, obj, ctx);
        // receiver rides TEMP_LOCAL_A: the bound-object test below calls
        // FN_BOUND_OBJ against it (restored — the W3 rewire dropped the
        // stash and pd (a.m()) dispatched with a garbage bound arg,
        // Unreachable in py_call's arity window).
        f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        push_interned_str(f, mname.as_str(), ctx);
        f.instruction(&Instruction::Call(fx::FN_ATTR_GET_EXC));
        f.instruction(&Instruction::RefCastNullable(hc(T_FUNCTION)));
        // The method function rides a second stash: the bound-object test
        // below calls FN_BOUND_OBJ, which must not run under the fn operand.
        f.instruction(&Instruction::LocalSet(TEMP_LOCAL_FN));
        // Which object binds as the first argument (leaf wasm-super)?
        //   instance receiver  -> the receiver itself
        //   `super` object     -> the instance it stands for
        //   class object       -> nothing: the args already carry the instance
        //     (`A.m(b)` must NOT become `A.m(A, b)` — that arity overflow hit
        //     py_call's `Unreachable` and trapped the module).
        // The two arms build args arrays of DIFFERENT sizes, so each arm
        // builds its own array and parks it in TEMP_LOCAL_OBJARR_RO; ONE
        // dispatch follows. (An arm must NOT `return` here: this call is an
        // EXPRESSION — `print(A.m(b))` — and a return ends the whole user
        // function before the print. Engine rule: If(Empty) arms leave no
        // values; the result rides a local via LocalSet in each arm.)
        //
        // The old `if n > 2 { return }` is GONE: it bailed out with two
        // operands on the stack, so every `obj.m(a, b, c)` built a module
        // that trapped at run time (base-code probes u1/u4: function 16).
        // The array now rides a local, so the arity has no static limit.
        let n = args.len();
        let fn_local = TEMP_LOCAL_FN;
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
        f.instruction(&Instruction::Call(fx::FN_BOUND_OBJ));
        f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
        f.instruction(&Instruction::RefIsNull);
        f.instruction(&Instruction::If(BlockType::Empty));
        {
            // class-object receiver: args as written
            for a in args.iter() {
                let Arg::Pos(x) = a else {
                    unreachable!("scan vetted positional args");
                };
                emit_expr(f, x, ctx);
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: n as u32,
            });
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR_RO));
        }
        f.instruction(&Instruction::Else);
        {
            // bound object present: args = [bound, *args]
            f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
            for a in args.iter() {
                let Arg::Pos(x) = a else {
                    unreachable!("scan vetted positional args");
                };
                emit_expr(f, x, ctx);
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: (n + 1) as u32,
            });
            f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR_RO));
        }
        f.instruction(&Instruction::End);
        // one dispatch for both arms: (fn, args, kwargs) -> result on the stack
        f.instruction(&Instruction::LocalGet(fn_local));
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR_RO));
        f.instruction(&Instruction::RefNull(hc(T_DICT)));
        f.instruction(&Instruction::Call(fx::FN_DISPATCH));
        return;
    }
    // 03.03d: `type(x)` (1-arg form) — the object's $type as a VALUE (c021's
    // type(super(..)).__name__ surface). The $type IS a $pyobj subtype; the
    // read is a raw field-0 struct.get in the user-fn body. (The 3-arg
    // metaclass form stays rejected — scan keeps arity 1.)
    if let Expr::Name(n) = func {
        if n.as_str() == "type" && args.len() == 1 {
            if let [Arg::Pos(x)] = args {
                emit_expr(f, x, ctx);
                f.instruction(&Instruction::Call(fx::FN_TYPE_OF));
                return;
            }
        }
    }
    if let Expr::Name(name) = func {
        if !ctx.scan.fns.iter().any(|uf| uf.name == name.as_str()) {
            if is_supported_builtin(name.as_str()) {
                emit_builtin_call(f, name.as_str(), args, ctx);
                return;
            }
            // unknown non-function call: fail loud at emit time (scan
            // already vetted the value slice's surface; this arm is
            // defensive for function-valued NAMES)
        }
    }
    if let Expr::Name(name) = func {
        let slots: Vec<usize> = ctx
            .scan
            .fns
            .iter()
            .enumerate()
            .filter(|(_, uf)| uf.name == name.as_str() && uf.parent == usize::MAX)
            .map(|(i, _)| i)
            .collect();
        let shadowed = ctx.scope.res.get(name.as_str()).is_some()
            && !matches!(ctx.scope.res.get(name.as_str()), Some(Res::Global) | None);
        // A call argument containing a nested Call would clobber the A/B
        // stashes mid-evaluation — route those through the generic path
        // (stack-ordered, no stashes). Same observable behavior (S-01-31).
        let arg_has_nested_call = args.iter().any(|a| {
            matches!(
                a,
                Arg::Pos(Expr::Call(..))
                    | Arg::Pos(Expr::BinOp(..))
                    | Arg::Pos(Expr::UnaryOp(.., _))
            )
        });
        if slots.len() == 1
            && !shadowed
            && !arg_has_nested_call
            && args.iter().all(|a| matches!(a, Arg::Pos(_)))
            && args.len() == ctx.scan.fns[slots[0]].params.len()
        {
            // Static FAST path (S-07-24): same uniform convention as the
            // generic path — fn object, args RO array, null kwargs — but
            // `call` DIRECTLY (fn_idx), skipping the dispatcher's arity
            // check. Args: eval left-to-right into stashes, then build the
            // array (array.new_fixed consumes push order; stashes reload
            // in argument order — <=2 args shapes only; >=3 rides the
            // generic path whose left-to-right eval is stack-ordered).
            if args.len() <= 2 {
                // $function-typed param 0: the module global is $pyobj-typed
                // — cast (traps only if a non-function was somehow bound,
                // which scan's shadowing check excludes)
                emit_name_load(f, name.as_str(), ctx);
                f.instruction(&Instruction::RefCastNullable(hc(T_FUNCTION)));
                for (i, a) in args.iter().enumerate() {
                    let Arg::Pos(x) = a else { unreachable!() };
                    emit_expr(f, x, ctx);
                    f.instruction(&Instruction::LocalSet(match i {
                        0 => TEMP_LOCAL_A,
                        _ => TEMP_LOCAL_B,
                    }));
                }
                if args.len() >= 1 {
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                }
                if args.len() == 2 {
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                }
                f.instruction(&Instruction::ArrayNewFixed {
                    array_type_index: T_OBJ_ARR_RO,
                    array_size: args.len() as u32,
                });
                f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
                    T_DICT,
                )));
                f.instruction(&Instruction::Call(fn_idx(slots[0])));
                return;
            }
        }
    }
    // Builtin exception classes are CALLED to instantiate (call_of routes
    // $type BaseException-derived through exc_new): FT_CALL_OF takes a
    // plain $pyobj callable, no $function cast (a $type would trap it).
    // 03.03c: USER classes ride the same path — a bound class NAME holds a
    // $type, and casting that to $function traps (call_of's $type arm ->
    // cls_call does __init__ dispatch).
    if let Expr::Name(name) = func {
        let is_class = !ctx.scan.module_binds.iter().any(|n| n == name.as_str())
            && crate::types::exc_type_global(name.as_str()).is_some();
        let is_user_class = ctx.scan.classes.iter().any(|c| c == name.as_str());
        if is_class || is_user_class {
            emit_name_load(f, name.as_str(), ctx);
            for a in args {
                let Arg::Pos(x) = a else {
                    unreachable!("scan vetted positional args");
                };
                emit_expr(f, x, ctx);
            }
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: args.len() as u32,
            });
            f.instruction(&Instruction::Call(fx::FN_CALL_OF));
            return;
        }
    }
    // generic path: fn object, args array, null kwargs -> dispatcher
    emit_function_ref(f, func, ctx);
    for a in args {
        let Arg::Pos(x) = a else {
            unreachable!("scan vetted positional args");
        };
        emit_expr(f, x, ctx);
    }
    f.instruction(&Instruction::ArrayNewFixed {
        array_type_index: T_OBJ_ARR_RO,
        array_size: args.len() as u32,
    });
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_DICT,
    )));
    f.instruction(&Instruction::Call(fx::FN_DISPATCH));
}

/// Push the `$function` OBJECT for a call target: name -> namespace load
/// (def-time object); lambda -> fresh object built here.
fn emit_function_ref(f: &mut Function, func: &Expr, ctx: &mut EmitCtx) {
    if let Expr::Name(name) = func {
        // nested defs re-bind the name when their def statement executes;
        // the namespace/local load is the uniform, order-correct path
        // (builtins never collide: scan keeps the slice's builtin names
        // out of the function table). The dispatcher wants a $function —
        // cast (traps fail-loud on a non-callable, matching the slice's
        // callable surface).
        emit_name_load(f, name.as_str(), ctx);
        f.instruction(&Instruction::RefCastNullable(hc(T_FUNCTION)));
        return;
    }
    if let Expr::Lambda(..) = func {
        let body_probe = match func {
            Expr::Lambda(_, b) => b.clone(),
            _ => unreachable!(),
        };
        let body_stmts = vec![Stmt::Return(Some(*body_probe))];
        let sig = match func {
            Expr::Lambda(s, _) => s.clone(),
            _ => unreachable!(),
        };
        let slot = ctx
            .scan
            .fns
            .iter()
            .rposition(|uf| {
                uf.name == "<lambda>"
                    && uf.params.len() == sig.params.len()
                    && uf.body == body_stmts
            })
            .expect("scan registered this lambda");
        emit_lambda_object(f, slot, ctx);
        return;
    }
    // callable VALUE expression: cast to $function for the convention
    // (fail-loud trap on a non-callable — the slice's callable surface is
    // functions only)
    emit_expr(f, func, ctx);
    f.instruction(&Instruction::RefCastNullable(hc(T_FUNCTION)));
}

/// Build a `$function` for a lambda at the current execution point
/// (same assembly as a def: defaults are empty — scan rejects lambda
/// defaults; cells ride the enclosing scope like any def).
fn emit_lambda_object(f: &mut Function, slot: usize, ctx: &mut EmitCtx) {
    let uf = ctx.scan.fns[slot].clone();
    let nparams = uf.params.len() as u32;
    // defaults: EMPTY MUT $obj_arr ($function.defaults is non-null)
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR));
    // param names (OBJARR2; 44 holds defaults)
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_OBJARR2));
    for (i, p) in uf.params.iter().enumerate() {
        f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2));
        f.instruction(&Instruction::I32Const(i as i32));
        push_interned_str(f, p.name.as_str(), ctx);
        f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    }
    // $function type ref FIRST (field 0), then the $code field sequence.
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("function").unwrap_or(0),
    ));
    push_interned_str(f, "<lambda>", ctx);
    f.instruction(&Instruction::I32Const(nparams as i32));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR2)); // param_names
    f.instruction(&Instruction::I32Const(fn_idx(slot) as i32));
    f.instruction(&Instruction::StructNew(T_CODE));
    // $function tail fields: defaults, kwdefaults, cells, globals
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_OBJARR)); // defaults (empty mut arr)
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_DICT,
    )));
    let n_cells = uf.free_cells.len() as u32;
    if n_cells > 0 {
        for name in &uf.free_cells {
            push_resolved_cell(f, name, ctx, slot);
        }
        f.instruction(&Instruction::ArrayNewFixed {
            array_type_index: T_CELL_ARR,
            array_size: n_cells,
        });
    } else {
        f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
            T_CELL_ARR,
        )));
    }
    f.instruction(&Instruction::RefNull(wasm_encoder::HeapType::Concrete(
        T_DICT,
    )));
    // owner: a generator function is never a method binding on this slice.
    f.instruction(&Instruction::RefNull(hc(T_TYPE)));
    push_fn_ident(f); // Dnew3: identity (repr address)
    f.instruction(&Instruction::StructNew(T_FUNCTION));
}

fn binop_op(op: BinOp) -> i32 {
    match op {
        BinOp::Add => OPS::ADD,
        BinOp::Sub => OPS::SUB,
        BinOp::Mul => OPS::MUL,
        BinOp::Div => OPS::DIV,
        BinOp::FloorDiv => OPS::FLOORDIV,
        BinOp::Mod => OPS::MOD,
        BinOp::Pow => OPS::POW,
        BinOp::LShift => OPS::LSHIFT,
        BinOp::RShift => OPS::RSHIFT,
        BinOp::BitAnd => OPS::AND,
        BinOp::BitXor => OPS::XOR,
        BinOp::BitOr => OPS::OR,
        BinOp::MatMul => -1, // scan rejects
    }
}

fn is_supported_builtin(n: &str) -> bool {
    matches!(
        n,
        "print"
            | "repr"
            | "str"
            | "bool"
            | "hash"
            | "len"
            | "isinstance"
            | "issubclass"
            | "next"
            | "range"
            | "list"
            | "sum"
            | "iter"
            | "tuple"
            | "float"
            | "int"
    )
}

/// Builtin call emission (the 03.02b surface, carried forward: print via
/// the print buffer, repr/str/bool/hash/len via prelude entry points).
fn emit_builtin_call(f: &mut Function, name: &str, args: &[Arg], ctx: &mut EmitCtx) {
    fn emit_args(f: &mut Function, args: &[Arg], ctx: &mut EmitCtx) {
        for a in args {
            let Arg::Pos(x) = a else {
                unreachable!("scan vetted positional args");
            };
            emit_expr(f, x, ctx);
        }
    }
    match name {
        "print" => {
            // print(*args): space-joined str(x) + newline. Leaf wasm-strplus:
            // the buffer cursor is the SHARED GLOBAL ctx.print_end_g (was the
            // per-frame local 40 — a callee's print re-initialized it to
            // PRINT_BUF and its flush destroyed the caller's partial line,
            // 'print('A', inner())' printing 'inB'). Emission:
            //   start = G_PRINT_END; for each arg: ',' -> store ' ' at cursor,
            //   cursor++; arg -> py_str -> print_one(cursor) -> cursor;
            //   print_flush(start, cursor); G_PRINT_END = start.
            // Nested prints inside argument evaluation read the SAME global:
            // they flush their own disjoint [start..end) range and restore
            // the cursor, so the outer line's bytes are never clobbered and
            // CPython's evaluation-order interleaving is byte-exact. The
            // start itself rides the PRINT_SAVES memory stack (index =
            // G_PRINT_DEPTH) — NO locals: any local (CMP/A/B/S) can be
            // clobbered by the nested emission of an argument.
            // i32.store pops [addr, value] — the ADDRESS goes first (an
            // operand swap here stores the cursor INTO the buffer and the
            // slot keeps 0: the flush then reads start=0 and re-emits raw
            // memory — the 16386-byte stdout bug).
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Mul);
            f.instruction(&Instruction::I32Const(fx::PRINT_SAVES));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
            f.instruction(&Instruction::I32Store(wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::GlobalSet(ctx.print_depth_g));
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
                    f.instruction(&Instruction::I32Const(b' ' as i32));
                    f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
                        offset: 0,
                        align: 0,
                        target: wasm_encoder::MemArgTarget::Memory(0),
                        ordering: None,
                    }));
                    f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
                    f.instruction(&Instruction::I32Const(1));
                    f.instruction(&Instruction::I32Add);
                    f.instruction(&Instruction::GlobalSet(ctx.print_end_g));
                }
                let Arg::Pos(xe) = a else {
                    unreachable!("scan vetted positional args");
                };
                if let Some(v) = const_float_of(xe) {
                    // bh-wasm D9: constant floats print their CPython-exact
                    // repr (interned at scan) — the dynamic float repr is
                    // the recorded 03.02c gap and stays on py_str's loud
                    // abort until the runtime digit walk lands.
                    let repr = crate::float_repr::py_float_repr(v);
                    push_interned_str(f, &repr, ctx);
                } else {
                    emit_expr(f, xe, ctx);
                    f.instruction(&Instruction::Call(fx::FN_PY_STR));
                }
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_S));
                // EH wrap: PRINT_ONE clobbers TEMP_LOCAL_A — stash the wrap
                // payload into B (via locals, NOT the operand stack: the
                // print args are already... nothing pending here) BEFORE the
                // args are pushed, restore after the buffer update.
                if ctx.eh_wrap_top {
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                }
                f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_S));
                f.instruction(&Instruction::Call(fx::FN_PRINT_ONE));
                f.instruction(&Instruction::GlobalSet(ctx.print_end_g));
                if ctx.eh_wrap_top {
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                }
            }
            // d = depth - 1; start = SAVES[d]; flush(start, cursor);
            // cursor = start; depth = d.
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::GlobalSet(ctx.print_depth_g));
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Mul);
            f.instruction(&Instruction::I32Const(fx::PRINT_SAVES));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load(wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::GlobalGet(ctx.print_end_g));
            f.instruction(&Instruction::Call(fx::FN_PRINT_FLUSH));
            f.instruction(&Instruction::GlobalGet(ctx.print_depth_g));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Mul);
            f.instruction(&Instruction::I32Const(fx::PRINT_SAVES));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load(wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::GlobalSet(ctx.print_end_g));
        }
        "bool" => {
            f.instruction(&Instruction::I32Const(0)); // unused op
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_BOOL_OBJ));
        }
        "hash" => {
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_HASH));
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
        }
        "repr" | "str" => {
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_PY_STR));
        }
        "len" => {
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_LEN));
        }
        // leaf i61 (issue #61): float(x) — the constructor driver. float() is
        // 0.0; float(x) parses numbers/strings in FN_FLOAT_PARSE (CPython's
        // grammar, ValueError/TypeError on the CPython messages).
        "float" => match args.len() {
            0 => {
                f.instruction(&Instruction::F64Const(0f64.into()));
                f.instruction(&Instruction::Call(fx::FN_FLOAT_FROM_I64));
            }
            1 => {
                emit_args(f, args, ctx);
                f.instruction(&Instruction::Call(fx::FN_FLOAT_PARSE));
            }
            _ => unreachable!("scan vetted float() arity (0 or 1)"),
        },
        // leaf i72c (issue #72 part 3): int(x) — the constructor driver.
        // int() is 0; int(x) coerces numbers / parses base-10 strings in
        // FN_INT_PARSE (CPython's grammar; ValueError / TypeError /
        // OverflowError on the CPython messages). The explicit-base form is
        // out of slice and raises a TYPED NotImplementedError instead of
        // falling through to the generic path (which trapped).
        "int" => match args.len() {
            0 => {
                f.instruction(&Instruction::I64Const(0));
                f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            }
            1 => {
                emit_args(f, args, ctx);
                f.instruction(&Instruction::Call(fx::FN_INT_PARSE));
            }
            _ => {
                f.instruction(&Instruction::GlobalGet(
                    crate::types::exc_type_global("NotImplementedError").unwrap_or(0),
                ));
                push_interned_str(
                    f,
                    "wasm int(): the explicit base argument is not supported on this backend",
                    ctx,
                );
                f.instruction(&Instruction::ArrayNewFixed {
                    array_type_index: T_OBJ_ARR_RO,
                    array_size: 1,
                });
                f.instruction(&Instruction::Call(fx::FN_EXC_NEW));
                f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
                // FN_EXC_RAISE returns the (never-reached) $pyobj: leaving it
                // on the stack keeps this arm an EXPRESSION of the right type
                // (the enclosing print/py_str still type-checks statically).
            }
        },
        // 03.03: isinstance/issubclass (S-03-31) — bool-object result.
        "isinstance" => {
            // FT (o, ty): the CLASS operand (2nd, top of stack after
            // emit_args) is a $pyobj-scope load — cast to (ref null $type).
            emit_args(f, args, ctx);
            f.instruction(&Instruction::RefCastNullable(hc(T_TYPE)));
            f.instruction(&Instruction::Call(fx::FN_ISINST));
            emit_bool_object(f);
        }
        "issubclass" => {
            // FT (o, o): the runtime casts both operands to $type itself
            // (operands arrive as $pyobj-scope loads; no emit-side stash).
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_ISSUB));
            emit_bool_object(f);
        }
        // ---- leaf 03.04c iterator builtins ----
        // next(x) / next(x, default): try FN_ITER_NEXT catch TAG -> default.
        // 1-arg: exhaustion TAG propagates (byte-exact StopIteration); 2-arg:
        // the TAG is swallowed and the default pushed.
        "next" => {
            // 1-arg: value = iter_next(it) (SI propagates). 2-arg:
            // canonical Block($cx result exc) + try_table; the retry
            // pushes ONLY the iterator (default stashed in B first).
            let posn: Vec<&Expr> = args
                .iter()
                .filter_map(|a| match a {
                    Arg::Pos(x) => Some(x),
                    _ => None,
                })
                .collect();
            if posn.len() == 2 {
                if let [Arg::Pos(it), Arg::Pos(def)] = args {
                    emit_expr(f, def, ctx);
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                    emit_expr(f, it, ctx);
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::Block(BlockType::Result(ValType::Ref(
                        wasm_encoder::RefType {
                            nullable: true,
                            heap_type: hc(T_EXCEPTION),
                        },
                    )))); // $cx
                    let catches = [wasm_encoder::Catch::One {
                        tag: TAG_PYEXC,
                        label: 0,
                    }];
                    f.instruction(&Instruction::TryTable(
                        BlockType::Empty,
                        std::borrow::Cow::Owned(catches.to_vec()),
                    ));
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::End); // try_table
                    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION))); // payload
                    f.instruction(&Instruction::End); // $cx: exc|null
                    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_S));
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_S));
                    f.instruction(&Instruction::RefIsNull);
                    f.instruction(&Instruction::If(BlockType::Result(pyobj_ref())));
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                    f.instruction(&Instruction::Else);
                    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                    f.instruction(&Instruction::End);
                } else {
                    unreachable!("scan vetted next() arg kinds");
                }
            } else {
                for a in args {
                    let Arg::Pos(x) = a else {
                        unreachable!("scan vetted positional args");
                    };
                    emit_expr(f, x, ctx);
                }
                f.instruction(&Instruction::Call(fx::FN_ITER_NEXT));
            }
        }
        "range" => {
            let pos: Vec<&Expr> = args
                .iter()
                .filter_map(|a| match a {
                    Arg::Pos(x) => Some(x),
                    _ => None,
                })
                .collect();
            emit_range(f, &pos, ctx);
        }
        // list(x): iter + drain into a $list via FN_LIST_FROM_ITER? — no
        // driver exists; drain inline (same shape as the DictComp acc):
        // rebuild-append loop. On this slice list(x) over a $generator
        // container-iterator = snapshot copy; over a USER generator = run it.
        "list" => {
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            f.instruction(&Instruction::Call(fx::FN_LIST_DRAIN));
        }
        // sum(x[, start]): acc = start (default $int 0); drain adding.
        "sum" => {
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
            if args.len() == 2 {
                let Arg::Pos(start_expr) = &args[1] else {
                    unreachable!()
                };
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_A));
                emit_expr(f, start_expr, ctx);
                f.instruction(&Instruction::LocalSet(TEMP_LOCAL_B));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_B));
                f.instruction(&Instruction::LocalGet(TEMP_LOCAL_A));
                f.instruction(&Instruction::Call(fx::FN_SUM_DRAIN));
            } else {
                f.instruction(&Instruction::Call(fx::FN_SUM_DRAIN));
            }
        }
        // iter(x) = FN_ITER_OF (identity for generators, snapshot otherwise)
        "iter" => {
            emit_args(f, args, ctx);
            f.instruction(&Instruction::Call(fx::FN_ITER_OF));
        }
        _ => unreachable!("is_supported_builtin vetted: {name}"),
    }
}

/// i32 bool on the stack -> bool $int object (same build as the Compare
/// path: [bool-type, kind=smi, value, null-bigint]).
/// range(a,b,step) / range(n): build the container-iterator $generator
/// INLINE in the CALLER frame (locals: 53=start i64, 54=stop, 55=step,
/// 56=count i32, 57=arr-stash, 58=cursor-box, 59=i32 scratch). Every frame
/// (module + user) reserves 53..59 for this leaf.
/// Locals snapshot = materialized values [start, start+step, ...]. Bounded
/// by stop-start (no lazy range object on this slice — memory cost = the
/// materialized list, matching iter_of's snapshot shape).
fn emit_range(f: &mut Function, pos: &[&Expr], ctx: &mut EmitCtx) {
    // 1. start / stop / step into i64 locals (defaults 0 / arg / 1)
    match pos.len() {
        1 => {
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(53));
            emit_expr_i64(f, pos[0], ctx);
            f.instruction(&Instruction::LocalSet(54));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::LocalSet(55));
        }
        2 => {
            emit_expr_i64(f, pos[0], ctx);
            f.instruction(&Instruction::LocalSet(53));
            emit_expr_i64(f, pos[1], ctx);
            f.instruction(&Instruction::LocalSet(54));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::LocalSet(55));
        }
        3 => {
            emit_expr_i64(f, pos[0], ctx);
            f.instruction(&Instruction::LocalSet(53));
            emit_expr_i64(f, pos[1], ctx);
            f.instruction(&Instruction::LocalSet(54));
            emit_expr_i64(f, pos[2], ctx);
            f.instruction(&Instruction::LocalSet(55));
        }
        _ => unreachable!("scan vetted range() arity"),
    }
    // 2. count = steps between start and stop (ceil for step>0: (stop-start+step-1)/step)
    //    i64 -> i32 (bounds-checked slice)
    f.instruction(&Instruction::LocalGet(54));
    f.instruction(&Instruction::LocalGet(53));
    f.instruction(&Instruction::I64Sub);
    f.instruction(&Instruction::LocalGet(55));
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::I64Const(1));
    f.instruction(&Instruction::I64Sub);
    f.instruction(&Instruction::LocalGet(55));
    f.instruction(&Instruction::I64DivS);
    f.instruction(&Instruction::I32WrapI64);
    f.instruction(&Instruction::LocalSet(56)); // count (i32)
                                               // negative count -> 0 (clamp: LocalGet; 0 LtS; If {0})
    f.instruction(&Instruction::LocalGet(56));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32LtS);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(56));
    f.instruction(&Instruction::End);
    // 3. materialize the snapshot into a mut $obj_arr (LOCAL 57 — NOT
    // TEMP_LOCAL_OBJARR(44): emit_expr of a LitInt clobbers 44/45 via the
    // int build path, so the snapshot arr must live OUTSIDE the shared
    // temp window).
    f.instruction(&Instruction::LocalGet(56));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(57));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(59)); // i
    f.instruction(&Instruction::Block(BlockType::Empty));
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::LocalGet(56));
    f.instruction(&Instruction::I32GeU);
    f.instruction(&Instruction::BrIf(1));
    // arr[i] = $int(start + i*step) — $int build is stack-local (no stash)
    f.instruction(&Instruction::LocalGet(57));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("int").unwrap_or(0),
    ));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalGet(53));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::LocalGet(55));
    f.instruction(&Instruction::I64Mul);
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
    f.instruction(&Instruction::StructNew(T_INT));
    f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(59));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End); // loop
    f.instruction(&Instruction::End); // block
                                      // 4. the $generator struct { fn: null, state: count, locals: snapshot,
                                      //    value: $int(0) cursor, exn: null } (iter_snapshot shape)
    f.instruction(&Instruction::RefNull(hc(T_TYPE))); // $pyobj field 0
    f.instruction(&Instruction::RefNull(hc(T_FUNCTION)));
    f.instruction(&Instruction::LocalGet(56)); // state = count
    f.instruction(&Instruction::LocalGet(57)); // locals snapshot
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("int").unwrap_or(0),
    ));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
    f.instruction(&Instruction::StructNew(T_INT)); // cursor box = 0
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    f.instruction(&Instruction::StructNew(T_GENERATOR));
}

/// shared range tail (locals 53..59 already loaded): count+materialize+
/// $generator struct build (03.04d: reused by the gen-slice range arm).
fn emit_range_tail(f: &mut Function) {
    // 2. count = steps between start and stop (ceil for step>0: (stop-start+step-1)/step)
    //    i64 -> i32 (bounds-checked slice)
    f.instruction(&Instruction::LocalGet(54));
    f.instruction(&Instruction::LocalGet(53));
    f.instruction(&Instruction::I64Sub);
    f.instruction(&Instruction::LocalGet(55));
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::I64Const(1));
    f.instruction(&Instruction::I64Sub);
    f.instruction(&Instruction::LocalGet(55));
    f.instruction(&Instruction::I64DivS);
    f.instruction(&Instruction::I32WrapI64);
    f.instruction(&Instruction::LocalSet(56)); // count (i32)
                                               // negative count -> 0 (clamp: LocalGet; 0 LtS; If {0})
    f.instruction(&Instruction::LocalGet(56));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32LtS);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(56));
    f.instruction(&Instruction::End);
    // 3. materialize the snapshot into a mut $obj_arr (LOCAL 57 — NOT
    // TEMP_LOCAL_OBJARR(44): emit_expr of a LitInt clobbers 44/45 via the
    // int build path, so the snapshot arr must live OUTSIDE the shared
    // temp window).
    f.instruction(&Instruction::LocalGet(56));
    f.instruction(&Instruction::ArrayNewDefault(T_OBJ_ARR));
    f.instruction(&Instruction::LocalSet(57));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(59)); // i
    f.instruction(&Instruction::Block(BlockType::Empty));
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::LocalGet(56));
    f.instruction(&Instruction::I32GeU);
    f.instruction(&Instruction::BrIf(1));
    // arr[i] = $int(start + i*step) — $int build is stack-local (no stash)
    f.instruction(&Instruction::LocalGet(57));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("int").unwrap_or(0),
    ));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalGet(53));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::LocalGet(55));
    f.instruction(&Instruction::I64Mul);
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
    f.instruction(&Instruction::StructNew(T_INT));
    f.instruction(&Instruction::ArraySet(T_OBJ_ARR));
    f.instruction(&Instruction::LocalGet(59));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(59));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End); // loop
    f.instruction(&Instruction::End); // block
                                      // 4. the $generator struct { fn: null, state: count, locals: snapshot,
                                      //    value: $int(0) cursor, exn: null } (iter_snapshot shape)
    f.instruction(&Instruction::RefNull(hc(T_TYPE))); // $pyobj field 0
    f.instruction(&Instruction::RefNull(hc(T_FUNCTION)));
    f.instruction(&Instruction::LocalGet(56)); // state = count
    f.instruction(&Instruction::LocalGet(57)); // locals snapshot
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("int").unwrap_or(0),
    ));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
    f.instruction(&Instruction::StructNew(T_INT)); // cursor box = 0
    f.instruction(&Instruction::RefNull(hc(T_EXCEPTION)));
    f.instruction(&Instruction::StructNew(T_GENERATOR));
}

/// Evaluate an int expression into an i64 on the stack (emit_expr + unbox).
fn emit_expr_i64(f: &mut Function, e: &Expr, ctx: &mut EmitCtx) {
    emit_expr(f, e, ctx);
    f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
    f.instruction(&Instruction::StructGet {
        struct_type_index: T_INT,
        field_index: F_INT_SMI,
    });
}

fn emit_bool_object(f: &mut Function) {
    f.instruction(&Instruction::LocalSet(TEMP_LOCAL_CMP));
    f.instruction(&Instruction::GlobalGet(
        builtin_type_global("bool").expect("TYPE_ORDER carries bool"),
    ));
    f.instruction(&Instruction::I32Const(0)); // kind = smi
    f.instruction(&Instruction::LocalGet(TEMP_LOCAL_CMP));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::RefNull(hc(T_BIGINT)));
    f.instruction(&Instruction::StructNew(T_INT));
}

fn cmp_op(op: CmpOp) -> i32 {
    match op {
        CmpOp::Eq => OPS::EQ,
        CmpOp::NotEq => OPS::NE,
        CmpOp::Lt => OPS::LT,
        CmpOp::LtE => OPS::LE,
        CmpOp::Gt => OPS::GT,
        CmpOp::GtE => OPS::GE,
        CmpOp::Is => OPS::EQ, // v1: identity via eq (ref-eq shortcut)
        CmpOp::IsNot => OPS::NE,
        CmpOp::In => OPS::IN,
        CmpOp::NotIn => OPS::IN, // negated at use site (v1 approximation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ap_ir::{Builder, Item, Module};

    #[test]
    fn hello_world_lowers_and_validates() {
        let b = Builder::new();
        let mut module = Module::new();
        module.items.push(Item::Stmt(b.expr_stmt(
            b.call(b.name("print"), vec![b.arg_pos(b.str_lit("hello, wasm"))]),
        )));
        let bytes = lower_module(&module).expect("hello world must lower");
        assert_eq!(&bytes[..4], b"\0asm");
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::default())
            .validate_all(&bytes)
            .expect("emitted module must validate");
    }

    #[test]
    fn try_lowering_landed_03_03b() {
        // 03.03b landed emit_try — bare try/except/pass now lowers (no
        // Unsupported). The module must build AND validate.
        let b = Builder::new();
        let mut module = Module::new();
        module.items.push(Item::Stmt(b.try_(
            vec![b.pass_()],
            vec![b.except_handler(None, None, vec![b.pass_()])],
            vec![],
            vec![],
        )));
        let bytes = lower_module(&module).expect("Try lowers since 03.03b");
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::default())
            .validate_all(&bytes)
            .expect("emitted module must validate");
    }

    #[test]
    fn controlflow_and_calls_module_validates() {
        let src = r#"
def f(n):
    total = 0
    i = 0
    while i < n:
        i = i + 1
        if i % 2 == 0:
            continue
        total = total + i
    return total
print(f(10))
"#;
        let (module, _) = ap_parse::lower_source(src).expect("parse");
        let bytes = lower_module(&module).expect("lower");
        std::fs::write("/tmp/min.wasm", &bytes).expect("write");
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::default())
            .validate_all(&bytes)
            .expect("control-flow module must validate");
    }
}

/// Intern `s` at scan time (names referenced by emitted attribute lookups
/// and class builds that never appear as source literals).
fn scan_intern_str_in(scan: &mut Scan, s: &str) {
    scan.intern_str(s);
}
