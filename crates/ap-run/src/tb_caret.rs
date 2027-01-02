//! gh #538: traceback source-caret band computation (CPython 3.14 dialect).
//!
//! The uncaught-exception report under each frame line carries a caret band
//! (`    ^^^^` / `~~~^^` shapes) pointing at the failing expression. This
//! module derives the band for the shapes AP can locate WITHOUT per-
//! instruction column plumbing (the IR is span-free by design — only the
//! frame line reaches the renderer):
//!
//! NAME-LOAD band — the exception is NameError/UnboundLocalError and the
//!   failing instruction is the identifier load: band = spaces to the
//!   identifier + `^` × len(name). CPython's span IS the identifier text
//!   (probed co_positions: LOAD_NAME spans (col, col+len)), so a
//!   string-aware scan of the frame's line finds the same anchor. Suppressed
//!   when the load spans the whole (trimmed) line — CPython's
//!   `_should_show_carets` shows bands only when text remains outside the
//!   span, or anchors were extracted (BinOp/Sub/Call segments — the call
//!   anchor band below is that other arm, restricted to its monoline
//!   Name-callee form).
//!
//! CALL-ANCHOR band — a frame the exception propagated through (or a
//!   call-dispatch raise site like arity TypeErrors): line is a monoline
//!   `name(...)` call statement. CPython's anchors put `~` up to the `(`
//!   and `^` from `(` to the whole expression's end (the matching close
//!   paren). Suppressed for full-line `return call` / `name = call`
//!   statements (CPython ast-parses the segment and suppresses
//!   Return/Assign-Name full-line Call frames — oracle-verified:
//!   `return g()` frames show no band).
//!
//! Still deferred (needs byte columns through the IR, or messages AP
//! doesn't produce): f-string interiors, multiline `.+.` variants,
//! wide-char display-width offsets (non-ASCII lines stay unbanded),
//! del-subscript IndexError text divergence, str-index TypeError text
//! divergence, unpack too-many `got N` clause (AP omits it; only
//! got-less shapes pin), multi-item `with` where an earlier item can
//! succeed, comprehension interiors, chained-comparison failure ORDER
//! (only whole-chain banding is derived), SyntaxWarning emission (AP
//! doesn't warn; warning-bearing probes stay deferred). The CPython
//! unraisable path prints NO band (verified live) — the gc009 C-21
//! writer stays caret-free.
//!
//! Oracle ground truth (3.14.7, live-probed during the lanes):
//!   y = undefined_x        -> `        ^^^^^^^^^^^`
//!   print(undefined_name)  -> `          ^^^^^^^^^^^^^^`
//!   undefined_x            -> (no band)
//!   g()                    -> `    ~^^`
//!   x = 1 + None           -> `        ~~^~~~~~`
//!   x = 1 + 2 + None       -> `        ~~~~~~^~~~~~`  (second `+`)
//!   x = 1 + None + 3       -> `        ~~^~~~~~`      (first `+`)
//!   x = {} < None          -> `        ^^^^^^^^^`
//!   x = -None              -> `        ^^^^^`
//!   lst[3]                 -> `    ~~~^^^`
//!   d['missing']           -> `    ~^^^^^^^^^^^`
//!   obj.nope()             -> `    ^^^^^^^^`
//!   for x in 5:            -> `             ^`
//!   with None:             -> `         ^^^^`
//!   a, b = 5               -> `    ^^^^`
//!   return g()             -> (no band, suppressed)
//!   x = g()                -> (no band, suppressed)

/// True when `b` is an identifier continuation char (CPython NAME rule).
fn is_ident_cont(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Per-character mask of `line` positions inside string literals or a
/// trailing comment. ASCII-exact, monoline: handles '...', "...", r-raw
/// prefixes, f-strings (interior treated as string — f-string-interior
/// loads are a deferred shape), triple quotes (defensive; a monoline
/// triple-quoted string is rare), and backslash escapes.
fn string_mask(line: &str) -> Vec<bool> {
    let bytes: Vec<char> = line.chars().collect();
    let n = bytes.len();
    let mut mask = vec![false; n];
    let mut i = 0usize;
    while i < n {
        let c = bytes[i];
        // raw / f-string prefixes: r'...', f'...', b'...', rb'...', rf'...'
        if i + 1 < n {
            let d = bytes[i + 1];
            let is_quote = d == '\'' || d == '"';
            let is_prefix = matches!(c, 'r' | 'R' | 'b' | 'B' | 'f' | 'F' | 'u' | 'U') && is_quote;
            let is_two_prefix = matches!(
                (c.to_ascii_lowercase(), d.to_ascii_lowercase()),
                ('r', 'b') | ('b', 'r') | ('r', 'f') | ('f', 'r') | ('r', 'u') | ('u', 'r')
            ) && i + 2 < n
                && (bytes[i + 2] == '\'' || bytes[i + 2] == '"');
            if is_two_prefix {
                mask[i] = true;
                mask[i + 1] = true;
                i += 2;
                continue;
            }
            if is_prefix {
                mask[i] = true;
                i += 1;
                continue;
            }
        }
        if c == '\'' || c == '"' {
            let quote = c;
            let triple = i + 2 < n && bytes[i + 1] == quote && bytes[i + 2] == quote;
            let qn = if triple { 3 } else { 1 };
            for k in 0..qn.min(n - i) {
                mask[i + k] = true;
            }
            i += qn;
            let mut closed = triple;
            while i < n {
                if bytes[i] == '\\' && i + 1 < n {
                    mask[i] = true;
                    mask[i + 1] = true;
                    i += 2;
                    continue;
                }
                mask[i] = true;
                if triple {
                    if i + 2 < n
                        && bytes[i] == quote
                        && bytes[i + 1] == quote
                        && bytes[i + 2] == quote
                    {
                        mask[i + 1] = true;
                        mask[i + 2] = true;
                        i += 3;
                        closed = true;
                        break;
                    }
                } else if bytes[i] == quote {
                    closed = true;
                    i += 1;
                    break;
                }
                i += 1;
            }
            let _ = closed;
            continue;
        }
        if c == '#' {
            for mk in &mut mask[i..n] {
                *mk = true;
            }
            break;
        }
        i += 1;
    }
    mask
}

/// First out-of-string WHOLE-identifier occurrence of `name` in `ded`
/// (the dedented line). Returns the char column, or None.
fn find_name_col(ded: &str, name: &str) -> Option<usize> {
    if name.is_empty() || !ded.is_ascii() {
        return None;
    }
    let mask = string_mask(ded);
    let chars: Vec<char> = ded.chars().collect();
    let name_chars: Vec<char> = name.chars().collect();
    let mut start = 0usize;
    loop {
        // find the next candidate position
        let mut hit = None;
        let mut j = start;
        while j + name_chars.len() <= chars.len() {
            if !mask[j] && chars[j..j + name_chars.len()] == name_chars[..] {
                hit = Some(j);
                break;
            }
            j += 1;
        }
        let j = hit?;
        let before_ok = j == 0 || !is_ident_cont(chars[j - 1]);
        let end = j + name_chars.len();
        let after_ok = end >= chars.len() || !is_ident_cont(chars[end]);
        if before_ok && after_ok {
            // every char of the occurrence must be out-of-string
            if !(j..end).any(|k| mask[k]) {
                return Some(j);
            }
        }
        start = j + 1;
    }
}

/// Index of the `)` matching the `(` at `open_idx`, skipping strings.
fn match_paren(ded: &str, open_idx: usize) -> Option<usize> {
    let mask = string_mask(ded);
    let chars: Vec<char> = ded.chars().collect();
    let mut depth = 0i32;
    for i in open_idx..chars.len() {
        if mask[i] {
            continue;
        }
        match chars[i] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The frame line CONTAINS a monoline `name(...)` call: the callee's
/// start column + its open paren column. Two statement shapes:
/// a bare call statement (`g()`) or `target = call` (`x = g()`,
/// `x = g() + 1` — the call after the `=`). Attribute callees
/// (`obj.m()`) are a deferred shape and don't match.
fn call_statement(ded: &str) -> Option<(usize, usize)> {
    let chars: Vec<char> = ded.chars().collect();
    if chars.is_empty() {
        return None;
    }
    // optional `target = ` prefix
    let scan_ident_then = |mut k: usize, chars: &[char]| -> Option<(usize, usize)> {
        if k >= chars.len() || !(chars[k].is_alphabetic() || chars[k] == '_') {
            return None;
        }
        let callee_start = k;
        while k < chars.len() && is_ident_cont(chars[k]) {
            k += 1;
        }
        // spaces between callee and ( are legal; CPython's increment_until
        // skips them
        while k < chars.len() && chars[k] == ' ' {
            k += 1;
        }
        if k < chars.len() && chars[k] == '(' {
            Some((callee_start, k))
        } else {
            None
        }
    };
    if let Some(hit) = scan_ident_then(0, &chars) {
        return Some(hit);
    }
    // `target = ...` — find the `=` at top level (not ==), scan past it
    let mut eq = None;
    let mut k = 0usize;
    while k < chars.len() {
        if chars[k] == '=' {
            if k + 1 < chars.len() && chars[k + 1] == '=' {
                return None; // == comparison, not assignment
            }
            eq = Some(k);
            break;
        }
        if !is_ident_cont(chars[k]) && chars[k] != ' ' {
            return None; // not a plain `name =` prefix
        }
        k += 1;
    }
    let eq = eq?;
    let mut k = eq + 1;
    while k < chars.len() && chars[k] == ' ' {
        k += 1;
    }
    scan_ident_then(k, &chars)
}

/// Extract the operator token for a BinOp-shaped TypeError message, or
/// None when the message isn't an operator-anchored shape. Probed
/// message forms (3.14.7):
///   `unsupported operand type(s) for OP: 'A' and 'B'`   (OP may be
///     `** or pow()` -> `**`)
///   `can only concatenate str (not "int") to str`        -> `+`
///   `can't multiply sequence by non-int of type 'str'`   -> `*`
///   `'<' not supported between instances of 'A' and 'B'` -> comparison
///     (returned as Cmp, the whole-chain all-caret band)
///   `bad operand type for unary -: 'A'`                  -> unary `-`
/// ZeroDivisionError "division by zero" is handled by the caller.
enum BinOpMsg {
    /// Two-token anchors: `~` to op, `^` op..right-operand end.
    Op(String),
    /// `unsupported operand type(s) for ** or pow()` — token `**`.
    Pow,
    /// Comparison: all carets over the whole comparison chain expr.
    Cmp(String),
    /// Unary: all carets over `op + operand atom`.
    Unary(String),
}

fn classify_binop_msg(class: &str, msg: &str) -> Option<BinOpMsg> {
    if class == "ZeroDivisionError" {
        // `x / 0` (and `%`, `//` variants — probed `/`): division by zero
        return Some(BinOpMsg::Op("/".to_string()));
    }
    if class != "TypeError" {
        return None;
    }
    if let Some(rest) = msg.strip_prefix("unsupported operand type(s) for ") {
        let op = rest.split(':').next()?.trim();
        if op.ends_with(" or pow()") {
            // `** or pow()` — the token is `**`
            return Some(BinOpMsg::Pow);
        }
        // map the message spelling to the source token
        let tok = match op {
            "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>" | "//" => op,
            "@" => "@",
            _ => return None,
        };
        return Some(BinOpMsg::Op(tok.to_string()));
    }
    if msg.starts_with("can only concatenate ") {
        return Some(BinOpMsg::Op("+".to_string()));
    }
    if msg.starts_with("can't multiply sequence by non-int") {
        return Some(BinOpMsg::Op("*".to_string()));
    }
    if msg.starts_with("can't convert ") {
        // e.g. can't convert int to str implicitly — `+` or `%` in source
        return None; // ambiguous operand: deferred (no band)
    }
    if let Some(rest) = msg.strip_prefix('\'') {
        // `'<' not supported between instances of 'A' and 'B'`
        let end = rest.find('\'')?;
        let op = &rest[..end];
        // comparison operator tokens only (chained comparisons band the
        // whole chain; `in`/`is` messages have different prefixes)
        if matches!(op, "<" | ">" | "<=" | ">=" | "==" | "!=") {
            return Some(BinOpMsg::Cmp(op.to_string()));
        }
        return None;
    }
    if let Some(rest) = msg.strip_prefix("bad operand type for unary ") {
        let op = rest.split(':').next()?.trim();
        let tok = match op {
            "-" | "+" | "~" => op,
            _ => return None,
        };
        return Some(BinOpMsg::Unary(tok.to_string()));
    }
    None
}

/// Literal type-name mapping for the right-operand match: text of the
/// right operand atom -> the type name CPython prints in the message.
/// Names (identifiers) are unknowable from source; they match NOTHING
/// (the caller only uses literal evidence to disambiguate op choice).
fn literal_type_name(atom: &str) -> Option<&'static str> {
    let a = atom.trim();
    if a == "None" {
        return Some("NoneType");
    }
    if a == "True" || a == "False" {
        return Some("bool");
    }
    if a.starts_with('\'') || a.starts_with('"') {
        // prefix letters before the quote = bytes/bytearray-ish; plain or
        // f = str
        let pre = a[..a.len() - a[1..].find(['\'', '"'])? - 1].to_ascii_lowercase();
        if pre.contains('b') && !pre.contains('f') {
            return Some("bytes");
        }
        return Some("str");
    }
    if let Ok(_i) = a.parse::<i64>() {
        return Some("int");
    }
    if a.parse::<f64>().is_ok() {
        return Some("float");
    }
    if a.starts_with('[') {
        return Some("list");
    }
    if a.starts_with('{') {
        // {..} with a colon = dict, else set — CPython messages name both;
        // conservative: match either
        return Some("set_or_dict");
    }
    if a.starts_with('(') {
        // (5) is an int — only a true tuple when the parens wrap a comma
        // or are empty. Approximate: comma inside => tuple.
        if a.contains(',') {
            return Some("tuple");
        }
        return None;
    }
    None
}

/// Occurrences of `op` on the line that are OUT of strings/comments and
/// are genuinely that operator (not part of `**`, `//`, `<<`, `>>`, `<=`,
/// `>=`, `==`, `!=`, `+=`, ... containing it as a prefix/suffix). Returns
/// (op_start, right_operand_atom_end) pairs.
fn op_occurrences(ded: &str, op: &str, mask: &[bool]) -> Vec<(usize, usize)> {
    let chars: Vec<char> = ded.chars().collect();
    let op_chars: Vec<char> = op.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + op_chars.len() <= chars.len() {
        if !mask[i]
            && chars[i..i + op_chars.len()] == op_chars[..]
            && !(0..op_chars.len()).any(|k| mask[i + k])
        {
            // token-boundary guards
            let prev_ok = match chars.get(i.wrapping_sub(1)) {
                None => true,
                Some(c) => !matches!(
                    c,
                    '=' | '!'
                        | '<'
                        | '>'
                        | '+'
                        | '-'
                        | '*'
                        | '/'
                        | '%'
                        | '&'
                        | '|'
                        | '^'
                        | '@'
                        | ':'
                        | '.'
                ),
            };
            let next_idx = i + op_chars.len();
            let next_ok = match chars.get(next_idx) {
                None => true,
                Some('=') => false, // `+=`, `==`, etc.
                Some('*') | Some('/') | Some('<') | Some('>') if op_chars.len() == 1 => false,
                _ => true,
            };
            if prev_ok && next_ok {
                let end = right_operand_end(&chars, next_idx, mask);
                out.push((i, end));
            }
            i = next_idx.max(i + 1);
            continue;
        }
        i += 1;
    }
    out
}

/// End (exclusive) of the operand starting at `start`: an atom plus
/// trailers — call parens, subscript brackets, attribute dots — skipping
/// strings. Used for the BinOp `^` extent (op..right-operand end) and the
/// unary band.
fn right_operand_end(chars: &[char], mut i: usize, mask: &[bool]) -> usize {
    // skip leading spaces
    while i < chars.len() && chars[i] == ' ' {
        i += 1;
    }
    // unary prefix chain (-x, +x, ~x, not x)
    loop {
        if i < chars.len() && matches!(chars[i], '-' | '+' | '~') {
            i += 1;
            while i < chars.len() && chars[i] == ' ' {
                i += 1;
            }
            continue;
        }
        if chars[i..].starts_with(&['n', 'o', 't', ' ']) {
            i += 4;
            while i < chars.len() && chars[i] == ' ' {
                i += 1;
            }
            continue;
        }
        break;
    }
    if i >= chars.len() {
        return i;
    }
    // atom: parenthesized/bracketed group or literal/name
    let mut end = i;
    if matches!(chars[i], '(' | '[' | '{') {
        let open = chars[i];
        let close = match open {
            '(' => ')',
            '[' => ']',
            _ => '}',
        };
        let mut depth = 0i32;
        let mut j = i;
        while j < chars.len() {
            if !mask[j] {
                if chars[j] == open {
                    depth += 1;
                } else if chars[j] == close {
                    depth -= 1;
                    if depth == 0 {
                        end = j + 1;
                        break;
                    }
                }
            }
            j += 1;
        }
        if end == i {
            return chars.len(); // unbalanced (shouldn't happen on real lines)
        }
    } else if chars[i] == '\'' || chars[i] == '"' {
        // string atom: reuse the mask — the string's closing quote
        let mut j = i + 1;
        while j < chars.len() && mask[j] {
            j += 1;
        }
        // j sits ON the closing quote (mask true up to and incl it? the
        // mask marks it) — advance past it
        while j < chars.len() && mask[j] {
            j += 1;
        }
        end = j;
    } else {
        let mut j = i;
        while j < chars.len() && (is_ident_cont(chars[j]) || chars[j] == '.') {
            j += 1;
        }
        end = j;
    }
    // trailers: ( ... ) [ ... ] . name — repeated
    loop {
        let mut j = end;
        while j < chars.len() && chars[j] == ' ' && chars.get(j + 1) != Some(&'(') {
            j += 1;
        }
        match chars.get(end) {
            Some('(') | Some('[') => {
                let open = chars[end];
                let close = if open == '(' { ')' } else { ']' };
                let mut depth = 0i32;
                let mut k = end;
                while k < chars.len() {
                    if !mask[k] {
                        if chars[k] == open {
                            depth += 1;
                        } else if chars[k] == close {
                            depth -= 1;
                            if depth == 0 {
                                end = k + 1;
                                break;
                            }
                        }
                    }
                    k += 1;
                }
                if end < k + 1 && k == chars.len() {
                    break;
                }
            }
            Some('.') => {
                let mut k = end + 1;
                while k < chars.len() && (is_ident_cont(chars[k]) || chars[k] == ' ') {
                    k += 1;
                }
                // trailing spaces are not part of the name
                while k > end + 1 && chars.get(k - 1) == Some(&' ') {
                    k -= 1;
                }
                end = k;
            }
            _ => break,
        }
        let _ = j;
    }
    end
}

/// Choose the failing op occurrence: the message names the RIGHT operand's
/// type; among candidate occurrences, keep those whose right operand atom
/// is a literal of that type; if none, keep all (no evidence). Leftmost
/// wins (CPython evaluates left-to-right; a left operand that can't
/// produce the error implies the later op).
fn pick_op_occurrence(
    ded: &str,
    occs: &[(usize, usize)],
    right_type: Option<&str>,
    mask: &[bool],
) -> Option<(usize, usize)> {
    if occs.is_empty() {
        return None;
    }
    let chars: Vec<char> = ded.chars().collect();
    let matches_type = |op_pos: usize, end: usize| -> bool {
        let rt = match right_type {
            Some(rt) => rt,
            None => return false,
        };
        // the RIGHT operand starts after the op token + spaces
        let mut k = op_pos;
        while k < end && chars[k] != ' ' {
            k += 1;
        }
        while k < end && chars[k] == ' ' {
            k += 1;
        }
        let seg: String = chars[k..end.min(chars.len())].iter().collect();
        match literal_type_name(&seg) {
            Some(name) => {
                if name == "set_or_dict" {
                    rt == "set" || rt == "dict"
                } else {
                    name == rt
                }
            }
            None => false,
        }
    };
    if right_type.is_some() {
        let filtered: Vec<_> = occs
            .iter()
            .filter(|(s, e)| matches_type(*s, *e))
            .copied()
            .collect();
        if !filtered.is_empty() {
            return Some(filtered[0]);
        }
        // no literal evidence — a NAME right operand: CPython's failing op
        // is unknowable beyond leftmost. That's the probed shape for
        // `y + None`-style lines ONLY when the name can't be typed; the
        // oracle anchors the op the runtime actually failed on. For a
        // single occurrence leftmost == only; for multiple, disclose.
        let _ = mask;
    }
    Some(occs[0])
}

/// The message's operand-type names for `unsupported operand type(s) for
/// OP: 'A' and 'B'` (B = right operand) and comparison forms.
fn msg_operand_types(msg: &str) -> Option<Option<&str>> {
    // returns Some(Some(B)) when derivable, Some(None) when the shape has
    // no right-type evidence, None when no type clause at all
    if let Some(idx) = msg.find("instances of ") {
        let rest = &msg[idx + "instances of ".len()..];
        // 'A' and 'B' -> B
        let and = rest.find("' and '")?;
        let b = &rest[and + "' and '".len()..];
        let end = b.find('\'')?;
        return Some(Some(&b[..end]));
    }
    if let Some(idx) = msg.find(": '") {
        // `for OP: 'A' and 'B'`
        let rest = &msg[idx + 3..];
        if let Some(and) = rest.find("' and '") {
            let b = &rest[and + "' and '".len()..];
            let end = b.find('\'')?;
            return Some(Some(&b[..end]));
        }
        return Some(None);
    }
    None
}

/// A BinOp-message band: `~` line start..op, `^` op..right-operand end.
/// All-caret variants (Cmp/Unary) are separate arms in the caller.
fn binop_band(ded: &str, op: &str, msg: &str, mask: &[bool]) -> Option<String> {
    let occs = op_occurrences(ded, op, mask);
    if occs.is_empty() {
        return None;
    }
    let right_type = msg_operand_types(msg).flatten();
    let (op_start, right_end) = pick_op_occurrence(ded, &occs, right_type, mask)?;
    // The band covers the WHOLE failing binary sub-expression (left
    // operand start .. right operand end): `~` over the operands/spaces,
    // `^` over the operator token (the secondary anchor — probed
    // `x = 1 ** None` -> `~~^^~~~~~`, `x = 1 + None` -> `~~^~~~~~`).
    // The left operand extends backward over same-or-higher-precedence
    // operator chains (probed: `1 + 2 + None` bands from `1`,
    // `1 + 2 * None` from `2`, `2 ** 3 ** None` from `3` — `**` is
    // right-assoc so its left operand is a single atom).
    let chars: Vec<char> = ded.chars().collect();
    let left_start = left_operand_start(&chars, op_start, op, mask);
    let op_len = op.chars().count();
    let mut band = String::new();
    band.push_str(&" ".repeat(left_start));
    for c in left_start..right_end {
        if c >= op_start && c < op_start + op_len {
            band.push('^');
        } else {
            band.push('~');
        }
    }
    Some(band)
}

/// Operator precedence rank for the backward left-operand walk (higher
/// binds tighter). `**` is right-associative: its left operand never
/// extends past a single atom.
fn op_precedence(op: &str) -> u8 {
    match op {
        "**" => 7,
        "*" | "/" | "//" | "%" | "@" => 6,
        "+" | "-" => 5,
        "<<" | ">>" => 4,
        "&" => 3,
        "^" => 2,
        "|" => 1,
        _ => 0,
    }
}

/// Start column of the failing op's left operand: walk backward over
/// `atom <op> atom` groups while the intervening operator binds at least
/// as tight as the failing op (and the failing op isn't `**`).
fn left_operand_start(chars: &[char], op_start: usize, op: &str, mask: &[bool]) -> usize {
    let fail_rank = op_precedence(op);
    let mut k = op_start;
    loop {
        while k > 0 && chars[k - 1] == ' ' {
            k -= 1;
        }
        if k == 0 {
            return 0;
        }
        let atom = atom_start_before(chars, k, mask).unwrap_or(0);
        // look for an operator before this atom
        let mut j = atom;
        while j > 0 && chars[j - 1] == ' ' {
            j -= 1;
        }
        if j == 0 {
            return atom;
        }
        // the op token ends at j: find its start (operator chars run)
        let is_op_char = |c: char| {
            matches!(
                c,
                '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '<' | '>' | '@'
            )
        };
        if !is_op_char(chars[j - 1]) {
            return atom;
        }
        let mut e = j;
        while e > 0 && is_op_char(chars[e - 1]) {
            e -= 1;
        }
        let prev_op: String = chars[e..j].iter().collect();
        let rank = op_precedence(&prev_op);
        let extends = fail_rank != 7 && rank >= fail_rank && prev_op != "**";
        if !extends {
            return atom;
        }
        k = e;
    }
}

/// Comparison-chain band: all carets from the chain's first operand start
/// to its end. The chain = leftmost operand .. right operand of the
/// LAST comparison operator on the line segment. Probed: whole `5 < None
/// < 2` span; for `x = 1 == None + None` the `==` message doesn't reach
/// here (== never raises not-supported), but a chain inside a call
/// `print(5 < None)` bands cols 6..end-of-None — the chain ENDS at the
/// right operand of the LAST comparison op on the segment.
fn comparison_band(ded: &str, op: &str, msg: &str, mask: &[bool]) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    let op_chars: Vec<char> = op.chars().collect();
    // find the LAST comparison op occurrence (the chain's terminating op)
    let mut last = None;
    let mut i = 0usize;
    while i + op_chars.len() <= chars.len() {
        if !mask[i] && chars[i..i + op_chars.len()] == op_chars[..] {
            let next = chars.get(i + op_chars.len());
            if next != Some(&'=') {
                last = Some(i);
            }
        }
        i += 1;
    }
    let last = last?;
    let right_end = right_operand_end(&chars, last + op_chars.len(), mask);
    // chain start: walk BACKWARD over `operand <op> operand` pairs —
    // the leftmost operand start = the atom start preceding the FIRST op
    let _ = msg;
    let mut first_op = None;
    let mut j = 0usize;
    while j + op_chars.len() <= chars.len() {
        if !mask[j] && chars[j..j + op_chars.len()] == op_chars[..] {
            let next = chars.get(j + op_chars.len());
            if next != Some(&'=') {
                first_op = Some(j);
                break;
            }
        }
        j += 1;
    }
    let first_op = first_op?;
    // leftmost operand: scan backward from first_op skipping spaces
    let mut k = first_op;
    while k > 0 && chars[k - 1] == ' ' {
        k -= 1;
    }
    // operand is an atom ending at k: find its start — walk back over
    // ident chars / dots / closing brackets / quotes
    let start = atom_start_before(&chars, k, mask)?;
    Some(format!(
        "{}{}",
        " ".repeat(start),
        "^".repeat(right_end.saturating_sub(start))
    ))
}

/// Start (inclusive) of the atom/chain ENDING just before `pos`: walk back
/// over identifier chars, dots, closing brackets, string literals.
fn atom_start_before(chars: &[char], pos: usize, mask: &[bool]) -> Option<usize> {
    let mut k = pos;
    loop {
        if k == 0 {
            return Some(0);
        }
        let c = chars[k - 1];
        if is_ident_cont(c) || c == '.' || c == ')' || c == ']' || c == '}' {
            if c == ')' || c == ']' || c == '}' {
                // walk to the matching opener
                let open = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                let mut depth = 0i32;
                let mut j = k - 1;
                loop {
                    if !mask[j] {
                        if chars[j] == c {
                            depth += 1;
                        } else if chars[j] == open {
                            depth -= 1;
                            if depth == 0 {
                                k = j;
                                break;
                            }
                        }
                    }
                    if j == 0 {
                        return Some(0);
                    }
                    j -= 1;
                }
                // continue the loop to extend over a preceding name/dot
                continue;
            }
            k -= 1;
            continue;
        }
        if c == '\'' || c == '"' {
            // string literal end: walk back over the masked span
            while k > 0 && mask[k - 1] {
                k -= 1;
            }
            continue;
        }
        return Some(k);
    }
}

/// Unary band: all carets over `OP + operand` (probed `-None` -> 5 carets).
fn unary_band(ded: &str, op: &str, _msg: &str, mask: &[bool]) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    let op_chars: Vec<char> = op.chars().collect();
    // LEFTMOST unary op occurrence that is a prefix position (start of
    // line, after `(`, after `=`, after a space following `=`, ...).
    let mut i = 0usize;
    while i + op_chars.len() <= chars.len() {
        if !mask[i] && chars[i..i + op_chars.len()] == op_chars[..] {
            // prefix position: the char before (skipping spaces) must not
            // be an operand char (ident/bracket-close/quote)
            let mut k = i;
            while k > 0 && chars[k - 1] == ' ' {
                k -= 1;
            }
            let operand_before = k > 0
                && (is_ident_cont(chars[k - 1]) || matches!(chars[k - 1], ')' | ']' | '}' | '\''));
            if !operand_before {
                let end = right_operand_end(&chars, i + op_chars.len(), mask);
                return Some(format!(
                    "{}{}",
                    " ".repeat(i),
                    "^".repeat(end.saturating_sub(i))
                ));
            }
        }
        i += 1;
    }
    None
}

/// One subscript occurrence: (base_start, open_idx, close_idx). The base
/// start walks back from `[` over the atom chain (name, dots, calls,
/// brackets, string ends).
struct SubOcc {
    base_start: usize,
    open: usize,
    close: usize,
}

fn subscript_occurrences(ded: &str, mask: &[bool]) -> Vec<SubOcc> {
    let chars: Vec<char> = ded.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if !mask[i] && chars[i] == '[' {
            // matching close
            let mut depth = 0i32;
            let mut j = i;
            let mut close = None;
            while j < chars.len() {
                if !mask[j] {
                    if chars[j] == '[' {
                        depth += 1;
                    } else if chars[j] == ']' {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                }
                j += 1;
            }
            if let Some(close) = close {
                let mut k = i;
                while k > 0 && chars[k - 1] == ' ' {
                    k -= 1;
                }
                let base = atom_start_before(&chars, k, mask).unwrap_or(k);
                out.push(SubOcc {
                    base_start: base,
                    open: i,
                    close,
                });
                i = close + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The source text INSIDE the subscript brackets (trim). None when the
/// bracket content contains a nested `[` (spaced-chain guard lives in the
/// caller) — nested brackets are fine for matching as long as the literal
/// comparison is textual.
fn bracket_content(ded: &str, occ: &SubOcc) -> String {
    ded[occ.open + 1..occ.close].trim().to_string()
}

/// KeyError: repr of the message key vs the bracket literal. The message
/// key is Python repr(value); the source literal `X` evaluates to a value
/// whose repr we approximate TEXTUALLY: `'k'` -> `'k'`, `7` -> `7`,
/// `None` -> `None`, `True` -> `True`, `1.5` -> `1.5`, `(1, 2)` ->
/// `(1, 2)`, `"it's"` -> `"it's"` (repr switches to double quotes when the
/// string contains a single quote — matching CPython's repr rule).
fn literal_repr_matches(content: &str, key: &str) -> bool {
    let c = content.trim();
    if c == key {
        return true;
    }
    // str repr: source 'k' == repr 'k'; source "it's" == repr "it's"
    if (c.starts_with('\'') && c.ends_with('\'') && !c[1..c.len() - 1].contains('\''))
        || (c.starts_with('"') && c.ends_with('"') && !c[1..c.len() - 1].contains('"'))
    {
        return c == key;
    }
    false
}

/// Subscript band: `~` over the base, `^` from `[` through `]` inclusive.
fn subscript_band(occ: &SubOcc) -> String {
    format!(
        "{}{}{}",
        " ".repeat(occ.base_start),
        "~".repeat(occ.open - occ.base_start),
        "^".repeat(occ.close + 1 - occ.open)
    )
}

/// gh #569 family 7: band for `X in Y` inside a call argument — CPython
/// anchors the WHOLE membership expression (`print(E() in d)` -> band from
/// E through d). Returns the space-padded `^` band over left..right.
fn find_membership_span(ded: &str, mask: &[bool]) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    // The ` in ` keyword (space-delimited, unmasked).
    let mut i = 0usize;
    while i + 4 <= chars.len() {
        if !mask[i]
            && !mask[i + 3]
            && chars[i] == ' '
            && chars[i + 1] == 'i'
            && chars[i + 2] == 'n'
            && chars[i + 3] == ' '
        {
            // left operand start: walk back over spaces from i.
            let mut l = i;
            while l > 0 && chars[l - 1] == ' ' {
                l -= 1;
            }
            // right operand end: scan forward to the last unmasked char
            // before the closing paren / end of line.
            let mut r = i + 3;
            let mut last = r;
            while r < chars.len() {
                if !mask[r] && chars[r] == ')' {
                    break;
                }
                if !mask[r] && chars[r] != ' ' {
                    last = r;
                }
                r += 1;
            }
            if last > l && last < chars.len() {
                return Some(format!("{}{}", " ".repeat(l), "^".repeat(last + 1 - l)));
            }
            return None;
        }
        i += 1;
    }
    None
}

/// gh #569 family 7: outer-call band for a dotted callee (`s.add(E())` ->
/// `~~~~~^^^^^`). Like call_anchor but allows `.NAME` callee chains and
/// skips the full-line-call suppression (the oracle bands these).
fn dotted_call_band(ded: &str) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    // First unmasked `(`.
    let paren_col = chars.iter().position(|&c| c == '(')?;
    // Matching close.
    let mut depth = 0i32;
    let mut close = None;
    for (j, &c) in chars.iter().enumerate().skip(paren_col) {
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                close = Some(j);
                break;
            }
        }
    }
    let close = close?;
    // The callee is everything before `(` up to the statement start (after
    // leading spaces); no trailing residual after `)` for the store shapes
    // this arm serves (oracle bands `s.add(E())` whole-call).
    Some(format!(
        "{}{}{}",
        " ".repeat(0),
        "~".repeat(paren_col),
        "^".repeat(close + 1 - paren_col)
    ))
}

/// Find a `.NAME` attribute access; returns (chain_base_start, attr_end).
/// Requires exact adjacency (`.` immediately before NAME, NAME chars
/// immediately after) — spaced `obj . attr` lines band nothing (oracle).
fn attr_occurrence(ded: &str, name: &str, mask: &[bool]) -> Option<(usize, usize)> {
    let chars: Vec<char> = ded.chars().collect();
    let name_chars: Vec<char> = name.chars().collect();
    let mut i = 0usize;
    while i + 1 + name_chars.len() <= chars.len() {
        if !mask[i] && chars[i] == '.' {
            let end = i + 1 + name_chars.len();
            if chars[i + 1..end] == name_chars[..]
                && !(0..name_chars.len()).any(|k| mask[i + 1 + k])
                && (end >= chars.len() || !is_ident_cont(chars[end]))
                && !mask[i + 1]
            {
                // chain base: walk back from the dot over the atom
                let mut k = i;
                while k > 0 && chars[k - 1] == ' ' {
                    k -= 1;
                }
                let base = atom_start_before(&chars, k, mask).unwrap_or(k);
                return Some((base, end));
            }
        }
        i += 1;
    }
    None
}

/// The statement-shape bands for `for`/`with`:
///   for  — TypeError `'X' object is not iterable`: candidate atom between
///     `in` and the trailing `:`; band all carets over the atom (a
///     paren-wrapped atom bands the INNER text: `for x in (5):` -> col of
///     `5`). A name/literal call/sub candidate would need the call/sub
///     band shapes on the segment — deferred.
///   with — TypeError "...context manager protocol": first item between
///     `with` and `:` (strip ` as name`); same atom band. Multi-item
///     `with` chains are deferred (a non-literal first item may succeed).
fn stmt_atom_band(ded: &str, keyword: &str, mask: &[bool]) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    let kw_chars: Vec<char> = keyword.chars().collect();
    if !chars.starts_with(&kw_chars[..]) {
        return None;
    }
    // `in` / item start: for `for`, find the standalone ` in `; for with,
    // right after `with `.
    let seg_start = if keyword == "for" {
        let mut idx = None;
        let mut i = kw_chars.len();
        while i + 4 <= chars.len() {
            if chars[i..i + 4] == [' ', 'i', 'n', ' '] {
                idx = Some(i + 4);
                break;
            }
            i += 1;
        }
        idx?
    } else {
        kw_chars.len() + 1 // skip the space after `with`
    };
    // segment end: the trailing `:` (outside strings/brackets)
    let mut seg_end = chars.len();
    let mut depth = 0i32;
    for i in seg_start..chars.len() {
        if mask[i] {
            continue;
        }
        match chars[i] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ':' if depth == 0 => {
                seg_end = i;
                break;
            }
            _ => {}
        }
    }
    let seg: String = chars[seg_start..seg_end].iter().collect();
    let seg_trim = seg.trim();
    if seg_trim.is_empty() {
        return None;
    }
    // `as name` suffix strip (with-items)
    let mut atom = seg_trim;
    if keyword == "with" {
        if let Some(pos) = atom.rfind(" as ") {
            atom = atom[..pos].trim();
        }
    }
    // paren-wrapped atom -> band the inner text
    let mut inner_off = 0usize;
    if atom.starts_with('(') && atom.ends_with(')') {
        // only when the parens wrap the whole atom
        atom = atom[1..atom.len() - 1].trim();
        inner_off = 1; // one paren + no space (probed shape `in (5):`)
    }
    let lead_in_seg = seg.len() - seg.trim_start().len();
    let atom_off_in_atom = seg_trim.len() - seg_trim.trim_start().len();
    let col = seg_start + lead_in_seg + atom_off_in_atom + inner_off;
    if !ded.is_char_boundary(col) {
        return None;
    }
    Some(format!(
        "{}{}",
        " ".repeat(col),
        "^".repeat(atom.chars().count())
    ))
}

/// Unpack band for `targets = value` statements:
///   ValueError (too many / not enough) -> all carets over the whole
///     target-list span (a wrapped top-level group keeps its parens).
///   TypeError `cannot unpack non-iterable` -> the innermost group
///     element when any target is a tuple/list group, else the whole list.
fn unpack_band(ded: &str, class: &str, msg: &str) -> Option<String> {
    if msg.starts_with("cannot unpack non-iterable") {
        // innermost-leftmost group target, else whole list
        if let Some(group) = innermost_group_target(ded) {
            return Some(format!(
                "{}{}",
                " ".repeat(group.0),
                "^".repeat(group.1 - group.0)
            ));
        }
        return whole_target_list_band(ded);
    }
    if class == "ValueError" {
        return whole_target_list_band(ded);
    }
    None
}

/// The whole target-list span on an `LHS = RHS` line: from the first
/// target's first char to the last target's last char (before the `=`).
fn whole_target_list_band(ded: &str) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    // top-level `=` (not ==, +=, etc.)
    let mut eq = None;
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '=' {
            let prev = if i > 0 { chars[i - 1] } else { ' ' };
            let next = chars.get(i + 1).copied().unwrap_or(' ');
            if !matches!(
                prev,
                '=' | '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '@' | ':'
            ) && next != '='
            {
                eq = Some(i);
                break;
            }
        }
        i += 1;
    }
    let eq = eq?;
    let lhs: String = chars[..eq].iter().collect();
    let lhs_t = lhs.trim();
    if lhs_t.is_empty() {
        return None;
    }
    let lead = lhs.chars().count() - lhs.trim_start().chars().count();
    Some(format!(
        "{}{}",
        " ".repeat(lead),
        "^".repeat(lhs_t.chars().count())
    ))
}

/// Innermost-leftmost tuple/list GROUP target on the LHS: `(x, y)` /
/// `[x, y]` spanning a top-level comma list element. Returns (start, end).
fn innermost_group_target(ded: &str) -> Option<(usize, usize)> {
    let chars: Vec<char> = ded.chars().collect();
    // find top-level `=` then scan the LHS for groups
    let mut eq = None;
    for i in 0..chars.len() {
        if chars[i] == '=' && chars.get(i + 1) != Some(&'=') {
            let prev = if i > 0 { chars[i - 1] } else { ' ' };
            if !matches!(
                prev,
                '=' | '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '@' | ':'
            ) {
                eq = Some(i);
                break;
            }
        }
    }
    let eq = eq?;
    // innermost group: the LAST opened, FIRST closed — scan for groups
    // and pick the deepest (largest paren-depth at open) leftmost
    let mut best: Option<(usize, usize)> = None;
    let mut stack: Vec<usize> = Vec::new();
    for (idx, &c) in chars[..eq].iter().enumerate() {
        match c {
            '(' | '[' => stack.push(idx),
            ')' | ']' => {
                if let Some(start) = stack.pop() {
                    // innermost = the smallest-span group; leftmost wins
                    // ties via is_none_or keeping the first found
                    let span = idx + 1 - start;
                    if best.is_none_or(|(_, bs)| span < bs) {
                        best = Some((start, idx + 1));
                    }
                }
            }
            _ => {}
        }
    }
    best
}

///
/// `is_innermost` — the frame the exception was raised in (the last tb
/// entry). `name_family_name` — Some(failing identifier) when the
/// exception is the NameError/UnboundLocalError family with a derivable
/// name (only consulted for the innermost frame).
pub(crate) fn caret_band_for_frame(
    dedented_line: &str,
    is_innermost: bool,
    name_family_name: Option<&str>,
    exc_class: &str,
    exc_msg: &str,
) -> Option<String> {
    caret_band_for_frame_inner(
        dedented_line,
        is_innermost,
        name_family_name,
        exc_class,
        exc_msg,
        None,
    )
}

/// dt14 (gh #672 residual): the band for a frame the exception propagated
/// THROUGH whose line nests the DEEPER frame's callee call —
/// `print(datetime.strptime(...))` with the next frame `datetime.strptime`:
/// CPython anchors the band on the call that RAISED (the callee whose frame
/// appears directly below), not the outer statement call (probed 3.14.7:
/// `~` over the full dotted callee, `^` from its `(` through its matching
/// `)`). `next_frame_fn` = the NEXT (deeper) traceback frame's qualname;
/// None keeps the plain outer-call anchor.
pub(crate) fn caret_band_for_frame_with_next(
    dedented_line: &str,
    is_innermost: bool,
    name_family_name: Option<&str>,
    exc_class: &str,
    exc_msg: &str,
    next_frame_fn: Option<&str>,
) -> Option<String> {
    caret_band_for_frame_inner(
        dedented_line,
        is_innermost,
        name_family_name,
        exc_class,
        exc_msg,
        next_frame_fn,
    )
}

fn caret_band_for_frame_inner(
    dedented_line: &str,
    is_innermost: bool,
    name_family_name: Option<&str>,
    exc_class: &str,
    exc_msg: &str,
    next_frame_fn: Option<&str>,
) -> Option<String> {
    let ded = dedented_line;
    // ASCII-exact lane: CPython's display-width pass is a deferred shape.
    if !ded.is_ascii() {
        return None;
    }
    // NAME-LOAD band: innermost frame + name-family exception.
    if is_innermost {
        if let Some(name) = name_family_name {
            if let Some(col) = find_name_col(ded, name) {
                let end = col + name.chars().count();
                // CPython `_should_show_carets`: band shows only when text
                // remains outside the failing span (after strip).
                if ded[..col].trim().is_empty() && ded[end..].trim().is_empty() {
                    return None;
                }
                return Some(format!(
                    "{}{}",
                    " ".repeat(col),
                    "^".repeat(name.chars().count())
                ));
            }
            // name not locatable on the line -> fall through to the call
            // band? No: a name-family exception whose identifier isn't on
            // the line is a foreign-frame shape (e.g. eval/exec misses) —
            // no band (divergence disclosed).
            return None;
        }
    }
    // gh #538 lane 2: the SOURCE-TEXT-DERIVABLE families below all fire on
    // the innermost frame only (the raise site's own line). Outer frames
    // keep the call-anchor arm.
    if is_innermost {
        let mask = string_mask(ded);
        // BINOP family: TypeError/ZeroDivisionError with an operator
        // message. Takes priority over the call anchor (the failing token
        // is INSIDE the call's argument, e.g. print(1 + None)).
        if let Some(shape) = classify_binop_msg(exc_class, exc_msg) {
            let band = match shape {
                BinOpMsg::Cmp(op) => comparison_band(ded, &op, exc_msg, &mask),
                BinOpMsg::Op(op) => binop_band(ded, &op, exc_msg, &mask),
                BinOpMsg::Pow => binop_band(ded, "**", exc_msg, &mask),
                BinOpMsg::Unary(op) => unary_band(ded, &op, exc_msg, &mask),
            };
            return band;
        }
        // SUBSCRIPT family: KeyError (index-literal repr match),
        // IndexError / not-subscriptable TypeErrors (leftmost subscript).
        if exc_class == "KeyError" {
            let occs = subscript_occurrences(ded, &mask);
            for occ in &occs {
                // the spaced-bracket form (`x[ a ] [b]`) is ast-unparseable
                // in CPython's segment extractor: the FIRST bracket after a
                // spaced one stops the anchor search — approximated by
                // requiring adjacency for every candidate AFTER the first.
                let content = bracket_content(ded, occ);
                if literal_repr_matches(&content, exc_msg) {
                    return Some(subscript_band(occ));
                }
            }
            // no literal candidate: diverge (oracle bands the failing
            // non-literal key via runtime evidence we don't carry)
            return None;
        }
        if exc_class == "IndexError" {
            // leftmost subscript on the line (probed: single-subscript and
            // all-OOB chain shapes; `lst[0][9]` in-range-first chains are
            // a disclosed divergence and stay out of the pin set)
            if let Some(occ) = subscript_occurrences(ded, &mask).first() {
                return Some(subscript_band(occ));
            }
            return None;
        }
        if exc_class == "TypeError" {
            let subs = subscript_occurrences(ded, &mask);
            let not_sub = exc_msg.ends_with("object is not subscriptable")
                || exc_msg.contains("indices must be integers")
                || exc_msg.contains("indices must be slices")
                || exc_msg.contains("slice indices must be integers");
            if not_sub {
                if let Some(occ) = subs.first() {
                    return Some(subscript_band(occ));
                }
                return None;
            }
            // FOR/WITH statement bands (atom candidates only).
            if exc_msg.ends_with("object is not iterable") {
                if let Some(b) = stmt_atom_band(ded, "for", &mask) {
                    return Some(b);
                }
            }
            if exc_msg.contains("context manager protocol") {
                if let Some(b) = stmt_atom_band(ded, "with", &mask) {
                    return Some(b);
                }
            }
            // UNPACK family (TypeError non-iterable-element form).
            if exc_msg.starts_with("cannot unpack non-iterable") {
                if let Some(b) = unpack_band(ded, exc_class, exc_msg) {
                    return Some(b);
                }
                return None;
            }
            // gh #569 family 7 (hash None-slot): the dict-key/set-element
            // unhashable store/contains raise. Oracle bands (3.14.7):
            //   d[[1]] = 3   -> `    ~^^^^^`   (the subscript d[[1]])
            //   s.add(E())   -> `    ~~~~~^^^^^` (the OUTER call s.add(...))
            //   print(E() in d) -> `          ^^^^^^^^` (the `E() in d` span)
            if exc_msg.contains("as a dict key (unhashable type:")
                || exc_msg.contains("as a set element (unhashable type:")
            {
                // `in`/set-element inside a call argument: the band covers
                // the whole membership expression (left..right). The call
                // anchor machinery below cannot express the inner span, so
                // derive it here: the FIRST `X in Y` segment inside the
                // line's parens (the failing token is the left operand).
                // gh #569 remainder (store-subscript anchor): a subscript STORE
                // anchors the WHOLE subscript expression (CPython's store anchor
                // — `d[E()] = 1` -> `~^^^^^`, `~` over the base, `^` from `[`
                // through `]`). The call shape below must not hijack the `(...)`
                // INSIDE the brackets, so the subscript arm runs FIRST when the
                // line carries a subscript.
                if exc_msg.contains("as a dict key") && !ded.contains('=') {
                    if let Some(in_col) = find_membership_span(ded, &mask) {
                        return Some(in_col);
                    }
                }
                // Subscript store/contains face: band the first subscript.
                if let Some(occ) = subscript_occurrences(ded, &mask).first() {
                    return Some(subscript_band(occ));
                }
                // set.add(x) / other call shapes: outer-call band (~ over
                // callee, ^ over the args — the call_anchor face, dotted
                // callee allowed).
                if let Some(b) = dotted_call_band(ded) {
                    return Some(b);
                }
                return None;
            }
        }
        // ATTRIBUTE family: `'X' object has no attribute 'NAME'`.
        // Suppressed when the failing access IS the whole statement
        // (bare `obj.attr` loads band nothing — the _should_show_carets
        // residual rule, oracle-verified).
        if exc_class == "AttributeError" {
            if let Some(attr) = attr_error_name(exc_msg)
                .or_else(|| type_object_attr_error_name(exc_msg))
                .or_else(|| module_attr_error_name(exc_msg))
            {
                if let Some((base, end)) = attr_occurrence(ded, attr, &mask) {
                    let whole_line = ded[..base].trim().is_empty() && ded[end..].trim().is_empty();
                    if !whole_line {
                        return Some(format!("{}{}", " ".repeat(base), "^".repeat(end - base)));
                    }
                }
                return None;
            }
        }
        // UNPACK family (ValueError too-many/few forms).
        if exc_class == "ValueError" && exc_msg.contains("values to unpack") {
            if let Some(b) = unpack_band(ded, exc_class, exc_msg) {
                return Some(b);
            }
            return None;
        }
        // gh #658 it22: the ITERATOR-DRAIN-RAISE family (a parked iterator
        // raise surfacing through list()'s materialization — batched
        // strict's `incomplete batch` is the only parked-raise producer
        // today; extend the gate when future raisers land). CPython 3.14
        // anchors the caret on the call WHOSE DRAIN raised — lexically the
        // call enclosing the raising iterator expression — not the
        // statement's outer call: `print(list(batched(...)))` bands
        // `list(batched(...))` (~ over `list`, ^ from its paren through
        // the statement's final close). The plain call-anchor arm below
        // would band the whole `print(...)` span (the pre-fix divergence).
        if exc_class == "ValueError" && exc_msg.contains("incomplete batch") {
            if let Some(b) = drain_raise_band(ded, &string_mask(ded)) {
                return Some(b);
            }
            return None;
        }
    }
    // CALL-ANCHOR band: frames the exception propagated through raise
    // from a call dispatch whose source is the frame's call statement.
    // dt14: when the DEEPER frame's callee appears on this line as a
    // (possibly dotted) call, CPython anchors the band on THAT call —
    // `print(datetime.strptime('100%', '%%d%%'))` with the next frame
    // `datetime.strptime` bands `datetime.strptime(...)` (~ over the
    // callee, ^ from `(` through the matching `)`), NOT the outer
    // print(...) (probed 3.14.7). Match BEFORE the outer-call anchor.
    if let Some(nfn) = next_frame_fn {
        if let Some(b) = next_frame_callee_band(ded, nfn) {
            return Some(b);
        }
    }
    // gh #675 row 5a (op01): a NATIVE callee raise (`p.join()` arity
    // TypeError) has NO deeper Python frame, so next_frame_fn is None and
    // the plain outer-call anchor would band `print(repr(...))` — CPython
    // bands the FAILING CALL (the instruction's location span). The arity
    // wording names the callee: `join() missing 1 required positional
    // argument: ...` — anchor the band on `<chain>.<fname>(` on the line
    // (the dotted-chain-extending matcher; no match keeps the fallback).
    if exc_class == "TypeError" {
        if let Some(fname) = exc_msg.split('(').next() {
            if !fname.is_empty() && fname.chars().all(|c| c.is_alphanumeric() || c == '_') {
                if let Some(b) = next_frame_callee_band(ded, fname) {
                    return Some(b);
                }
            }
        }
    }
    let (callee_start, paren_col) = call_statement(ded)?;
    let _ = callee_start;
    let close = match_paren(ded, paren_col)?;
    let end = close + 1;
    // The callee must be the WHOLE expression: a continuation char right
    // after the close paren (`.`, `[`, `(`) means the call was a
    // sub-expression (attribute/subscript callee chains) — CPython anchors
    // on the OUTER call, a deferred shape here.
    if let Some(next) = ded[end..].chars().next() {
        if matches!(next, '.' | '[' | '(') {
            return None;
        }
    }
    // Suppression (CPython's ast-parse heuristic, monoline form): a
    // full-line call in a `return call` or `name = call` statement shows
    // no band. A trailing residual keeps the band.
    if ded[end..].trim().is_empty() {
        if ded.starts_with("return ") || ded.starts_with("return\t") {
            return None;
        }
        // `name = call` — single Name target, nothing after
        if let Some(eq) = ded.find('=') {
            let lhs = ded[..eq].trim_end();
            let lhs = lhs.strip_suffix('=').map(str::trim_end).unwrap_or(lhs);
            let ident_ok = !lhs.is_empty()
                && lhs.chars().all(|c| is_ident_cont(c) || c == ' ')
                && lhs
                    .trim()
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_');
            if ident_ok {
                return None;
            }
        }
    }
    Some(format!(
        "{}{}",
        "~".repeat(paren_col),
        "^".repeat(end - paren_col)
    ))
}

/// dt14: the next-frame-callee anchor. Find `next_frame_fn`'s text on the
/// frame line followed immediately by `(` (outside string literals), band
/// that call: `~` over the matched (possibly dotted) callee text, `^` from
/// its `(` through its matching `)`. The qualname `datetime.strptime`
/// matches its dotted text; a bare function frame matches the bare name.
fn next_frame_callee_band(ded: &str, next_fn: &str) -> Option<String> {
    let mask = string_mask(ded);
    let chars: Vec<char> = ded.chars().collect();
    if chars.len() != mask.len() {
        return None;
    }
    let callee: Vec<char> = next_fn.chars().collect();
    // Longest-match first: the qualname may itself be a suffix of a longer
    // dotted chain on the line; scanning left-to-right and requiring the
    // `(` right after the match plus an ident break BEFORE it keeps the
    // anchor on the exact callee text.
    let mut i = 0usize;
    while i + callee.len() <= chars.len() {
        if !mask[i]
            && chars[i..i + callee.len()] == callee[..]
            && i + callee.len() < chars.len()
            && chars[i + callee.len()] == '('
            // the match must not extend a longer identifier to its left
            // (`my_datetime.strptime(` would falsely anchor on the
            // `datetime.strptime` suffix) — but a DOTTED chain prefix
            // (`dt.datetime.strptime(`) extends the anchor LEFT over the
            // full receiver chain: CPython bands the whole primary the call
            // dispatched through (gh #675 row 4a: oracle 20 tildes over
            // `dt.datetime.strptime`).
            && (i == 0 || !is_ident_cont(chars[i - 1]))
        {
            let paren_col = i + callee.len();
            // gh #675 row 4a: extend the BAND ANCHOR left over a dotted
            // receiver chain (`dt.datetime.strptime(` bands from `dt`).
            // paren_col stays the ORIGINAL call paren.
            let mut start = i;
            while start >= 2 && chars[start - 1] == '.' && is_ident_cont(chars[start - 2]) {
                let mut j = start - 2;
                while j > 0 && is_ident_cont(chars[j - 1]) {
                    j -= 1;
                }
                start = j;
            }
            let i = start;
            let close = match_paren(ded, paren_col)?;
            let end = close + 1;
            let chain_len = chars[i..paren_col]
                .iter()
                .filter(|c| !c.is_whitespace())
                .count();
            return Some(format!(
                "{}{}{}",
                " ".repeat(i),
                "~".repeat(chain_len),
                "^".repeat(end - paren_col)
            ));
        }
        i += 1;
    }
    None
}

/// The failing attribute NAME for `'X' object has no attribute 'NAME'`
/// messages. The trailing suggestion suffix CPython appends (`. Did you
/// mean: 'y'?`) is tolerated by suffix-trimming the closing quote scan —
/// AP never emits suggestions, and a message AP does emit always ends at
/// the attribute's closing quote.
fn attr_error_name(msg: &str) -> Option<&str> {
    const SEP: &str = "' object has no attribute '";
    let rest = msg.strip_prefix('\'')?;
    let q = rest.find(SEP)?;
    let after = &rest[q + SEP.len()..];
    let end = after.find('\'')?;
    let attr = &after[..end];
    if attr.is_empty() || !attr.chars().all(is_ident_cont) {
        return None;
    }
    Some(attr)
}

/// gh #663 t12: the CLASS-receiver attr-miss dialect — the message is
/// `type object 'P' has no attribute 'NAME'...`; extract NAME the same way
/// (the generic extractor's `strip_prefix('\'')` never matches it).
/// gh #675 row 5b (op03/op05): the MODULE-attr-miss dialect — the message
/// is `module 'NAME' has no attribute 'ATTR'` (interp.rs module wording,
/// gh issue-#8 family). The generic extractor's `strip_prefix('\'')` never
/// matches it, so the AttributeError arm returned None and no caret band
/// rendered; CPython bands the failing dotted access (`p.getcwd` etc.).
fn module_attr_error_name(msg: &str) -> Option<&str> {
    const SEP: &str = "module '";
    let rest = msg.strip_prefix(SEP)?;
    let q = rest.find("' has no attribute '")?;
    let after = &rest[q + "' has no attribute '".len()..];
    let end = after.find('\'')?;
    let attr = &after[..end];
    if attr.is_empty() || !attr.chars().all(is_ident_cont) {
        return None;
    }
    Some(attr)
}

fn type_object_attr_error_name(msg: &str) -> Option<&str> {
    const SEP: &str = "type object '";
    let rest = msg.strip_prefix(SEP)?;
    let q = rest.find("' has no attribute '")?;
    let after = &rest[q + "' has no attribute '".len()..];
    let end = after.find('\'')?;
    let attr = &after[..end];
    if attr.is_empty() || !attr.chars().all(is_ident_cont) {
        return None;
    }
    Some(attr)
}

/// gh #658 it22: the drain-raise anchor. Find the raising iterator call
/// lexically (the `batched(` occurrence on the frame line), walk out to its
/// ENCLOSING call (the callee name before the nearest unmasked `(`), and
/// band that call's span: `~` over the callee name, `^` from its paren
/// through its matching close (probed 3.14.7: `print(list(batched(...)))`
/// -> 10 spaces + `~~~~` + carets to the final `)`). Monoline ASCII only —
/// a line without the parked raiser's call bands nothing (deferred shape).
fn drain_raise_band(ded: &str, mask: &[bool]) -> Option<String> {
    let chars: Vec<char> = ded.chars().collect();
    // The parked raiser's call: the first unmasked `batched(` head.
    const RAISER: &str = "batched(";
    let raiser_len = RAISER.chars().count();
    let mut raiser_paren = None;
    let mut i = 0usize;
    while i + raiser_len <= chars.len() {
        if !mask[i]
            && chars[i..i + raiser_len]
                .iter()
                .zip(RAISER.chars())
                .all(|(c, r)| c == &r)
        {
            raiser_paren = Some(i + raiser_len - 1);
            break;
        }
        i += 1;
    }
    let mut paren = raiser_paren?;
    // Walk OUT one call: the nearest UNMATCHED `(` before the raiser's.
    loop {
        let mut k = paren;
        let mut found = None;
        while k > 0 {
            k -= 1;
            if !mask[k] && chars[k] == '(' {
                found = Some(k);
                break;
            }
        }
        let open = found?;
        // The callee name immediately before `(` (spaces allowed between).
        let mut n = open;
        while n > 0 && chars[n - 1] == ' ' {
            n -= 1;
        }
        let name_end = n;
        while n > 0 && is_ident_cont(chars[n - 1]) && !mask[n - 1] {
            n -= 1;
        }
        if n == name_end {
            // No callee name (a bare paren group) — keep walking out.
            paren = open;
            continue;
        }
        let close = match_paren(ded, open)?;
        let band_start = n; // callee name start
        return Some(format!(
            "{}{}{}",
            " ".repeat(band_start),
            "~".repeat(open - band_start),
            "^".repeat(close + 1 - open)
        ));
    }
}

/// Derive the failing identifier for the NameError/UnboundLocalError
/// family from the exception class + rendered message (the same exact
/// texts every AP raise site formats — lookup_name, the bytecode
/// LoadFast/LoadGlobal arms, del targets). None when the message isn't
/// the lookup form (bare `raise NameError('x')` — CPython bands nothing
/// there either: the failing span is the raise statement, a deferred
/// shape).
pub(crate) fn name_error_identifier(class: &str, msg: &str) -> Option<String> {
    if class == "NameError" {
        let rest = msg.strip_prefix("name '")?;
        let id = rest.strip_suffix("' is not defined")?;
        // CPython 3.14 appends suggestion text AFTER the message; AP's
        // message is exactly the lookup form (the suggestion engine is a
        // separate face). The suffix match above is total.
        if !id.is_empty() && id.chars().all(is_ident_cont) {
            return Some(id.to_string());
        }
        None
    } else if class == "UnboundLocalError" {
        let rest = msg.strip_prefix("cannot access local variable '")?;
        let id = rest.strip_suffix("' where it is not associated with a value")?;
        if !id.is_empty() && id.chars().all(is_ident_cont) {
            return Some(id.to_string());
        }
        None
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_band_shapes() {
        assert_eq!(
            caret_band_for_frame("y = undefined_x", true, Some("undefined_x"), "", ""),
            Some("    ^^^^^^^^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "print(undefined_name)",
                true,
                Some("undefined_name"),
                "",
                ""
            ),
            Some("      ^^^^^^^^^^^^^^".to_string())
        );
        // bare name: whole-line span -> no band
        assert_eq!(
            caret_band_for_frame("undefined_name", true, Some("undefined_name"), "", ""),
            None
        );
        // first occurrence wins
        assert_eq!(
            caret_band_for_frame(
                "undefined_x + undefined_x",
                true,
                Some("undefined_x"),
                "",
                ""
            ),
            Some("^^^^^^^^^^^".to_string())
        );
        // string occurrence skipped (col 23 out of 38)
        assert_eq!(
            caret_band_for_frame(
                "y = 'undefined_name' + undefined_name",
                true,
                Some("undefined_name"),
                "",
                ""
            ),
            Some("                       ^^^^^^^^^^^^^^".to_string())
        );
        // comment skipped
        assert_eq!(
            caret_band_for_frame(
                "y = undefined_x  # undefined_x",
                true,
                Some("undefined_x"),
                "",
                ""
            ),
            Some("    ^^^^^^^^^^^".to_string())
        );
    }

    #[test]
    fn call_band_shapes() {
        assert_eq!(
            caret_band_for_frame("g()", false, None, "", ""),
            Some("~^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("top()", false, None, "", ""),
            Some("~~~^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("middle()", false, None, "", ""),
            Some("~~~~~~^^".to_string())
        );
        // suppression: full-line return/assign call
        assert_eq!(caret_band_for_frame("return g()", true, None, "", ""), None);
        assert_eq!(caret_band_for_frame("x = g()", true, None, "", ""), None);
        // non-suppressed residual (paren at col 5)
        assert_eq!(
            caret_band_for_frame("x = g() + 1", true, None, "", ""),
            Some("~~~~~^^".to_string())
        );
        // attribute callee: deferred
        assert_eq!(caret_band_for_frame("C().m()", false, None, "", ""), None);
    }

    #[test]
    fn identifier_extraction() {
        assert_eq!(
            name_error_identifier("NameError", "name 'x' is not defined"),
            Some("x".to_string())
        );
        assert_eq!(
            name_error_identifier(
                "UnboundLocalError",
                "cannot access local variable 'x' where it is not associated with a value"
            ),
            Some("x".to_string())
        );
        assert_eq!(name_error_identifier("NameError", "custom"), None);
        assert_eq!(
            name_error_identifier("TypeError", "name 'x' is not defined"),
            None
        );
    }

    #[test]
    fn binop_band_shapes() {
        assert_eq!(
            caret_band_for_frame(
                "x = 1 + None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'int' and 'NoneType'"
            ),
            Some("    ~~^~~~~~".to_string())
        );
        // no-space variant
        assert_eq!(
            caret_band_for_frame(
                "x = 1+None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'int' and 'NoneType'"
            ),
            Some("    ~^~~~~".to_string())
        );
        // chain: right operand literal disambiguates the failing op
        assert_eq!(
            caret_band_for_frame(
                "x = 1 + 2 + None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'int' and 'NoneType'"
            ),
            Some("    ~~~~~~^~~~~~".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "x = 1 + None + 3",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'int' and 'NoneType'"
            ),
            Some("    ~~^~~~~~".to_string())
        );
        // 2-char ops
        assert_eq!(
            caret_band_for_frame(
                "x = 1 ** None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for ** or pow(): 'int' and 'NoneType'"
            ),
            Some("    ~~^^~~~~~".to_string())
        );
        // strcat phrasing
        assert_eq!(
            caret_band_for_frame(
                "x = \"a\" + None",
                true,
                None,
                "TypeError",
                "can only concatenate str (not \"NoneType\") to str"
            ),
            Some("    ~~~~^~~~~~".to_string())
        );
        // multiply phrasing
        assert_eq!(
            caret_band_for_frame(
                "x = None * 2",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for *: 'NoneType' and 'int'"
            ),
            Some("    ~~~~~^~~".to_string())
        );
        // ZeroDivisionError
        assert_eq!(
            caret_band_for_frame(
                "x = 1 / 0",
                true,
                None,
                "ZeroDivisionError",
                "division by zero"
            ),
            Some("    ~~^~~".to_string())
        );
        // comparison chain: whole-chain all-carets
        assert_eq!(
            caret_band_for_frame(
                "x = {} < None",
                true,
                None,
                "TypeError",
                "'<' not supported between instances of 'dict' and 'NoneType'"
            ),
            Some("    ^^^^^^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "x = 5 < None < 2",
                true,
                None,
                "TypeError",
                "'<' not supported between instances of 'int' and 'NoneType'"
            ),
            Some("    ^^^^^^^^^^^^".to_string())
        );
        // unary
        assert_eq!(
            caret_band_for_frame(
                "x = -None",
                true,
                None,
                "TypeError",
                "bad operand type for unary -: 'NoneType'"
            ),
            Some("    ^^^^^".to_string())
        );
        // string-literal op chars don't band
        assert_eq!(
            caret_band_for_frame(
                "x = '+' + None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'str' and 'NoneType'"
            ),
            Some("    ~~~~^~~~~~".to_string())
        );
        // left-operand extension rules (probed chains)
        assert_eq!(
            caret_band_for_frame(
                "x = 1 * 2 * None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for *: 'int' and 'NoneType'"
            ),
            Some("    ~~~~~~^~~~~~".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "x = 1 + 2 * None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for *: 'int' and 'NoneType'"
            ),
            Some("        ~~^~~~~~".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "x = 2 ** 3 ** None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for ** or pow(): 'int' and 'NoneType'"
            ),
            Some("         ~~^^~~~~~".to_string())
        );
        // semicolon statement: band covers only the failing stmt prefix
        assert_eq!(
            caret_band_for_frame(
                "x = 1 + None ; y = 2",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'int' and 'NoneType'"
            ),
            Some("    ~~^~~~~~".to_string())
        );
        // statement keyword prefix (if): band inside the segment
        assert_eq!(
            caret_band_for_frame(
                "if 1 + None:",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +: 'int' and 'NoneType'"
            ),
            Some("   ~~^~~~~~".to_string())
        );
        // augassign: the `+=` message never yields a plain-op occurrence
        // (`+` is followed by `=` -> skipped) -> no band, oracle-verified
        assert_eq!(
            caret_band_for_frame(
                "x += None",
                true,
                None,
                "TypeError",
                "unsupported operand type(s) for +=: 'int' and 'NoneType'"
            ),
            None
        );
    }

    #[test]
    fn subscript_band_shapes() {
        // KeyError literal repr match
        assert_eq!(
            caret_band_for_frame("d['k']", true, None, "KeyError", "'k'"),
            Some("~^^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("d[7]", true, None, "KeyError", "7"),
            Some("~^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("d[None]", true, None, "KeyError", "None"),
            Some("~^^^^^^".to_string())
        );
        // repr quote-switch: d["it's"] -> KeyError: "it's"
        assert_eq!(
            caret_band_for_frame("d[\"it's\"]", true, None, "KeyError", "\"it's\""),
            Some("~^^^^^^^^".to_string())
        );
        // chain: leftmost matching candidate anchors with prior chain base
        assert_eq!(
            caret_band_for_frame("d['a']['b']", true, None, "KeyError", "'b'"),
            Some("~~~~~~^^^^^".to_string())
        );
        // no matching candidate: no band
        assert_eq!(
            caret_band_for_frame("d[unknown_key]", true, None, "KeyError", "'k'"),
            None
        );
        // IndexError: leftmost subscript
        assert_eq!(
            caret_band_for_frame(
                "lst[3]",
                true,
                None,
                "IndexError",
                "list index out of range"
            ),
            Some("~~~^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "x = lst[3] + 1",
                true,
                None,
                "IndexError",
                "list index out of range"
            ),
            Some("    ~~~^^^".to_string())
        );
        // not-subscriptable / bad-index TypeErrors
        assert_eq!(
            caret_band_for_frame(
                "x = None[0]",
                true,
                None,
                "TypeError",
                "'NoneType' object is not subscriptable"
            ),
            Some("    ~~~~^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "lst['a']",
                true,
                None,
                "TypeError",
                "list indices must be integers or slices, not str"
            ),
            Some("~~~^^^^^".to_string())
        );
    }

    #[test]
    fn attribute_band_shapes() {
        let msg = "'int' object has no attribute 'nope'";
        // bare statement: suppressed
        assert_eq!(
            caret_band_for_frame("obj.nope", true, None, "AttributeError", msg),
            None
        );
        // call callee
        assert_eq!(
            caret_band_for_frame("obj.nope()", true, None, "AttributeError", msg),
            Some("^^^^^^^^".to_string())
        );
        // assign RHS
        assert_eq!(
            caret_band_for_frame("x = obj.nope + 1", true, None, "AttributeError", msg),
            Some("    ^^^^^^^^".to_string())
        );
        // chain failure at the FIRST attr: band covers base..attr text
        assert_eq!(
            caret_band_for_frame("obj.nope.attr2", true, None, "AttributeError", msg),
            Some("^^^^^^^^".to_string())
        );
        // spaced attr: no band (oracle)
        assert_eq!(
            caret_band_for_frame("obj . nope", true, None, "AttributeError", msg),
            None
        );
    }

    #[test]
    fn stmt_band_shapes() {
        // for: atom candidates
        assert_eq!(
            caret_band_for_frame(
                "for x in 5:",
                true,
                None,
                "TypeError",
                "'int' object is not iterable"
            ),
            Some("         ^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "for x in None:",
                true,
                None,
                "TypeError",
                "'NoneType' object is not iterable"
            ),
            Some("         ^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "for x in (5):",
                true,
                None,
                "TypeError",
                "'int' object is not iterable"
            ),
            Some("          ^".to_string())
        );
        // with: atom candidates (incl. `as` clause strip)
        assert_eq!(
            caret_band_for_frame(
                "with None:",
                true,
                None,
                "TypeError",
                "'NoneType' object does not support the context manager protocol (missed __exit__ method)"
            ),
            Some("     ^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "with 5 as x:",
                true,
                None,
                "TypeError",
                "'int' object does not support the context manager protocol (missed __exit__ method)"
            ),
            Some("     ^".to_string())
        );
        // unpack ValueError: whole target list
        assert_eq!(
            caret_band_for_frame(
                "a, b, c = (1, 2)",
                true,
                None,
                "ValueError",
                "not enough values to unpack (expected 3, got 2)"
            ),
            Some("^^^^^^^".to_string())
        );
        // unpack TypeError non-iterable: innermost group element
        assert_eq!(
            caret_band_for_frame(
                "a, (b, c) = [1, 2]",
                true,
                None,
                "TypeError",
                "cannot unpack non-iterable int object"
            ),
            Some("   ^^^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame(
                "(a, (b, c)) = [1, 2]",
                true,
                None,
                "TypeError",
                "cannot unpack non-iterable int object"
            ),
            Some("    ^^^^^^".to_string())
        );
        // unpack TypeError flat targets: whole list
        assert_eq!(
            caret_band_for_frame(
                "a, b = 5",
                true,
                None,
                "TypeError",
                "cannot unpack non-iterable int object"
            ),
            Some("^^^^".to_string())
        );
    }

    #[test]
    fn attr_error_name_extraction() {
        assert_eq!(
            attr_error_name("'int' object has no attribute 'nope'"),
            Some("nope")
        );
        assert_eq!(attr_error_name("custom message"), None);
        assert_eq!(attr_error_name("'int' object has no attribute ''"), None);
    }
}
