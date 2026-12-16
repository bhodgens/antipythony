//! Scope classification for the cpyc emitter, built from
//! `ap_parse::ScopeInfoModule` plus a recursive walk of the ap-ir module.
//!
//! localsplus layout per scope (matches oracle dumps):
//! 1. args in binding order: pos-only, pos-or-kw, vararg, kw-only, kwarg
//! 2. plain locals (first-bind order), kind LOCAL (+arg bits when arg)
//! 3. cells: locals captured by nested scopes (kind CELL, +HIDDEN when
//!    a comp hidden slot), then frees (kind FREE)

//!
//! Class bodies: locals first, then the __classdict__ cell (probed
//! MAKE_CELL/STORE_DEREF prologue).

use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// One slot in a scope's localsplus table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub name: String,
    pub kind: u8,
}

/// Classification for one function-like scope.
#[derive(Debug, Clone, Default)]
pub struct ScopeLayout {
    pub path: Vec<String>,
    pub slots: Vec<Slot>,
    /// name -> slot index
    pub index: BTreeMap<String, usize>,
    pub globals: BTreeSet<String>,
    pub nonlocals: BTreeSet<String>,
    pub is_class_body: bool,
    /// argcount / posonly / kwonly counts derived from the FnDef params.
    pub argcount: u32,
    pub posonlyargcount: u32,
    pub kwonlyargcount: u32,
    pub varargs: bool,
    pub kwargs: bool,
    /// qualname per CPython convention (`f`, `C.m`, `f.<locals>.g`).
    pub qualname: String,
    /// co_firstlineno.
    pub firstlineno: u32,
}

/// Build the layout for one function-like scope from its ScopeInfo
/// (cells/frees/global/nonlocal) and param list.
pub fn fn_layout(
    path: &[String],
    params: &[(String, ap_ir::item::ParamKind)],
    plain_locals: &[String],
    info: Option<&ap_parse::lowering::ScopeInfo>,
    firstlineno: u32,
    nested: bool,
) -> ScopeLayout {
    let mut layout = ScopeLayout {
        path: path.to_vec(),
        firstlineno,
        ..Default::default()
    };
    // args in binding order
    let mut n_pos = 0u32;
    let mut n_posonly = 0u32;
    let mut n_kwonly = 0u32;
    for (name, kind) in params {
        let mut k = crate::opcodes::KIND_LOCAL;
        match kind {
            ap_ir::item::ParamKind::PosOnly => {
                k |= crate::opcodes::KIND_ARG_POS;
                n_pos += 1;
                n_posonly += 1;
            }
            ap_ir::item::ParamKind::PosOrKw => {
                k |= crate::opcodes::KIND_ARG_POS | crate::opcodes::KIND_ARG_KW;
                n_pos += 1;
            }
            ap_ir::item::ParamKind::VarArg => {
                k |= crate::opcodes::KIND_ARG_POS | crate::opcodes::KIND_ARG_VAR;
                layout.varargs = true;
            }
            ap_ir::item::ParamKind::KwOnly => {
                k |= crate::opcodes::KIND_ARG_KW;
                n_kwonly += 1;
            }
            ap_ir::item::ParamKind::KwArg => {
                k |= crate::opcodes::KIND_ARG_KW | crate::opcodes::KIND_ARG_VAR;
                layout.kwargs = true;
            }
        }
        push_slot(&mut layout, name.clone(), k);
    }
    layout.argcount = n_pos;
    layout.posonlyargcount = n_posonly;
    // argcount counts pos-only + pos-or-kw; kwonly separate
    layout.kwonlyargcount = n_kwonly;
    if let Some(info) = info {
        for g in &info.globals {
            layout.globals.insert(g.clone());
        }
        for nl in &info.nonlocals {
            layout.nonlocals.insert(nl.clone());
        }
    }
    // plain locals (pre-scanned assigned names, first-occurrence order),
    // excluding globals/nonlocals/cells/free names; THEN cells, THEN frees
    // (probed localsplus layout: locals, cells, frees)
    let captured: Vec<String> = info
        .map(|i| {
            let mut v = i.cells.clone();
            v.extend(i.frees.clone());
            v.extend(i.nonlocals.clone());
            v
        })
        .unwrap_or_default();
    for name in plain_locals {
        if layout.index.contains_key(name) || captured.iter().any(|c| c == name) {
            continue;
        }
        push_slot(&mut layout, name.clone(), crate::opcodes::KIND_LOCAL);
    }
    if let Some(info) = info {
        // cells: this scope's locals captured by nested scopes
        for c in &info.cells {
            if layout.index.contains_key(c) {
                layout.slots[layout.index[c]].kind |= crate::opcodes::KIND_CELL;
            } else {
                push_slot(&mut layout, c.clone(), crate::opcodes::KIND_CELL);
            }
        }
        // frees: names read from enclosing scopes (nonlocal-bound names are
        // also free slots — they live in the enclosing cell)
        let mut free_names = info.frees.clone();
        free_names.extend(info.nonlocals.clone());
        free_names.sort();
        free_names.dedup();
        for f in &free_names {
            if !layout.index.contains_key(f) {
                push_slot(&mut layout, f.clone(), crate::opcodes::KIND_FREE);
            } else {
                layout.slots[layout.index[f]].kind |= crate::opcodes::KIND_FREE;
            }
        }
    }
    if nested {
        // CO_NESTED
    }
    layout
}

/// Add a plain local slot if not present.
pub fn push_local(layout: &mut ScopeLayout, name: &str) {
    if layout.index.contains_key(name) {
        return;
    }
    push_slot(layout, name.to_string(), crate::opcodes::KIND_LOCAL);
}

fn push_slot(layout: &mut ScopeLayout, name: String, kind: u8) {
    let idx = layout.slots.len();
    layout.slots.push(Slot {
        name: name.clone(),
        kind,
    });
    layout.index.insert(name, idx);
}

/// Class body layout: locals then the `__classdict__` cell.
pub fn class_layout(name: &str, firstlineno: u32) -> ScopeLayout {
    let mut layout = ScopeLayout {
        path: vec![name.to_string()],
        firstlineno,
        is_class_body: true,
        qualname: name.to_string(),
        ..Default::default()
    };
    let idx = layout.slots.len();
    layout.slots.push(Slot {
        name: "__classdict__".to_string(),
        kind: crate::opcodes::KIND_CELL,
    });
    layout.index.insert("__classdict__".to_string(), idx);
    layout
}
