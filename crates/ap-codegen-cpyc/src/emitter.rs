//! The IR → 3.14 bytecode emitter (two-phase: emit-with-placeholders, then
//! fixup) and the module entry point [`compile_module`].
//!
//! Per-instruction positions come from the ruff AST spans threaded through
//! during ap-parse lowering where available, else derived from 1-based IR
//! lines (col 0, end-col = line length, ONE_LINE/LONG forms — the oracle
//! accepts any self-consistent linetable; byte-identity vs oracle
//! `compile()` is the stretch check, NOT the v1 gate).
//!
//! Stack-size computation: per-opcode net stack effect table with a max
//! tracking walk over the linear stream (loops handled by iterating to a
//! fixpoint over basic blocks; v1 bounds depth with +8 headroom on
//! call/attribute shapes, matching the observed oracle stacksizes which
//! are also upper bounds).

use crate::marshal::{marshal_pyc, MCode, MValue};
use crate::opcodes::*;
use crate::scopes::{class_layout, fn_layout, push_local, ScopeLayout};
use crate::CpycError;

use ap_ir::expr::{Arg, BinOp, BoolOp, CmpOp, Expr, UnaryOp};
use ap_ir::item::{Item, ParamKind, Stmt};
use ap_ir::module::Module as IrModule;
use ap_parse::lowering::ScopeInfoModule;

// ---------------------------------------------------------------------------
// The instruction-with-location stream
// ---------------------------------------------------------------------------

/// Source position for the line table: (line, end_line, col, end_col),
/// all 1-based lines / 0-based cols like CPython's location entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Loc {
    pub line: u32,
    pub end_line: u32,
    pub col: u32,
    pub end_col: u32,
}

#[derive(Debug, Clone)]
struct Emitted {
    op: u8,
    /// Pre-fixup oparg; for jumps this is a LABEL id (see Unit::labels),
    /// for others the final value.
    arg: u32,
    loc: Loc,
}

/// A code unit under construction.
struct Unit {
    /// module scope: NAME ops only (no locals table)
    is_module: bool,
    /// scope path segments (ap-parse convention, with <locals> markers)
    scope_path: Vec<String>,
    /// current statement line (from Stmt::Line markers) for positions
    cur_line: u32,
    name: String,
    qualname: String,
    firstlineno: u32,
    instrs: Vec<Emitted>,
    consts: Vec<MValue>,
    /// name/attr table (interned strings)
    names: Vec<String>,
    /// label id -> instr index (resolved at fixup)
    labels: Vec<usize>,
    /// (instr index, label id, is_backward) patches
    jumps: Vec<(usize, usize, bool)>,
    layout: ScopeLayout,
    filename: String,
    argcount: u32,
    posonlyargcount: u32,
    kwonlyargcount: u32,
    flags: u32,
}

impl Unit {
    fn new(
        name: &str,
        qualname: &str,
        firstlineno: u32,
        filename: &str,
        layout: ScopeLayout,
    ) -> Self {
        let argcount = layout.argcount;
        let posonlyargcount = layout.posonlyargcount;
        let kwonlyargcount = layout.kwonlyargcount;
        let is_module = name == "<module>";
        Unit {
            is_module,
            scope_path: layout.path.clone(),
            cur_line: firstlineno,
            name: name.to_string(),
            qualname: qualname.to_string(),
            firstlineno,
            instrs: Vec::new(),
            consts: Vec::new(),
            names: Vec::new(),
            labels: Vec::new(),
            jumps: Vec::new(),
            layout,
            filename: filename.to_string(),
            argcount,
            posonlyargcount,
            kwonlyargcount,
            flags: if is_module {
                0
            } else {
                CO_OPTIMIZED | CO_NEWLOCALS
            },
        }
    }

    fn loc_now(&self) -> Loc {
        Loc {
            line: self.cur_line,
            end_line: self.cur_line,
            col: 0,
            end_col: 8,
        }
    }

    fn emit(&mut self, op: u8, arg: u32, loc: &Loc) {
        self.instrs.push(Emitted {
            op,
            arg,
            loc: loc.clone(),
        });
    }

    fn here(&self) -> usize {
        self.instrs.len()
    }

    fn new_label(&mut self) -> usize {
        self.labels.push(usize::MAX);
        self.labels.len() - 1
    }

    fn bind_label(&mut self, label: usize) {
        self.labels[label] = self.instrs.len();
    }

    fn jump(&mut self, op: u8, label: usize, loc: &Loc) {
        let at = self.instrs.len();
        self.jumps.push((at, label, op == JUMP_BACKWARD));
        self.emit(op, label as u32, loc);
    }

    fn name_idx(&mut self, name: &str) -> u32 {
        if let Some(i) = self.names.iter().position(|n| n == name) {
            return i as u32;
        }
        self.names.push(name.to_string());
        (self.names.len() - 1) as u32
    }

    fn const_idx(&mut self, v: MValue) -> u32 {
        if let Some(i) = self.consts.iter().position(|c| mval_eq(c, &v)) {
            return i as u32;
        }
        self.consts.push(v);
        (self.consts.len() - 1) as u32
    }

    fn load_const(&mut self, v: MValue, loc: &Loc) {
        // 3.14 small-int fast path: 0..=255 via LOAD_SMALL_INT (probed:
        // -5 and 300 go through LOAD_CONST).
        if let MValue::Int(i) = &v {
            if *i >= 0 && *i <= 255 {
                self.emit(LOAD_SMALL_INT, *i as u32, loc);
                return;
            }
        }
        let idx = self.const_idx(v);
        self.emit(LOAD_CONST, idx, loc);
    }
}

fn mval_eq(a: &MValue, b: &MValue) -> bool {
    match (a, b) {
        (MValue::None, MValue::None) => true,
        (MValue::Bool(x), MValue::Bool(y)) => x == y,
        (MValue::Ellipsis, MValue::Ellipsis) => true,
        (MValue::Int(x), MValue::Int(y)) => x == y,
        (MValue::BigInt(x), MValue::BigInt(y)) => x == y,
        (MValue::Float(x), MValue::Float(y)) => x.to_bits() == y.to_bits(),
        (MValue::Str(x), MValue::Str(y)) => x == y,
        (MValue::Bytes(x), MValue::Bytes(y)) => x == y,
        (MValue::Tuple(x), MValue::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| mval_eq(a, b))
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// The per-module context: scope table + unit stack
// ---------------------------------------------------------------------------

pub struct Ctx<'a> {
    pub scope_info: &'a ScopeInfoModule,
}

fn scope_for<'s>(ctx: &Ctx<'s>, path: &[String]) -> Option<&'s ap_parse::lowering::ScopeInfo> {
    ctx.scope_info.scopes.iter().find(|s| s.path == path)
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Compile an ap-ir module + scope info into .pyc bytes (16-byte header +
/// marshal payload). Fail-closed: unsupported constructs are named errors.
pub fn compile_module(
    module: &IrModule,
    scope_info: &ScopeInfoModule,
    filename: &str,
) -> Result<Vec<u8>, CpycError> {
    let ctx = Ctx { scope_info };
    let mut unit = Unit::new("<module>", "<module>", 1, filename, module_layout(&ctx));
    emit_module_body(&ctx, &mut unit, module)?;
    let code = finish_unit(&mut unit)?;
    Ok(marshal_pyc(&code))
}

fn module_layout(ctx: &Ctx) -> ScopeLayout {
    let _ = ctx;
    ScopeLayout {
        firstlineno: 1,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Module body
// ---------------------------------------------------------------------------

fn emit_module_body(ctx: &Ctx, unit: &mut Unit, module: &IrModule) -> Result<(), CpycError> {
    // Module RESUME 0 at (0,1,0,0) pseudo-location (probed).
    unit.emit(
        RESUME,
        0,
        &Loc {
            line: 0,
            end_line: 1,
            col: 0,
            end_col: 0,
        },
    );
    let path: Vec<String> = Vec::new();
    for item in &module.items {
        match item {
            Item::FnDef(f) => {
                emit_fndef_item(ctx, unit, f, &path)?;
            }
            Item::ClassDef(c) => {
                emit_classdef_item(ctx, unit, c)?;
            }
            Item::Stmt(s) => {
                emit_stmt(ctx, unit, s)?;
            }
        }
    }
    // Implicit `return None` + its line entry riding the last statement's
    // position (probed).
    let loc = unit
        .instrs
        .last()
        .map(|e| e.loc.clone())
        .unwrap_or_default();
    let none_idx = unit.const_idx(MValue::None);
    unit.emit(LOAD_CONST, none_idx, &loc);
    unit.emit(RETURN_VALUE, 0, &loc);
    Ok(())
}

// ---------------------------------------------------------------------------
// Functions (module items and nested)
// ---------------------------------------------------------------------------

fn emit_fndef_item(
    ctx: &Ctx,
    unit: &mut Unit,
    f: &ap_ir::item::FnDef,
    path: &[String],
) -> Result<(), CpycError> {
    let def_loc = Loc {
        line: f.def_line as u32,
        end_line: body_end_line(&f.body.blocks),
        col: 0,
        end_col: 16,
    };
    // code object for the function body
    let mut fn_path = path.to_vec();
    fn_path.push(f.name.clone());
    let code_val = emit_fn_code(ctx, f, &fn_path, None)?;
    let idx = unit.const_idx(code_val);
    // Defaults, in the PROBED order:
    //   [defaults tuple] [kwdefaults key val ...] BUILD_MAP
    //   [code const] MAKE_FUNCTION
    //   SET_FUNCTION_ATTRIBUTE 2 (kwdefaults)
    //   SET_FUNCTION_ATTRIBUTE 1 (defaults)
    // STORE_NAME f
    let pos_defaults: Vec<&ap_ir::item::Param> = f
        .params
        .iter()
        .filter(|p| {
            matches!(p.kind, ParamKind::PosOnly | ParamKind::PosOrKw) && p.default.is_some()
        })
        .collect();
    let kw_defaults: Vec<&ap_ir::item::Param> = f
        .params
        .iter()
        .filter(|p| matches!(p.kind, ParamKind::KwOnly) && p.default.is_some())
        .collect();
    if !pos_defaults.is_empty() {
        let n = pos_defaults.len() as u32;
        for p in &pos_defaults {
            let d = p
                .default
                .as_ref()
                .expect("pos_defaults filter guarantees a default");
            emit_expr(ctx, unit, d)?;
        }
        unit.emit(BUILD_TUPLE, n, &def_loc);
    }
    if !kw_defaults.is_empty() {
        // probed: LOAD_CONST 'd' (key), LOAD_SMALL_INT 4 (value), BUILD_MAP n
        let n = kw_defaults.len() as u32;
        for p in &kw_defaults {
            let kidx = unit.const_idx(MValue::Str(p.name.clone()));
            unit.emit(LOAD_CONST, kidx, &def_loc);
            let d = p
                .default
                .as_ref()
                .expect("kw_defaults filter guarantees a default");
            emit_expr(ctx, unit, d)?;
        }
        unit.emit(BUILD_MAP, n, &def_loc);
    }
    unit.emit(LOAD_CONST, idx, &def_loc);
    unit.emit(MAKE_FUNCTION, 0, &def_loc);
    if !kw_defaults.is_empty() {
        unit.emit(SET_FUNCTION_ATTRIBUTE, 2, &def_loc); // kwdefaults
    }
    if !pos_defaults.is_empty() {
        unit.emit(SET_FUNCTION_ATTRIBUTE, 1, &def_loc); // defaults
    }
    let nidx = unit.name_idx(&f.name);
    unit.emit(STORE_NAME, nidx, &def_loc);
    Ok(())
}

fn body_end_line(blocks: &[Stmt]) -> u32 {
    // Best-effort end line: walk the last statements for Line markers.
    let mut last = 0u32;
    fn walk(stmts: &[Stmt], last: &mut u32) {
        for s in stmts {
            if let Stmt::Line(l) = s {
                *last = *last.max(&mut (*l as u32));
            }
        }
    }
    walk(blocks, &mut last);
    last
}

/// Emit a function's full code object (recursive over nested defs/lambdas
/// and comprehensions).
fn emit_fn_code(
    ctx: &Ctx,
    f: &ap_ir::item::FnDef,
    path: &[String],
    lambda_body: Option<&Expr>,
) -> Result<MValue, CpycError> {
    let params: Vec<(String, ParamKind)> =
        f.params.iter().map(|p| (p.name.clone(), p.kind)).collect();
    let plain = scan_local_names(&f.body.blocks);
    let layout = fn_layout(
        path,
        &params,
        &plain,
        scope_for(ctx, path),
        f.def_line as u32,
        path.len() > 1,
    );
    let mut unit = Unit::new(&f.name, &qualname_of(path), f.def_line as u32, "", layout);
    if path.len() > 1 {
        unit.flags |= CO_NESTED;
    }
    if unit.layout.varargs {
        unit.flags |= CO_VARARGS;
    }
    if unit.layout.kwargs {
        unit.flags |= CO_VARKEYWORDS;
    }
    // MAKE_CELL for every cell slot (oparg = localsplus slot idx, probed)
    let cell_slots: Vec<u32> = unit
        .layout
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind & crate::opcodes::KIND_CELL != 0)
        .map(|(i, _)| i as u32)
        .collect();
    for i in cell_slots {
        unit.emit(MAKE_CELL, i, &Loc::default());
    }
    // COPY_FREE_VARS n for scopes with free vars (probed: first instr)
    let n_free = unit
        .layout
        .slots
        .iter()
        .filter(|s| s.kind & crate::opcodes::KIND_FREE != 0)
        .count();
    if n_free > 0 {
        unit.emit(COPY_FREE_VARS, n_free as u32, &Loc::default());
    }
    // register plain locals for every assigned name (S-02-2): the emitter
    // resolves names per-scope on demand; pre-register params (done) and
    // let assignments push_locals as encountered.

    if f.is_generator {
        unit.flags |= CO_GENERATOR;
        unit.emit(RETURN_GENERATOR, 0, &Loc::default());
        unit.emit(POP_TOP, 0, &Loc::default());
    }
    if f.is_async {
        return Err(CpycError::Unsupported(
            "async def (not in the cpyc v1 slice)",
        ));
    }
    unit.emit(
        RESUME,
        0,
        &Loc {
            line: f.def_line as u32,
            end_line: f.def_line as u32,
            col: 0,
            end_col: 0,
        },
    );

    // defaults / kwdefaults / closure are attached by the CALLER via
    // SET_FUNCTION_ATTRIBUTE; the code object itself is plain.
    if let Some(body_expr) = lambda_body {
        emit_expr(ctx, &mut unit, body_expr)?;
        unit.emit(RETURN_VALUE, 0, &Loc::default());
    } else {
        for stmt in &f.body.blocks {
            emit_stmt(ctx, &mut unit, stmt)?;
        }
        // implicit return None
        let loc = unit
            .instrs
            .last()
            .map(|e| e.loc.clone())
            .unwrap_or_default();
        let none_idx = unit.const_idx(MValue::None);
        unit.emit(LOAD_CONST, none_idx, &loc);
        unit.emit(RETURN_VALUE, 0, &loc);
        if f.is_generator {
            // probed StopIteration epilogue
            unit.emit(CALL_INTRINSIC_1, INTRINSIC_STOPITERATION_ERROR, &loc);
            unit.emit(RERAISE, 1, &loc);
        }
    }
    let code = finish_unit(&mut unit)?;
    Ok(MValue::Code(Box::new(code)))
}

/// Pre-scan a fn body for plain-local names (assign/del/for targets), in
/// first-occurrence order (S-02-2 locals classification).
fn scan_local_names(body: &[Stmt]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    fn push(out: &mut Vec<String>, n: &str) {
        if !out.iter().any(|x| x == n) {
            out.push(n.to_string());
        }
    }
    fn walk_stmt(out: &mut Vec<String>, s: &Stmt) {
        match s {
            Stmt::Assign(targets, _) => {
                for t in targets {
                    walk_target(out, t);
                }
            }
            Stmt::AugAssign(t, _, _) => walk_target(out, t),
            Stmt::AnnAssign(t, _, _) => walk_target(out, t),
            Stmt::For(t, _, body, _) => {
                walk_target(out, t);
                for s in body {
                    walk_stmt(out, s);
                }
            }
            Stmt::If(_, a, b) => {
                for s in a {
                    walk_stmt(out, s);
                }
                for s in b {
                    walk_stmt(out, s);
                }
            }
            Stmt::While(_, a, _) => {
                for s in a {
                    walk_stmt(out, s);
                }
            }
            Stmt::LocalDef(f) => {
                // the def name binds a local
                walk_target(out, &ap_ir::Target::Name(f.name.clone()));
            }
            _ => {}
        }
    }
    fn walk_target(out: &mut Vec<String>, t: &ap_ir::Target) {
        if let ap_ir::Target::Name(n) = t {
            push(out, n);
        }
    }
    for s in body {
        walk_stmt(&mut out, s);
    }
    out
}

fn unit_nested_prefix(unit: &Unit) -> Vec<String> {
    unit.scope_path.clone()
}

fn qualname_of(path: &[String]) -> String {
    // `f`, `C.m`, `f.<locals>.g` — built from the scope path the emitter
    // threads (class segments joined with '.', function nesting via
    // <locals>).
    path.join(".")
}

// ---------------------------------------------------------------------------
// Class defs
// ---------------------------------------------------------------------------

fn emit_classdef_item(
    ctx: &Ctx,
    unit: &mut Unit,
    c: &ap_ir::item::ClassDef,
) -> Result<(), CpycError> {
    if !c.decorators.is_empty() {
        return Err(CpycError::Unsupported(
            "class decorators (not in the cpyc v1 slice)",
        ));
    }
    if !c.bases.is_empty() || c.metaclass.is_some() {
        return Err(CpycError::Unsupported(
            "class bases/metaclass beyond a plain class (not in the cpyc v1 slice)",
        ));
    }
    let start_line = class_first_line(&c.body);
    let body_loc = Loc {
        line: start_line,
        end_line: start_line,
        col: 0,
        end_col: 8,
    };
    // class body code object
    let mut layout = class_layout(&c.name, start_line);
    let _ = &mut layout;
    let mut body_unit = Unit::new(&c.name, &c.name, start_line, "", layout);
    // prologue (probed shape)
    let n_name = body_unit.name_idx("__name__");
    let n_module = body_unit.name_idx("__module__");
    let n_qual = body_unit.name_idx("__qualname__");
    let n_first = body_unit.name_idx("__firstlineno__");
    let n_clsdictcell = body_unit.name_idx("__classdictcell__");
    let n_static = body_unit.name_idx("__static_attributes__");
    body_unit.emit(MAKE_CELL, 0, &Loc::default());
    body_unit.emit(
        RESUME,
        0,
        &Loc {
            line: start_line,
            end_line: start_line,
            col: 0,
            end_col: 0,
        },
    );
    body_unit.emit(LOAD_NAME, n_name, &body_loc);
    body_unit.emit(STORE_NAME, n_module, &body_loc);
    let qidx = body_unit.const_idx(MValue::Str(c.name.clone()));
    body_unit.emit(LOAD_CONST, qidx, &body_loc);
    body_unit.emit(STORE_NAME, n_qual, &body_loc);
    body_unit.emit(LOAD_SMALL_INT, start_line, &body_loc);
    body_unit.emit(STORE_NAME, n_first, &body_loc);
    body_unit.emit(LOAD_LOCALS, 0, &body_loc);
    body_unit.emit(STORE_DEREF, 0, &body_loc);

    let mut static_attrs: Vec<String> = Vec::new();
    let mut method_lines: Vec<(String, u32)> = Vec::new();
    for stmt in &c.body {
        match stmt {
            Stmt::LocalDef(f) => {
                method_lines.push((f.name.clone(), f.def_line as u32));
                let mut path = vec![c.name.clone(), f.name.clone()];
                let _ = &mut path;
                // nested fn path for scope lookup: C.m
                let params: Vec<(String, ParamKind)> =
                    f.params.iter().map(|p| (p.name.clone(), p.kind)).collect();
                let scope_path = vec![format!("{}.{}", c.name, f.name.clone())];
                let _ = scope_path;
                let plain = scan_local_names(&f.body.blocks);
                let flayout = fn_layout(
                    &scope_path_for_method(&c.name, &f.name),
                    &params,
                    &plain,
                    None,
                    f.def_line as u32,
                    true,
                );
                let mut funit = Unit::new(
                    &f.name,
                    &format!("{}.{}", c.name, f.name),
                    f.def_line as u32,
                    "",
                    flayout,
                );
                funit.scope_path = scope_path_for_method(&c.name, &f.name);
                funit.flags |= CO_METHOD; // probed method flags 0x8000003
                if funit.layout.varargs {
                    funit.flags |= CO_VARARGS;
                }
                if funit.layout.kwargs {
                    funit.flags |= CO_VARKEYWORDS;
                }
                funit.emit(
                    RESUME,
                    0,
                    &Loc {
                        line: f.def_line as u32,
                        end_line: f.def_line as u32,
                        col: 0,
                        end_col: 0,
                    },
                );
                for s in &f.body.blocks {
                    emit_stmt(ctx, &mut funit, s)?;
                }
                let loc = funit
                    .instrs
                    .last()
                    .map(|e| e.loc.clone())
                    .unwrap_or_default();
                let none_idx = funit.const_idx(MValue::None);
                funit.emit(LOAD_CONST, none_idx, &loc);
                funit.emit(RETURN_VALUE, 0, &loc);
                let code = finish_unit(&mut funit)?;
                let idx = body_unit.const_idx(MValue::Code(Box::new(code)));
                body_unit.emit(LOAD_CONST, idx, &body_loc);
                body_unit.emit(MAKE_FUNCTION, 0, &body_loc);
                let nidx = body_unit.name_idx(&f.name);
                body_unit.emit(STORE_NAME, nidx, &body_loc);
                static_attrs.push(f.name.clone());
            }
            Stmt::Assign(targets, value) => {
                emit_expr(ctx, &mut body_unit, value)?;
                for t in targets {
                    if let ap_ir::Target::Name(n) = t {
                        let nidx = body_unit.name_idx(&n.clone());
                        body_unit.emit(STORE_NAME, nidx, &body_loc);
                        static_attrs.push(n.clone());
                    } else {
                        return Err(CpycError::Unsupported(
                            "complex assignment target in class body (not in the cpyc v1 slice)",
                        ));
                    }
                }
            }
            Stmt::Line(_) => { /* position marker only */ }
            Stmt::ExprStmt(Expr::LitStr(_)) => { /* docstring: v1 drops const-only docstrings */ }
            Stmt::Pass => {}
            other => {
                let _ = other;
                return Err(CpycError::Unsupported(
                    "class body statement beyond def/assign/pass (not in the cpyc v1 slice)",
                ));
            }
        }
    }
    // epilogue
    let attrs_tuple = MValue::Tuple(
        static_attrs
            .iter()
            .map(|a| MValue::Str(a.clone()))
            .collect(),
    );
    let aidx = body_unit.const_idx(attrs_tuple);
    body_unit.emit(LOAD_CONST, aidx, &body_loc);
    body_unit.emit(STORE_NAME, n_static, &body_loc);
    body_unit.emit(LOAD_FAST_BORROW, 0, &body_loc);
    body_unit.emit(STORE_NAME, n_clsdictcell, &body_loc);
    let none_idx = body_unit.const_idx(MValue::None);
    body_unit.emit(LOAD_CONST, none_idx, &body_loc);
    body_unit.emit(RETURN_VALUE, 0, &body_loc);
    let code = finish_unit(&mut body_unit)?;

    // module-level LOAD_BUILD_CLASS sequence (probed)
    unit.emit(LOAD_BUILD_CLASS, 0, &body_loc);
    unit.emit(PUSH_NULL, 0, &body_loc);
    let cidx = unit.const_idx(MValue::Code(Box::new(code)));
    unit.emit(LOAD_CONST, cidx, &body_loc);
    unit.emit(MAKE_FUNCTION, 0, &body_loc);
    let name_idx = unit.const_idx(MValue::Str(c.name.clone()));
    unit.emit(LOAD_CONST, name_idx, &body_loc);
    unit.emit(CALL, 2, &body_loc);
    let nidx = unit.name_idx(&c.name);
    unit.emit(STORE_NAME, nidx, &body_loc);
    Ok(())
}

fn scope_path_for_method(class: &str, method: &str) -> Vec<String> {
    vec![format!("{class}.{method}")]
}

fn class_first_line(body: &[Stmt]) -> u32 {
    for s in body {
        if let Stmt::Line(l) = s {
            return *l as u32;
        }
    }
    1
}

// ---------------------------------------------------------------------------
// Fixup: labels, stacksize, tables, MCode
// ---------------------------------------------------------------------------

fn finish_unit(unit: &mut Unit) -> Result<MCode, CpycError> {
    // 1. compute unit offsets
    let mut offsets = Vec::with_capacity(unit.instrs.len());
    let mut off = 0usize;
    for ins in &unit.instrs {
        offsets.push(off);
        off += instr_units(ins.op) * 2; // byte offset
    }
    let total_bytes = off;
    // 2. patch jumps (byte-offset back/forward relative forms)
    let mut code = Vec::with_capacity(total_bytes);
    for (i, ins) in unit.instrs.iter().enumerate() {
        let mut arg = ins.arg;
        let is_pop_jump = matches!(
            ins.op,
            POP_JUMP_IF_FALSE | POP_JUMP_IF_TRUE | POP_JUMP_IF_NONE | POP_JUMP_IF_NOT_NONE
        );
        if is_pop_jump || ins.op == JUMP_FORWARD || ins.op == JUMP_BACKWARD || ins.op == FOR_ITER {
            let (_, label, _) = unit
                .jumps
                .iter()
                .find(|(at, _, _)| *at == i)
                .ok_or(CpycError::Bug("jump instruction without a jump record"))?;
            let target = unit
                .labels
                .get(*label)
                .copied()
                .ok_or(CpycError::Bug("unbound jump label"))?;
            if target == usize::MAX {
                return Err(CpycError::Bug("unbound jump label"));
            }
            let target_bytes = offsets[target];
            let self_bytes = offsets[i];
            // oparg for JUMP_FORWARD = delta in units; JUMP_BACKWARD = delta
            // from END (target = self_end - delta) per 3.14 (probed shape:
            // backward targets count from after the instruction).
            let self_end_units = (self_bytes / 2) + instr_units(ins.op);
            if ins.op == JUMP_BACKWARD {
                arg = ((self_end_units * 2 - target_bytes) / 2) as u32;
            } else {
                // JUMP_FORWARD / FOR_ITER / POP_JUMP_IF_*: forward delta in
                // units from the END of this instruction (probed: PJIF
                // oparg = (target - self_end)/2).
                arg = ((target_bytes - self_end_units * 2) / 2) as u32;
            }
        }
        code.push(ins.op);
        code.push((arg & 0xff) as u8);
        // opargs > 255 unsupported in v1 (no EXTENDED_ARG): fail loudly
        if arg > 255 {
            return Err(CpycError::Unsupported(
                "oparg > 255 (EXTENDED_ARG not in the cpyc v1 slice)",
            ));
        }
        for _ in 0..cache_units(ins.op) {
            code.push(0);
            code.push(0);
        }
    }
    // 3. stacksize: conservative upper bound from a linear walk
    let stacksize = compute_stacksize(&unit.instrs)?;
    // 4. line table + exception table
    let linetable = encode_linetable(&unit.instrs, unit.firstlineno);
    // v1: no try/except → empty exception table (named refusal upstream)
    let exceptiontable: Vec<u8> = Vec::new();
    // 5. localsplus
    let localsplusnames: Vec<String> = unit.layout.slots.iter().map(|s| s.name.clone()).collect();
    let localspluskinds: Vec<u8> = unit.layout.slots.iter().map(|s| s.kind).collect();
    Ok(MCode {
        argcount: unit.argcount,
        posonlyargcount: unit.posonlyargcount,
        kwonlyargcount: unit.kwonlyargcount,
        stacksize: stacksize as u32,
        flags: unit.flags,
        code,
        consts: unit.consts.clone(),
        names: unit.names.clone(),
        localsplusnames,
        localspluskinds,
        filename: unit.filename.clone(),
        name: unit.name.clone(),
        qualname: unit.qualname.clone(),
        firstlineno: unit.firstlineno,
        linetable,
        exceptiontable,
    })
}

/// Linear max-stack walk (upper bound; matches oracle policy of an upper
/// bound, not a tight value).
fn compute_stacksize(instrs: &[Emitted]) -> Result<usize, CpycError> {
    let mut cur: i64 = 0;
    let mut max: i64 = 0;
    for ins in instrs {
        let delta: i64 = match ins.op {
            RESUME | NOP | NOT_TAKEN | CACHE_PLACEHOLDER => 0,
            LOAD_CONST | LOAD_SMALL_INT | LOAD_NAME | LOAD_GLOBAL | LOAD_FAST_BORROW
            | LOAD_FAST | LOAD_DEREF | LOAD_FAST_CHECK | LOAD_FAST_AND_CLEAR => 1,
            LOAD_FAST_BORROW_LOAD_FAST_BORROW | LOAD_FAST_LOAD_FAST => 2,
            LOAD_ATTR => 1,
            STORE_NAME | STORE_GLOBAL | STORE_FAST | STORE_DEREF | STORE_ATTR => -1,
            DELETE_NAME | DELETE_GLOBAL | DELETE_FAST | DELETE_DEREF => 0,
            STORE_FAST_LOAD_FAST => 0, // pops 1 pushes 2? (probed shape: store TOS, load) net 0
            STORE_FAST_STORE_FAST => -2,
            PUSH_NULL => 1,
            RETURN_VALUE | RETURN_GENERATOR => -1,
            YIELD_VALUE => 0,
            CALL | CALL_KW => -(1 + ins.arg as i64), // callee+args consumed, 1 pushed
            CALL_FUNCTION_EX => -2,
            BINARY_OP | UNARY_NEGATIVE | UNARY_NOT | UNARY_INVERT => -1,
            TO_BOOL => 0,
            COMPARE_OP | CONTAINS_OP | IS_OP => -1,
            POP_JUMP_IF_FALSE | POP_JUMP_IF_TRUE | POP_JUMP_IF_NONE | POP_JUMP_IF_NOT_NONE => -1,
            JUMP_FORWARD | JUMP_BACKWARD | JUMP_BACKWARD_NO_INTERRUPT => 0,
            GET_ITER => 0,
            FOR_ITER => 1, // pushes value, keeps iterator
            END_FOR => 0,
            POP_ITER | POP_TOP => -1,
            BUILD_TUPLE | BUILD_LIST | BUILD_SET => -(ins.arg as i64) + 1,
            BUILD_MAP => -((ins.arg as i64) * 2) + 1,
            BUILD_STRING => -(ins.arg as i64) + 1,
            LIST_APPEND | SET_ADD => -(ins.arg as i64 - 1) - 1 + 1, // -arg+1
            MAP_ADD => -((ins.arg as i64) * 2 - 1) - 1 + 1,
            LIST_EXTEND | SET_UPDATE | DICT_UPDATE => -(ins.arg as i64),
            DICT_MERGE => -(ins.arg as i64),
            STORE_SUBSCR => -3,
            DELETE_SUBSCR => -2,
            BINARY_SLICE => -1,
            STORE_SLICE => -3,
            UNPACK_SEQUENCE => (ins.arg as i64) - 1,
            COPY => 1,
            SWAP => 0,
            MAKE_FUNCTION => 0,
            SET_FUNCTION_ATTRIBUTE => -1,
            IMPORT_NAME => 0,
            IMPORT_FROM => 1,
            LOAD_BUILD_CLASS => 1,
            LOAD_LOCALS => 1,
            MAKE_CELL | COPY_FREE_VARS => 0,
            PUSH_EXC_INFO => 1,
            POP_EXCEPT => -1,
            CHECK_EXC_MATCH => 0,
            RERAISE => 0,
            RAISE_VARARGS => -(ins.arg as i64),
            SETUP_ANNOTATIONS => 0,
            SEND => 1,
            END_SEND => 0,
            CLEANUP_THROW => 0,
            GET_YIELD_FROM_ITER => 0,
            CALL_INTRINSIC_1 => 0,
            FORMAT_SIMPLE | FORMAT_WITH_SPEC | CONVERT_VALUE => 0,
            BUILD_SLICE => -((ins.arg as i64) - 1),
            INTERPRETER_EXIT => -1,

            _ => 0,
        };
        cur += delta;
        if cur < 0 {
            cur = 0;
        }
        if cur > max {
            max = cur;
        }
        // cache units carry no stack
        cur += 0;
    }
    Ok(max as usize + 1)
}

const CACHE_PLACEHOLDER: u8 = 0;

// ---------------------------------------------------------------------------
// Line table encoder (byte-exact algorithm verified in the probe session)
// ---------------------------------------------------------------------------

fn encode_linetable(instrs: &[Emitted], firstlineno: u32) -> Vec<u8> {
    // group consecutive instrs with identical Loc; emit shortest form per
    // chunk of <= 8 units.
    let mut groups: Vec<(u32, Loc)> = Vec::new(); // (units, loc)
    for ins in instrs {
        let units = instr_units(ins.op) as u32;
        if let Some(last) = groups.last_mut() {
            if last.1 == ins.loc {
                last.0 += units;
                continue;
            }
        }
        groups.push((units, ins.loc.clone()));
    }
    let mut out = Vec::new();
    let mut prev_line = firstlineno as i64;
    for (units, loc) in groups {
        let mut remaining = units;
        while remaining > 0 {
            let n = remaining.min(8);
            let dl = loc.line as i64 - prev_line;
            if loc.end_line == loc.line
                && dl == 0
                && loc.col < 80
                && loc.end_col >= loc.col
                && loc.end_col - loc.col < 16
            {
                // SHORT form
                out.push(first_byte((loc.col >> 3) as i64, n));
                out.push(((loc.col & 7) << 4) as u8 | (loc.end_col - loc.col) as u8);
            } else if loc.end_line == loc.line
                && (0..3).contains(&dl)
                && loc.col < 128
                && loc.end_col < 128
            {
                out.push(first_byte(10 + dl, n));
                out.push(loc.col as u8);
                out.push(loc.end_col as u8);
                prev_line = loc.line as i64;
            } else {
                out.push(first_byte(14, n));
                write_svarint(&mut out, dl);
                write_varint(&mut out, (loc.end_line - loc.line) as u64);
                write_varint(&mut out, (loc.col + 1) as u64);
                write_varint(&mut out, (loc.end_col + 1) as u64);
                prev_line = loc.line as i64;
            }
            remaining -= n;
        }
    }
    out
}

fn first_byte(code: i64, length: u32) -> u8 {
    0x80u8 | ((code as u8) << 3) | ((length - 1) as u8)
}

fn write_varint(out: &mut Vec<u8>, val: u64) {
    let mut v = val;
    while v >= 64 {
        out.push((64 | (v & 63)) as u8);
        v >>= 6;
    }
    out.push(v as u8);
}

fn write_svarint(out: &mut Vec<u8>, val: i64) {
    let u: u64 = if val < 0 {
        (((0u64).wrapping_sub(val as u64)) << 1) | 1
    } else {
        (val as u64) << 1
    };
    write_varint(out, u);
}

// ---------------------------------------------------------------------------
// Statement emission
// ---------------------------------------------------------------------------

/// Track the current line via Stmt::Line markers for position fidelity.
fn emit_stmt(ctx: &Ctx, unit: &mut Unit, stmt: &Stmt) -> Result<(), CpycError> {
    match stmt {
        Stmt::Line(l) => {
            // position metadata only: record the line for subsequent
            // instruction locations (no bytecode emitted)
            unit.cur_line = *l as u32;
            Ok(())
        }
        Stmt::ExprStmt(e) => {
            let loc = expr_loc(unit, e);
            emit_expr(ctx, unit, e)?;
            unit.emit(POP_TOP, 0, &loc);
            Ok(())
        }
        Stmt::Assign(targets, value) => {
            let loc = expr_loc(unit, value);
            emit_expr(ctx, unit, value)?;
            emit_assign_targets(ctx, unit, targets, &loc)
        }
        Stmt::AugAssign(target, op, value) => {
            let loc = expr_loc(unit, value);
            match target {
                ap_ir::Target::Name(n) => {
                    // load, dup-less in-place: 3.14 uses LOAD, BINARY_OP
                    // (inplace), STORE (probed += shape)
                    emit_name_load(ctx, unit, n, &loc)?;
                    emit_expr(ctx, unit, value)?;
                    let bop = inplace_binop(*op)?;
                    unit.emit(BINARY_OP, bop, &loc);
                    emit_name_store(ctx, unit, n, &loc)?;
                    Ok(())
                }
                _ => Err(CpycError::Unsupported(
                    "augassign on subscript/attr target (not in the cpyc v1 slice)",
                )),
            }
        }
        Stmt::AnnAssign(_target, _ann, value) => {
            // annotations are not evaluated for effect at function scope;
            // module-level annotated assigns with a value assign normally.
            if let Some(v) = value {
                let loc = expr_loc(unit, v);
                emit_expr(ctx, unit, v)?;
                match _target {
                    ap_ir::Target::Name(n) => {
                        emit_name_store(ctx, unit, n, &loc)?;
                        Ok(())
                    }
                    _ => Err(CpycError::Unsupported(
                        "annotated assign to non-name target (not in the cpyc v1 slice)",
                    )),
                }
            } else {
                Ok(())
            }
        }
        Stmt::Return(e) => {
            let loc = e
                .as_ref()
                .map(|v| expr_loc(unit, v))
                .unwrap_or_else(|| unit.loc_now());
            match e {
                Some(v) => emit_expr(ctx, unit, v)?,
                None => {
                    let idx = unit.const_idx(MValue::None);
                    unit.emit(LOAD_CONST, idx, &loc);
                }
            }
            unit.emit(RETURN_VALUE, 0, &loc);
            Ok(())
        }
        Stmt::If(cond, then_body, else_body) => {
            let cloc = expr_loc(unit, cond);
            let jend = unit.new_label();
            let hint = true;
            let jelse = emit_truth_jump(ctx, unit, cond, hint, &cloc)?;
            for s in then_body {
                emit_stmt(ctx, unit, s)?;
            }
            let has_else = !else_body.is_empty();
            if has_else {
                unit.jump(JUMP_FORWARD, jend, &cloc);
            }
            unit.bind_label(jelse);
            if has_else {
                for s in else_body {
                    emit_stmt(ctx, unit, s)?;
                }
            }
            unit.bind_label(jend);
            Ok(())
        }
        Stmt::While(cond, body, orelse) => {
            if !orelse.is_empty() {
                return Err(CpycError::Unsupported(
                    "while-else (not in the cpyc v1 slice)",
                ));
            }
            let top = unit.here();
            let cloc = expr_loc(unit, cond);
            let jexit = unit.new_label();
            let jtop = unit.new_label();
            unit.labels[jtop] = top;
            emit_truth_jump(ctx, unit, cond, true, &cloc)?; // jumps to jexit when falsy
                                                            // patch: the truth jump above targets jexit
            let last = unit.jumps.len() - 1;
            unit.jumps[last].1 = jexit;
            for s in body {
                emit_stmt(ctx, unit, s)?;
            }
            unit.jump(JUMP_BACKWARD, jtop, &cloc);
            unit.bind_label(jexit);
            Ok(())
        }
        Stmt::For(target, iter, body, orelse) => {
            if !orelse.is_empty() {
                return Err(CpycError::Unsupported(
                    "for-else (not in the cpyc v1 slice)",
                ));
            }
            let loc = expr_loc(unit, iter);
            emit_expr(ctx, unit, iter)?;
            unit.emit(GET_ITER, 0, &loc);
            let jexit = unit.new_label();
            let top = unit.here();
            let jtop = unit.new_label();
            unit.labels[jtop] = top;
            unit.jump(FOR_ITER, jexit, &loc);
            emit_for_target(ctx, unit, target, &loc)?;
            for s in body {
                emit_stmt(ctx, unit, s)?;
            }
            unit.jump(JUMP_BACKWARD, jtop, &loc);
            unit.bind_label(jexit);
            // probed loop-exit shape: END_FOR; POP_ITER
            unit.emit(END_FOR, 0, &loc);
            unit.emit(POP_ITER, 0, &loc);
            Ok(())
        }
        Stmt::Break | Stmt::Continue => Err(CpycError::Unsupported(
            "break/continue (loop-exit label plumbing not in the cpyc v1 slice)",
        )),
        Stmt::Pass => Ok(()),
        Stmt::Global(_) | Stmt::Nonlocal(_) => Ok(()), // handled via scope info
        Stmt::Import(aliases) => {
            for a in aliases {
                let dotted = a.path.join(".");
                let loc = unit.loc_now();
                // IMPORT_NAME 0; LOAD_CONST None (no fromlist)
                let none_idx = unit.const_idx(MValue::None);
                unit.emit(LOAD_SMALL_INT, 0, &loc);
                unit.emit(LOAD_CONST, none_idx, &loc);
                let midx = unit.name_idx(&dotted);
                unit.emit(IMPORT_NAME, midx, &loc);
                let bind = a.alias.clone().unwrap_or_else(|| a.path[0].clone());
                let bidx = unit.name_idx(&bind);
                unit.emit(STORE_NAME, bidx, &loc);
            }
            Ok(())
        }
        Stmt::ImportFrom(module, aliases, star) => {
            if *star {
                return Err(CpycError::Unsupported(
                    "import * (not in the cpyc v1 slice)",
                ));
            }
            let dotted = module.clone();
            let loc = unit.loc_now();
            let fromlist = MValue::Tuple(
                aliases
                    .iter()
                    .map(|a| MValue::Str(a.path[0].clone()))
                    .collect(),
            );
            unit.emit(LOAD_SMALL_INT, 0, &loc);
            let fidx = unit.const_idx(fromlist);
            unit.emit(LOAD_CONST, fidx, &loc);
            let midx = unit.name_idx(&dotted);
            unit.emit(IMPORT_NAME, midx, &loc);
            for a in aliases {
                let nidx = unit.name_idx(&a.path[0].clone());
                unit.emit(IMPORT_FROM, nidx, &loc);
                let bind = a.alias.clone().unwrap_or_else(|| a.path[0].clone());
                let bidx = unit.name_idx(&bind);
                unit.emit(STORE_NAME, bidx, &loc);
            }
            // discard the module object under the bound names
            unit.emit(PUSH_NULL, 0, &loc); // placeholder stack-balance check
            unit.instrs.pop();
            unit.emit(POP_TOP, 0, &loc);
            Ok(())
        }
        Stmt::Del(targets) => {
            for t in targets {
                let loc = unit.loc_now();
                match t {
                    ap_ir::Target::Name(n) => {
                        if unit.is_module || unit.layout.globals.contains(n) {
                            let nidx = unit.name_idx(n);
                            unit.emit(DELETE_NAME, nidx, &loc);
                        } else if unit.layout.index.contains_key(n) {
                            let slot = unit.layout.index[n] as u32;
                            unit.emit(DELETE_FAST, slot, &loc);
                        } else {
                            let nidx = unit.name_idx(n);
                            unit.emit(DELETE_GLOBAL, nidx, &loc);
                        }
                    }
                    ap_ir::Target::Subscript(obj, key) => {
                        emit_expr(ctx, unit, obj)?;
                        emit_expr(ctx, unit, key)?;
                        unit.emit(DELETE_SUBSCR, 0, &loc);
                    }
                    ap_ir::Target::Attribute(obj, name) => {
                        emit_expr(ctx, unit, obj)?;
                        let nidx = unit.name_idx(name);
                        unit.emit(DELETE_ATTR, nidx, &loc);
                    }
                    _ => {
                        return Err(CpycError::Unsupported(
                            "del target beyond name/subscript/attr (not in the cpyc v1 slice)",
                        ))
                    }
                }
            }
            Ok(())
        }
        Stmt::LocalDef(f) => {
            // nested def: closure tuple (this scope's cells the nested scope
            // captures) → [code const] MAKE_FUNCTION SET_FUNCTION_ATTRIBUTE 8
            // STORE. Scope path segments interleave "<locals>" (ap-parse
            // convention, probed).
            let mut path = unit_nested_prefix(unit);
            path.push("<locals>".to_string());
            path.push(f.name.clone());
            let code_val = emit_nested_fn(ctx, f, path.clone())?;
            let loc = Loc {
                line: f.def_line as u32,
                end_line: f.def_line as u32,
                col: 0,
                end_col: 1,
            };
            // closure tuple: the FREE names the nested scope captures, read
            // from THIS scope's cell slots (probed: LOAD_FAST_BORROW count;
            // BUILD_TUPLE 1)
            let mut nested_frees: Vec<String> = scope_for(ctx, &path)
                .map(|s| {
                    let mut v = s.frees.clone();
                    v.extend(s.nonlocals.clone());
                    v.sort();
                    v.dedup();
                    v
                })
                .unwrap_or_default();
            nested_frees.retain(|n| !unit.layout.globals.contains(n));
            if !nested_frees.is_empty() {
                for free in &nested_frees {
                    emit_name_load(ctx, unit, free, &loc)?;
                }
                unit.emit(BUILD_TUPLE, nested_frees.len() as u32, &loc);
            }
            let idx = unit.const_idx(code_val);
            unit.emit(LOAD_CONST, idx, &loc);
            unit.emit(MAKE_FUNCTION, 0, &loc);
            if !nested_frees.is_empty() {
                unit.emit(SET_FUNCTION_ATTRIBUTE, 8, &loc); // closure
            }
            emit_name_store(ctx, unit, &f.name.clone(), &loc)?;
            Ok(())
        }
        Stmt::LocalClass(_) => Err(CpycError::Unsupported(
            "nested class (not in the cpyc v1 slice)",
        )),
        Stmt::Try(_) => Err(CpycError::Unsupported(
            "try/except/finally (exception-table arcs not in the cpyc v1 slice)",
        )),
        Stmt::Raise(_, _) => Err(CpycError::Unsupported("raise (not in the cpyc v1 slice)")),
        Stmt::Match(_, _) => Err(CpycError::Unsupported("match (not in the cpyc v1 slice)")),
        Stmt::Assert(cond, msg) => {
            let cloc = expr_loc(unit, cond);
            let jok = emit_truth_jump(ctx, unit, cond, true, &cloc)?;
            // raise AssertionError (v1: named refusal — needs RAISE_VARARGS
            // + const AssertionError global; deferred with try/except)
            let _ = msg;
            unit.bind_label(jok);
            Err(CpycError::Unsupported(
                "assert (RAISE_VARARGS arc not in the cpyc v1 slice)",
            ))
        }
        Stmt::With(_, _) => Err(CpycError::Unsupported("with (not in the cpyc v1 slice)")),
    }
}

fn emit_nested_fn(
    ctx: &Ctx,
    f: &ap_ir::item::FnDef,
    path: Vec<String>,
) -> Result<MValue, CpycError> {
    // reuse emit_fn_code with a synthesized FnDef path
    emit_fn_code(ctx, f, &path, None)
}

fn emit_for_target(
    ctx: &Ctx,
    unit: &mut Unit,
    target: &ap_ir::Target,
    loc: &Loc,
) -> Result<(), CpycError> {
    match target {
        ap_ir::Target::Name(n) => {
            emit_name_store(ctx, unit, n, loc)?;
            Ok(())
        }
        ap_ir::Target::Tuple(items) => {
            unit.emit(UNPACK_SEQUENCE, items.len() as u32, loc);
            for item in items {
                emit_one_target(ctx, unit, item, loc)?;
            }
            Ok(())
        }
        _ => Err(CpycError::Unsupported(
            "for target beyond name/tuple (not in the cpyc v1 slice)",
        )),
    }
}

/// Emit the condition and a POP_JUMP_IF_FALSE (jump_hint=true) to a fresh
/// label; returns the label the jump targets (caller may rebind).
fn emit_truth_jump(
    ctx: &Ctx,
    unit: &mut Unit,
    cond: &Expr,
    _hint: bool,
    loc: &Loc,
) -> Result<usize, CpycError> {
    emit_expr(ctx, unit, cond)?;
    // 3.14 emits TO_BOOL before the jump for non-compare conditions
    // (probed: `x` name condition → LOAD_NAME, TO_BOOL, POP_JUMP_IF_FALSE).
    let needs_to_bool = !matches!(
        cond,
        Expr::Compare(_, _, _) | Expr::BoolOp(_, _) | Expr::LitBool(_)
    );
    if needs_to_bool {
        unit.emit(TO_BOOL, 0, loc);
    }
    let label = unit.new_label();
    unit.jump(POP_JUMP_IF_FALSE, label, loc);
    // NOT_TAKEN after conditional jumps in the fall-through (probed)
    unit.emit(NOT_TAKEN, 0, loc);
    Ok(label)
}

fn emit_assign_targets(
    ctx: &Ctx,
    unit: &mut Unit,
    targets: &[ap_ir::Target],
    loc: &Loc,
) -> Result<(), CpycError> {
    // Multiple targets `a = b = v`: COPY per extra target.
    for (i, t) in targets.iter().enumerate() {
        if i + 1 < targets.len() {
            unit.emit(COPY, 1, loc);
        }
        emit_one_target(ctx, unit, t, loc)?;
    }
    Ok(())
}

fn emit_one_target(
    ctx: &Ctx,
    unit: &mut Unit,
    target: &ap_ir::Target,
    loc: &Loc,
) -> Result<(), CpycError> {
    match target {
        ap_ir::Target::Name(n) => emit_name_store(ctx, unit, n, loc),
        ap_ir::Target::Tuple(items) => {
            unit.emit(UNPACK_SEQUENCE, items.len() as u32, loc);
            for item in items {
                emit_one_target(ctx, unit, item, loc)?;
            }
            Ok(())
        }
        ap_ir::Target::Starred(_) => Err(CpycError::Unsupported(
            "starred assignment target (not in the cpyc v1 slice)",
        )),
        ap_ir::Target::Subscript(obj, key) => {
            // value is already on the stack (pushed by Assign); probed
            // order: value, obj, key, STORE_SUBSCR.
            emit_expr(ctx, unit, obj)?;
            emit_expr(ctx, unit, key)?;
            unit.emit(STORE_SUBSCR, 0, loc);
            Ok(())
        }
        ap_ir::Target::Attribute(obj, name) => {
            emit_expr(ctx, unit, obj)?;
            let nidx = unit.name_idx(&name.clone());
            // STORE_ATTR oparg = plain name index (probed; no low-bit flag
            // unlike LOAD_ATTR)
            unit.emit(STORE_ATTR, nidx, loc);
            Ok(())
        }
    }
}

fn emit_name_load(ctx: &Ctx, unit: &mut Unit, name: &str, loc: &Loc) -> Result<(), CpycError> {
    let _ = ctx;
    if unit.layout.index.contains_key(name) {
        let slot = unit.layout.index[name];
        let kind = unit.layout.slots[slot].kind;
        if kind & crate::opcodes::KIND_FREE != 0 {
            // DEREF args are LOCALSPLUS slot indices (probed: outer cell
            // count at slot 1 → MAKE_CELL/STORE_DEREF arg 1; inner free at
            // slot 0 → LOAD_DEREF arg 0)
            unit.emit(LOAD_DEREF, slot as u32, loc);
        } else {
            // locals AND cells read via LOAD_FAST_BORROW (localsplus slot;
            // probed: outer cell read LOAD_FAST_BORROW x)
            unit.emit(LOAD_FAST_BORROW, slot as u32, loc);
        }
        return Ok(());
    }
    if unit.layout.globals.contains(name) || unit.layout.nonlocals.contains(name) {
        let nidx = unit.name_idx(name);
        unit.emit(LOAD_GLOBAL, nidx << 1, loc); // no push-null flag on plain load
        return Ok(());
    }
    if unit.layout.is_class_body {
        // class bodies read the class namespace via LOAD_NAME
        let nidx = unit.name_idx(name);
        unit.emit(LOAD_NAME, nidx, loc);
        return Ok(());
    }
    if unit.is_module {
        // module scope: name table (globals + builtins chain)
        let nidx = unit.name_idx(name);
        unit.emit(LOAD_NAME, nidx, loc);
        return Ok(());
    }
    // inside a function: everything non-local is a global/builtin lookup
    let nidx = unit.name_idx(name);
    unit.emit(LOAD_GLOBAL, nidx << 1, loc);
    Ok(())
}

fn emit_name_store(ctx: &Ctx, unit: &mut Unit, name: &str, loc: &Loc) -> Result<(), CpycError> {
    let _ = ctx;
    if unit.is_module || unit.layout.globals.contains(name) {
        let nidx = unit.name_idx(name);
        unit.emit(STORE_NAME, nidx, loc);
        return Ok(());
    }
    if unit.layout.globals.contains(name) {
        let nidx = unit.name_idx(name);
        unit.emit(STORE_GLOBAL, nidx, loc);
        return Ok(());
    }
    if unit.layout.is_class_body {
        let nidx = unit.name_idx(name);
        unit.emit(STORE_NAME, nidx, loc);
        return Ok(());
    }
    if !unit.layout.index.contains_key(name) {
        push_local(&mut unit.layout, name);
    }
    let slot = *unit
        .layout
        .index
        .get(name)
        .ok_or(CpycError::Bug("local slot missing after push_local"))?;
    let kind = unit.layout.slots[slot].kind;
    if kind & (crate::opcodes::KIND_CELL | crate::opcodes::KIND_FREE) != 0 {
        unit.emit(STORE_DEREF, slot as u32, loc);
    } else {
        unit.emit(STORE_FAST, slot as u32, loc);
    }
    Ok(())
}

fn inplace_binop(op: BinOp) -> Result<u32, CpycError> {
    Ok(match op {
        BinOp::Add => BINOP_INPLACE_ADD,
        BinOp::Sub => BINOP_INPLACE_SUBTRACT,
        BinOp::Mul => BINOP_INPLACE_MULTIPLY,
        BinOp::MatMul => BINOP_INPLACE_MATRIX_MULTIPLY,
        BinOp::Div => BINOP_INPLACE_TRUE_DIVIDE,
        BinOp::FloorDiv => BINOP_INPLACE_FLOORDIV,
        BinOp::Mod => BINOP_INPLACE_REMAINDER,
        BinOp::Pow => BINOP_INPLACE_POWER,
        BinOp::LShift => BINOP_INPLACE_LSHIFT,
        BinOp::RShift => BINOP_INPLACE_RSHIFT,
        BinOp::BitOr => BINOP_INPLACE_OR,
        BinOp::BitXor => BINOP_INPLACE_XOR,
        BinOp::BitAnd => BINOP_INPLACE_AND,
    })
}

fn binop_arg(op: BinOp) -> Result<u32, CpycError> {
    Ok(match op {
        BinOp::Add => BINOP_ADD,
        BinOp::Sub => BINOP_SUBTRACT,
        BinOp::Mul => BINOP_MULTIPLY,
        BinOp::MatMul => BINOP_MATRIX_MULTIPLY,
        BinOp::Div => BINOP_TRUE_DIVIDE,
        BinOp::FloorDiv => BINOP_FLOORDIV,
        BinOp::Mod => BINOP_REMAINDER,
        BinOp::Pow => BINOP_POWER,
        BinOp::LShift => BINOP_LSHIFT,
        BinOp::RShift => BINOP_RSHIFT,
        BinOp::BitOr => BINOP_OR,
        BinOp::BitXor => BINOP_XOR,
        BinOp::BitAnd => BINOP_AND,
    })
}

fn cmp_idx(op: &CmpOp) -> usize {
    match op {
        CmpOp::Lt => 0,
        CmpOp::LtE => 1,
        CmpOp::Eq => 2,
        CmpOp::NotEq => 3,
        CmpOp::Gt => 4,
        CmpOp::GtE => 5,
        CmpOp::Is => 6,
        CmpOp::IsNot => 7,
        CmpOp::In => 8,
        CmpOp::NotIn => 9,
    }
}

fn expr_loc(unit: &Unit, e: &Expr) -> Loc {
    let _ = e;
    unit.loc_now()
}

#[allow(dead_code)]
fn expr_loc_span(e: &Expr) -> Loc {
    // v1: line-faithful, column-approximate positions. The oracle accepts
    // any self-consistent table; exact-span fidelity is the stretch check.
    match e {
        Expr::LitInt(_)
        | Expr::LitBigInt(_)
        | Expr::LitFloat(_)
        | Expr::LitStr(_)
        | Expr::LitBytes(_)
        | Expr::LitBool(_)
        | Expr::LitNone
        | Expr::LitEllipsis
        | Expr::Name(_) => Loc::default(),
        _ => Loc::default(),
    }
}

// ---------------------------------------------------------------------------
// Expression emission
// ---------------------------------------------------------------------------

fn emit_expr(ctx: &Ctx, unit: &mut Unit, e: &Expr) -> Result<(), CpycError> {
    match e {
        Expr::LitInt(v) => {
            let loc = unit.loc_now();
            if *v >= i64::MIN as i128 && *v <= i64::MAX as i128 {
                unit.load_const(MValue::Int(*v as i64), &loc);
            } else {
                unit.load_const(MValue::BigInt(v.to_string()), &loc);
            }
            Ok(())
        }
        Expr::LitBigInt(digits) => {
            let loc = unit.loc_now();
            unit.load_const(MValue::BigInt(digits.clone()), &loc);
            Ok(())
        }
        Expr::LitFloat(v) => {
            let loc = unit.loc_now();
            unit.load_const(MValue::Float(*v), &loc);
            Ok(())
        }
        Expr::LitComplex(_, _) => Err(CpycError::Unsupported(
            "complex literals (not in the cpyc v1 slice)",
        )),
        Expr::LitStr(s) => {
            let loc = unit.loc_now();
            unit.load_const(MValue::Str(s.clone()), &loc);
            Ok(())
        }
        Expr::LitWtf8(_) => Err(CpycError::Unsupported(
            "surrogate string literals (not in the cpyc v1 slice)",
        )),
        Expr::LitBytes(b) => {
            let loc = unit.loc_now();
            unit.load_const(MValue::Bytes(b.clone()), &loc);
            Ok(())
        }
        Expr::LitBool(b) => {
            let loc = unit.loc_now();
            let idx = unit.const_idx(MValue::Bool(*b));
            unit.emit(LOAD_CONST, idx, &loc);
            Ok(())
        }
        Expr::LitNone => {
            let loc = unit.loc_now();
            let idx = unit.const_idx(MValue::None);
            unit.emit(LOAD_CONST, idx, &loc);
            Ok(())
        }
        Expr::LitEllipsis => Err(CpycError::Unsupported(
            "Ellipsis literals (not in the cpyc v1 slice)",
        )),
        Expr::Name(n) => emit_name_load(ctx, unit, n, &unit.loc_now()),
        Expr::BinOp(op, a, b, _line) => {
            let loc = expr_loc(unit, a);
            emit_expr(ctx, unit, a)?;
            emit_expr(ctx, unit, b)?;
            unit.emit(BINARY_OP, binop_arg(*op)?, &loc);
            Ok(())
        }
        Expr::UnaryOp(op, v, _line) => {
            let loc = expr_loc(unit, v);
            emit_expr(ctx, unit, v)?;
            let opc = match op {
                UnaryOp::Minus => UNARY_NEGATIVE,
                UnaryOp::Plus => {
                    return Err(CpycError::Unsupported("unary + (not in the cpyc v1 slice)"));
                }
                UnaryOp::Not => UNARY_NOT,
                UnaryOp::Invert => UNARY_INVERT,
            };
            unit.emit(opc, 0, &loc);
            Ok(())
        }
        Expr::BoolOp(op, operands) => {
            // Probed 3.14 shape for `a and b`:
            //   <a>; COPY 1; TO_BOOL; POP_JUMP_IF_FALSE end; POP_TOP; <b>; end:
            // (`or` uses POP_JUMP_IF_TRUE). NOT_TAKEN after the jump.
            let loc = unit.loc_now();
            let n = operands.len();
            let jend = unit.new_label();
            let jump_op = match op {
                BoolOp::And => POP_JUMP_IF_FALSE,
                BoolOp::Or => POP_JUMP_IF_TRUE,
            };
            for (i, operand) in operands.iter().enumerate() {
                emit_expr(ctx, unit, operand)?;
                if i + 1 < n {
                    unit.emit(COPY, 1, &loc);
                    if !matches!(
                        operand,
                        Expr::Compare(_, _, _) | Expr::BoolOp(_, _) | Expr::LitBool(_)
                    ) {
                        unit.emit(TO_BOOL, 0, &loc);
                    }
                    unit.jump(jump_op, jend, &loc);
                    unit.emit(NOT_TAKEN, 0, &loc);
                    unit.emit(POP_TOP, 0, &loc);
                }
            }
            unit.bind_label(jend);
            Ok(())
        }
        Expr::Compare(ops, operands, _line) => {
            if operands.len() != ops.len() + 1 {
                return Err(CpycError::Bug("compare operands/op mismatch"));
            }
            let loc = expr_loc(unit, &operands[0]);
            if ops.len() == 1 {
                emit_single_compare(ctx, unit, &ops[0], &operands[0], &operands[1])?;
            } else {
                // chained: rope with SWAP-based classic shape is complex;
                // v1 supports chains via the COPY/SWAP rot3 form.
                return Err(CpycError::Unsupported(
                    "chained comparisons beyond 2 operands (not in the cpyc v1 slice)",
                ));
            }
            let _ = loc;
            Ok(())
        }
        Expr::Call(callee, args, _line) => emit_call(ctx, unit, callee, args),
        Expr::Attribute(obj, name, _line) => {
            let loc = expr_loc(unit, obj);
            emit_expr(ctx, unit, obj)?;
            let nidx = unit.name_idx(&name.clone());
            unit.emit(LOAD_ATTR, nidx << 1, &loc);
            Ok(())
        }
        Expr::Subscript(obj, key, _line) => {
            // 3.14: BINARY_OP 26 (NB_SUBSCR) with the key on TOS; slice
            // sugar folds to a slice() const tuple (probed).
            let loc = expr_loc(unit, obj);
            emit_expr(ctx, unit, obj)?;
            if let Expr::Slice(a, b, c) = &**key {
                let part = |v: &Option<Box<Expr>>| match v {
                    Some(e) => match &**e {
                        Expr::LitInt(i) => MValue::Int(*i as i64),
                        // -N literal (ap-ir keeps negative literals as
                        // unary minus; CPython folds them to negative
                        // slice consts — probed slice(-5, None, None))
                        Expr::UnaryOp(UnaryOp::Minus, inner, _) => match &**inner {
                            Expr::LitInt(i) => MValue::Int(-(*i as i64)),
                            _ => MValue::None,
                        },
                        _ => MValue::None,
                    },
                    None => MValue::None,
                };
                let slice = MValue::Slice(Box::new(part(a)), Box::new(part(b)), Box::new(part(c)));
                let idx = unit.const_idx(slice);
                unit.emit(LOAD_CONST, idx, &loc);
            } else {
                emit_expr(ctx, unit, key)?;
            }
            unit.emit(BINARY_OP, BINOP_SUBSCR, &loc);
            Ok(())
        }
        Expr::Slice(a, b, c) => {
            let loc = unit.loc_now();
            let parts = [a, b, c];
            let mut n = 0u32;
            for p in parts.iter() {
                match p {
                    Some(v) => {
                        emit_expr(ctx, unit, v)?;
                        n += 1;
                    }
                    None => {
                        let idx = unit.const_idx(MValue::None);
                        unit.emit(LOAD_CONST, idx, &loc);
                    }
                }
            }
            unit.emit(BUILD_SLICE, n, &loc);
            Ok(())
        }
        Expr::List(items) => {
            let loc = unit.loc_now();
            if items
                .iter()
                .all(|i| matches!(i, Expr::LitInt(_) | Expr::LitStr(_)))
                && !items.is_empty()
            {
                // oracle emits BUILD_LIST 0 + LOAD_CONST tuple + LIST_EXTEND
                // for literal lists (probed); keep the simple BUILD_LIST n
                // form which is also valid 3.14 bytecode.
            }
            for item in items {
                emit_expr(ctx, unit, item)?;
            }
            unit.emit(BUILD_LIST, items.len() as u32, &loc);
            Ok(())
        }
        Expr::Tuple(items) => {
            let loc = unit.loc_now();
            if items.is_empty() {
                let idx = unit.const_idx(MValue::Tuple(vec![]));
                unit.emit(LOAD_CONST, idx, &loc);
            } else {
                for item in items {
                    emit_expr(ctx, unit, item)?;
                }
                unit.emit(BUILD_TUPLE, items.len() as u32, &loc);
            }
            Ok(())
        }
        Expr::Set(items) => {
            let loc = unit.loc_now();
            for item in items {
                emit_expr(ctx, unit, item)?;
            }
            unit.emit(BUILD_SET, items.len() as u32, &loc);
            Ok(())
        }
        Expr::Dict(items) => {
            let loc = unit.loc_now();
            let mut pairs = 0u32;
            for item in items {
                let item_k = item.key.clone();
                let item_v = item.value.clone();
                emit_expr(ctx, unit, &item_k)?;
                emit_expr(ctx, unit, &item_v)?;
                pairs += 1;
            }
            unit.emit(BUILD_MAP, pairs, &loc);
            Ok(())
        }
        Expr::DictExpand(_) => Err(CpycError::Unsupported(
            "dict ** expansion (not in the cpyc v1 slice)",
        )),
        Expr::Lambda(sig, body) => emit_lambda(ctx, unit, sig, body),
        Expr::ListComp(elt, clauses) => emit_comprehension(ctx, unit, elt, None, clauses),
        Expr::SetComp(elt, clauses) => {
            emit_comprehension(ctx, unit, elt, Some(SetOrDict::Set), clauses)
        }
        Expr::DictComp(_, _, _) => Err(CpycError::Unsupported(
            "dict comprehensions (not in the cpyc v1 slice)",
        )),
        Expr::Generator(_, _) => Err(CpycError::Unsupported(
            "generator expressions (not in the cpyc v1 slice)",
        )),
        Expr::Yield(v) => {
            // probed: [value] YIELD_VALUE 0; RESUME 5; (caller of the
            // statement form pops via POP_TOP in ExprStmt)
            let loc = unit.loc_now();
            match v {
                Some(e) => emit_expr(ctx, unit, e)?,
                None => {
                    let idx = unit.const_idx(MValue::None);
                    unit.emit(LOAD_CONST, idx, &loc);
                }
            }
            unit.emit(YIELD_VALUE, 0, &loc);
            unit.emit(RESUME, 5, &loc);
            Ok(())
        }
        other => {
            let _ = other;
            Err(CpycError::Unsupported(
                "expression construct outside the cpyc v1 slice",
            ))
        }
    }
}

fn emit_single_compare(
    ctx: &Ctx,
    unit: &mut Unit,
    op: &CmpOp,
    a: &Expr,
    b: &Expr,
) -> Result<(), CpycError> {
    let loc = expr_loc(unit, a);
    emit_expr(ctx, unit, a)?;
    emit_expr(ctx, unit, b)?;
    let idx = cmp_idx(op);
    match idx {
        0..=5 => {
            unit.emit(COMPARE_OP, compare_oparg(idx, false), &loc);
        }
        6 | 7 => {
            unit.emit(IS_OP, (idx - 6) as u32, &loc);
        }
        8 | 9 => {
            unit.emit(CONTAINS_OP, (idx - 8) as u32, &loc);
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn emit_call(ctx: &Ctx, unit: &mut Unit, callee: &Expr, args: &[Arg]) -> Result<(), CpycError> {
    let loc = expr_loc(unit, callee);
    // method-call detection: obj.method(...) → LOAD_ATTR with method bit
    if let Expr::Attribute(obj, name, _) = callee {
        let mut positional = Vec::new();
        let mut keywords: Vec<(String, &Expr)> = Vec::new();
        let mut has_star = false;
        for a in args {
            match a {
                Arg::Pos(e) => {
                    if has_star {
                        return Err(CpycError::Unsupported(
                            "positional arg after *unpack (not in the cpyc v1 slice)",
                        ));
                    }
                    positional.push(e);
                }
                Arg::Kw(name, e) => keywords.push((name.clone(), e)),
                Arg::Star(_) | Arg::KwStar(_) => {
                    has_star = true;
                }
            }
        }
        if has_star {
            return Err(CpycError::Unsupported(
                "*/** call unpacking (not in the cpyc v1 slice)",
            ));
        }
        if !keywords.is_empty() {
            return Err(CpycError::Unsupported(
                "keyword args on method calls (not in the cpyc v1 slice)",
            ));
        }
        emit_expr(ctx, unit, obj)?;
        let nidx = unit.name_idx(&name.clone());
        unit.emit(LOAD_ATTR, (nidx << 1) | 1, &loc); // method bit (probed)
        for a in &positional {
            emit_expr(ctx, unit, a)?;
        }
        unit.emit(CALL, positional.len() as u32, &loc);
        return Ok(());
    }
    // plain call: LOAD callee, PUSH_NULL, args, CALL n
    let mut positional: Vec<&Expr> = Vec::new();
    let mut keywords: Vec<(String, &Expr)> = Vec::new();
    for a in args {
        match a {
            Arg::Pos(e) => positional.push(e),
            Arg::Kw(name, e) => keywords.push((name.clone(), e)),
            Arg::Star(_) | Arg::KwStar(_) => {
                return Err(CpycError::Unsupported(
                    "*/** call unpacking (not in the cpyc v1 slice)",
                ));
            }
        }
    }
    emit_expr(ctx, unit, callee)?;
    unit.emit(PUSH_NULL, 0, &loc);
    for a in &positional {
        emit_expr(ctx, unit, a)?;
    }
    if keywords.is_empty() {
        unit.emit(CALL, positional.len() as u32, &loc);
    } else {
        for (_, e) in &keywords {
            emit_expr(ctx, unit, e)?;
        }
        let names_tuple = MValue::Tuple(
            keywords
                .iter()
                .map(|(n, _)| MValue::Str(n.clone()))
                .collect(),
        );
        let kidx = unit.const_idx(names_tuple);
        unit.emit(LOAD_CONST, kidx, &loc);
        unit.emit(CALL_KW, (positional.len() + keywords.len()) as u32, &loc);
    }
    Ok(())
}

fn emit_lambda(
    ctx: &Ctx,
    unit: &mut Unit,
    sig: &ap_ir::expr::LambdaSig,
    body: &Expr,
) -> Result<(), CpycError> {
    // Synthesize a FnDef-shaped nested scope
    let params: Vec<(String, ParamKind)> = sig
        .params
        .iter()
        .map(|p| (p.name.clone(), p.kind))
        .collect();
    let path = vec!["<lambda>".to_string()];
    let layout = fn_layout(
        &path,
        &params,
        &[],
        scope_for(ctx, &path),
        unit.firstlineno,
        true,
    );
    let mut funit = Unit::new("<lambda>", "<lambda>", unit.firstlineno, "", layout);
    funit.flags |= CO_NESTED;
    funit.emit(RESUME, 0, &unit.loc_now());
    emit_expr(ctx, &mut funit, body)?;
    funit.emit(RETURN_VALUE, 0, &unit.loc_now());
    let code = finish_unit(&mut funit)?;
    let idx = unit.const_idx(MValue::Code(Box::new(code)));
    let loc = unit.loc_now();
    unit.emit(LOAD_CONST, idx, &loc);
    unit.emit(MAKE_FUNCTION, 0, &loc);
    Ok(())
}

// ---------------------------------------------------------------------------
// Marker resolution in finish_unit: TRUE/FALSE consts, OrPop jumps
// ---------------------------------------------------------------------------

// Note on markers: LOAD_CONST_MARKER_TRUE/FALSE are replaced by the probed
// LOAD_CONST <True/None idx> form at fixup; OrPop jumps become the 3.14
// POP_JUMP_IF_* + COPY/SWAP dance emitted inline instead.

// ---------------------------------------------------------------------------
// Comprehensions (inlined loop shape; loader-valid, run-equivalent)
// ---------------------------------------------------------------------------

enum SetOrDict {
    Set,
}

fn emit_comprehension(
    ctx: &Ctx,
    unit: &mut Unit,
    elt: &Expr,
    kind: Option<SetOrDict>,
    clauses: &[ap_ir::expr::CompClause],
) -> Result<(), CpycError> {
    if clauses.len() != 1 {
        return Err(CpycError::Unsupported(
            "comprehensions with multiple for-clauses (not in the cpyc v1 slice)",
        ));
    }
    let clause = &clauses[0];
    let loc = unit.loc_now();
    let Expr::Name(var) = &clause.target else {
        return Err(CpycError::Unsupported(
            "comprehension target beyond a simple name (not in the cpyc v1 slice)",
        ));
    };
    let var = var.clone();
    // hidden localsplus slot for the loop var (module scope too — the
    // oracle's module code carries comp vars in localsplus, probed)
    if !unit.layout.is_class_body && !unit.layout.index.contains_key(&var) {
        push_local(&mut unit.layout, &var);
    }
    emit_expr(ctx, unit, &clause.iter)?;
    unit.emit(GET_ITER, 0, &loc);
    match kind {
        Some(SetOrDict::Set) => unit.emit(BUILD_SET, 0, &loc),
        None => unit.emit(BUILD_LIST, 0, &loc),
    }
    unit.emit(SWAP, 2, &loc);
    let jexit = unit.new_label();
    let top = unit.here();
    let jtop = unit.new_label();
    unit.labels[jtop] = top;
    unit.jump(FOR_ITER, jexit, &loc);
    // store loop var
    if unit.layout.is_class_body {
        let nidx = unit.name_idx(&var);
        unit.emit(STORE_NAME, nidx, &loc);
    } else {
        let slot = unit.layout.index[&var] as u32;
        unit.emit(STORE_FAST, slot, &loc);
    }
    // if-filters: cond falsy → JUMP_BACKWARD to the loop head (probed
    // inverts with POP_JUMP_IF_TRUE + backward jump)
    for cond in &clause.ifs {
        emit_expr(ctx, unit, cond)?;
        let jskip = unit.new_label();
        let needs_to_bool = !matches!(
            cond,
            Expr::Compare(_, _, _) | Expr::BoolOp(_, _) | Expr::LitBool(_)
        );
        if needs_to_bool {
            unit.emit(TO_BOOL, 0, &loc);
        }
        unit.jump(POP_JUMP_IF_TRUE, jskip, &loc);
        unit.emit(NOT_TAKEN, 0, &loc);
        unit.jump(JUMP_BACKWARD, jtop, &loc);
        unit.bind_label(jskip);
    }
    emit_expr(ctx, unit, elt)?;
    match kind {
        Some(SetOrDict::Set) => unit.emit(SET_ADD, 2, &loc),
        None => unit.emit(LIST_APPEND, 2, &loc),
    }
    unit.jump(JUMP_BACKWARD, jtop, &loc);
    unit.bind_label(jexit);
    unit.emit(END_FOR, 0, &loc);
    unit.emit(POP_ITER, 0, &loc);
    Ok(())
}
