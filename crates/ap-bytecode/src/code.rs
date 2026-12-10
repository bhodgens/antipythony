//! The assembled unit of bytecode: what leaf 02's frame consumes.

use crate::exctable::ExcTable;
use crate::instr::Instr;
use crate::linetable::LineTable;
use crate::pool::ConstPool;
use crate::sites::SiteTable;

/// One lowered function.
#[derive(Debug, Clone)]
pub struct CodeObject {
    /// Frame name (`co_name`; tracebacks / `<lambda>` per S-02-38).
    pub name: String,
    /// 1-based line of the `def` (`co_firstlineno`).
    pub def_line: usize,
    /// Number of local slots (frame locals vector length).
    pub n_locals: usize,
    /// Slot -> name, ordered by slot index.
    pub local_names: Vec<String>,
    /// The flat instruction stream.
    pub instrs: Vec<Instr>,
    pub consts: ConstPool,
    /// Shared name table (LoadGlobal/StoreGlobal/LoadAttr indices).
    pub names: Vec<String>,
    pub lines: LineTable,
    pub sites: SiteTable,
    /// Zero-cost exception table (leaf fp-exceptions): (start, end,
    /// handler, stack_depth) arcs consulted ONLY when an exception is
    /// in flight. Empty for functions without try.
    pub excs: ExcTable,
}

impl CodeObject {
    /// Instruction count (also the jump-target address space bound).
    pub fn instr_count(&self) -> usize {
        self.instrs.len()
    }

    /// The visible slot of a local NAME (params prefill by name for the
    /// defaults/vararg/kwarg shapes — hidden comp slots are unreachable by
    /// name here because they are not in local_names).
    pub fn visible_slot_of(&self, name: &str) -> Option<u16> {
        self.local_names
            .iter()
            .position(|n| n == name)
            .map(|i| i as u16)
    }

    /// Validate structural invariants that lowering must preserve:
    /// - every jump target is in bounds (back-edges ARE emitted since
    ///   leaf 01-core/01: loop back-edges Jump to the loop head),
    /// - every site id carried by an instruction is a valid table index
    ///   whose recorded instr_idx matches the instruction's own index,
    /// - every const-pool index referenced is in bounds.
    ///
    /// Used by tests and debug tooling; the dispatch loop re-asserts the
    /// jump bound per opcode (buffer bounds proven at lowering time).
    pub fn validate(&self) -> Result<(), String> {
        let n = self.instrs.len();
        for (i, ins) in self.instrs.iter().enumerate() {
            if let Some(t) = ins.jump_target() {
                // L6: the sentinel check must precede the bounds check (an
                // unpatched u32::MAX target would otherwise be reported as
                // "out of bounds" and this branch never reached), and it
                // must cover EVERY jump variant — `jump_target()` yields the
                // sentinel for all of Jump/JumpIf*/ForNext/CheckExcept, not
                // just Jump/ForNext.
                if t == u32::MAX {
                    return Err(format!("unpatched jump placeholder at instr {i}"));
                }
                let t = t as usize;
                if t >= n {
                    return Err(format!("jump target {t} out of bounds (n={n})"));
                }
            }
            if let Some(site) = ins.site_id() {
                match self.sites.get(site) {
                    Some(info) => {
                        if info.instr_idx as usize != i {
                            return Err(format!(
                                "site {site} points at instr {} but sits on instr {i}",
                                info.instr_idx
                            ));
                        }
                    }
                    None => return Err(format!("site id {site} not in site table")),
                }
            }
            if let Instr::LoadConst(idx) = ins {
                if (*idx as usize) >= self.consts.len() {
                    return Err(format!("const idx {idx} out of bounds"));
                }
            }
            if let Instr::LoadConst2BinOp { a, b, .. } = ins {
                if (*a as usize) >= self.consts.len() || (*b as usize) >= self.consts.len() {
                    return Err(format!("fused const idx {a}/{b} out of bounds"));
                }
            }
            if let Instr::LoadFastConstBinOp { b, .. } = ins {
                if (*b as usize) >= self.consts.len() {
                    return Err(format!("fused const idx {b} out of bounds"));
                }
            }
            if let Instr::LoadAttr { idx, .. } = ins {
                if (*idx as usize) >= self.names.len() {
                    return Err(format!("attr name idx {idx} out of bounds"));
                }
            }
        }
        self.excs.validate(n)
    }
}
