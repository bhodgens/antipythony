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
//! Everything else (binary-op two-token `~~^~~~~`, subscript `~^^^^^^`,
//! attribute callees, f-string interiors, multiline `.+.` variants,
//! wide-char display-width offsets) is NOT banded by AP this lane — the
//! deferred shapes are disclosed in the gh538 differential pin header.
//! The band also stays off non-ASCII lines (CPython applies east-asian
//! display widths there; AP's scanner is ASCII-exact, divergence
//! disclosed).
//!
//! Oracle ground truth (3.14.7, live-probed during the lane):
//!   y = undefined_x        -> `        ^^^^^^^^^^^`
//!   print(undefined_name)  -> `          ^^^^^^^^^^^^^^`
//!   undefined_x            -> (no band)
//!   g()                    -> `    ~^^`
//!   top()                  -> `    ~~~^^`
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
            for k in i..n {
                mask[k] = true;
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
    let mut i = 0usize;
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

/// The caret band string for one frame (in DEDENTED coordinates; the
/// renderer prefixes the 4-space traceback indent), or None when this
/// lane's shapes don't band the frame.
///
/// `is_innermost` — the frame the exception was raised in (the last tb
/// entry). `name_family_name` — Some(failing identifier) when the
/// exception is the NameError/UnboundLocalError family with a derivable
/// name (only consulted for the innermost frame).
pub(crate) fn caret_band_for_frame(
    dedented_line: &str,
    is_innermost: bool,
    name_family_name: Option<&str>,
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
    // CALL-ANCHOR band: frames the exception propagated through raise
    // from a call dispatch whose source is the frame's call statement.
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
        if !id.is_empty() && id.chars().all(|c| is_ident_cont(c)) {
            return Some(id.to_string());
        }
        None
    } else if class == "UnboundLocalError" {
        let rest = msg.strip_prefix("cannot access local variable '")?;
        let id = rest.strip_suffix("' where it is not associated with a value")?;
        if !id.is_empty() && id.chars().all(|c| is_ident_cont(c)) {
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
            caret_band_for_frame("y = undefined_x", true, Some("undefined_x")),
            Some("    ^^^^^^^^^^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("print(undefined_name)", true, Some("undefined_name")),
            Some("      ^^^^^^^^^^^^^^".to_string())
        );
        // bare name: whole-line span -> no band
        assert_eq!(
            caret_band_for_frame("undefined_name", true, Some("undefined_name")),
            None
        );
        // first occurrence wins
        assert_eq!(
            caret_band_for_frame("undefined_x + undefined_x", true, Some("undefined_x")),
            Some("^^^^^^^^^^^".to_string())
        );
        // string occurrence skipped (col 23 out of 38)
        assert_eq!(
            caret_band_for_frame(
                "y = 'undefined_name' + undefined_name",
                true,
                Some("undefined_name")
            ),
            Some("                       ^^^^^^^^^^^^^^".to_string())
        );
        // comment skipped
        assert_eq!(
            caret_band_for_frame("y = undefined_x  # undefined_x", true, Some("undefined_x")),
            Some("    ^^^^^^^^^^^".to_string())
        );
    }

    #[test]
    fn call_band_shapes() {
        assert_eq!(
            caret_band_for_frame("g()", false, None),
            Some("~^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("top()", false, None),
            Some("~~~^^".to_string())
        );
        assert_eq!(
            caret_band_for_frame("middle()", false, None),
            Some("~~~~~~^^".to_string())
        );
        // suppression: full-line return/assign call
        assert_eq!(caret_band_for_frame("return g()", true, None), None);
        assert_eq!(caret_band_for_frame("x = g()", true, None), None);
        // non-suppressed residual (paren at col 5)
        assert_eq!(
            caret_band_for_frame("x = g() + 1", true, None),
            Some("~~~~~^^".to_string())
        );
        // attribute callee: deferred
        assert_eq!(caret_band_for_frame("C().m()", false, None), None);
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
}
