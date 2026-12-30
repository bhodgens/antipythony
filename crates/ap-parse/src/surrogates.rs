//! B2/F1: lone-surrogate string literals (parser-layer entry).
//!
//! ruff_python_parser 0.0.4 maps every `\u`/`\U` escape in D800..DFFF to
//! U+FFFD at parse time (string.rs:179) because a Rust `char` cannot hold
//! a lone surrogate. CPython keeps them: `"\ud800"` is a 1-code-point str
//! that raises UnicodeEncodeError on `.encode("utf-8")`.
//!
//! This module re-decodes the CONTENT of every accepted string literal
//! from the original source with CPython escape semantics. It does NOT put
//! WTF-8 bytes into the ruff AST any more (B2: a `str` cannot hold
//! U+D800..U+DFFF, so `from_utf8_unchecked` was unsound):
//!
//!  * the ruff AST keeps ruff's own valid-UTF-8 form (U+FFFD per lone
//!    surrogate — see design §4.6 item 3, an `ast.dump` divergence);
//!  * the true code points are recorded in a SIDE TABLE keyed by the
//!    literal's source range. Lowering reads it and emits the byte
//!    carrier (`Expr::LitWtf8`), so no `str` ever sees surrogate bytes.
//!
//! The shim runs AFTER ruff accepts the program: malformed escapes
//! already failed ruff's parse, so re-decoding cannot introduce new
//! syntax errors. Raw strings keep their content verbatim (no escapes).
//!
//! The same helpers live in ap-obj::wtf8 for the runtime; ap-obj cannot
//! depend on ap-parse (crate-layering rule: the object model sits below
//! the frontend), so the small codec is duplicated with a cross-reference.
//! Keep the two in sync.

use ruff_python_ast as ast;
use std::collections::BTreeMap;

/// Side table: literal source range → its true code points (surrogates as
/// D800..DFFF). Only literals whose decoded content carries a lone
/// surrogate get an entry, so lookups miss on every ordinary literal.
pub type SurrogateTable = BTreeMap<(u32, u32), Vec<u32>>;

/// A re-decoded literal: ruff-valid text plus the true code points when the
/// content carries a lone surrogate.
pub struct DecodedContent {
    /// Valid UTF-8 (a lone surrogate appears as U+FFFD). This is what the
    /// ruff AST stores.
    pub text: String,
    /// `Some(code points)` iff `text` came from content with a surrogate.
    pub cps: Option<Vec<u32>>,
}

/// True if `b` contains a WTF-8 lone-surrogate sequence (ED A0..BF ..).
/// Valid UTF-8 never contains these bytes, so this is a cheap scan.
pub fn has_surrogates_bytes(b: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i] == 0xED && (0xA0..=0xBF).contains(&b[i + 1]) {
            return true;
        }
        i += 1;
    }
    false
}

/// Encode one code point (possibly a lone surrogate) as WTF-8 bytes.
///
/// B2/F1: appends raw bytes — no `from_utf8_unchecked`, no `str`.
pub fn push_cp(out: &mut Vec<u8>, cp: u32) {
    let mut buf = [0u8; 4];
    let n = if cp < 0x80 {
        buf[0] = cp as u8;
        1
    } else if cp < 0x800 {
        buf[0] = 0xC0 | (cp >> 6) as u8;
        buf[1] = 0x80 | (cp & 0x3F) as u8;
        2
    } else if cp < 0x10000 {
        buf[0] = 0xE0 | (cp >> 12) as u8;
        buf[1] = 0x80 | ((cp >> 6) & 0x3F) as u8;
        buf[2] = 0x80 | (cp & 0x3F) as u8;
        3
    } else {
        buf[0] = 0xF0 | (cp >> 18) as u8;
        buf[1] = 0x80 | ((cp >> 12) & 0x3F) as u8;
        buf[2] = 0x80 | ((cp >> 6) & 0x3F) as u8;
        buf[3] = 0x80 | (cp & 0x3F) as u8;
        4
    };
    out.extend_from_slice(&buf[..n]);
}

/// Build WTF-8 bytes from code points (surrogates allowed).
pub fn from_code_points(cps: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let mut out = Vec::new();
    for cp in cps {
        push_cp(&mut out, cp);
    }
    out
}

/// Iterate the code points of a WTF-8 byte payload. Fast path: valid
/// UTF-8 (checked `from_utf8`); the slow path handles surrogate sequences.
pub fn code_points(b: impl AsRef<[u8]>) -> Vec<u32> {
    let b = b.as_ref();
    if let Ok(s) = std::str::from_utf8(b) {
        return s.chars().map(|c| c as u32).collect();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let x = b[i];
        let (cp, n) = if x < 0x80 {
            (x as u32, 1)
        } else if x < 0xE0 {
            (((x as u32 & 0x1F) << 6) | (b[i + 1] as u32 & 0x3F), 2)
        } else if x < 0xF0 {
            (
                ((x as u32 & 0x0F) << 12)
                    | ((b[i + 1] as u32 & 0x3F) << 6)
                    | (b[i + 2] as u32 & 0x3F),
                3,
            )
        } else {
            (
                ((x as u32 & 0x07) << 18)
                    | ((b[i + 1] as u32 & 0x3F) << 12)
                    | ((b[i + 2] as u32 & 0x3F) << 6)
                    | (b[i + 3] as u32 & 0x3F),
                4,
            )
        };
        if i + n > b.len() {
            break;
        }
        out.push(cp);
        i += n;
    }
    out
}

/// Code-point count of a WTF-8 byte payload.
pub fn cp_len(b: impl AsRef<[u8]>) -> usize {
    let b = b.as_ref();
    if let Ok(s) = std::str::from_utf8(b) {
        return s.chars().count();
    }
    code_points(b).len()
}

/// Re-decode a string literal's raw content with CPython escape rules,
/// emitting WTF-8 bytes for lone surrogates. `raw` = r/R prefix (no
/// escapes). `fmiddle` = f/t-string middle chunk: doubled braces {{ }}
/// collapse to one brace (ruff's parse_interpolated_string_middle
/// semantics).
pub fn decode_content(content: &str, raw: bool, fmiddle: bool) -> DecodedContent {
    if raw {
        return DecodedContent {
            text: content.to_string(),
            cps: None,
        };
    }
    let b = content.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(content.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c != b'\\' {
            if fmiddle && (c == b'{' || c == b'}') {
                // Doubled brace collapses; a lone brace in a middle chunk
                // is kept verbatim (ruff only sees escaped/doubled ones).
                if i + 1 < b.len() && b[i + 1] == c {
                    out.push(c);
                    i += 2;
                    continue;
                }
            }
            // Copy one UTF-8 scalar verbatim (source is a valid `str`, so
            // this slice is always on a scalar boundary).
            let ch_len = utf8_len(c);
            out.extend_from_slice(&content.as_bytes()[i..i + ch_len]);
            i += ch_len;
            continue;
        }
        // Escape sequence.
        i += 1;
        if i >= b.len() {
            // Trailing backslash: ruff keeps it in f-string middles; in a
            // plain literal this cannot occur (parse would have failed).
            out.push(b'\\');
            break;
        }
        let e = b[i];
        i += 1;
        match e {
            b'\\' => out.push(b'\\'),
            b'\'' => out.push(b'\''),
            b'"' => out.push(b'"'),
            b'a' => out.push(0x07),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0c),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'v' => out.push(0x0b),
            b'\n' => {} // line continuation: dropped
            b'\r' => {
                if i < b.len() && b[i] == b'\n' {
                    i += 1;
                }
            }
            b'0'..=b'7' => {
                // Octal: up to 3 digits total (the first is `e`).
                let mut v = (e - b'0') as u32;
                let mut n = 1;
                while n < 3 && i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                    v = v * 8 + (b[i] - b'0') as u32;
                    i += 1;
                    n += 1;
                }
                push_cp(&mut out, v);
            }
            b'x' => {
                let (v, ni) = hex_escape(b, i, 2);
                i = ni;
                push_cp(&mut out, v);
            }
            b'u' => {
                let (v, ni) = hex_escape(b, i, 4);
                i = ni;
                push_cp(&mut out, v); // surrogate range kept as WTF-8
            }
            b'U' => {
                let (v, ni) = hex_escape(b, i, 8);
                i = ni;
                push_cp(&mut out, v);
            }
            b'N' => {
                // \N{name}: ruff already validated the name; resolve via
                // the same unicode_names2 table ruff uses.
                if i < b.len() && b[i] == b'{' {
                    if let Some(close) = content[i..].find('}') {
                        let name = &content[i + 1..i + close];
                        if let Some(ch) = unicode_names2::character(name) {
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        i += close + 1;
                    }
                }
            }
            other => {
                // Unknown escape: CPython keeps backslash + char.
                out.push(b'\\');
                let ch_len = utf8_len(other);
                out.extend_from_slice(&content.as_bytes()[i - 1..i - 1 + ch_len]);
                i += ch_len - 1;
            }
        }
    }
    // B2/F1: the AST must stay ruff-valid, so surrogate payloads are
    // reported as code points and stored as U+FFFD; everything else is the
    // same checked UTF-8 text as before.
    if !has_surrogates_bytes(&out) {
        match String::from_utf8(out) {
            Ok(text) => DecodedContent { text, cps: None },
            // Unreachable by construction (the encoder only emits
            // well-formed sequences) — degrade to the code-point path
            // rather than panicking.
            Err(e) => decoded_from_cps(code_points(e.as_bytes())),
        }
    } else {
        decoded_from_cps(code_points(&out))
    }
}

fn decoded_from_cps(cps: Vec<u32>) -> DecodedContent {
    let mut text = String::with_capacity(cps.len());
    for cp in &cps {
        text.push(char::from_u32(*cp).unwrap_or('\u{FFFD}'));
    }
    DecodedContent {
        text,
        cps: Some(cps),
    }
}
fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first < 0xE0 {
        2
    } else if first < 0xF0 {
        3
    } else {
        4
    }
}

/// Read exactly `n` hex digits at b[i..]; ruff already validated them.
fn hex_escape(b: &[u8], i: usize, n: usize) -> (u32, usize) {
    let mut v = 0u32;
    let mut j = i;
    for _ in 0..n {
        if j >= b.len() {
            break;
        }
        let d = (b[j] as char).to_digit(16).unwrap_or(0);
        v = v * 16 + d;
        j += 1;
    }
    (v, j)
}

/// True if the content has a `\u`/`\U` escape (the only escapes ruff
/// destroys). Cheap pre-scan so the shim skips untouched literals.
fn needs_redecode(content: &str) -> bool {
    let b = content.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'\\' && (b[i + 1] == b'u' || b[i + 1] == b'U') {
            return true;
        }
        i += 1;
    }
    false
}

/// Patch every string-literal value in the module whose content carries
/// a `\u`/`\U` escape. Walks the full ruff AST (mutable) and returns the
/// side table of literal range -> true code points for surrogate payloads.
pub fn patch_module(
    module: &mut ast::ModModule,
    source: &str,
) -> (SurrogateTable, Vec<InvalidEscapeWarn>) {
    let mut ctx = Ctx {
        source,
        table: SurrogateTable::new(),
        escape_warns: Vec::new(),
    };
    for stmt in &mut module.body {
        patch_stmt(stmt, &mut ctx);
    }
    (ctx.table, ctx.escape_warns)
}

/// Walk state: the source text plus the surrogate side table being built.
/// Threaded through every `patch_*` helper (no globals, no interior
/// mutability — the parser stays reentrant).
use crate::lowering::InvalidEscapeWarn;

struct Ctx<'a> {
    source: &'a str,
    table: SurrogateTable,
    /// js23: one record per string literal with an invalid escape (the
    /// FIRST only - CPython tokens.c warns once per literal).
    escape_warns: Vec<InvalidEscapeWarn>,
}

fn patch_stmt(stmt: &mut ast::Stmt, ctx: &mut Ctx<'_>) {
    use ast::Stmt::*;
    match stmt {
        FunctionDef(f) => {
            for d in &mut f.decorator_list {
                patch_expr(&mut d.expression, ctx);
            }
            if let Some(tp) = &mut f.type_params {
                patch_type_params(tp, ctx);
            }
            patch_parameters(&mut f.parameters, ctx);
            if let Some(r) = &mut f.returns {
                patch_expr(r, ctx);
            }
            for s in &mut f.body {
                patch_stmt(s, ctx);
            }
        }
        ClassDef(c) => {
            for d in &mut c.decorator_list {
                patch_expr(&mut d.expression, ctx);
            }
            if let Some(tp) = &mut c.type_params {
                patch_type_params(tp, ctx);
            }
            if let Some(a) = &mut c.arguments {
                patch_arguments(a, ctx);
            }
            for s in &mut c.body {
                patch_stmt(s, ctx);
            }
        }
        Return(r) => {
            if let Some(v) = &mut r.value {
                patch_expr(v, ctx);
            }
        }
        Delete(d) => {
            for t in &mut d.targets {
                patch_expr(t, ctx);
            }
        }
        TypeAlias(t) => {
            patch_expr(&mut t.name, ctx);
            if let Some(tp) = &mut t.type_params {
                patch_type_params(tp, ctx);
            }
            patch_expr(&mut t.value, ctx);
        }
        Assign(a) => {
            patch_expr(&mut a.value, ctx);
            for t in &mut a.targets {
                patch_expr(t, ctx);
            }
        }
        AugAssign(a) => {
            patch_expr(&mut a.value, ctx);
            patch_expr(&mut a.target, ctx);
        }
        AnnAssign(a) => {
            if let Some(v) = &mut a.value {
                patch_expr(v, ctx);
            }
            patch_expr(&mut a.annotation, ctx);
            patch_expr(&mut a.target, ctx);
        }
        For(f) => {
            patch_expr(&mut f.iter, ctx);
            patch_expr(&mut f.target, ctx);
            for s in &mut f.body {
                patch_stmt(s, ctx);
            }
            for s in &mut f.orelse {
                patch_stmt(s, ctx);
            }
        }
        While(w) => {
            patch_expr(&mut w.test, ctx);
            for s in &mut w.body {
                patch_stmt(s, ctx);
            }
            for s in &mut w.orelse {
                patch_stmt(s, ctx);
            }
        }
        If(i) => {
            patch_expr(&mut i.test, ctx);
            for s in &mut i.body {
                patch_stmt(s, ctx);
            }
            for cl in &mut i.elif_else_clauses {
                if let Some(t) = &mut cl.test {
                    patch_expr(t, ctx);
                }
                for s in &mut cl.body {
                    patch_stmt(s, ctx);
                }
            }
        }
        With(w) => {
            for it in &mut w.items {
                patch_expr(&mut it.context_expr, ctx);
                if let Some(v) = &mut it.optional_vars {
                    patch_expr(v, ctx);
                }
            }
            for s in &mut w.body {
                patch_stmt(s, ctx);
            }
        }
        Match(m) => {
            patch_expr(&mut m.subject, ctx);
            for case in &mut m.cases {
                patch_pattern(&mut case.pattern, ctx);
                if let Some(g) = &mut case.guard {
                    patch_expr(g, ctx);
                }
                for s in &mut case.body {
                    patch_stmt(s, ctx);
                }
            }
        }
        Raise(r) => {
            if let Some(e) = &mut r.exc {
                patch_expr(e, ctx);
            }
            if let Some(c) = &mut r.cause {
                patch_expr(c, ctx);
            }
        }
        Try(t) => {
            for s in &mut t.body {
                patch_stmt(s, ctx);
            }
            for h in &mut t.handlers {
                let ast::ExceptHandler::ExceptHandler(h) = h;
                if let Some(ty) = &mut h.type_ {
                    patch_expr(ty, ctx);
                }
                for s in &mut h.body {
                    patch_stmt(s, ctx);
                }
            }
            for s in &mut t.orelse {
                patch_stmt(s, ctx);
            }
            for s in &mut t.finalbody {
                patch_stmt(s, ctx);
            }
        }
        Assert(a) => {
            patch_expr(&mut a.test, ctx);
            if let Some(m) = &mut a.msg {
                patch_expr(m, ctx);
            }
        }
        Expr(e) => patch_expr(&mut e.value, ctx),
        Import(_) | ImportFrom(_) | Global(_) | Nonlocal(_) | Pass(_) | Break(_) | Continue(_)
        | IpyEscapeCommand(_) => {}
    }
}

fn patch_expr(expr: &mut ast::Expr, ctx: &mut Ctx<'_>) {
    use ast::Expr::*;
    match expr {
        StringLiteral(s) => {
            // B2/F1: implicit concatenation is ONE object at runtime
            // (lowering joins the parts), so the side-table entry must be
            // keyed by the OUTER range and carry the JOINED code points.
            let outer = s.range;
            let mut joined: Vec<u32> = Vec::new();
            let mut any = false;
            for part in s.value.iter_mut() {
                match patch_string_literal(part, ctx) {
                    Some(cps) => {
                        any = true;
                        joined.extend(cps);
                    }
                    None => joined.extend(code_points(part.value.as_bytes())),
                }
            }
            if any {
                ctx.table
                    .insert((u32::from(outer.start()), u32::from(outer.end())), joined);
            }
        }
        FString(f) => {
            for part in f.value.iter_mut() {
                match part {
                    ast::FStringPart::Literal(sl) => {
                        if let Some(cps) = patch_string_literal(sl, ctx) {
                            let r = sl.range;
                            ctx.table
                                .insert((u32::from(r.start()), u32::from(r.end())), cps);
                        }
                    }
                    ast::FStringPart::FString(fs) => patch_fstring(fs, ctx),
                }
            }
        }
        TString(t) => {
            use ast::StringFlags as _;
            for ts in t.value.iter_mut() {
                let raw = ts.flags.as_any_string_flags().is_raw_string();
                patch_fstring_elements(&mut ts.elements, ctx, raw);
            }
        }
        BoolOp(b) => {
            for v in &mut b.values {
                patch_expr(v, ctx);
            }
        }
        Named(n) => {
            patch_expr(&mut n.value, ctx);
            patch_expr(&mut n.target, ctx);
        }
        BinOp(b) => {
            patch_expr(&mut b.left, ctx);
            patch_expr(&mut b.right, ctx);
        }
        UnaryOp(u) => patch_expr(&mut u.operand, ctx),
        Lambda(l) => {
            if let Some(p) = &mut l.parameters {
                patch_parameters(p, ctx);
            }
            patch_expr(&mut l.body, ctx);
        }
        If(i) => {
            patch_expr(&mut i.test, ctx);
            patch_expr(&mut i.body, ctx);
            patch_expr(&mut i.orelse, ctx);
        }
        Dict(d) => {
            for it in &mut d.items {
                if let Some(k) = &mut it.key {
                    patch_expr(k, ctx);
                }
                patch_expr(&mut it.value, ctx);
            }
        }
        Set(s) => {
            for e in &mut s.elts {
                patch_expr(e, ctx);
            }
        }
        ListComp(c) => {
            patch_comp_generators(&mut c.generators, ctx);
            patch_expr(&mut c.elt, ctx);
        }
        SetComp(c) => {
            patch_comp_generators(&mut c.generators, ctx);
            patch_expr(&mut c.elt, ctx);
        }
        DictComp(c) => {
            patch_comp_generators(&mut c.generators, ctx);
            if let Some(k) = &mut c.key {
                patch_expr(k, ctx);
            }
            patch_expr(&mut c.value, ctx);
        }
        Generator(g) => {
            patch_comp_generators(&mut g.generators, ctx);
            patch_expr(&mut g.elt, ctx);
        }
        Await(a) => patch_expr(&mut a.value, ctx),
        Yield(y) => {
            if let Some(v) = &mut y.value {
                patch_expr(v, ctx);
            }
        }
        YieldFrom(y) => patch_expr(&mut y.value, ctx),
        Compare(c) => {
            patch_expr(&mut c.left, ctx);
            for e in c.comparators.iter_mut() {
                patch_expr(e, ctx);
            }
        }
        Call(c) => {
            patch_expr(&mut c.func, ctx);
            patch_arguments(&mut c.arguments, ctx);
        }
        Attribute(a) => patch_expr(&mut a.value, ctx),
        Subscript(s) => {
            patch_expr(&mut s.value, ctx);
            patch_expr(&mut s.slice, ctx);
        }
        Starred(s) => patch_expr(&mut s.value, ctx),
        List(l) => {
            for e in &mut l.elts {
                patch_expr(e, ctx);
            }
        }
        Tuple(t) => {
            for e in &mut t.elts {
                patch_expr(e, ctx);
            }
        }
        Slice(s) => {
            if let Some(l) = &mut s.lower {
                patch_expr(l, ctx);
            }
            if let Some(u) = &mut s.upper {
                patch_expr(u, ctx);
            }
            if let Some(st) = &mut s.step {
                patch_expr(st, ctx);
            }
        }
        BytesLiteral(_) | NumberLiteral(_) | BooleanLiteral(_) | NoneLiteral(_)
        | EllipsisLiteral(_) | Name(_) | IpyEscapeCommand(_) => {}
    }
}

/// js23: scan one string literal's CONTENT (the bytes between the quotes,
/// `content_start` = its absolute source offset) for invalid escape
/// sequences. CPython tokens.c `_diagnose_invalid_escape_sequence` warns
/// ONCE per literal - the first unrecognized escape - with message
/// `"<bs><ch>" is an invalid escape sequence. Such sequences will not work
/// in the future. Did you mean "<bs><bs><ch>"? A raw string is also an
/// option.` Valid escapes (tokens.c ESCAPE table): backslash, quote, apos,
/// a b f n r t v, octal 0-7, x, u, U, N, backslash-newline continuation.
/// Raw strings never reach here (caller gates).
fn scan_invalid_escapes(
    content: &str,
    content_start: usize,
    source: &str,
    warns: &mut Vec<InvalidEscapeWarn>,
) {
    let b = content.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != 0x5C {
            // 0x5C never appears inside a multi-byte UTF-8 sequence, so a
            // byte-wise walk is scalar-safe.
            i += 1;
            continue;
        }
        if i + 1 >= b.len() {
            break;
        }
        let e = b[i + 1];
        let skip = match e {
            0x5C | 0x27 | 0x22 => 2,
            b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' => 2,
            b'0'..=b'7' => {
                // Octal: the escape spans up to 3 digits total.
                let mut n = 2;
                while n < 4 && i + n < b.len() && (b'0'..=b'7').contains(&b[i + n]) {
                    n += 1;
                }
                n
            }
            b'x' => 4,  // \xHH
            b'u' => 6,  // \uXXXX
            b'U' => 10, // \UXXXXXXXX
            b'N' => {
                // \N{NAME}: skip to the closing brace.
                match content[i + 2..].find('}') {
                    Some(close) => (close + 3).min(b.len() - i),
                    None => 2,
                }
            }
            b'\n' => 2,
            b'\r' => {
                if i + 2 < b.len() && b[i + 2] == b'\n' {
                    3
                } else {
                    2
                }
            }
            _ => {
                // INVALID: record the first per literal and stop (CPython
                // warns once). The byte at i+1 is a UTF-8 scalar start (a
                // lone backslash can never precede a continuation byte in
                // valid UTF-8 source).
                let ch = content[i + 1..]
                    .chars()
                    .next()
                    .unwrap_or(char::REPLACEMENT_CHARACTER);
                let abs = content_start + i;
                let before = &source[..abs.min(source.len())];
                let lineno = before.matches('\n').count() + 1;
                let colno = abs - before.rfind('\n').map(|p| p + 1).unwrap_or(0);
                warns.push(InvalidEscapeWarn { lineno, colno, ch });
                return;
            }
        };
        i += skip;
    }
}

/// Patch one `StringLiteral` node. Returns `Some(code points)` when the
/// decoded content carries a lone surrogate (B2/F1: the AST text is
/// ruff's valid UTF-8, the true code points go to the caller's side table).
fn patch_string_literal(sl: &mut ast::StringLiteral, ctx: &mut Ctx<'_>) -> Option<Vec<u32>> {
    use ast::StringFlags;
    if sl.flags.as_any_string_flags().is_raw_string() {
        // F5: a raw string literal keeps its backslashes verbatim (ruff does
        // no escape processing for raw), so there is nothing to repair here.
        return None;
    }
    let source = ctx.source;
    let cr = sl.content_range();
    let start = usize::try_from(u32::from(cr.start())).unwrap_or(0);
    let end = usize::try_from(u32::from(cr.end())).unwrap_or(0);
    if end > source.len() || start > end {
        return None;
    }
    let content = &source[start..end];
    // js23: invalid-escape SyntaxWarning records (raw strings gated above;
    // CPython warns once per literal, first invalid escape only).
    scan_invalid_escapes(content, start, source, &mut ctx.escape_warns);
    if !needs_redecode(content) {
        return None;
    }
    let d = decode_content(content, false, false);
    sl.value = d.text.into_boxed_str();
    d.cps
}

fn patch_fstring(fs: &mut ast::FString, ctx: &mut Ctx<'_>) {
    use ast::StringFlags as _;
    let raw = fs.flags.as_any_string_flags().is_raw_string();
    patch_fstring_elements(&mut fs.elements, ctx, raw);
}

fn patch_fstring_elements(
    elements: &mut ast::InterpolatedStringElements,
    ctx: &mut Ctx<'_>,
    raw: bool,
) {
    for el in elements.iter_mut() {
        match el {
            ast::InterpolatedStringElement::Literal(lit) => {
                // F5: an f-string middle chunk is ALWAYS escape-processed by
                // ruff (even in a raw f-string, where `\u` is kept verbatim as
                // backslash-u), so a `\ud800` chunk must be re-decoded with the
                // enclosing string's raw flag: raw => keep the 6 literal chars
                // (CPython len 6), non-raw => lone surrogate (WTF-8).
                let source = ctx.source;
                let start = usize::try_from(u32::from(lit.range.start())).unwrap_or(0);
                let end = usize::try_from(u32::from(lit.range.end())).unwrap_or(0);
                if end > source.len() || start > end {
                    continue;
                }
                let content = &source[start..end];
                if !raw && !needs_redecode(content) {
                    continue;
                }
                let d = decode_content(content, raw, true);
                lit.value = d.text.into_boxed_str();
                // Keyed by the chunk's own range: the chunk is a separate
                // runtime part (leaf B consumes this for f-string output).
                if let Some(cps) = d.cps {
                    let r = lit.range;
                    ctx.table
                        .insert((u32::from(r.start()), u32::from(r.end())), cps);
                }
            }
            ast::InterpolatedStringElement::Interpolation(interp) => {
                patch_expr(&mut interp.expression, ctx);
                if let Some(spec) = &mut interp.format_spec {
                    patch_fstring_elements(&mut spec.elements, ctx, raw);
                }
            }
        }
    }
}

fn patch_arguments(args: &mut ast::Arguments, ctx: &mut Ctx<'_>) {
    for a in args.args.iter_mut() {
        patch_expr(a, ctx);
    }
    for k in &mut args.keywords {
        patch_expr(&mut k.value, ctx);
    }
}

fn patch_parameters(params: &mut ast::Parameters, ctx: &mut Ctx<'_>) {
    for p in params
        .posonlyargs
        .iter_mut()
        .chain(params.args.iter_mut())
        .chain(params.kwonlyargs.iter_mut())
    {
        if let Some(d) = &mut p.default {
            patch_expr(d, ctx);
        }
        if let Some(a) = &mut p.parameter.annotation {
            patch_expr(a, ctx);
        }
    }
    if let Some(v) = &mut params.vararg {
        if let Some(a) = &mut v.annotation {
            patch_expr(a, ctx);
        }
    }
    if let Some(k) = &mut params.kwarg {
        if let Some(a) = &mut k.annotation {
            patch_expr(a, ctx);
        }
    }
}

fn patch_comp_generators(gens: &mut [ast::Comprehension], ctx: &mut Ctx<'_>) {
    for g in gens {
        patch_expr(&mut g.iter, ctx);
        patch_expr(&mut g.target, ctx);
        for i in &mut g.ifs {
            patch_expr(i, ctx);
        }
    }
}

fn patch_type_params(tp: &mut ast::TypeParams, ctx: &mut Ctx<'_>) {
    for p in &mut tp.type_params {
        match p {
            ast::TypeParam::TypeVar(v) => {
                if let Some(b) = &mut v.bound {
                    patch_expr(b, ctx);
                }
                if let Some(d) = &mut v.default {
                    patch_expr(d, ctx);
                }
            }
            ast::TypeParam::TypeVarTuple(v) => {
                if let Some(d) = &mut v.default {
                    patch_expr(d, ctx);
                }
            }
            ast::TypeParam::ParamSpec(v) => {
                if let Some(d) = &mut v.default {
                    patch_expr(d, ctx);
                }
            }
        }
    }
}

fn patch_pattern(pat: &mut ast::Pattern, ctx: &mut Ctx<'_>) {
    use ast::Pattern::*;
    match pat {
        MatchValue(v) => patch_expr(&mut v.value, ctx),
        MatchSequence(s) => {
            for p in &mut s.patterns {
                patch_pattern(p, ctx);
            }
        }
        MatchMapping(m) => {
            for k in m.keys.iter_mut() {
                patch_expr(k, ctx);
            }
            for p in m.patterns.iter_mut() {
                patch_pattern(p, ctx);
            }
        }
        MatchClass(c) => {
            patch_expr(&mut c.cls, ctx);
            for p in c.arguments.patterns.iter_mut() {
                patch_pattern(p, ctx);
            }
            for k in &mut c.arguments.keywords {
                patch_pattern(&mut k.pattern, ctx);
            }
        }
        MatchAs(a) => {
            if let Some(p) = &mut a.pattern {
                patch_pattern(p, ctx);
            }
        }
        MatchOr(o) => {
            for p in &mut o.patterns {
                patch_pattern(p, ctx);
            }
        }
        MatchSingleton(_) | MatchStar(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surrogate_escape_decodes_to_code_points_not_str() {
        // B2/F1: a lone surrogate never becomes a `str`; the AST text is
        // ruff's U+FFFD and the true code point travels in the side table.
        let d = decode_content(r"\ud800", false, false);
        assert_eq!(d.text, "\u{FFFD}");
        assert_eq!(d.cps.as_deref(), Some(&[0xD800u32][..]));
    }

    #[test]
    fn astral_escape_stays_scalar() {
        let d = decode_content(r"\U0001F600", false, false);
        assert_eq!(d.text, "\u{1F600}");
        assert!(d.cps.is_none());
    }

    #[test]
    fn mixed_content() {
        let d = decode_content(r"a\ud800b\udc00c", false, false);
        assert_eq!(
            d.cps.as_deref(),
            Some(&[0x61u32, 0xD800, 0x62, 0xDC00, 0x63][..])
        );
        assert_eq!(d.text, "a\u{FFFD}b\u{FFFD}c");
    }

    #[test]
    fn standard_escapes_match_ruff() {
        assert_eq!(decode_content(r"\n\t\\", false, false).text, "\n\t\\");
        assert_eq!(decode_content("\\\"", false, false).text, "\"");
        assert_eq!(decode_content(r"\x41", false, false).text, "A");
    }

    #[test]
    fn js23_invalid_escape_scan() {
        let mut w = Vec::new();
        // content of 'a\/b' (content spans source[6..10]); the invalid
        // escape's backslash is at content offset 1 => abs 7.
        scan_invalid_escapes("a\\/b", 6, "x = 'a\\/b'\n", &mut w);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].ch, '/');
        assert_eq!(w[0].lineno, 1);
        assert_eq!(w[0].colno, 7);

        // valid escapes produce nothing
        w.clear();
        scan_invalid_escapes("a\\nb\\t\\\\", 0, "", &mut w);
        assert!(w.is_empty());

        // octal is valid
        w.clear();
        scan_invalid_escapes("\\101", 0, "", &mut w);
        assert!(w.is_empty());
    }

    #[test]
    fn standard_escapes_full_table() {
        assert_eq!(decode_content(r"\101", false, false).text, "A");
        assert_eq!(
            decode_content(r"\N{LATIN SMALL LETTER A}", false, false).text,
            "a"
        );
        // Unknown escape kept verbatim (CPython).
        assert_eq!(decode_content(r"\q", false, false).text, "\\q");
        // Line continuation dropped.
        assert_eq!(decode_content("a\\\nb", false, false).text, "ab");
    }

    #[test]
    fn raw_content_verbatim() {
        assert_eq!(decode_content(r"\ud800", true, false).text, r"\ud800");
    }

    #[test]
    fn fmiddle_braces_collapse() {
        assert_eq!(decode_content("{{x}}", false, true).text, "{x}");
        assert_eq!(
            decode_content(r"\ud800{{", false, true).cps.as_deref(),
            Some(&[0xD800u32, 0x7B][..])
        );
    }

    #[test]
    fn roundtrip_code_points() {
        let cps = vec![0x41, 0xD800, 0xDC00, 0x1F600, 0xE9, 0x7F];
        let s = from_code_points(cps.iter().copied());
        assert_eq!(code_points(&s), cps);
        assert_eq!(cp_len(&s), cps.len());
        // The payload is WTF-8, not valid UTF-8.
        assert!(std::str::from_utf8(&s).is_err());
    }

    #[test]
    fn valid_utf8_fast_path() {
        let s = "café \u{1F600}";
        assert!(!has_surrogates_bytes(s.as_bytes()));
        assert_eq!(cp_len(s), s.chars().count());
        assert_eq!(
            code_points(s),
            s.chars().map(|c| c as u32).collect::<Vec<_>>()
        );
    }
}
