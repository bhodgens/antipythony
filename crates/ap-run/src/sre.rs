//! Leaf 02.08-full part 2 — the real regex engine.
//!
//! DESIGN CHOICE (documented per the leaf brief): a fully hand-rolled
//! backtracking engine in Rust — hand-written recursive-descent pattern
//! parser + recursive backtracking matcher over an AST. The Rust `regex`
//! crate was REJECTED: its DFA execution deliberately differs from
//! CPython's leftmost-first backtracking semantics (no backrefs, no
//! uniform lookaround, different alternation preference), which would make
//! byte-exactness impossible. The vendored CPython re/_parser + re/_compiler
//! + C _sre path was also rejected: it needs array-module semantics,
//!   memoryview.cast and a bytecode VM — far more interpreter surface than a
//!   native engine, for the same observable behavior.
//!
//! CPython SEMANTICS honored: leftmost-first (PCRE-style) match, greedy/
//! lazy quantifiers with backtracking, capture groups reset on backtrack,
//! fixed-width lookbehind (byte-exact compile error), \1 backrefs, named
//! groups, conditional groups (?(1)y|n), atomic groups + possessive
//! quantifiers (no backtrack into them), \b/\B/\A/\Z anchors, MULTILINE/
//! DOTALL/IGNORECASE/VERBOSE/ASCII flags, inline (?i:...) / scoped (?i)...,
//! full-Unicode \d \w \s tables (sre_tables.rs, extracted from CPython
//! 3.14.7) and the _casefix extra-cases set for IGNORECASE.
//!
//! CATASTROPHIC-BACKTRACKING GUARD (documented divergence): CPython has no
//! step limit (it hangs); this engine aborts with
//! re.error("ap: matching step limit exceeded") after 4M atomic steps per
//! match call — the corpus must not hang. No probe reaches the limit.
//!
//! Value layer: Pattern and Match are Opaque objects; attributes/methods
//! dispatch through `re_pattern_attr` / `re_match_attr` / `call_re_obj`.

use std::collections::HashMap;
use std::sync::Arc;

use ap_obj::value::Value;
use ap_obj::PyObject;

use crate::builtins_modules::{i as vi, raise, s as vs, s_wtf8, tuple as vtuple};
use crate::sre_tables::{in_ranges, DIGIT_RANGES, SPACE_RANGES, WORD_RANGES};

// ===========================================================================
// Flags (values match re._constants SRE_FLAG_*)
// ===========================================================================

pub const F_IGNORECASE: u32 = 2;
pub const F_LOCALE: u32 = 4;
pub const F_MULTILINE: u32 = 8;
pub const F_DOTALL: u32 = 16;
pub const F_UNICODE: u32 = 32;
pub const F_VERBOSE: u32 = 64;
pub const F_ASCII: u32 = 256;

// _casefix: extra chars sharing an uppercase (vendored re/_casefix.py).
const EXTRA_CASES: &[(u32, &[u32])] = &[
    (0x0069, &[0x0131]),
    (0x0073, &[0x017f]),
    (0x00b5, &[0x03bc]),
    (0x0131, &[0x0069]),
    (0x017f, &[0x0073]),
    (0x0345, &[0x03b9, 0x1fbe]),
    (0x0390, &[0x1fd3]),
    (0x03b0, &[0x1fe3]),
    (0x03b2, &[0x03d0]),
    (0x03b5, &[0x03f5]),
    (0x03b8, &[0x03d1]),
    (0x03b9, &[0x0345, 0x1fbe]),
    (0x03ba, &[0x03f0]),
    (0x03bc, &[0x00b5]),
    (0x03c0, &[0x03d6]),
    (0x03c1, &[0x03f1]),
    (0x03c2, &[0x03c3]),
    (0x03c3, &[0x03c2]),
    (0x03c6, &[0x03d5]),
    (0x03d0, &[0x03b2]),
    (0x03d1, &[0x03b8]),
    (0x03d5, &[0x03c6]),
    (0x03d6, &[0x03c0]),
    (0x03f0, &[0x03ba]),
    (0x03f1, &[0x03c1]),
    (0x03f5, &[0x03b5]),
    (0x0432, &[0x1c80]),
    (0x0434, &[0x1c81]),
    (0x043e, &[0x1c82]),
    (0x0441, &[0x1c83]),
    (0x0442, &[0x1c84, 0x1c85]),
    (0x044a, &[0x1c86]),
    (0x0463, &[0x1c87]),
    (0x1c80, &[0x0432]),
    (0x1c81, &[0x0434]),
    (0x1c82, &[0x043e]),
    (0x1c83, &[0x0441]),
    (0x1c84, &[0x0442, 0x1c85]),
    (0x1c85, &[0x0442, 0x1c84]),
    (0x1c86, &[0x044a]),
    (0x1c87, &[0x0463]),
    (0x1c88, &[0xa64b]),
    (0xa64b, &[0x1c88]),
    (0x1e61, &[0x1e9b]),
    (0x1e9b, &[0x1e61]),
    (0x1fbe, &[0x0345, 0x03b9]),
    (0x1fd3, &[0x0390]),
    (0x1fe3, &[0x03b0]),
    (0xfb05, &[0xfb06]),
    (0xfb06, &[0xfb05]),
];

fn extra_cases(c: u32) -> &'static [u32] {
    EXTRA_CASES
        .iter()
        .find(|(k, _)| *k == c)
        .map(|(_, v)| *v)
        .unwrap_or(&[])
}

// ===========================================================================
// AST
// ===========================================================================

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
#[derive(Clone, Debug)]
pub(crate) enum Node {
    Empty,
    Literal(u32),
    LiteralIgnore(u32),
    NotLiteral(u32),
    NotLiteralIgnore(u32),
    AnyChar,     // dot, no DOTALL
    AnyCharAll,  // dot with DOTALL
    In(CharSet), // char set
    InIgnore(CharSet),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Repeat {
        min: u32,
        max: u32,
        greedy: bool,
        possessive: bool,
        body: Box<Node>,
    },
    Group {
        index: Option<usize>, // None = non-capturing
        body: Box<Node>,
    },
    AtomicGroup(Box<Node>),
    Backref(usize),
    BackrefIgnore(usize),
    Cond {
        group: usize,
        yes: Box<Node>,
        no: Option<Box<Node>>,
    },
    Look {
        ahead: bool,
        negative: bool,
        body: Box<Node>,
    },
    At(Anchor),
    // Parsed-template marker for sub() replacement; not matched directly.
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    Beginning,     // ^
    BeginningLine, // ^ with M
    End,           // $
    EndLine,       // $ with M
    AbsoluteEnd,   // \Z (end of string ONLY; $ also allows a trailing \n)
    Boundary,      // \b
    NonBoundary,   // \B
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CharSet {
    pub negate: bool,
    pub items: Vec<SetItem>,
}

#[derive(Clone, Debug)]
pub(crate) enum SetItem {
    Literal(u32),
    LiteralIgnore(u32),
    Range(u32, u32),
    RangeIgnore(u32, u32),
    Digit,
    NotDigit,
    Space,
    NotSpace,
    Word,
    NotWord,
}

// ===========================================================================
// Pattern (compiled form) + compile errors
// ===========================================================================

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
pub(crate) struct Compiled {
    /// WTF-8 bytes of the source pattern (a lone surrogate is legal).
    pub pattern: Vec<u8>,
    pub flags: u32,
    pub root: Node,
    pub groups: usize, // number of capturing groups
    pub groupindex: HashMap<String, usize>,
    /// Insertion order of named groups (groupindex is a HashMap; CPython's
    /// groupindex dict iterates in definition order — s010 pins it).
    pub grouporder: Vec<(String, usize)>,
    pub indexgroup: Vec<Option<String>>,
    // Template for sub(): interleaved literal chunks and group refs.
    // None = derive at sub() time from the repl string.
    pub min_width: usize,
    /// gh #431: unanchored-search prefilter — the set of code points that can
    /// begin a match, when computable (None = must try every position, the
    /// pre-#431 behavior). CPython's C _sre computes the same shape (charset
    /// + prefix) for its search loop; without it a scan of a large binary
    /// window pays a full CPS attempt at EVERY start position (the 240s
    /// ubuntu fence kill on platform.libc_ver over our ~100MB binary).
    /// Soundness contract: every position where `m(root, pos, ..)` could
    /// match must have text[pos] in the set. Computed ONLY over
    /// decidable heads (Literal / closed In sets); Look/Backref/Cond/negated
    /// sets/set-of-everything leave None.
    pub first_set: Option<Vec<u32>>,
}

pub(crate) fn re_error(msg: &str, pattern: &[u8], pos: usize) -> crate::Flow {
    let mut full = format!("{} at position {}", msg, pos);
    // Multi-line patterns get the (line L, column C) suffix (CPython
    // PatternError.__init__).
    if pattern.contains(&b'\n') {
        let before = &pattern[..pos.min(pattern.len())];
        let line = before.iter().filter(|b| **b == b'\n').count() + 1;
        let col = pos
            - before
                .iter()
                .rposition(|b| *b == b'\n')
                .map(|i| i + 1)
                .unwrap_or(0);
        full = format!("{} (line {}, column {})", full, line, col);
    }
    raise("PatternError", full)
}

fn bad_pattern(msg: &str) -> crate::Flow {
    raise("PatternError", msg)
}

// ===========================================================================
// Code-point plumbing (issue #59)
//
// The engine is code-point addressed, not `char` addressed. A lone surrogate
// (U+D800..U+DFFF) is a legal Python string element but NOT a Rust scalar
// value, so `char` can never carry it: a `Vec<char>` subject made every
// surrogate shape raise NotImplementedError. Pattern text and subjects enter
// as WTF-8 bytes (`PyString::as_bytes`) and are walked as `u32` code points;
// every string the engine mints goes back out as WTF-8 so surrogates survive.
// ===========================================================================

/// Code points of a WTF-8 payload — the engine's only text view.
pub(crate) fn code_points(b: &[u8]) -> Vec<u32> {
    ap_obj::wtf8::code_points(b)
}

/// Code-point count of a WTF-8 payload (CPython `len(str)`).
pub(crate) fn cp_len(b: &[u8]) -> usize {
    ap_obj::wtf8::cp_len(b)
}

/// WTF-8 bytes of a code-point slice (lone surrogates preserved).
fn wtf8_of(cps: &[u32]) -> Vec<u8> {
    ap_obj::wtf8::from_code_points(cps.iter().copied())
        .into_boxed()
        .into_vec()
}

/// Python str Value from a code-point slice.
fn vs_cps(cps: &[u32]) -> Value {
    Value::Str(ap_obj::PyString::from_code_points(cps.iter().copied()))
}

/// Pattern-dispatch view of a code point. Every regex metacharacter is ASCII,
/// so mapping a non-scalar code point (a lone surrogate) onto the sentinel
/// `char::MAX` can only ever fall through to a literal arm — exactly
/// CPython's treatment of a bare surrogate in a pattern.
fn pc(c: u32) -> char {
    char::from_u32(c).unwrap_or(char::MAX)
}

/// Error-message display form of a code point (`\uXXXX` when non-scalar).
fn cp_display(c: u32) -> String {
    match char::from_u32(c) {
        Some(ch) => ch.to_string(),
        None => format!("\\u{:04x}", c),
    }
}

/// ASCII code point as a `char` (caller guarantees `c < 0x80`).
fn ascii_ch(c: u32) -> char {
    (c as u8) as char
}

/// `c` is an ASCII digit.
fn is_digit(c: u32) -> bool {
    (0x30..=0x39).contains(&c)
}

/// UTF-8 length of one code point (3 for a surrogate, as WTF-8 encodes it).
fn cp_utf8_len(c: u32) -> usize {
    if c < 0x80 {
        1
    } else if c < 0x800 {
        2
    } else if c < 0x10000 {
        3
    } else {
        4
    }
}

/// Single-code-point lowercase fold (CPython's IGNORECASE key). A lone
/// surrogate has no case mapping, so it folds to itself.
fn lower_cp(c: u32) -> u32 {
    match char::from_u32(c).and_then(|ch| ch.to_lowercase().next()) {
        Some(ch) => ch as u32,
        None => c,
    }
}

/// Byte search over WTF-8 payloads (template error offsets).
fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Reverse byte search over WTF-8 payloads (template error offsets).
fn rfind_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).rposition(|w| w == needle)
}

// ===========================================================================
// Node helpers
// ===========================================================================

/// Literal with the active IGNORECASE folding applied (CPython compiles
/// cased literals to LITERAL_IGNORE with the LOWERCASED code).
fn lit(c: u32, flags: &u32) -> Node {
    if *flags & F_IGNORECASE != 0
        && char::from_u32(c)
            .map(|ch| ch.is_alphabetic())
            .unwrap_or(false)
    {
        Node::LiteralIgnore(
            char::from_u32(c)
                .and_then(|ch| ch.to_lowercase().next())
                .unwrap_or(char::from_u32(c).unwrap_or('\0')) as u32,
        )
    } else {
        Node::Literal(c)
    }
}

fn mk_lit_item(c: u32, flags: &u32) -> SetItem {
    match lit(c, flags) {
        Node::Literal(v) => SetItem::Literal(v),
        Node::LiteralIgnore(v) => SetItem::LiteralIgnore(v),
        _ => unreachable!(),
    }
}

fn set_node(set: CharSet) -> Node {
    if set_has_cased(set.items.iter()) {
        Node::InIgnore(set)
    } else {
        Node::In(set)
    }
}

fn set_has_cased<'a>(mut items: impl Iterator<Item = &'a SetItem>) -> bool {
    items.any(|it| match it {
        SetItem::LiteralIgnore(_) | SetItem::RangeIgnore(_, _) => true,
        // A range covering cased characters under IGNORECASE is folded via
        // InIgnore so matches test both cases.
        _ => false,
    })
}

fn set_of(item: SetItem) -> CharSet {
    CharSet {
        negate: false,
        items: vec![item],
    }
}

/// (min, max) match width in characters (MAX = usize::MAX).
fn width_of(n: &Node) -> (usize, usize) {
    width_of_g(n, &[])
}

/// gh #551: width with GROUP-WIDTH CONTEXT so a backreference contributes the
/// width of its target (CPython tracks groupwidths during parsing); the plain
/// width_of above has no context and treats refs as variable.
fn width_of_g(n: &Node, gw: &[Option<(usize, usize)>]) -> (usize, usize) {
    const INF: usize = usize::MAX;
    match n {
        Node::Empty => (0, 0),
        Node::Literal(_)
        | Node::LiteralIgnore(_)
        | Node::NotLiteral(_)
        | Node::NotLiteralIgnore(_)
        | Node::AnyChar
        | Node::AnyCharAll => (1, 1),
        Node::In(_) | Node::InIgnore(_) => (1, 1),
        Node::Seq(items) => items.iter().fold((0usize, 0usize), |(lo, hi), it| {
            let (l, h) = width_of_g(it, gw);
            (lo + l, hi.saturating_add(h))
        }),
        Node::Alt(branches) => {
            let mut lo = INF;
            let mut hi = 0;
            for b in branches {
                let (l, h) = width_of_g(b, gw);
                lo = lo.min(l);
                hi = hi.max(h);
            }
            (if lo == INF { 0 } else { lo }, hi)
        }
        Node::Repeat { min, max, body, .. } => {
            let (l, h) = width_of_g(body, gw);
            (
                l.saturating_mul(*min as usize),
                if h == 0 {
                    0
                } else if *max == u32::MAX {
                    INF
                } else {
                    h.saturating_mul(*max as usize)
                },
            )
        }
        Node::Group { body, .. } => width_of_g(body, gw),
        Node::AtomicGroup(body) => width_of_g(body, gw),
        Node::Backref(idx) | Node::BackrefIgnore(idx) => {
            gw.get(*idx).and_then(|w| *w).unwrap_or((0, INF))
        }
        Node::Cond { yes, no, .. } => {
            let (mut lo, mut hi) = width_of_g(yes, gw);
            if let Some(n2) = no {
                let (l, h) = width_of_g(n2, gw);
                lo = lo.min(l);
                hi = hi.max(h);
            } else {
                lo = 0;
            }
            (lo, hi)
        }
        Node::Look { .. } => (0, 0),
        Node::At(_) => (0, 0),
    }
}

/// gh #431: first-set analysis for the unanchored search prefilter.
/// Returns None when the pattern's match start is not decidable from the
/// first code point alone (AnyChar/AnyCharAll head, negated or open sets,
/// Look/Backref/Cond/Group-backref heads) — the caller must then try every
/// position (pre-#431 behavior). A closed set (Even when LARGE, like
/// [\d\D] via negate — rejected below) is otherwise exact.
///
/// Soundness: for every pos where m(root, pos, ..) may succeed,
/// text[pos] ∈ first_set. The analysis inspects the branch head only;
/// a branch whose head is a zero-width Look can still match starting at
/// pos with ANY char at pos (the look constrains neighbors) — head
/// None rejects the whole analysis there.
fn first_cp_of(n: &Node, flags: u32, out: &mut Vec<u32>) -> bool {
    const MAX_SET: usize = 512;
    match n {
        Node::Literal(c) => {
            if !out.contains(c) {
                out.push(*c);
            }
            true
        }
        // IGNORECASE folds the subject char; the stored literal is the
        // LOWERCASED code, so a match can start on c OR its EXTRA_CASES
        // partners (gh #431 soundness: the engine compares
        // lower(t)==c || uni_case_eq(lower(t), c)).
        Node::LiteralIgnore(c) => {
            for c2 in [*c]
                .iter()
                .copied()
                .chain(extra_cases(*c).iter().copied())
                .collect::<Vec<u32>>()
            {
                if !out.contains(&c2) {
                    out.push(c2);
                }
            }
            true
        }
        Node::In(set) => set_first(set, flags, out),
        Node::InIgnore(set) => set_first(set, flags, out),
        // Seq: skip zero-width prefixes (anchors, looks); if ALL leading
        // items are zero-width and decidable, the head after them decides.
        Node::Seq(items) => {
            for it in items {
                let (lo, _hi) = width_of(it);
                if lo > 0 {
                    return first_cp_of(it, flags, out);
                }
                // zero-width item: only anchors and Looks are safe to skip
                match it {
                    Node::At(_) | Node::Look { .. } | Node::Empty => continue,
                    // zero-width but start-undecidable shapes: give up
                    _ => return false,
                }
            }
            // all-zero-width seq (e.g. ^$): matches at pos with any char?
            // ^ alone matches (empty match) — set is undecidable.
            false
        }
        Node::Alt(branches) => {
            for b in branches {
                if !first_cp_of(b, flags, out) {
                    return false;
                }
                if out.len() > MAX_SET {
                    return false;
                }
            }
            true
        }
        Node::Group { body, .. } | Node::AtomicGroup(body) => first_cp_of(body, flags, out),
        // Repeat with min=0 matches empty at pos — any char can follow a
        // non-match... the FIRST-CP of a zero-min repeat is undecidable
        // (the match may be empty). min>=1 requires the body head.
        Node::Repeat { min, body, .. } => {
            if *min == 0 {
                false
            } else {
                first_cp_of(body, flags, out)
            }
        }
        _ => false,
    }
}

/// Closed-set head extraction. Negated sets and open classes (Digit/Word/
/// Space and their complements) are rejected: the complement of a closed
/// enumeration is not enumerable here and open classes approach "any char".
fn set_first(set: &CharSet, flags: u32, out: &mut Vec<u32>) -> bool {
    const MAX_SET: usize = 512;
    if set.negate {
        return false;
    }
    for item in &set.items {
        match item {
            SetItem::Literal(v) => {
                if !out.contains(v) {
                    out.push(*v);
                }
            }
            SetItem::LiteralIgnore(v) => {
                for v2 in [*v]
                    .iter()
                    .copied()
                    .chain(extra_cases(*v).iter().copied())
                    .collect::<Vec<u32>>()
                {
                    if !out.contains(&v2) {
                        out.push(v2);
                    }
                }
            }
            SetItem::Range(lo, hi) => {
                // Bound enumeration: a huge range is useless as a set
                if hi.saturating_sub(*lo) > MAX_SET as u32 {
                    return false;
                }
                for c in *lo..=*hi {
                    if !out.contains(&c) {
                        out.push(c);
                    }
                }
            }
            SetItem::RangeIgnore(lo, hi) => {
                if hi.saturating_sub(*lo) > MAX_SET as u32 {
                    return false;
                }
                for c in *lo..=*hi {
                    if !out.contains(&c) {
                        out.push(c);
                    }
                    // extra-case partners of range members can also match
                    for x in extra_cases(c) {
                        if !out.contains(x) {
                            out.push(*x);
                        }
                    }
                }
            }
            // open classes: undecidable as an enumeration
            SetItem::Digit
            | SetItem::NotDigit
            | SetItem::Space
            | SetItem::NotSpace
            | SetItem::Word
            | SetItem::NotWord => return false,
        }
        if out.len() > MAX_SET {
            return false;
        }
    }
    true
}

/// gh #431: IGNORECASE-aware first-set assembly. A literal branch can match
/// on ANY case variant of its literal under IGNORECASE (uni_case_eq consults
/// extra_cases both directions), so collect the closure. Folds under both
/// flag regimes; called once at compile end.
fn compute_first_set(root: &Node, flags: u32, saw_inline_ignorecase: bool) -> Option<Vec<u32>> {
    // gh #431 soundness guard: under IGNORECASE the engine folds the SUBJECT
    // (lower_cp(t) compared against the lowered literal), so a match can
    // start on any case variant of a literal — enumerating that closure is
    // not fully sound with the _casefix table (re_differential casefold_edge
    // proved it: prefilter ['k'] skipped the subject 'K'). Patterns compiled
    // with re.I get NO prefilter; the libc_ver scan pattern is ASCII-only,
    // so the gh #431 shape keeps the full skip benefit.
    // gh #433: the INLINE forms (global (?i), scoped (?i:...)) never touch
    // the compile flags (the scoped body even save/restores self.flags), so
    // the flags check alone missed them and the first set came out UNfolded
    // (findall(r"(?i)ABC","xAbCy") skipped 'AbC'). The parser latches any
    // inline 'i' into saw_inline_ignorecase; disable the prefilter there too.
    if flags & F_IGNORECASE != 0 || saw_inline_ignorecase {
        return None;
    }
    let mut out = Vec::new();
    if first_cp_of(root, flags, &mut out) && !out.is_empty() {
        Some(out)
    } else {
        None
    }
}

/// unicodedata.lookup port — a small name table is NOT viable; we support
/// only the common control/Latin-1 names via a generated no-op: CPython's
/// table is 30k entries. Documented gap: \N{...} supports ASCII single-char
/// names only (LATIN SMALL LETTER X form); anything else fails with
/// "undefined character name".
fn unicodedata_lookup(name: &str) -> Option<u32> {
    // U+XXXX style first (not valid names but harmless)
    if let Some(hex) = name.strip_prefix("U+") {
        if let Ok(v) = u32::from_str_radix(hex, 16) {
            return char::from_u32(v).map(|_| v);
        }
    }
    // <control> form
    if let Some(hex) = name
        .strip_prefix("<control-")
        .and_then(|s| s.strip_suffix('>'))
    {
        if let Ok(v) = u32::from_str_radix(hex.trim_start_matches("0x"), 16) {
            return Some(v);
        }
    }
    // Try cp437-ish C0 names
    const C0: &[(&str, u32)] = &[
        ("NULL", 0),
        ("START OF HEADING", 1),
        ("START OF TEXT", 2),
        ("END OF TEXT", 3),
        ("END OF TRANSMISSION", 4),
        ("ENQUIRY", 5),
        ("ACKNOWLEDGE", 6),
        ("BELL", 7),
        ("BACKSPACE", 8),
        ("CHARACTER TABULATION", 9),
        ("LINE FEED", 10),
        ("LINE TABULATION", 11),
        ("FORM FEED", 12),
        ("CARRIAGE RETURN", 13),
        ("SHIFT OUT", 14),
        ("SHIFT IN", 15),
        ("DATA LINK ESCAPE", 16),
        ("DEVICE CONTROL ONE", 17),
        ("DEVICE CONTROL TWO", 18),
        ("DEVICE CONTROL THREE", 19),
        ("DEVICE CONTROL FOUR", 20),
        ("NEGATIVE ACKNOWLEDGE", 21),
        ("SYNCHRONOUS IDLE", 22),
        ("END OF TRANSMISSION BLOCK", 23),
        ("CANCEL", 24),
        ("END OF MEDIUM", 25),
        ("SUBSTITUTE", 26),
        ("ESCAPE", 27),
        ("INFORMATION SEPARATOR FOUR", 28),
        ("INFORMATION SEPARATOR THREE", 29),
        ("INFORMATION SEPARATOR TWO", 30),
        ("INFORMATION SEPARATOR ONE", 31),
        ("SPACE", 32),
        ("DELETE", 127),
    ];
    for (n, v) in C0 {
        if *n == name {
            return Some(*v);
        }
    }
    None
}

// ===========================================================================
// Parser
// ===========================================================================

struct Parser {
    src: Vec<u32>,
    pat: Vec<u8>,
    pos: usize,
    flags: u32,
    ngroups: usize,
    groupindex: HashMap<String, usize>,
    group_widths: Vec<Option<(usize, usize)>>, // per group index (1-based slot 0 unused)
    // For lookbehind validation: group indices visible outside the current
    // lookbehind (CPython forbids refs into the same lookbehind).
    lookbehind_depth: usize,
    /// gh #548: CPython validates lookbehind width in the COMPILER (after the
    /// whole pattern parsed), so a later PARSE error (e.g. "multiple repeat"
    /// from `a**`) wins over an earlier invalid-width lookbehind. Deferred
    /// here and raised post-parse to match that precedence.
    lookbehind_width_err: bool,
    /// Group-count watermark at each lookbehind entry: a ref is only illegal
    /// when its target group was DEFINED INSIDE that lookbehind (CPython
    /// lookbehindgroups), not merely referenced inside one.
    lookbehind_group_mark: Vec<usize>,
    /// gh #553: first-char position of the most recently parsed group NAME -
    /// the CPython error anchor for redefinitions (NOT the last textual
    /// occurrence, which rfind_sub used).
    last_group_name_pos: usize,
    /// gh #567: end offset of the leading run of GLOBAL inline-flag groups.
    /// CPython accepts (?i)(?m)a - each flag group must start exactly where
    /// the previous one ended - and rejects any flag group after real
    /// content or an alternation bar. usize::MAX = prefix closed.
    flags_prefix_end: usize,
    // Wave-4 (RF-6, COMPILE_MISSED fuzz family): stack of currently-open
    // group indices. A backref to an open group is a compile error in
    // CPython ('cannot refer to an open group at position N'); the parser
    // previously accepted ((b)\1) because it never tracked nesting.
    open_groups: Vec<usize>,
    pat_is_str: bool,
    pending_backrefs: Vec<(usize, usize)>,
    // gh #433: set when an inline IGNORECASE flag was seen ANYWHERE in the
    // pattern — the global (?i) form AND the scoped (?i:...) /
    // (?i:...-flags) forms. compute_first_set must disable the prefilter for
    // these: the compile-flags check alone misses them (the first set was
    // computed from unfolded literal heads, so findall(r"(?i)ABC","xAbCy")
    // skipped 'AbC'). Sticky-by-construction: the scoped forms save/restore
    // self.flags around the body, so a flag derived from self.flags at
    // compile end would miss them; a parser-level latch cannot.
    saw_inline_ignorecase: bool,
}

impl Parser {
    fn peek(&self) -> Option<u32> {
        self.src.get(self.pos).copied()
    }
    fn peek2(&self) -> Option<u32> {
        self.src.get(self.pos + 1).copied()
    }
    fn bump(&mut self) -> Option<u32> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }
    fn eat(&mut self, c: u32) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn err(&self, msg: &str, offset: usize) -> crate::Flow {
        if std::env::var_os("AP_SRE_DEBUG").is_some() {
            eprintln!(
                "SRE-ERR msg={msg} pattern={:?} pos={}",
                String::from_utf8_lossy(&self.pat),
                self.pos
            );
        }
        re_error(msg, &self.pat, self.pos.saturating_sub(offset))
    }

    fn parse_alternation(&mut self) -> Result<Node, crate::Flow> {
        let mut branches = vec![self.parse_sequence()?];
        while self.eat(0x7c) {
            self.flags_prefix_end = usize::MAX;
            branches.push(self.parse_sequence()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            Ok(Node::Alt(branches))
        }
    }

    fn parse_sequence(&mut self) -> Result<Node, crate::Flow> {
        let mut items: Vec<Node> = Vec::new();
        loop {
            // T1 (_pydecimal/cookies/_attr_re VERBOSE): whitespace and
            // comment skipping loops back to the TOP so a ')' or '|'
            // reached through skipped text is re-examined by the loop-top
            // break (CPython strips whitespace before token dispatch).
            self.skip_verbose();
            match self.peek().map(pc) {
                None | Some('|') | Some(')') => break,
                _ => {}
            }
            let c = self.bump().unwrap();
            // gh #567: every token except '(' (whose parse_group re-opens
            // the flag prefix for (?i-style groups) closes the prefix.
            if pc(c) != '(' {
                self.flags_prefix_end = usize::MAX;
            }
            match pc(c) {
                '^' => {
                    items.push(Node::At(if self.flags & F_MULTILINE != 0 {
                        Anchor::BeginningLine
                    } else {
                        Anchor::Beginning
                    }));
                }
                '$' => {
                    items.push(Node::At(if self.flags & F_MULTILINE != 0 {
                        Anchor::EndLine
                    } else {
                        Anchor::End
                    }));
                }
                '.' => {
                    if self.flags & F_DOTALL != 0 {
                        items.push(Node::AnyCharAll);
                    } else {
                        items.push(Node::AnyChar);
                    }
                }
                '[' => items.push(self.parse_charset()?),
                '(' => items.push(self.parse_group()?),
                '\\' => {
                    let e = self.bump().ok_or_else(|| {
                        re_error("bad escape (end of pattern)", &self.pat, self.pat.len() - 1)
                    })?;
                    items.push(self.parse_escape(e)?);
                }
                '*' | '+' | '?' => {
                    // A quantifier here is either "nothing to repeat" (start
                    // of a sequence) or "multiple repeat" (a***). CPython
                    // distinguishes by whether the previous token exists.
                    let msg = if items.is_empty() {
                        "nothing to repeat"
                    } else {
                        "multiple repeat"
                    };
                    return Err(self.err(msg, 1));
                }
                '{' => {
                    // gh #549: a brace group that IS a valid quantifier must
                    // go through parse_quantifier here (CPython raises
                    // "nothing to repeat" for `{2}` and "multiple repeat" for
                    // `a{2}{3}`; only an INVALID brace form is a literal,
                    // and parse_quantifier restores pos for those).
                    // the '{' was consumed by the token bump; rewind so
                    // parse_quantifier sees it at self.peek().
                    self.pos -= 1;
                    let before = self.pos;
                    self.parse_quantifier(&mut items)?;
                    if self.pos == before {
                        self.pos += 1; // literal '{' (invalid quantifier form)
                        items.push(lit('{' as u32, &self.flags));
                    }
                }
                _ => items.push(lit(c, &self.flags)),
            }
            // CPython strips VERBOSE whitespace/comments BEFORE reading the
            // next token, and a quantifier is that next token — so `a + b`
            // under re.X is `a+b`, not "multiple repeat". Skip here too.
            self.skip_verbose();
            // quantifier?
            self.parse_quantifier(&mut items)?;
        }
        if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            Ok(Node::Seq(items))
        }
    }

    /// In VERBOSE mode, skip whitespace and `#`-to-EOL comments. No-op
    /// otherwise. Shared by the sequence loop-top and the pre-quantifier
    /// skip so both match CPython's sre_parse whitespace stripping.
    fn skip_verbose(&mut self) {
        if self.flags & F_VERBOSE == 0 {
            return;
        }
        loop {
            match self.peek().map(pc) {
                Some(ch) if ch.is_whitespace() => {
                    self.pos += 1;
                }
                Some('#') => {
                    self.pos += 1;
                    while let Some(nc) = self.bump() {
                        if pc(nc) == '\n' {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
    }

    fn parse_quantifier(&mut self, items: &mut Vec<Node>) -> Result<(), crate::Flow> {
        // gh #549: brace-quantifier errors report the '{' INDEX (CPython:
        // \b{2} -> 2, a{2}{3} -> 4, {2} -> 0); usize::MAX = non-brace form.
        let mut brace_pos = usize::MAX;
        // gh #552: the quantifier character itself is the error anchor for
        // nothing/multiple repeat (\b*? -> 2); the brace case overrides it.
        let q_start = self.pos;
        let (mut min, mut max) = match self.peek().map(pc) {
            Some('*') => {
                self.pos += 1;
                (0u32, u32::MAX)
            }
            Some('+') => {
                self.pos += 1;
                (1u32, u32::MAX)
            }
            Some('?') => {
                self.pos += 1;
                (0u32, 1u32)
            }
            Some('{') => {
                // {m}, {m,}, {m,n}; invalid forms are literals.
                let save = self.pos;
                brace_pos = save;
                self.pos += 1;
                let mut lo = String::new();
                while let Some(d) = self.peek() {
                    if is_digit(d) {
                        lo.push(ascii_ch(d));
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let lo_n: u32 = if lo.is_empty() {
                    0 // {,n} == {0,n}
                } else {
                    // CPython raises OverflowError (not re.error) when the
                    // repetition number does not fit.
                    lo.parse()
                        .map_err(|_| raise("OverflowError", "the repetition number is too large"))?
                };
                if lo_n >= 4294967295 {
                    return Err(raise("OverflowError", "the repetition number is too large"));
                }
                let hi_n = if self.eat(0x2c) {
                    let mut hi = String::new();
                    while let Some(d) = self.peek() {
                        if is_digit(d) {
                            hi.push(ascii_ch(d));
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    if hi.is_empty() {
                        u32::MAX
                    } else {
                        // CPython raises OverflowError (not re.error).
                        let h: u32 = hi.parse().map_err(|_| {
                            raise("OverflowError", "the repetition number is too large")
                        })?;
                        if h >= 4294967295 {
                            return Err(raise(
                                "OverflowError",
                                "the repetition number is too large",
                            ));
                        }
                        h
                    }
                } else {
                    lo_n
                };
                if !self.eat(0x7d) {
                    // not a quantifier: literal '{' — restore; the '{' we
                    // consumed was already pushed as a literal below? No:
                    // the caller pushed the literal already; just restore.
                    self.pos = save;
                    return Ok(());
                }
                if hi_n < lo_n {
                    return Err(self.err("min repeat greater than max repeat", self.pos - save - 1));
                }
                (lo_n, hi_n)
            }
            _ => return Ok(()),
        };
        let _ = &mut min;
        let mut greedy = true;
        let mut possessive = false;
        if self.eat(0x3f) {
            greedy = false;
        } else if self.eat(0x2b) {
            possessive = true;
        }
        // item = last item (unpacking non-capturing groups like CPython is
        // unnecessary — the matcher recurses through groups fine).
        let brace_pos = if brace_pos == usize::MAX {
            q_start
        } else {
            brace_pos
        };
        let last = items
            .pop()
            .ok_or_else(|| re_error("nothing to repeat", &self.pat, brace_pos))?;
        if matches!(last, Node::At(_)) {
            return Err(re_error("nothing to repeat", &self.pat, brace_pos));
        }
        if matches!(last, Node::Repeat { .. }) {
            // CPython: a** / a*+ / a*? all raise "multiple repeat".
            return Err(re_error("multiple repeat", &self.pat, brace_pos));
        }
        items.push(Node::Repeat {
            min,
            max,
            greedy,
            possessive,
            body: Box::new(last),
        });
        let _ = &mut max;
        Ok(())
    }

    fn parse_group(&mut self) -> Result<Node, crate::Flow> {
        // '(' already consumed.
        let start = self.pos - 1;
        if self.eat(0x3f) {
            let c = self
                .bump()
                .ok_or_else(|| self.err("unexpected end of pattern", 0))?;
            match pc(c) {
                'P' => {
                    if self.eat(0x3c) {
                        let name = self.read_group_name(0x3e)?;
                        let idx = self.open_group(Some(name))?;
                        let body = self.parse_alternation()?;
                        if !self.eat(0x29) {
                            return Err(
                                self.err("missing ), unterminated subpattern", self.pos - start)
                            );
                        }
                        self.close_group(idx, &body);
                        Ok(Node::Group {
                            index: Some(idx),
                            body: Box::new(body),
                        })
                    } else if self.eat(0x3d) {
                        let name = self.read_group_name(0x29)?;
                        let idx = *self.groupindex.get(&name).ok_or_else(|| {
                            self.err(&format!("unknown group name '{}'", name), name.len() + 1)
                        })?;
                        if self.open_groups.contains(&idx) {
                            return Err(self.err("cannot refer to an open group", name.len() + 1));
                        }
                        self.validate_lookbehind_ref(idx)?;
                        Ok(Node::Backref(idx))
                    } else {
                        let c2 = self.bump();
                        Err(self.err(
                            &format!(
                                "unknown extension ?P{}",
                                c2.map(cp_display).unwrap_or_default()
                            ),
                            3,
                        ))
                    }
                }
                ':' => {
                    let body = self.parse_alternation()?;
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    Ok(Node::Group {
                        index: None,
                        body: Box::new(body),
                    })
                }
                '#' => {
                    // comment group
                    loop {
                        match self.bump() {
                            None => {
                                return Err(
                                    self.err("missing ), unterminated comment", self.pos - start)
                                );
                            }
                            Some(x) if pc(x) == ')' => break,
                            _ => {}
                        }
                    }
                    Ok(Node::Empty)
                }
                '=' => {
                    let body = self.parse_alternation()?;
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    Ok(Node::Look {
                        ahead: true,
                        negative: false,
                        body: Box::new(body),
                    })
                }
                '!' => {
                    let body = self.parse_alternation()?;
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    Ok(Node::Look {
                        ahead: true,
                        negative: true,
                        body: Box::new(body),
                    })
                }
                '<' => {
                    let c2 = self
                        .bump()
                        .ok_or_else(|| self.err("unexpected end of pattern", 0))?;
                    if pc(c2) != '=' && pc(c2) != '!' {
                        return Err(self.err(&format!("unknown extension ?<{}", cp_display(c2)), 3));
                    }
                    self.lookbehind_depth += 1;
                    self.lookbehind_group_mark.push(self.ngroups);
                    let body = self.parse_alternation()?;
                    self.lookbehind_group_mark.pop();
                    self.lookbehind_depth -= 1;
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    let (lo, hi) = width_of_g(&body, &self.group_widths);
                    if lo != hi {
                        // deferred: raised after the full parse succeeds
                        self.lookbehind_width_err = true;
                    }
                    Ok(Node::Look {
                        ahead: false,
                        negative: pc(c2) == '!',
                        body: Box::new(body),
                    })
                }
                '(' => {
                    // conditional backreference group (?(1)y|n) / (?(name)y|n)
                    // Numeric refs are legal here (unlike (?P<name>) group
                    // NAMES), so read the raw name and let the digit branch
                    // below handle numbering.
                    let name = self.read_name(0x29, false)?;
                    let group: usize = if name.chars().all(|c| c.is_ascii_digit()) {
                        let n: usize = name
                            .parse()
                            .map_err(|_| self.err("bad group number", name.len() + 1))?;
                        if n == 0 {
                            return Err(self.err("bad group number", name.len() + 1));
                        }
                        // CPython: a conditional group ref to a nonexistent
                        // group is 'invalid group reference N at position P'
                        // (P = the first digit). Deferred check against the
                        // final group count (same machinery as \N refs).
                        self.pending_backrefs.push((n, self.pos - name.len() - 1));
                        n
                    } else {
                        // Non-numeric: must be a valid identifier, else
                        // CPython reports "bad character in group name".
                        let valid = name
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphabetic() || c == '_')
                            && name.chars().all(|c| c.is_alphanumeric() || c == '_');
                        if !valid {
                            return Err(self.err(
                                &format!("bad character in group name '{}'", name),
                                name.len() + 1,
                            ));
                        }
                        *self.groupindex.get(&name).ok_or_else(|| {
                            self.err(&format!("unknown group name '{}'", name), name.len() + 1)
                        })?
                    };
                    self.validate_lookbehind_ref(group)?;
                    let yes = self.parse_sequence()?;
                    let no = if self.eat(0x7c) {
                        Some(self.parse_sequence()?)
                    } else {
                        None
                    };
                    if self.peek().map(pc) == Some('|') {
                        return Err(self.err("conditional backref with more than two branches", 0));
                    }
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    Ok(Node::Cond {
                        group,
                        yes: Box::new(yes),
                        no: no.map(Box::new),
                    })
                }
                '>' => {
                    let body = self.parse_alternation()?;
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    Ok(Node::AtomicGroup(Box::new(body)))
                }
                '-' | 'i' | 'm' | 's' | 'x' | 'a' | 'u' | 'L' => self.parse_inline_flags(c, start),
                _ => Err(self.err(&format!("unknown extension ?{}", cp_display(c)), 2)),
            }
        } else {
            let idx = self.open_group(None)?;
            let body = self.parse_alternation()?;
            if !self.eat(0x29) {
                return Err(self.err("missing ), unterminated subpattern", self.pos - start));
            }
            self.close_group(idx, &body);
            Ok(Node::Group {
                index: Some(idx),
                body: Box::new(body),
            })
        }
    }

    fn parse_inline_flags(&mut self, first: u32, start: usize) -> Result<Node, crate::Flow> {
        // (?flags:...) or (?flags)... (global) or (?flags-flags:...)
        let mut add: u32 = 0;
        let mut del: u32 = 0;
        let mut c = first;
        let mut global = false;
        loop {
            let bit = match pc(c) {
                'i' => {
                    // gh #433: latch ANY inline IGNORECASE (global (?i) or
                    // scoped (?i:...)) so compute_first_set drops the
                    // prefilter regardless of compile flags.
                    self.saw_inline_ignorecase = true;
                    F_IGNORECASE
                }
                'L' => {
                    if self.pat_is_str {
                        return Err(self.err(
                            "bad inline flags: cannot use 'L' flag with a str pattern",
                            0,
                        ));
                    }
                    F_LOCALE
                }
                'm' => F_MULTILINE,
                's' => F_DOTALL,
                'u' => F_UNICODE,
                'x' => F_VERBOSE,
                'a' => F_ASCII,
                '-' => {
                    // negation part. gh #573: turning flags OFF cannot be a
                    // GLOBAL group in CPython - it forces the scoped form, so
                    // ')' (or EOF) after at least one deleted flag is
                    // "missing :", not "missing flag"; with zero deleted
                    // flags it stays "missing flag".
                    let mut del_count = 0usize;
                    loop {
                        let d = match self.bump() {
                            Some(d) => d,
                            None => {
                                return Err(if del_count > 0 {
                                    self.err("missing :", 0)
                                } else {
                                    self.err("missing flag", 0)
                                })
                            }
                        };
                        if pc(d) == ')' {
                            return Err(if del_count > 0 {
                                self.err("missing :", 1)
                            } else {
                                self.err("missing flag", 1)
                            });
                        }
                        match pc(d) {
                            ':' => {
                                // gh #573: '(?i-:y)' - the ':' after a bare '-'
                                // is "missing flag", not a valid empty del set.
                                if del_count == 0 {
                                    return Err(self.err("missing flag", 1));
                                }
                                break;
                            }
                            'i' => {
                                del |= F_IGNORECASE;
                                del_count += 1;
                            }
                            'm' => {
                                del |= F_MULTILINE;
                                del_count += 1;
                            }
                            's' => {
                                del |= F_DOTALL;
                                del_count += 1;
                            }
                            'x' => {
                                del |= F_VERBOSE;
                                del_count += 1;
                            }
                            'a' | 'u' | 'L' => {
                                // gh #546: CPython raises at the DELIMITER
                                // (the ')' or ':' that ends the flag group),
                                // i.e. the parse position AFTER the flag
                                // char - offset 0, not 1 (re_fuzz
                                // COMPILE_TEXT: "(?i)(?ai-a)" ref position
                                // 10 vs our 9; "(?-a:x)" ref 4 vs our 3).
                                return Err(self.err(
                                    "bad inline flags: cannot turn off flags 'a', 'u' and 'L'",
                                    0,
                                ));
                            }
                            _ => {
                                // gh #582: a SECOND '-' after flags were already
                                // deleted is CPython's "missing :" (the group
                                // must close with ':'), e.g. (?ai-x-).
                                if pc(d) == '-' && del_count > 0 {
                                    return Err(self.err("missing :", 1));
                                }
                                let m = if pc(d).is_alphabetic() {
                                    "unknown flag"
                                } else {
                                    "missing flag"
                                };
                                return Err(self.err(m, 1));
                            }
                        }
                    }
                    // after -: expects ':'
                    // gh #433 order fix (same as the plain ':' path below):
                    // flags must be in effect while the body is PARSED.
                    let saved = self.flags;
                    self.flags = (self.flags | add) & !del;
                    let scoped = self.parse_alternation()?;
                    if !self.eat(0x29) {
                        return Err(
                            self.err("missing ), unterminated subpattern", self.pos - start)
                        );
                    }
                    self.flags = saved;
                    return Ok(scoped);
                }
                _ => {
                    let m = if pc(c).is_alphabetic() {
                        "unknown flag"
                    } else {
                        "missing flag"
                    };
                    return Err(self.err(m, self.pos - start));
                }
            };
            add |= bit;
            if (bit & (F_ASCII | F_UNICODE | F_LOCALE)) != 0
                && (add & (F_ASCII | F_UNICODE | F_LOCALE)).count_ones() > 1
            {
                return Err(self.err(
                    "bad inline flags: flags 'a', 'u' and 'L' are incompatible",
                    0,
                ));
            }
            match self.bump() {
                None => return Err(self.err("missing -, : or )", 0)),
                Some(x) if pc(x) == ')' => {
                    global = true;
                    break;
                }
                Some(x) if pc(x) == ':' => break,
                Some(ch) => {
                    if !pc(ch).is_alphabetic() && pc(ch) != '-' {
                        return Err(self.err("missing -, : or )", 1));
                    }
                    c = ch;
                }
            }
        }
        if global {
            // Global flags: only in the LEADING run of flag groups (CPython:
            // "global flags not at the start of the expression"). Any item,
            // group or '|' before them closes the prefix.
            if start != self.flags_prefix_end {
                return Err(self.err(
                    "global flags not at the start of the expression",
                    self.pos - start,
                ));
            }
            self.flags_prefix_end = self.pos;
            self.flags = (self.flags | add) & !del;
            // Re-parse the rest with the new flags.
            let body = self.parse_alternation()?;
            return self.apply_verbose(body);
        }
        // gh #433 order fix: the flags must be IN EFFECT while the body is
        // PARSED (Literal/In→Ignore node choice, AnyChar vs AnyCharAll,
        // anchors, VERBOSE skipping all read self.flags at parse time), not
        // only around apply_verbose. The old order parsed the body with the
        // OLD flags — (?i:abc) never lowered its literals, (?s:.) stayed a
        // newline-excluding AnyChar, (?x: a b ) kept the spaces — and since
        // the parse-time IGNORECASE shape was absent, the first-set
        // prefilter computed an unfolded set for scoped-ic patterns too.
        let saved = self.flags;
        self.flags = (self.flags | add) & !del;
        let body = self.parse_alternation()?;
        if !self.eat(0x29) {
            return Err(self.err("missing ), unterminated subpattern", self.pos - start));
        }
        self.flags = saved;
        // gh #574: the scoped group must stay a GROUP node. Returning the body
        // bare made (?i:\b)* look like a quantified bare anchor -> "nothing
        // to repeat"; CPython accepts it (the anchor sits inside a group).
        // Same shape as (?:...), which already wraps.
        Ok(Node::Group {
            index: None,
            body: Box::new(body),
        })
    }

    fn apply_verbose(&self, n: Node) -> Result<Node, crate::Flow> {
        // VERBOSE was already honored at parse time (we check the flag in
        // parse_sequence), so nothing to transform here.
        Ok(n)
    }

    fn read_group_name(&mut self, term: u32) -> Result<String, crate::Flow> {
        // the caller has consumed the opening '<'; self.pos is the first
        // char of the name (the CPython error anchor for redefinitions).
        self.last_group_name_pos = self.pos;
        self.read_name(term, true)
    }

    /// Shared name reader. `ident`: enforce Python-identifier charset
    /// (group names only — \N{...} unicode names may contain spaces).
    fn read_name(&mut self, term: u32, ident: bool) -> Result<String, crate::Flow> {
        let start = self.pos;
        let mut name = String::new();
        loop {
            match self.bump() {
                None => {
                    if name.is_empty() {
                        return Err(self.err("missing group name", 0));
                    }
                    return Err(self.err(
                        &format!("missing {}, unterminated name", cp_display(term)),
                        name.len(),
                    ));
                }
                Some(c) if c == term => {
                    if name.is_empty() {
                        return Err(self.err("missing group name", 1));
                    }
                    // CPython: group names must be valid Python identifiers
                    // (sre_parse: "bad character in group name %a").
                    if ident {
                        let mut ok = name
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphabetic() || c == '_');
                        if ok {
                            ok = name.chars().all(|c| c.is_alphanumeric() || c == '_');
                        }
                        if !ok {
                            let bad = self.pos - name.len() - 1;
                            return Err(re_error(
                                &format!("bad character in group name '{}'", name),
                                &self.pat,
                                bad.max(start.saturating_sub(1)),
                            ));
                        }
                    }
                    return Ok(name);
                }
                Some(c) => match char::from_u32(c) {
                    Some(ch) => name.push(ch),
                    // A lone surrogate is never a valid group/name character;
                    // CPython rejects it as a bad character in the name.
                    None => {
                        return Err(self.err(
                            &format!("bad character in group name '{}'", cp_display(c)),
                            1,
                        ))
                    }
                },
            }
        }
    }

    fn open_group(&mut self, name: Option<String>) -> Result<usize, crate::Flow> {
        self.ngroups += 1;
        let idx = self.ngroups;
        self.open_groups.push(idx);
        if let Some(n) = name {
            if let Some(old) = self.groupindex.get(&n) {
                return Err(re_error(
                    &format!(
                        "redefinition of group name '{}' as group {}; was group {}",
                        n, idx, old
                    ),
                    &self.pat,
                    self.last_group_name_pos,
                ));
            }
            self.groupindex.insert(n, idx);
        }
        while self.group_widths.len() <= idx {
            self.group_widths.push(None);
        }
        Ok(idx)
    }

    fn close_group(&mut self, idx: usize, body: &Node) {
        let w = width_of_g(body, &self.group_widths);
        self.group_widths[idx] = Some(w);
        // Pop this group (and any inner stragglers from error paths).
        while let Some(top) = self.open_groups.last() {
            let t = *top;
            self.open_groups.pop();
            if t == idx {
                break;
            }
        }
    }

    fn validate_lookbehind_ref(&self, idx: usize) -> Result<(), crate::Flow> {
        if let Some(&mark) = self.lookbehind_group_mark.last() {
            if idx <= mark {
                return Ok(()); // target defined OUTSIDE this lookbehind
            }
            // gh #551: a reference (backref OR conditional) into a group that
            // lives in the SAME lookbehind is CPython's "cannot refer to
            // group defined in the same lookbehind subpattern" - not the
            // generic open-group message (re_fuzz COMPILE_TEXT: the
            // `(?<=(a)?b(?(1)c|d)+)` shape).
            return Err(self.err(
                "cannot refer to group defined in the same lookbehind subpattern",
                0,
            ));
        }
        // Forward refs are checked at end of parse (grouprefpos semantics).
        let _ = idx;
        Ok(())
    }

    fn parse_escape(&mut self, e: u32) -> Result<Node, crate::Flow> {
        let pat_is_str = self.pat_is_str;
        match pc(e) {
            'd' => Ok(Node::In(set_of(SetItem::Digit))),
            'D' => Ok(Node::In(set_of(SetItem::NotDigit))),
            's' => Ok(Node::In(set_of(SetItem::Space))),
            'S' => Ok(Node::In(set_of(SetItem::NotSpace))),
            'w' => Ok(Node::In(set_of(SetItem::Word))),
            'W' => Ok(Node::In(set_of(SetItem::NotWord))),
            'b' => Ok(Node::At(Anchor::Boundary)),
            'B' => Ok(Node::At(Anchor::NonBoundary)),
            'A' => Ok(Node::At(Anchor::Beginning)),
            'Z' => Ok(Node::At(Anchor::AbsoluteEnd)),
            // T1 (CPython 3.14 urllib.parse): \z — strict end-of-string
            // anchor (3.14 addition). Same semantics as \Z in this engine
            // (AbsoluteEnd never allows a trailing newline).
            'z' => Ok(Node::At(Anchor::AbsoluteEnd)),
            'a' => Ok(lit(0x07, &self.flags)),
            't' => Ok(lit(0x09, &self.flags)),
            'n' => Ok(lit(0x0a, &self.flags)),
            'f' => Ok(lit(0x0c, &self.flags)),
            'r' => Ok(lit(0x0d, &self.flags)),
            'v' => Ok(lit(0x0b, &self.flags)),
            'x' => {
                let h = self.read_hex(2)?;
                Ok(lit(h, &self.flags))
            }
            'u' if pat_is_str => {
                let h = self.read_hex(4)?;
                Ok(lit(h, &self.flags))
            }
            'u' => Err(self.err(&format!("bad escape \\{}", cp_display(e)), 2)),
            'U' if pat_is_str => {
                let h = self.read_hex(8)?;
                Ok(lit(h, &self.flags))
            }
            'U' => Err(self.err(&format!("bad escape \\{}", cp_display(e)), 2)),
            'N' if pat_is_str => {
                if !self.eat(0x7b) {
                    return Err(self.err("missing {", 0));
                }
                let name = self.read_name(0x7d, false)?;
                let c = unicodedata_lookup(&name).ok_or_else(|| {
                    self.err(
                        &format!("undefined character name '{}'", name),
                        name.len() + 4,
                    )
                })?;
                Ok(lit(c, &self.flags))
            }
            'N' => Err(self.err(&format!("bad escape \\{}", cp_display(e)), 2)),
            _ if pc(e).is_ascii_alphabetic() => {
                Err(self.err(&format!("bad escape \\{}", cp_display(e)), 2))
            }
            '0'..='9' => {
                // octal or backref. CPython (sre_parse): leading '0' means
                // octal (up to 3 digits); otherwise a group reference takes
                // AT MOST 2 digits and errors at the first digit's position.
                // T1 (email fcre octal ranges like \\041-\\176): a 3-digit
                // all-octal escape with a NONZERO first digit is still octal
                // (CPython \\176 == '~'); 2-digit nonzero stays a backref.
                // T1: 3-octal-digit escapes (e.g. \\176) are octal even with
                // a nonzero first digit; group refs are at most 2 digits.
                let max_digits = if (0x30..=0x37).contains(&e) { 3 } else { 2 };
                let mut digits = String::new();
                digits.push(ascii_ch(e));
                while let Some(d) = self.peek() {
                    if is_digit(d) && digits.len() < max_digits {
                        digits.push(ascii_ch(d));
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let all_octal = digits.bytes().all(|d| (b'0'..=b'7').contains(&d));
                if e == 0x30 || (digits.len() == 3 && all_octal && e != 0x38 && e != 0x39) {
                    // octal (3-digit all-octal form incl. nonzero first digit)
                    let v = u32::from_str_radix(digits.trim_start_matches('0').max("0"), 8)
                        .map_err(|_| self.err("bad escape", digits.len()))?;
                    if v > 0o377 {
                        return Err(self.err(
                            &format!("octal escape value {} outside of range 0-0o377", digits),
                            digits.len(),
                        ));
                    }
                    Ok(lit(v, &self.flags))
                } else {
                    // backreference (1-2 digits, both fit usize trivially)
                    let n: usize = digits.parse().unwrap();
                    if n == 0 {
                        return Err(self.err(&format!("bad escape \\{}", digits), digits.len()));
                    }
                    // RF-6: a numeric ref to a group still OPEN at this point
                    // is a compile error in CPython (e.g. ((b)\1)); error
                    // position is the backslash.
                    if self.open_groups.contains(&n) {
                        return Err(self.err("cannot refer to an open group", digits.len() + 1));
                    }
                    // gh #551: numeric refs honour the same lookbehind rule
                    // as named refs / conditionals.
                    if self.lookbehind_depth > 0 {
                        self.validate_lookbehind_ref(n)?;
                    }
                    self.pending_backrefs.push((n, self.pos - digits.len()));
                    Ok(if self.flags & F_IGNORECASE != 0 {
                        Node::BackrefIgnore(n)
                    } else {
                        Node::Backref(n)
                    })
                }
            }
            // Anything else (including a lone surrogate) is a literal code
            // point: CPython compiles a backslash + surrogate as a literal.
            _ => Ok(Node::Literal(e)),
        }
    }

    fn read_hex(&mut self, n: usize) -> Result<u32, crate::Flow> {
        let mut h = String::new();
        for _ in 0..n {
            match self.bump() {
                Some(c) if pc(c).is_ascii_hexdigit() => h.push(ascii_ch(c)),
                _ => {
                    return Err(self.err(&format!("incomplete escape \\x{}", h), h.len() + 2));
                }
            }
        }
        u32::from_str_radix(&h, 16).map_err(|_| self.err("bad escape", h.len()))
    }

    fn parse_charset(&mut self) -> Result<Node, crate::Flow> {
        // '[' consumed.
        let here = self.pos - 1;
        let mut set = CharSet::default();
        if self.eat(0x5e) {
            set.negate = true;
        }
        let mut first = true;
        loop {
            let c = self
                .bump()
                .ok_or_else(|| self.err("unterminated character set", self.pos - here))?;
            if pc(c) == ']' && !first {
                break;
            }
            first = false;
            let item: SetItem = if pc(c) == '\\' {
                let e = self
                    .bump()
                    .ok_or_else(|| self.err("bad escape (end of pattern)", self.pat.len() - 1))?;
                match pc(e) {
                    'd' => SetItem::Digit,
                    'D' => SetItem::NotDigit,
                    's' => SetItem::Space,
                    'S' => SetItem::NotSpace,
                    'w' => SetItem::Word,
                    'W' => SetItem::NotWord,
                    'b' => SetItem::Literal(0x08), // inside classes \b is backspace
                    _ => {
                        // reuse escape parsing for literals
                        let n = self.parse_escape(e)?;
                        match n {
                            Node::Literal(v) => SetItem::Literal(v),
                            Node::LiteralIgnore(v) => SetItem::LiteralIgnore(v),
                            other => {
                                return Err(bad_pattern(&format!(
                                    "internal: unsupported set item {:?}",
                                    other
                                )));
                            }
                        }
                    }
                }
            } else {
                mk_lit_item(c, &self.flags)
            };
            // range?
            if self.peek().map(pc) == Some('-')
                && self.peek2().map(|c| pc(c) != ']').unwrap_or(false)
            {
                self.pos += 1; // '-'
                let c2 = self.bump().unwrap();
                let item2: SetItem = if pc(c2) == '\\' {
                    let e = self.bump().ok_or_else(|| {
                        self.err("bad escape (end of pattern)", self.pat.len() - 1)
                    })?;
                    match pc(e) {
                        'd' | 'D' | 's' | 'S' | 'w' | 'W' => {
                            return Err(self.err(
                                &format!(
                                    "bad character range {}-\\{}",
                                    cp_display(c),
                                    cp_display(e)
                                ),
                                3,
                            ));
                        }
                        _ => {
                            let n = self.parse_escape(e)?;
                            match n {
                                Node::Literal(v) => SetItem::Literal(v),
                                Node::LiteralIgnore(v) => SetItem::LiteralIgnore(v),
                                _ => {
                                    return Err(self.err(
                                        &format!(
                                            "bad character range {}-\\{}",
                                            cp_display(c),
                                            cp_display(e)
                                        ),
                                        3,
                                    ));
                                }
                            }
                        }
                    }
                } else {
                    mk_lit_item(c2, &self.flags)
                };
                match (item, item2) {
                    (SetItem::Literal(a), SetItem::Literal(b)) => {
                        if b < a {
                            return Err(self.err(
                                &format!(
                                    "bad character range {}-{}",
                                    cp_display(c),
                                    cp_display(c2)
                                ),
                                cp_utf8_len(c) + 1 + cp_utf8_len(c2),
                            ));
                        }
                        set.items.push(SetItem::Range(a, b));
                    }
                    (SetItem::LiteralIgnore(a), SetItem::LiteralIgnore(b)) => {
                        if b < a {
                            return Err(self.err(
                                &format!(
                                    "bad character range {}-{}",
                                    cp_display(c),
                                    cp_display(c2)
                                ),
                                cp_utf8_len(c) + 1 + cp_utf8_len(c2),
                            ));
                        }
                        set.items.push(SetItem::RangeIgnore(a, b));
                    }
                    (SetItem::Literal(a), other) => {
                        // Left side was a literal, right side is a category:
                        // CPython errors ("bad character range").
                        let _ = a;
                        let _ = other;
                        return Err(self.err(
                            &format!("bad character range {}-{}", cp_display(c), cp_display(c2)),
                            cp_utf8_len(c) + 1 + cp_utf8_len(c2),
                        ));
                    }
                    _ => {
                        return Err(self.err(
                            &format!("bad character range {}-{}", cp_display(c), cp_display(c2)),
                            cp_utf8_len(c) + 1 + cp_utf8_len(c2),
                        ));
                    }
                }
            } else {
                set.items.push(item);
            }
        }
        Ok(set_node(set))
    }
}

// ===========================================================================
// Compile entry + top-level API
// ===========================================================================

pub(crate) fn compile_pattern(pattern: &[u8], flags: u32) -> Result<Compiled, crate::Flow> {
    // Always a str pattern here: bytes patterns are latin-1 decoded by the
    // re glue before they reach the engine.
    let is_str = true;
    let mut p = Parser {
        src: code_points(pattern),
        pat: pattern.to_vec(),
        pos: 0,
        flags,
        ngroups: 0,
        groupindex: HashMap::new(),
        group_widths: vec![None],
        lookbehind_depth: 0,
        open_groups: Vec::new(),
        pat_is_str: is_str,
        pending_backrefs: Vec::new(),
        saw_inline_ignorecase: false,
        lookbehind_width_err: false,
        lookbehind_group_mark: Vec::new(),
        last_group_name_pos: 0,
        flags_prefix_end: 0,
    };
    // fix_flags (str patterns: UNICODE implied, LOCALE/ASCII+UNICODE errors)
    if flags & F_LOCALE != 0 {
        return Err(bad_pattern("cannot use LOCALE flag with a str pattern"));
    }
    let mut flags = flags;
    if flags & F_ASCII == 0 {
        flags |= F_UNICODE;
    } else if flags & F_UNICODE != 0 {
        return Err(bad_pattern("ASCII and UNICODE flags are incompatible"));
    }
    p.flags = flags;
    let mut root = p.parse_alternation()?;
    if p.pos < p.src.len() {
        // must be unbalanced ')' — CPython reports its position
        return Err(p.err("unbalanced parenthesis", 0));
    }
    // forward backref validation (invalid group reference N at position P)
    for &(g, gpos) in &p.pending_backrefs {
        if g > p.ngroups {
            return Err(re_error(
                &format!("invalid group reference {}", g),
                pattern,
                gpos,
            ));
        }
    }
    // gh #548: lookbehind width is a COMPILER-time check in CPython (no
    // position; a later parse error would have aborted before this point).
    if p.lookbehind_width_err {
        return Err(bad_pattern("look-behind requires fixed-width pattern"));
    }
    // Expand ^/$ anchors according to MULTILINE (they were parsed with the
    // flag in scope, so nothing further).
    let _ = &mut root;
    let ngroups = p.ngroups;
    let mut indexgroup = vec![None; ngroups + 1];
    for (name, idx) in &p.groupindex {
        indexgroup[*idx] = Some(name.clone());
    }
    let grouporder: Vec<(String, usize)> = indexgroup
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(|(idx, name)| name.clone().map(|n| (n, idx)))
        .collect();
    let (min_w, _) = width_of(&root);
    // gh #431: unanchored-search prefilter (see Compiled::first_set).
    // gh #433: the parser's inline-IGNORECASE latch joins the compile flags
    // in the disable decision — inline (?i)/(?i:...) must also kill it.
    let first_set = compute_first_set(&root, flags, p.saw_inline_ignorecase);
    Ok(Compiled {
        pattern: pattern.to_vec(),
        flags,
        root,
        groups: ngroups,
        groupindex: p.groupindex,
        grouporder,
        indexgroup,
        min_width: min_w,
        first_set,
    })
}

// ===========================================================================
// Matcher (recursive backtracking, leftmost-first)
// ===========================================================================

const STEP_LIMIT: u64 = 4_000_000;

#[derive(Clone)]
pub(crate) struct MatchResult {
    pub start: usize,
    pub end: usize,
    /// Per-group (start, end); index 0 = whole match. Groups that did not
    /// participate are (usize::MAX, usize::MAX).
    pub spans: Vec<(usize, usize)>,
    /// gh #545: CPython match.lastindex = the group that CLOSED last (the
    /// matcher stamps each group's end write with an increasing counter),
    /// not the highest-numbered group that participated. Nested groups tie on
    /// end position; the INNER one closes first, so `((?P<a>1))` reports
    /// lastindex 1 and lastgroup None (re_fuzz strict, CI run 50668794737).
    pub lastindex: Option<usize>,
}

pub(crate) struct Matcher<'a> {
    /// Subject as code points (a lone surrogate is a D800..DFFF entry).
    pub text: &'a [u32],
    flags: u32,
    steps: Cell<u64>,
    /// CPython SRE `must_advance`: set by a scan loop right after it emitted
    /// an EMPTY match at a position. The next run() at that same position
    /// rejects zero-width results (re-run the engine from the same spot and
    /// let it backtrack to a consuming alternative, e.g. \d*? -> \d), and
    /// only advances the start once every attempt at that position is
    /// exhausted. Without this, `\d*?` over "0" yields ['', ''] matching
    /// [(0,0),(1,1)] where CPython yields ['', '0', ''] / [(0,0),(0,1),(1,1)].
    pub must_advance: bool,
}

use std::cell::Cell;

type MRes = Result<Option<usize>, crate::Flow>; // Ok(Some(end)) on match

impl<'a> Matcher<'a> {
    fn tick(&mut self) -> Result<(), crate::Flow> {
        let s = self.steps.get() + 1;
        self.steps.set(s);
        if s > STEP_LIMIT {
            Err(bad_pattern(
                "ap: matching step limit exceeded (documented divergence: CPython hangs)",
            ))
        } else {
            Ok(())
        }
    }

    fn is_word(&self, c: u32) -> bool {
        if self.flags & F_ASCII != 0 {
            matches!(c, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)
        } else {
            in_ranges(WORD_RANGES, c)
        }
    }

    fn at(&self, i: usize) -> Option<u32> {
        self.text.get(i).copied()
    }

    /// Match `node` at `pos`; on success call `k` with the new position.
    /// This is CPS style to get proper backtracking order without
    /// materializing all continuations.
    fn m(
        &mut self,
        node: &Node,
        pos: usize,
        groups: &mut Groups,
        k: &mut dyn FnMut(&mut Matcher<'a>, usize, &mut Groups) -> MRes,
    ) -> MRes {
        self.tick()?;
        match node {
            Node::Empty => k(self, pos, groups),
            Node::Literal(c) => {
                if self.at(pos) == Some(*c) {
                    k(self, pos + 1, groups)
                } else {
                    Ok(None)
                }
            }
            Node::LiteralIgnore(c) => {
                let t = match self.at(pos) {
                    Some(t) => t,
                    None => return Ok(None),
                };
                let tl = lower_cp(t);
                if tl == *c || self.uni_case_eq(tl, *c) {
                    k(self, pos + 1, groups)
                } else {
                    Ok(None)
                }
            }
            Node::NotLiteral(c) => match self.at(pos) {
                None => Ok(None),
                Some(t) if t == *c => Ok(None),
                Some(_) => k(self, pos + 1, groups),
            },
            Node::NotLiteralIgnore(c) => {
                let t = match self.at(pos) {
                    Some(t) => t,
                    None => return Ok(None),
                };
                let tl = lower_cp(t);
                if tl == *c || self.uni_case_eq(tl, *c) {
                    Ok(None)
                } else {
                    k(self, pos + 1, groups)
                }
            }
            Node::AnyChar => match self.at(pos) {
                Some(t) if t != 0x0a => k(self, pos + 1, groups),
                _ => Ok(None),
            },
            Node::AnyCharAll => {
                if self.at(pos).is_some() {
                    k(self, pos + 1, groups)
                } else {
                    Ok(None)
                }
            }
            Node::In(set) => match self.at(pos) {
                Some(t) if self.set_matches(set, t, false) => k(self, pos + 1, groups),
                _ => Ok(None),
            },
            Node::InIgnore(set) => match self.at(pos) {
                Some(t) if self.set_matches(set, t, true) => k(self, pos + 1, groups),
                _ => Ok(None),
            },
            Node::Seq(items) => {
                let ptr = items.as_ptr();
                let n = items.len();
                // items lives in the AST; transmute to 'a lifetime.
                let items2: *const Node = ptr;
                self.m_seq(items2, n, 0, pos, groups, k)
            }
            Node::Alt(branches) => {
                for b in branches {
                    if self.m(b, pos, groups, k)?.is_some() {
                        return Ok(Some(pos)); // value unused by k signature
                    }
                }
                Ok(None)
            }
            Node::Group { index, body } => match index {
                None => self.m(body, pos, groups, k),
                Some(gi) => {
                    let saved = groups.checkpoint(*gi);
                    let start = pos;
                    let ok = self.m(body, pos, groups, &mut |m, end, g| {
                        let prev = g.checkpoint(*gi);
                        g.set(*gi, (start, end));
                        // continue AFTER this group with the group set
                        match k(m, end, g) {
                            Ok(Some(x)) => Ok(Some(x)),
                            Ok(None) => {
                                g.rollback(*gi, prev);
                                Ok(None)
                            }
                            Err(e) => Err(e),
                        }
                    });
                    match ok {
                        Ok(Some(_)) => ok,
                        Ok(None) => {
                            groups.rollback(*gi, saved);
                            Ok(None)
                        }
                        Err(e) => Err(e),
                    }
                }
            },
            Node::AtomicGroup(body) => {
                // match body, then commit (no backtracking into it)
                let mut end_pos: Option<usize> = None;
                let r = self.m(body, pos, groups, &mut |_m, end, _g| {
                    end_pos = Some(end);
                    Ok(Some(end))
                })?;
                match r {
                    Some(_) => {
                        let end = end_pos.unwrap();
                        k(self, end, groups)
                    }
                    None => Ok(None),
                }
            }
            Node::Repeat {
                min,
                max,
                greedy,
                possessive,
                body,
            } => {
                if *possessive {
                    // Possessive = atomic(greedy repeat): consume the max,
                    // then ONE continuation attempt; no backtracking into
                    // the repetitions.
                    let inner = Node::Repeat {
                        min: *min,
                        max: *max,
                        greedy: true,
                        possessive: false,
                        body: body.clone(),
                    };
                    let mut committed_end: Option<usize> = None;
                    let r = self.m(&inner, pos, groups, &mut |_m, e, _g| {
                        committed_end = Some(e);
                        Ok(Some(e))
                    })?;
                    return match r {
                        Some(_) => k(self, committed_end.unwrap(), groups),
                        None => Ok(None),
                    };
                }
                self.m_repeat(*min, *max, *greedy, *possessive, body, pos, groups, k)
            }
            Node::Backref(gi) => {
                let (s, e) = groups.get(*gi);
                if s == usize::MAX {
                    // Unmatched group backref: CPython FAILS the match.
                    return Ok(None);
                }
                let len = e - s;
                if pos + len > self.text.len() {
                    return Ok(None);
                }
                if self.text[pos..pos + len] == self.text[s..e] {
                    k(self, pos + len, groups)
                } else {
                    Ok(None)
                }
            }
            Node::BackrefIgnore(gi) => {
                let (s, e) = groups.get(*gi);
                if s == usize::MAX {
                    return Ok(None);
                }
                let len = e - s;
                if pos + len > self.text.len() {
                    return Ok(None);
                }
                for j in 0..len {
                    let a = self.text[s + j];
                    let b = self.text[pos + j];
                    let al = lower_cp(a);
                    let bl = lower_cp(b);
                    if al != bl && !self.uni_case_eq(al, bl) {
                        return Ok(None);
                    }
                }
                k(self, pos + len, groups)
            }
            Node::Cond { group, yes, no } => {
                let (s, _) = groups.get(*group);
                let branch: &Node = if s != usize::MAX {
                    yes
                } else {
                    match no {
                        Some(n2) => n2,
                        None => &Node::Empty,
                    }
                };
                self.m(branch, pos, groups, k)
            }
            Node::Look {
                ahead,
                negative,
                body,
            } => {
                if !ahead {
                    let w = width_of(body).0;
                    if pos < w {
                        // gh #536 (re_fuzz linux CI): fewer characters behind
                        // than the lookbehind width - CPython treats "nothing
                        // behind" as typed: the positive form FAILS, the
                        // negative form SUCCEEDS. The old clamp (w.min(pos))
                        // re-based the window to 0 and matched the body
                        // against the FOLLOWING text, so (?<!a) on "a" wrongly
                        // failed and (?<=a) on "a" wrongly succeeded at 0.
                        if *negative {
                            k(self, pos, groups)
                        } else {
                            Ok(None)
                        }
                    } else {
                        let start = pos - w;
                        let saved = groups.snapshot();
                        let matched =
                            self.m(body, start, groups, &mut |_m, _e, _g| Ok(Some(_e)))?;
                        if *negative {
                            if matched.is_some() {
                                groups.restore(&saved);
                                Ok(None)
                            } else {
                                groups.restore(&saved);
                                k(self, pos, groups)
                            }
                        } else if matched.is_some() {
                            // CPython keeps captures from a positive lookaround.
                            k(self, pos, groups)
                        } else {
                            groups.restore(&saved);
                            Ok(None)
                        }
                    }
                } else {
                    let saved = groups.snapshot();
                    let matched = self.m(body, pos, groups, &mut |_m, _e, _g| Ok(Some(_e)))?;
                    if *negative {
                        if matched.is_some() {
                            groups.restore(&saved);
                            Ok(None)
                        } else {
                            groups.restore(&saved);
                            k(self, pos, groups)
                        }
                    } else if matched.is_some() {
                        k(self, pos, groups)
                    } else {
                        groups.restore(&saved);
                        Ok(None)
                    }
                }
            }
            Node::At(a) => {
                if self.anchor_holds(*a, pos) {
                    k(self, pos, groups)
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn m_seq(
        &mut self,
        items: *const Node,
        len: usize,
        idx: usize,
        pos: usize,
        groups: &mut Groups,
        k: &mut dyn FnMut(&mut Matcher<'a>, usize, &mut Groups) -> MRes,
    ) -> MRes {
        if idx == len {
            return k(self, pos, groups);
        }
        // SAFETY: idx < len (the idx == len arm returned above) and items points at
        // the first element of a len-element slice of the immutable pattern AST,
        // which is never mutated during a match, so items.add(idx) derefs a live Node.
        let item: &'a Node = unsafe { &*items.add(idx) };
        let rest = items;
        let rest_len = len;
        let next = idx + 1;
        self.m(item, pos, groups, &mut |m2, p2, g2| {
            m2.m_seq(rest, rest_len, next, p2, g2, k)
        })
    }

    #[allow(clippy::too_many_arguments)] // mirrors the CPython C-function signature shape
    fn m_repeat(
        &mut self,
        min: u32,
        max: u32,
        greedy: bool,
        possessive: bool,
        body: &Node,
        pos: usize,
        groups: &mut Groups,
        k: &mut dyn FnMut(&mut Matcher<'a>, usize, &mut Groups) -> MRes,
    ) -> MRes {
        self.m_repeat_rec(min, max, 0, greedy, possessive, body, pos, groups, k, pos)
    }

    #[allow(clippy::too_many_arguments)]
    fn m_repeat_rec(
        &mut self,
        min: u32,
        max: u32,
        count: u32,
        greedy: bool,
        possessive: bool,
        body: &Node,
        pos: usize,
        groups: &mut Groups,
        k: &mut dyn FnMut(&mut Matcher<'a>, usize, &mut Groups) -> MRes,
        _last_pos: usize,
    ) -> MRes {
        self.tick()?;
        let can_more = count < max;
        let try_more = move |m: &mut Matcher<'a>,
                             groups: &mut Groups,
                             k: &mut dyn FnMut(&mut Matcher<'a>, usize, &mut Groups) -> MRes|
              -> MRes {
            if !can_more {
                return k(m, pos, groups);
            }
            // Zero-width iteration protection: if the body matched empty at
            // the same position as the previous iteration, stop looping.
            let saved = groups.snapshot();
            let r = m.m(body, pos, groups, &mut |m2, p2, g2| {
                if p2 == pos && count + 1 > min {
                    // Zero-width iteration: CPython performs one more empty
                    // iteration (groups already set by the body) then stops
                    // looping — proceed to k once, no further repeats.
                    return k(m2, p2, g2);
                }
                m2.m_repeat_rec(
                    min,
                    max,
                    count + 1,
                    greedy,
                    possessive,
                    body,
                    p2,
                    g2,
                    k,
                    pos,
                )
            })?;
            if r.is_none() {
                groups.restore(&saved);
            }
            Ok(r.map(|_| pos))
        };
        if count < min {
            return try_more(self, groups, k);
        }
        if greedy {
            let more = try_more(self, groups, k)?;
            if more.is_some() {
                return Ok(more);
            }
            if possessive {
                return Ok(None);
            }
            k(self, pos, groups)
        } else {
            // lazy: try continuation first
            let r = k(self, pos, groups)?;
            if r.is_some() {
                return Ok(r);
            }
            try_more(self, groups, k)
        }
    }

    fn uni_case_eq(&self, a: u32, b: u32) -> bool {
        if a == b {
            return true;
        }
        if self.flags & F_ASCII != 0 {
            return false;
        }
        // _casefix extra cases (both directions)
        extra_cases(a).contains(&b) || extra_cases(b).contains(&a)
    }

    fn set_matches(&self, set: &CharSet, t: u32, ic: bool) -> bool {
        let c = t;
        let mut hit = false;
        for item in &set.items {
            let m = match item {
                SetItem::Literal(v) => c == *v,
                SetItem::LiteralIgnore(v) => {
                    let tl = lower_cp(t);
                    tl == *v || (ic && self.uni_case_eq(tl, *v))
                }
                SetItem::Range(lo, hi) => c >= *lo && c <= *hi,
                SetItem::RangeIgnore(lo, hi) => {
                    let tl = lower_cp(t);
                    (tl >= *lo && tl <= *hi)
                        || (ic && extra_cases(tl).iter().any(|x| x >= lo && x <= hi))
                }
                SetItem::Digit => {
                    if self.flags & F_ASCII != 0 {
                        (48..=57).contains(&c)
                    } else {
                        in_ranges(DIGIT_RANGES, c)
                    }
                }
                SetItem::NotDigit => {
                    let d = if self.flags & F_ASCII != 0 {
                        (48..=57).contains(&c)
                    } else {
                        in_ranges(DIGIT_RANGES, c)
                    };
                    !d
                }
                SetItem::Space => {
                    if self.flags & F_ASCII != 0 {
                        matches!(c, 0x09..=0x0d | 0x20)
                    } else {
                        in_ranges(SPACE_RANGES, c)
                    }
                }
                SetItem::NotSpace => {
                    let s2 = if self.flags & F_ASCII != 0 {
                        matches!(c, 0x09..=0x0d | 0x20)
                    } else {
                        in_ranges(SPACE_RANGES, c)
                    };
                    !s2
                }
                SetItem::Word => self.is_word(t),
                SetItem::NotWord => !self.is_word(t),
            };
            if m {
                hit = true;
                break;
            }
        }
        hit != set.negate
    }

    fn anchor_holds(&self, a: Anchor, pos: usize) -> bool {
        match a {
            Anchor::Beginning => pos == 0,
            Anchor::BeginningLine => pos == 0 || self.text[pos - 1] == 0x0a,
            Anchor::End => {
                pos == self.text.len()
                    || (self.flags & F_MULTILINE == 0
                        && pos == self.text.len() - 1
                        && self.text[pos] == 0x0a)
            }
            Anchor::EndLine => pos == self.text.len() || self.text[pos] == 0x0a,
            // \Z: absolute end of string only (CPython: unlike $, a trailing
            // newline does NOT satisfy \Z).
            Anchor::AbsoluteEnd => pos == self.text.len(),
            Anchor::Boundary | Anchor::NonBoundary => {
                let before = pos > 0 && self.is_word(self.text[pos - 1]);
                let after = pos < self.text.len() && self.is_word(self.text[pos]);
                let boundary = before != after;
                boundary == (a == Anchor::Boundary)
            }
        }
    }
}

// m_seq recursion: the AST (`items`) is an immutable borrow that outlives
// the matcher; Rust cannot express that through a `&mut Matcher` closure, so
// m_seq carries the rest-slice as a raw pointer and rebuilds the reference
// per level. Sound: the AST is never mutated during a match.
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn items_rest(items: &[Node], from: usize) -> *const Node {
    // SAFETY: from <= items.len() (slice bounds of a valid slice); the returned
    // raw pointer keeps no provenance beyond the slice's own lifetime — callers
    // (m_seq) only rebuild references while the AST borrow is live.
    unsafe { items.as_ptr().add(from) }
}

#[derive(Clone)]
pub(crate) struct Groups {
    pub spans: Vec<(usize, usize)>, // index 1..=ngroups
    /// Close-order stamps (gh #545): seq[gi] = the write counter value when
    /// group gi's end was last set; 0 = never set.
    pub seq: Vec<u64>,
    pub ctr: u64,
}

/// Snapshot/restore payload (spans + close order move together so backtrack
/// restores cannot desynchronise lastindex).
pub(crate) struct GroupsSnap {
    spans: Vec<(usize, usize)>,
    seq: Vec<u64>,
    ctr: u64,
}

impl Groups {
    fn new(n: usize) -> Self {
        Groups {
            spans: vec![(usize::MAX, usize::MAX); n + 1],
            seq: vec![0u64; n + 1],
            ctr: 0,
        }
    }
    fn get(&self, gi: usize) -> (usize, usize) {
        *self.spans.get(gi).unwrap_or(&(usize::MAX, usize::MAX))
    }
    fn set(&mut self, gi: usize, v: (usize, usize)) {
        if gi < self.spans.len() {
            self.spans[gi] = v;
            if gi >= 1 {
                self.ctr += 1;
                self.seq[gi] = self.ctr;
            }
        }
    }

    /// Capture a group's (span, close stamp) for a NON-stamping rollback.
    /// gh #547: restoring a failed group attempt through set() re-stamped the
    /// close counter, so an alternation branch that matched (a) and then
    /// failed left a phantom lastindex=1 even though the group's span was
    /// rolled back to non-participating (re_fuzz: `(a)\1|a|\w` lastindex
    /// ref None vs our 1).
    fn checkpoint(&self, gi: usize) -> ((usize, usize), u64) {
        (
            *self.spans.get(gi).unwrap_or(&(usize::MAX, usize::MAX)),
            self.seq.get(gi).copied().unwrap_or(0),
        )
    }

    /// Write back a checkpoint without disturbing the close-order counter.
    fn rollback(&mut self, gi: usize, snap: ((usize, usize), u64)) {
        if gi < self.spans.len() {
            self.spans[gi] = snap.0;
            self.seq[gi] = snap.1;
        }
    }

    /// Index of the group whose end was written most recently (CPython
    /// match.lastindex), or None when no group participated.
    fn lastindex(&self) -> Option<usize> {
        let mut best: Option<(u64, usize)> = None;
        for gi in 1..self.seq.len() {
            let q = self.seq[gi];
            if q > 0 && best.map(|(bq, _)| q > bq).unwrap_or(true) {
                best = Some((q, gi));
            }
        }
        best.map(|(_, gi)| gi)
    }
    fn snapshot(&self) -> GroupsSnap {
        GroupsSnap {
            spans: self.spans.clone(),
            seq: self.seq.clone(),
            ctr: self.ctr,
        }
    }
    fn restore(&mut self, snap: &GroupsSnap) {
        self.spans.clear();
        self.spans.extend_from_slice(&snap.spans);
        self.seq.clear();
        self.seq.extend_from_slice(&snap.seq);
        self.ctr = snap.ctr;
    }
}

impl<'a> Matcher<'a> {
    /// Search: leftmost match starting at each position in [from, end).
    ///
    /// Issue #30 proof (transmute REMOVED): `run` borrows the AST root for
    /// exactly the duration of the call and never lets the reference
    /// escape (m/m_seq carry node data only as re-borrows or raw pointers
    /// re-dereferenced inside the call). Every caller passes a root that
    /// outlives the statement: sre.rs pat_exec/pat_sub/pat_split/pat_findall
    /// and builtins_modules.rs re_dispatch `run_from` all borrow
    /// `&pat.compiled.root` (an Arc<PatBox> held across the call) or a
    /// local `wrapped` clone, with the local `chars` vec as the text.
    /// RE_CACHE reuse is not a hazard: the cache stores the Gc pattern
    /// OBJECT, and each match re-borrows through the live Arc — a cached
    /// Compiled can never dangle because no borrow outlives its `pat`
    /// parameter. The old transmute to &'a existed only so m_seq's
    /// re-built references type-checked; with m_seq re-dereferencing per
    /// level (see its SAFETY block), the extension is not needed here.
    fn run(
        &mut self,
        root: &Node,
        from: usize,
        end: usize,
        anchored_start: bool,
        ngroups: usize,
        prefilter: Option<&[u32]>,
    ) -> Result<Option<MatchResult>, crate::Flow> {
        let mut start = from;
        // must_advance pins the RE-RUN to the position where the previous
        // empty match landed: zero-width results there are rejected (forcing
        // a consuming alternative), but once the search moves on, empty
        // matches are allowed again (CPython clears must_advance when the
        // scan advances; keeping it would reject every later empty match -
        // the re_fuzz "0\na\n" case stopped after (1,1)).
        let mv_pin = if self.must_advance { Some(from) } else { None };
        loop {
            // gh #431: skip start positions whose first char cannot begin a
            // match (compile-time first-set prefilter; None = try all).
            // ANCHORED calls (match/fullmatch) must attempt exactly `from`:
            // the skip loop would move the anchor (re_differential lookbehind:
            // re.match(r'(?<=a)b','ab') — the anchor at 0 fails, and skipping
            // to the 'b' at pos 1 answered a match CPython never attempts).
            // For anchored calls the set only prunes the single attempt.
            if let Some(first) = prefilter {
                if anchored_start {
                    if start < end && !first.contains(&self.text[start]) {
                        return Ok(None);
                    }
                } else {
                    while start < end && !first.contains(&self.text[start]) {
                        start += 1;
                    }
                    if start >= end {
                        return Ok(None);
                    }
                }
            }
            let mut groups = Groups::new(ngroups);
            let mut result_end: Option<usize> = None;
            {
                // must_advance (CPython SRE_MATCH): reject a zero-width accept
                // AT THE CONTINUATION, so the matcher backtracks into a
                // consuming alternative at this same start (\d*? -> \d)
                // instead of the search skipping the position outright.
                let r = self.m(root, start, &mut groups, &mut |_m2, e, _g| {
                    if mv_pin == Some(start) && e == start {
                        return Ok(None);
                    }
                    result_end = Some(e);
                    Ok(Some(e))
                })?;
                if r.is_some() {
                    if let Some(endpos) = result_end {
                        let mut snap = groups.snapshot();
                        snap.spans[0] = (start, endpos);
                        let lastindex = groups.lastindex();
                        return Ok(Some(MatchResult {
                            start,
                            end: endpos,
                            spans: snap.spans,
                            lastindex,
                        }));
                    }
                }
            }
            if anchored_start || start >= end {
                return Ok(None);
            }
            start += 1;
        }
    }
}

// ===========================================================================
// Value layer: Pattern / Match objects + module API
// ===========================================================================

/// A compiled pattern wrapped for the interpreter.
pub(crate) struct PatBox {
    pub compiled: Compiled,
}

// 02.09a P3: RE_CACHE / PAT_TABLE / MATCH_TABLE moved to the RuntimeState
// tables (runtime_state.rs::RE_CACHE_T / PAT_TABLE_T / MATCH_TABLE_T). The
// thread_locals made compiled patterns cross-thread INVISIBLE (audit row:
// sre.rs:2017/2049/2050 — "PAT/MATCH keyed by Rc::as_ptr -> a worker
// matching a main-compiled re.Pattern misses"; RE_CACHE held Gc payloads).

/// CPython re._cache cap (libreftest MAXCACHE).
const RE_CACHE_MAX: usize = 512;

fn re_cache_lookup(key: &(Vec<u8>, u32)) -> Option<GcPyObject> {
    use crate::runtime_state as rs;
    rs::with_active(rs::RE_CACHE_T_acc(), |c| c.0.get(key).cloned())
}

fn re_cache_insert(key: (Vec<u8>, u32), o: GcPyObject) {
    use crate::runtime_state as rs;
    rs::with_active_mut(rs::RE_CACHE_T_acc(), |c| {
        let m = &mut c.0;
        let ord = &mut c.1;
        if m.contains_key(&key) {
            return;
        }
        if ord.len() >= RE_CACHE_MAX {
            // Evict the oldest entry (FIFO, close enough to CPython's
            // LRU-for-compile-purpose; the corpus pins no eviction order).
            let oldest = ord.remove(0);
            m.remove(&oldest);
        }
        ord.push(key.clone());
        m.insert(key, o);
    });
}

/// Module-level re.compile(path): consult the 512-entry pattern cache first
/// (CPython semantics: `re.compile(p) is re.compile(p)` for the SAME args),
/// minting and caching a fresh Pattern object on a miss. Called only where
/// the re module resolves compile/match/search/findall module-level calls.
pub(crate) fn cached_pattern_object(compiled: Compiled) -> Value {
    let key = (compiled.pattern.clone(), compiled.flags);
    if let Some(o) = re_cache_lookup(&key) {
        return Value::Obj(o);
    }
    let v = pattern_object(compiled);
    if let Value::Obj(o) = &v {
        re_cache_insert(key, o.clone());
    }
    v
}

type GcPyObject = std::sync::Arc<ap_obj::PyObject>;

pub(crate) fn pattern_object(compiled: Compiled) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::Opaque, "re.Pattern");
    // The Compiled engine rides a thread-local identity map (attrs carry the
    // Python-visible surface only).
    let key = compiled_identity(&o);
    let pat_rc: PatRc = Arc::new(PatBox { compiled });
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(vs("pattern"), s_wtf8(pat_rc.compiled.pattern.clone()));
        let _ = a.set(vs("flags"), vi(pat_rc.compiled.flags as i64));
        let _ = a.set(vs("groups"), vi(pat_rc.compiled.groups as i64));
        let gd = ap_obj::dict::PyDict::new();
        for (name, idx) in &pat_rc.compiled.grouporder {
            let _ = gd.set(vs(name.clone()), vi(*idx as i64));
        }
        let _ = a.set(vs("groupindex"), Value::Dict(gd));
    }
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(pattern_repr(&pat_rc.compiled));
    pat_table_insert(key, pat_rc);
    Value::Obj(o)
}

pub(crate) type PatRc = Arc<PatBox>;

// 02.09a P3: PAT_TABLE / MATCH_TABLE / their order ledgers live in the
// RuntimeState tables as (HashMap, Vec) rows — see the block comment above
// re_cache_lookup. The helper below takes the runtime_state table (NOT a
// LocalKey anymore).

const SRE_TABLE_CAP: usize = 1024;

fn pat_table_insert(key: usize, pat_rc: PatRc) {
    use crate::runtime_state as rs;
    rs::with_active_mut(rs::PAT_TABLE_T_acc(), |row| {
        let (ref mut m, ref mut ledger) = *row;
        if !m.contains_key(&key) {
            ledger.push(key);
            if ledger.len() > SRE_TABLE_CAP {
                let oldest = ledger.remove(0);
                m.remove(&oldest);
            }
        }
        m.insert(key, pat_rc);
    });
}

fn match_table_insert(key: usize, mb: Arc<MatchBox>) {
    use crate::runtime_state as rs;
    // T3-S2 (issue #20): the match payload must live as long as the MATCH
    // OBJECT, not the last-1024 window. The old fixed-cap ledger evicted the
    // row under a live object (finditer over a >1024-line source mints more
    // Matches than SRE_TABLE_CAP; a later match[0] on an EARLIER object then
    // raised "bad receiver for Match.__getitem__" — the vendored ast.py
    // _splitlines_no_ff path hit exactly this and blocked the
    // pydantic.json_schema import). Now: NO cap eviction. Reclamation is
    // liveness-driven via weak pins (same shape as SLOT_STORAGE_PINS, c018):
    // sre_match_evict_dead() drops rows whose pin died, and it rides the
    // existing evict_stale_tables major-GC sweep. A recycled address simply
    // overwrites its row (match_object always inserts).
    rs::with_active_mut(rs::MATCH_TABLE_T_acc(), |row| {
        let (ref mut m, ref mut ledger) = *row;
        if !m.contains_key(&key) {
            ledger.push(key);
        }
        m.insert(key, mb);
    });
    // Pin the owning object (a fresh insert or an overwrite refreshes it).
    // The pin is a Weak to the match OBJECT (the Value::Obj the caller
    // holds); when the object dies the sweep drops the row.
    rs::with_active_mut(rs::SRE_MATCH_PINS_T_acc(), |pins| {
        pins.insert(key, pin_slot_for_last_match());
    });
}

/// Weak pin to the most recently minted match object (match_object sets it
/// right after PyObject::new, before any matching callee can run — single-
/// threaded under the GIL protocol, so the "last" slot is exact).
thread_local! {
    static LAST_MATCH_PIN: std::cell::RefCell<Option<std::sync::Weak<ap_obj::PyObject>>> =
        const { std::cell::RefCell::new(None) };
}

fn pin_slot_for_last_match() -> std::sync::Weak<ap_obj::PyObject> {
    LAST_MATCH_PIN.with(|c| c.borrow().clone().unwrap_or_else(|| std::sync::Weak::new()))
}

/// Drop MATCH_TABLE rows whose owning Match object is dead. Called from the
/// evict_stale_tables major-GC sweep (threading.rs) — main thread only.
pub(crate) fn sre_match_evict_dead() -> usize {
    use crate::runtime_state as rs;
    let dead: Vec<usize> = rs::with_active(rs::SRE_MATCH_PINS_T_acc(), |pins| {
        pins.iter()
            .filter(|(_, p)| p.upgrade().is_none())
            .map(|(k, _)| *k)
            .collect()
    });
    if dead.is_empty() {
        return 0;
    }
    let mut freed = 0usize;
    rs::with_active_mut(rs::MATCH_TABLE_T_acc(), |row| {
        let (ref mut m, ref mut ledger) = *row;
        for k in &dead {
            if m.remove(k).is_some() {
                freed += 1;
            }
        }
        ledger.retain(|k| m.contains_key(k));
    });
    rs::with_active_mut(rs::SRE_MATCH_PINS_T_acc(), |pins| {
        for k in &dead {
            pins.remove(k);
        }
    });
    freed
}

fn compiled_identity(o: &GcPyObject) -> usize {
    std::sync::Arc::as_ptr(o) as *const u8 as usize
}

pub(crate) struct MatchBox {
    pub pattern: PatRc,
    /// Subject as WTF-8 bytes (a lone surrogate is legal).
    pub text: Vec<u8>,
    pub pos: usize,
    pub endpos: usize,
    pub result: MatchResult,
    /// gh #416: the subject was a bytes object — CPython surfaces group
    /// text as bytes for bytes subjects (platform.libc_ver decodes the
    /// groups; str groups crash it with AttributeError).
    pub is_bytes: bool,
}

pub(crate) fn pattern_of(obj: &Value) -> Option<PatRc> {
    if let Value::Obj(o) = obj {
        if o.name == "re.Pattern" {
            let key = compiled_identity(o);
            use crate::runtime_state as rs;
            return rs::with_active(rs::PAT_TABLE_T_acc(), |t| t.0.get(&key).cloned());
        }
    }
    None
}

pub(crate) fn match_of(obj: &Value) -> Option<Arc<MatchBox>> {
    if let Value::Obj(o) = obj {
        if o.name == "re.Match" {
            let key = compiled_identity(o);
            use crate::runtime_state as rs;
            return rs::with_active(rs::MATCH_TABLE_T_acc(), |t| t.0.get(&key).cloned());
        }
    }
    None
}

/// CPython Pattern repr: re.compile('pat', re.FLAG|...) with long names.
fn pattern_repr(c: &Compiled) -> String {
    let mut f = c.flags;
    let mut parts: Vec<&str> = Vec::new();
    // strip UNICODE (implicit, not shown) — CPython shows re.UNICODE only if
    // explicitly passed, but str patterns always end up with the bit; CPython
    // actually shows `re.UNICODE` for str patterns compiled with default
    // flags? No: repr(re.compile('a')) is "re.compile('a')". The UNICODE bit
    // IS set but repr masks it for str patterns.
    f &= !F_UNICODE;
    if f & F_IGNORECASE != 0 {
        parts.push("re.IGNORECASE");
    }
    if f & F_LOCALE != 0 {
        parts.push("re.LOCALE");
    }
    if f & F_MULTILINE != 0 {
        parts.push("re.MULTILINE");
    }
    if f & F_DOTALL != 0 {
        parts.push("re.DOTALL");
    }
    if f & F_VERBOSE != 0 {
        parts.push("re.VERBOSE");
    }
    if f & F_ASCII != 0 {
        parts.push("re.ASCII");
    }
    if f & 128 != 0 {
        parts.push("re.DEBUG");
    }
    let pat_escaped = py_repr_wtf8(&c.pattern);
    if parts.is_empty() {
        format!("re.compile({})", pat_escaped)
    } else {
        format!("re.compile({}, {})", pat_escaped, parts.join(" | "))
    }
}

/// Python str repr for a WTF-8 payload: surrogate-free payloads keep the
/// local rule set below (byte-identical to the pre-#59 output); a payload
/// carrying a lone surrogate uses the canonical ap-obj repr, which escapes
/// U+D800..U+DFFF as \udXXX.
fn py_repr_wtf8(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => py_repr_str(s),
        Err(_) => ap_obj::str_repr::str_repr(b),
    }
}

/// Python str repr with CPython quoting rules (simplified: prefer ' quotes,
/// escape \ ' \n \r \t and non-printables as \xNN/\uNNNN).
fn py_repr_str(s: &str) -> String {
    // CPython repr: ' unless the string contains ' and no " (then ").
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// CPython Match repr: <re.Match object; span=(0, 2), match='ab'>
fn match_repr(mb: &MatchBox) -> String {
    // result.start/end are CODE POINT indices (the matcher runs over
    // &[u32]); mb.text is WTF-8 bytes. Slice by code point, never by byte
    // (issue #59: a surrogate is 3 WTF-8 bytes; RF-1: byte slicing panicked
    // on multibyte subjects, e.g. re.search('b', 'ääb')).
    // gh #431: decode ONLY the matched span's bytes when the span is pure
    // ASCII (code point == byte there) — the full-subject decode cost is
    // O(window) per mint, and the vendored libc_ver scan mints ~9.5M Match
    // objects whose repr is never read. The span-slice keeps repr output
    // byte-identical; non-ASCII spans fall back to the full decode.
    let span_bytes = {
        // byte offset of code-point index: ASCII-prefixed scan over text
        // (subjects here are bytes-latin1 or str WTF-8; count chars cheaply
        // up to start by walking UTF-8 lead bytes).
        let mut cp = 0usize;
        let mut i = 0usize;
        let bytes = mb.text.as_slice();
        let target_start = mb.result.start;
        let target_end = mb.result.end;
        let mut byte_start = 0usize;
        let mut byte_end = bytes.len();
        while i < bytes.len() && cp < target_end {
            if cp == target_start {
                byte_start = i;
            }
            let b = bytes[i];
            let w = if b < 0x80 {
                1
            } else if b >> 5 == 0b110 {
                2
            } else if b >> 4 == 0b1110 {
                3
            } else if b >> 3 == 0b11110 {
                4
            } else {
                // WTF-8 surrogate encoding is 3 bytes (ED A0-BF ..); treat
                // any other lead as 1 to stay in bounds.
                1
            };
            i += w;
            cp += 1;
        }
        // gh #543 (re_fuzz linux CI run 50656911355): a ZERO-WIDTH match at
        // the scan's stop point (start == end == cp) never hits the in-loop
        // setter (the loop exits at cp == target_end), so byte_start stayed 0
        // and the repr sliced from the subject head: (?i:(?=a)) on
        // "x -ba--.ß" printed match='x -b' where CPython prints match=''.
        if cp == target_start {
            byte_start = i;
        }
        byte_end = i.min(bytes.len());
        if byte_start > byte_end {
            byte_start = byte_end;
        }
        bytes[byte_start..byte_end].to_vec()
    };
    let matched = if span_bytes.is_ascii() {
        span_bytes
    } else {
        let cps = code_points(&mb.text);
        let end = mb.result.end.min(cps.len());
        let start = mb.result.start.min(end);
        wtf8_of(&cps[start..end])
    };
    format!(
        "<re.Match object; span=({}, {}), match={}>",
        mb.result.start,
        mb.result.end,
        py_repr_wtf8(&matched)
    )
}

// ------------------------------------------------------------------ ops ---

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
pub(crate) struct PatOp;

/// Run one pattern op. `method` is match/fullmatch/search; `pos`/`endpos`
/// from args. Returns the Match PyObject or None.
pub(crate) fn pat_exec(
    pat: &PatRc,
    method: &str,
    text: &[u8],
    pos: usize,
    endpos: usize,
    is_bytes: bool,
) -> Result<Option<Value>, crate::Flow> {
    let chars: Vec<u32> = code_points(text);
    let end = endpos.min(chars.len());
    let c = &pat.compiled;
    let mut m = Matcher {
        text: &chars[..end],
        flags: c.flags,
        steps: Cell::new(0),
        must_advance: false,
    };
    let anchored = method == "match" || method == "fullmatch";
    let start = pos.min(end);
    let r = m.run(
        &c.root,
        start,
        end,
        anchored,
        c.groups,
        c.first_set.as_deref(),
    )?;
    if let Some(mut res) = r {
        if method == "fullmatch" && res.end != end {
            // retry: backtracking should reach full width; our CPS returns
            // the FIRST match, so implement fullmatch as anchored match of
            // (?:pat)\Z — wrap: re-run requiring end == end.
            // Cheap approach: scan all matches until end==endpos.
            // The engine returns leftmost-first; CPython fullmatch is
            // "the whole string must match", which the engine's first
            // match may not satisfy even though a later backtrack would.
            // Re-run with an appended absolute-end anchor (\Z semantics:
            // fullmatch must span the WHOLE string; $ would wrongly allow a
            // trailing newline).
            let wrapped = Node::Seq(vec![c.root.clone(), Node::At(Anchor::AbsoluteEnd)]);
            let mut m2 = Matcher {
                text: &chars[..end],
                flags: c.flags,
                steps: Cell::new(0),
                must_advance: false,
            };
            match m2.run(&wrapped, start, end, true, c.groups, None)? {
                Some(res2) => res = res2,
                None => return Ok(None),
            }
        }
        let mb = Arc::new(MatchBox {
            pattern: pat.clone(),
            text: text.to_vec(),
            pos,
            endpos: end,
            result: res,
            is_bytes,
        });
        return Ok(Some(match_object(mb)));
    }
    Ok(None)
}

pub(crate) fn match_object(mb: Arc<MatchBox>) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::Opaque, "re.Match");
    // Stamp the pin BEFORE match_table_insert reads it (match_object is the
    // only mint path; GIL protocol = single-threaded here).
    LAST_MATCH_PIN.with(|c| *c.borrow_mut() = Some(std::sync::Arc::downgrade(&o)));
    let key = compiled_identity(&o);
    // gh #431: repr stays EAGER (byte-exact repr(m) contract with the
    // re_differential suite) but match_repr now decodes only the matched
    // span, not the whole subject window — the vendored libc_ver scan mints
    // millions of Match objects whose repr is never read.
    let repr = match_repr(&mb);
    match_table_insert(key, mb);
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(repr);
    Value::Obj(o)
}

/// Group value extraction by index or name.
pub(crate) fn group_value(mb: &MatchBox, key: &Value) -> Result<Value, crate::Flow> {
    let idx: usize = match key {
        Value::Int(n) => n.to_i64().unwrap_or(-1) as usize,
        Value::Str(sv) => {
            let name = sv.as_str();
            match mb.pattern.compiled.groupindex.get(name) {
                Some(i) => *i,
                None => {
                    return Err(raise("IndexError", "no such group"));
                }
            }
        }
        _ => {
            return Err(raise(
                "TypeError",
                format!(
                    "group() argument must be str or int, not {}",
                    key.type_name()
                ),
            ));
        }
    };
    if idx > mb.pattern.compiled.groups {
        return Err(raise("IndexError", "no such group"));
    }
    let (s, e) = mb.result.spans[idx];
    if s == usize::MAX {
        return Ok(Value::None);
    }
    let chars: Vec<u32> = code_points(&mb.text);
    if mb.is_bytes {
        // gh #416: bytes-subject groups surface as bytes (latin-1 round
        // trip — 1 code point == 1 byte by the re glue's decode contract).
        let bytes: Vec<u8> = chars[s..e].iter().map(|&c| c as u8).collect();
        return Ok(Value::Bytes(std::sync::Arc::new(bytes)));
    }
    Ok(vs_cps(&chars[s..e]))
}

/// groups() / group(...) multi-arg.
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
pub(crate) fn match_groups_all(mb: &MatchBox, keys: &[Value]) -> Result<Vec<Value>, crate::Flow> {
    if keys.is_empty() {
        let mut out = Vec::new();
        for gi in 1..=mb.pattern.compiled.groups {
            out.push(group_value(mb, &vi(gi as i64))?);
        }
        Ok(out)
    } else {
        let mut out = Vec::new();
        for k in keys {
            out.push(group_value(mb, k)?);
        }
        Ok(out)
    }
}

pub(crate) fn group_span(mb: &MatchBox, idx: usize) -> (i64, i64) {
    let (s, e) = mb.result.spans[idx];
    if s == usize::MAX {
        (-1, -1)
    } else {
        (s as i64, e as i64)
    }
}

// -------------------------------------------------------------- template ---

/// Parse a sub() repl string into interleaved literals and group refs
/// (parse_template semantics).
pub(crate) enum ReplPart {
    /// WTF-8 bytes (a lone surrogate in the template is legal).
    Lit(Vec<u8>),
    Group(usize),
}

pub(crate) fn parse_repl(
    repl: &[u8],
    groups: usize,
    groupindex: &HashMap<String, usize>,
    pattern: Option<&[u8]>,
) -> Result<Vec<ReplPart>, crate::Flow> {
    let mut out: Vec<ReplPart> = Vec::new();
    let mut lit: Vec<u8> = Vec::new();
    let chars: Vec<u32> = code_points(repl);
    let mut i = 0;
    let flush = |lit: &mut Vec<u8>, out: &mut Vec<ReplPart>| {
        if !lit.is_empty() {
            out.push(ReplPart::Lit(std::mem::take(lit)));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if pc(c) == '\\' {
            if i + 1 >= chars.len() {
                return Err(bad_pattern("bad escape (end of pattern)"));
            }
            let e = chars[i + 1];
            i += 2;
            match pc(e) {
                'g' => {
                    if i >= chars.len() || pc(chars[i]) != '<' {
                        return Err(bad_pattern("missing <"));
                    }
                    i += 1;
                    let mut name = String::new();
                    while i < chars.len() && pc(chars[i]) != '>' {
                        name.push(pc(chars[i]));
                        i += 1;
                    }
                    if i >= chars.len() {
                        return Err(bad_pattern("missing >, unterminated name"));
                    }
                    i += 1;
                    let idx = if name.chars().all(|c| c.is_ascii_digit()) && !name.is_empty() {
                        let n: usize = name.parse().unwrap_or(999999);
                        if n >= 100 {
                            return Err(re_error(
                                &format!("invalid group reference {}", n),
                                pattern.unwrap_or(b""),
                                find_sub(repl, format!("\\g<{}", name).as_bytes()).unwrap_or(0),
                            ));
                        }
                        n
                    } else {
                        *groupindex.get(&name).ok_or_else(|| {
                            crate::builtins_modules::raise(
                                "IndexError",
                                format!("unknown group name '{}'", name),
                            )
                        })?
                    };
                    if idx > groups {
                        // CPython's parse_template error: position IN THE
                        // REPL at the reference; the error's .pattern is the
                        // compiled pattern (message format identical).
                        let pos = rfind_sub(repl, format!("\\g<{}>", name).as_bytes())
                            .map(|x| x + 1 + name.len())
                            .unwrap_or(0);
                        return Err(re_error(
                            &format!("invalid group reference {}", idx),
                            pattern.unwrap_or(b""),
                            pos,
                        ));
                    }
                    flush(&mut lit, &mut out);
                    out.push(ReplPart::Group(idx));
                }
                '0'..='9' => {
                    // B10: CPython parse_template reads at most TWO digits;
                    // "\01" is an octal escape (chr(1)), not group 1. The
                    // old code treated every two-digit sequence as a group
                    // reference.
                    let mut digits = String::new();
                    digits.push(ascii_ch(e));
                    while i < chars.len() && is_digit(chars[i]) && digits.len() < 2 {
                        digits.push(ascii_ch(chars[i]));
                        i += 1;
                    }
                    if digits.len() == 2 && digits.starts_with('0') {
                        // Octal escape: \0NN -> chr(0oNN).
                        let oct = u32::from_str_radix(&digits, 8).unwrap_or(0);
                        ap_obj::wtf8::push_cp(&mut lit, oct);
                    } else {
                        let n: usize = digits.parse().unwrap();
                        if n == 0 {
                            ap_obj::wtf8::push_cp(&mut lit, 0);
                        } else if n > groups {
                            // position in the REPL: the backslash of \n
                            let pos = rfind_sub(repl, format!("\\{}", digits).as_bytes())
                                .map(|x| x + 1)
                                .unwrap_or(0);
                            return Err(re_error(
                                &format!("invalid group reference {}", n),
                                pattern.unwrap_or(b""),
                                pos,
                            ));
                        } else {
                            flush(&mut lit, &mut out);
                            out.push(ReplPart::Group(n));
                        }
                    }
                }
                'n' => ap_obj::wtf8::push_cp(&mut lit, 0x0a),
                'r' => ap_obj::wtf8::push_cp(&mut lit, 0x0d),
                't' => ap_obj::wtf8::push_cp(&mut lit, 0x09),
                'b' => ap_obj::wtf8::push_cp(&mut lit, 0x08),
                'a' => ap_obj::wtf8::push_cp(&mut lit, 0x07),
                'f' => ap_obj::wtf8::push_cp(&mut lit, 0x0c),
                'v' => ap_obj::wtf8::push_cp(&mut lit, 0x0b),
                '\\' => ap_obj::wtf8::push_cp(&mut lit, 0x5c),
                // B10: CPython parse_template keeps a backslash followed by
                // a non-alphanumeric char literally (e.g. '\\\n' -> backslash
                // + newline); the old catch-all dropped the backslash.
                _ if !pc(e).is_ascii_alphanumeric() => {
                    ap_obj::wtf8::push_cp(&mut lit, 0x5c);
                    ap_obj::wtf8::push_cp(&mut lit, e);
                }
                _ if pc(e).is_ascii_alphabetic() => {
                    let pos = i.saturating_sub(2);
                    return Err(re_error(
                        &format!("bad escape \\{}", cp_display(e)),
                        pattern.unwrap_or(b""),
                        pos,
                    ));
                }
                _ => ap_obj::wtf8::push_cp(&mut lit, e),
            }
        } else {
            ap_obj::wtf8::push_cp(&mut lit, c);
            i += 1;
        }
    }
    flush(&mut lit, &mut out);
    Ok(out)
}

/// Expand a parsed repl against a match.
pub(crate) fn expand_repl(mb: &MatchBox, parts: &[ReplPart]) -> Result<Vec<u8>, crate::Flow> {
    let chars: Vec<u32> = code_points(&mb.text);
    let mut out: Vec<u8> = Vec::new();
    for p in parts {
        match p {
            ReplPart::Lit(s) => out.extend_from_slice(s),
            ReplPart::Group(gi) => {
                let (s, e) = mb.result.spans[*gi];
                if s != usize::MAX {
                    for cp in &chars[s..e] {
                        ap_obj::wtf8::push_cp(&mut out, *cp);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// B10: bytes-template variant of parse_repl. The engine matches over the
/// latin-1 decoding of the bytes pattern/subject, so group spans map 1:1
/// to bytes; literals are kept as bytes (latin-1 round-trip).
pub(crate) fn parse_repl_bytes(
    repl: &[u8],
    groups: usize,
    groupindex: &HashMap<String, usize>,
    pattern: Option<&[u8]>,
) -> Result<Vec<ReplPart>, crate::Flow> {
    // The bytes template is a latin-1 decode (1 byte == 1 code point); the
    // template grammar is identical, and the resulting literal chunks keep
    // that encoding (byte-identical to the pre-#59 String round-trip).
    let text: Vec<u8> = repl
        .iter()
        .map(|&c| c as char)
        .collect::<String>()
        .into_bytes();
    parse_repl(&text, groups, groupindex, pattern)
}

// ------------------------------------------------------------------ sub ---

pub(crate) fn pat_sub(
    pat: &PatRc,
    repl_parts: Option<Vec<ReplPart>>,
    repl_fn: Option<&Value>,
    text: &[u8],
    count: i64,
) -> Result<(Vec<u8>, i64), crate::Flow> {
    let chars: Vec<u32> = code_points(text);
    let c = &pat.compiled;
    let mut m = Matcher {
        text: &chars,
        flags: c.flags,
        steps: Cell::new(0),
        must_advance: false,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut last = 0usize;
    let mut n: i64 = 0;
    let mut pos = 0usize;
    while pos <= chars.len() {
        if count > 0 && n >= count {
            break;
        }
        let r = m.run(
            &c.root,
            pos,
            chars.len(),
            false,
            c.groups,
            c.first_set.as_deref(),
        )?;
        let res = match r {
            Some(r) => r,
            None => break,
        };
        for cp in &chars[last..res.start] {
            ap_obj::wtf8::push_cp(&mut out, *cp);
        }
        let mb = Arc::new(MatchBox {
            pattern: pat.clone(),
            text: text.to_vec(),
            pos: 0,
            endpos: chars.len(),
            result: res.clone(),
            is_bytes: false,
        });
        if let Some(f) = repl_fn {
            let rv = crate::interp::call_value_pub3(f, &[match_object(mb.clone())])?;
            match rv {
                Value::Str(sv) => out.extend_from_slice(sv.as_bytes()),
                Value::Bytes(b) => {
                    // bytes repl on str subject is a TypeError in CPython
                    let _ = b;
                    return Err(raise(
                        "TypeError",
                        "not all arguments converted during bytes formatting",
                    ));
                }
                other => {
                    let _ = other;
                    return Err(raise(
                        "TypeError",
                        "repl must be a string or callable, not NoneType",
                    ));
                }
            }
        } else {
            out.extend_from_slice(&expand_repl(&mb, repl_parts.as_ref().unwrap())?);
        }
        n += 1;
        // CPython empty-match semantics (SRE_STATE must_advance): after an
        // EMPTY match, re-run at the same spot with zero-width results
        // rejected, so a consuming alternative at that position is taken
        // next (\d*? over "0" -> '' then '0'); the start only advances once
        // that position is exhausted.
        if res.end == res.start {
            m.must_advance = true;
            last = res.end;
            pos = res.end;
        } else {
            m.must_advance = false;
            last = res.end;
            pos = res.end;
        }
    }
    if last < chars.len() {
        for cp in &chars[last..] {
            ap_obj::wtf8::push_cp(&mut out, *cp);
        }
    }
    Ok((out, n))
}

// ----------------------------------------------------------------- split ---

pub(crate) fn pat_split(
    pat: &PatRc,
    text: &[u8],
    maxsplit: i64,
) -> Result<Vec<Value>, crate::Flow> {
    let chars: Vec<u32> = code_points(text);
    let c = &pat.compiled;
    let mut m = Matcher {
        text: &chars,
        flags: c.flags,
        steps: Cell::new(0),
        must_advance: false,
    };
    let mut out: Vec<Value> = Vec::new();
    let mut last = 0usize;
    let mut n: i64 = 0;
    let mut pos = 0usize;
    while pos <= chars.len() {
        if maxsplit > 0 && n >= maxsplit {
            break;
        }
        let r = m.run(
            &c.root,
            pos,
            chars.len(),
            false,
            c.groups,
            c.first_set.as_deref(),
        )?;
        let res = match r {
            Some(r) => r,
            None => break,
        };
        out.push(vs_cps(&chars[last..res.start]));
        // captured groups appended
        for gi in 1..=c.groups {
            let (s, e) = res.spans[gi];
            if s == usize::MAX {
                out.push(Value::None);
            } else {
                out.push(vs_cps(&chars[s..e]));
            }
        }
        n += 1;
        // CPython _sre pattern_split: last = state.start = state.ptr with
        // must_advance set when the match was empty (sre.c split_impl); the
        // position does NOT jump by one - the next search re-attempts this
        // position with zero-width rejected and moves on by itself.
        last = res.end; // CPython: last = state.start = state.ptr (match END)
        pos = res.end;
        m.must_advance = res.end == res.start;
    }
    if last <= chars.len() {
        out.push(vs_cps(&chars[last.min(chars.len())..]));
    }
    Ok(out)
}

// -------------------------------------------------------------- findall ---

pub(crate) fn pat_findall(pat: &PatRc, text: &[u8]) -> Result<Vec<Value>, crate::Flow> {
    let chars: Vec<u32> = code_points(text);
    let c = &pat.compiled;
    let mut m = Matcher {
        text: &chars,
        flags: c.flags,
        steps: Cell::new(0),
        must_advance: false,
    };
    let mut out: Vec<Value> = Vec::new();
    let mut pos = 0usize;
    while pos <= chars.len() {
        let r = m.run(
            &c.root,
            pos,
            chars.len(),
            false,
            c.groups,
            c.first_set.as_deref(),
        )?;
        let res = match r {
            Some(r) => r,
            None => break,
        };
        let mb = Arc::new(MatchBox {
            pattern: pat.clone(),
            text: text.to_vec(),
            pos: 0,
            endpos: chars.len(),
            result: res.clone(),
            is_bytes: false,
        });
        if c.groups == 0 {
            out.push(vs_cps(&chars[res.start..res.end]));
        } else if c.groups == 1 {
            // RF-4: a NON-PARTICIPATING group yields '' in findall, not None
            // (CPython: re.findall('(a)|b', 'b') -> ['']).
            let (s, _) = res.spans[1];
            if s == usize::MAX {
                out.push(vs(String::new()));
            } else {
                out.push(group_value(&mb, &vi(1))?);
            }
        } else {
            let mut tup = Vec::new();
            for gi in 1..=c.groups {
                let (s, _e) = res.spans[gi];
                if s == usize::MAX {
                    // CPython findall: unmatched groups become ''
                    tup.push(vs(String::new()));
                } else {
                    tup.push(group_value(&mb, &vi(gi as i64))?);
                }
            }
            out.push(vtuple(tup));
        }
        if res.end == res.start {
            // CPython must_advance: keep the position, reject zero-width on
            // the retry so a consuming alternative at the same spot lands
            // next; run() advances the start when the spot is exhausted.
            pos = res.end;
            m.must_advance = true;
        } else {
            pos = res.end;
            m.must_advance = false;
        }
    }
    Ok(out)
}

/// re.escape (CPython 3.7+: only special chars escaped).
pub(crate) fn re_escape(pattern: &[u8]) -> Vec<u8> {
    const SPECIAL: &[u8] = b"()[]{}?*+-|^$\\.&~# \t\n\r\x0b\x0c";
    let mut out = Vec::with_capacity(pattern.len() * 2);
    for cp in code_points(pattern) {
        if cp < 0x80 && SPECIAL.contains(&(cp as u8)) {
            ap_obj::wtf8::push_cp(&mut out, 0x5c);
        }
        ap_obj::wtf8::push_cp(&mut out, cp);
    }
    out
}

/// Build a fresh matcher over `chars` for `pat`.
pub(crate) fn engine_for<'a>(pat: &PatRc, chars: &'a [u32]) -> Matcher<'a> {
    Matcher {
        text: chars,
        flags: pat.compiled.flags,
        steps: Cell::new(0),
        must_advance: false,
    }
}

/// Run one leftmost search from `pos` (non-anchored).
pub(crate) fn run_from(
    m: &mut Matcher,
    pat: &PatRc,
    pos: usize,
) -> Result<Option<MatchResult>, crate::Flow> {
    m.run(
        &pat.compiled.root,
        pos,
        m.text.len(),
        false,
        pat.compiled.groups,
        pat.compiled.first_set.as_deref(),
    )
}

/// pattern_object from an already-boxed pattern (compile_arg path).
pub(crate) fn pattern_object_patbox(pat: PatRc) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::Opaque, "re.Pattern");
    let key = compiled_identity(&o);
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(vs("pattern"), s_wtf8(pat.compiled.pattern.clone()));
        let _ = a.set(vs("flags"), vi(pat.compiled.flags as i64));
        let _ = a.set(vs("groups"), vi(pat.compiled.groups as i64));
        let gd = ap_obj::dict::PyDict::new();
        for (name, idx) in &pat.compiled.grouporder {
            let _ = gd.set(vs(name.clone()), vi(*idx as i64));
        }
        let _ = a.set(vs("groupindex"), Value::Dict(gd));
    }
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(pattern_repr(&pat.compiled));
    pat_table_insert(key, pat);
    Value::Obj(o)
}
