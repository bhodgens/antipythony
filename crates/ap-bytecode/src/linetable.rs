//! Sparse line table: `(instr_idx -> line)`, entry only where the line
//! CHANGES.
//!
//! Replaces the tree-walker's per-node `last_line.set()`: the dispatch
//! loop does NOT touch lines; exception/warning paths consult
//! [`LineTable::line_for`] (which does the binary search the walker did
//! per-step, but only on the cold path).
//!
//! Invariant: `entries` strictly sorted by `instr_idx` (monotonic), each
//! line >= 1 (0 = unknown never recorded).

/// One sparse entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEntry {
    /// First instruction index at which `line` is current.
    pub instr_idx: u32,
    /// 1-based source line.
    pub line: u32,
}

/// Sparse sorted map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineTable {
    entries: Vec<LineEntry>,
}

impl LineTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that instruction `instr_idx` is at `line`. Only records when
    /// the line differs from the current tail entry (sparse discipline).
    /// `instr_idx` must be monotonic non-decreasing across calls (the
    /// lowerer appends in emission order); `line` must be >= 1.
    pub fn record(&mut self, instr_idx: u32, line: usize) {
        debug_assert!(line >= 1, "line 0 = unknown; never record it");
        if let Some(last) = self.entries.last_mut() {
            debug_assert!(
                instr_idx >= last.instr_idx,
                "line-table instr indices must be monotonic"
            );
            if last.instr_idx == instr_idx {
                // Same instruction re-recorded (a later subexpression on
                // the same instr): overwrite.
                last.line = line as u32;
                return;
            }
            if last.line == line as u32 {
                return; // line unchanged — stay sparse
            }
        }
        self.entries.push(LineEntry {
            instr_idx,
            line: line as u32,
        });
    }

    /// The line current at `instr_idx` (binary search). Instructions
    /// before the first entry report the FIRST entry's line; an empty
    /// table reports 0.
    pub fn line_for(&self, instr_idx: u32) -> u32 {
        match self.entries.partition_point(|e| e.instr_idx <= instr_idx) {
            0 => self.entries.first().map(|e| e.line).unwrap_or(0),
            i => self.entries[i - 1].line,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &LineEntry> {
        self.entries.iter()
    }

    /// fp-superinstructions: rebuild from remapped instruction indices
    /// (peephole rewrite). Caller supplies entries in monotonic order.
    /// Rebuild the table after the peephole shrinks the instruction stream
    /// (`map` = old instr_idx -> new instr_idx; several old instructions can
    /// collapse onto ONE new slot — a fused triple).
    ///
    /// gh #658 it22 (line-attribution residual): the rebuild MUST NOT go
    /// through `record`'s sparse dedup. A fused triple's co-mapped entries
    /// (say (4,2),(5,2),(6,3)) arrive at the SAME new slot in old-index
    /// order, so `record`'s "same line as tail — skip" arm silently drops
    /// the (6,3) entry and the slot keeps the FIRST leg's line 2. Every
    /// following entry then keys off that wrong anchor: the dense map
    /// smears line 2 across the NEXT statement's instructions (the it22
    /// probe's raise reported line 2 for a line-3 raise), and the traceback
    /// caret underlined the wrong call. OR-accumulate LAST-wins instead —
    /// the highest old index at a slot is the closest to the statement's
    /// dispatch boundary, exactly the entry plain emission would have
    /// recorded there — then compress with the ordinary monotonic walk.
    pub fn from_remapped<'a, I, F>(entries: I, mut map: F) -> Self
    where
        I: IntoIterator<Item = &'a LineEntry>,
        F: FnMut(u32) -> u32,
    {
        let mut slots: Vec<(u32, u32)> = Vec::new();
        for e in entries {
            let new_idx = map(e.instr_idx);
            match slots.last_mut() {
                // Same slot co-mapped: the LATER old instruction wins.
                Some((idx, line)) if *idx == new_idx => *line = e.line,
                _ => slots.push((new_idx, e.line)),
            }
        }
        // gh #658 it22 round 2: keep only the line-CHANGE anchors. The
        // sparse table records an entry only where the line CHANGES
        // (`record`'s dedup), so a fused slot whose mapped entries were
        // (5,2),(8,2),(10,3) carries NO (·,2) entry — its anchor is the
        // (8,3) change. Rebuilding with EVERY slot entry re-seeds the
        // dedup with stale lines: the anchor that plain emission would
        // have recorded (the change to 3 inside the fused instr) stays
        // swallowed, the NEXT slot's entries all read the running line 3,
        // and its own anchor is dropped too — the statement-3 instrs then
        // resolve to the PREVIOUS statement's line 2 through the dense
        // map (the it22 raise reported line 2 for a line-3 raise; the
        // try-tail fallback shape 105). Walk ascending, emit an entry
        // only when the line departs from the running one.
        slots.sort_by_key(|(idx, _)| *idx);
        let mut anchors: Vec<(u32, u32)> = Vec::new();
        let mut running: u32 = 0; // no entry recorded yet
        for (idx, line) in slots {
            if line != running {
                anchors.push((idx, line));
                running = line;
            }
        }
        let mut t = Self::new();
        for (idx, line) in anchors {
            t.record(idx, line as usize);
        }
        t
    }

    /// gh #578 (module-lane per-statement fallback): drop every entry at or
    /// after `from` (a rolled-back partial emission). Monotonic order means
    /// the tail is contiguous — a single truncate.
    pub fn retain_before(&mut self, from: u32) {
        let cut = self.entries.partition_point(|e| e.instr_idx < from);
        self.entries.truncate(cut);
    }
}

#[cfg(test)]
mod addr2line_dialect_tests {
    // fix-t5-frameval: the PyCode_Addr2Line byte-offset dialect over THIS
    // lookup (CPython 3.14.7 measured via /tmp/t5fprobe — see
    // plans/antipythony/05-ecosystem-t2/NEXT-T5-FRAMEVAL.md): offsets
    // before/at the first entry -> the FIRST recorded line; interior
    // offsets -> the line current at that offset; offsets >= the code
    // length (2 bytes/instr) -> -1, applied by the ap-run dispatch arm.

    use super::LineTable;

    fn probe_table() -> LineTable {
        // def pf():\n  a = 1\n  b = 2\n  return a + b  (lines 1/2/3/4)
        let mut t = LineTable::new();
        t.record(0, 1);
        t.record(1, 2);
        t.record(3, 4);
        t
    }

    #[test]
    fn byte_offset_dialect_matches_cpython_addr2line() {
        let t = probe_table();
        // CPython: addr2line(-5) = addr2line(0) = addr2line(1) = first line.
        assert_eq!(t.line_for(0), 1, "offset 0 -> instr 0 -> def line");
        // addr2line(2) = 2, addr2line(5) = 2 (instr 1..2 are line 2).
        assert_eq!(t.line_for(1), 2);
        assert_eq!(t.line_for(2), 2);
        // addr2line(6) = addr2line(9) = 4 (instr 3..4 are line 4 here).
        assert_eq!(t.line_for(3), 4);
        assert_eq!(t.line_for(4), 4);
        // Monotone non-decreasing over the whole offset space (the
        // differential pins the sorted-unique line SET byte-exact).
        let mut prev = 0;
        for i in 0..5u32 {
            let l = t.line_for(i);
            assert!(l >= prev, "line table must be monotone");
            prev = l;
        }
    }
}
