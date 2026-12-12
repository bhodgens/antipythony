//! Native multibyte CJK codecs (GitHub issue #13).
//!
//! Modules surfaced: `_multibytecodec`, `_codecs_jp`, `_codecs_kr`,
//! `_codecs_cn`, `_codecs_tw`, `_codecs_hk`, `_codecs_iso2022`.
//!
//! Byte-exactness contract vs CPython 3.14.0: the mapping tables are
//! GENERATED from the reference interpreter's own codec data
//! (tests/corpus/codecs_cjk/gen_tables.py + gen_gb18030_4.py); the
//! iso2022 escape designations were probed from the reference
//! (tests/corpus/codecs_cjk/probe_iso2022*.py). Differential triples are
//! pinned in tests/corpus/codecs_cjk/ground_truth_py314.json and exercised
//! by tests/t11_stdlib/test_cjk_codecs.py.
//!
//! Architecture: every codec's `getcodec(name)` returns a CodecInfo-shaped
//! namespace whose `encode`/`decode` are `_mbc.<name>.encode|decode`
//! markers; the vendored encodings/*.py wrappers bind them into their Codec
//! classes exactly like CPython (codec.encode/codec.decode). The marker
//! dispatch (call_mbc) routes to ONE stateless engine parameterized by the
//! codec's table set, so the seven native modules differ only in table
//! selection — mirroring how CPython's five C modules share
//! _multibytecodec's engine.
//!
//! Error handlers on encode: strict/replace/ignore/backslashreplace/
//! xmlcharrefreplace; on decode: strict/replace/ignore. Unknown handler
//! names raise LookupError like CPython (real registered handlers such as
//! w3lib's resolve through the codecs-module Python layer — this engine
//! raises `LookupError: unknown error handler` only when the handler is
//! neither builtin nor registered).

use crate::builtins_modules::{finish, i, marker, new_module, raise, s, str_arg, tuple, BResult};
use ap_obj::int::Gc;
use ap_obj::object::{ObjKind, PyObject};
use ap_obj::value::Value;
use ap_obj::wtf8;
use std::collections::HashMap;
use std::sync::OnceLock;

#[path = "mbc_gb18030_4.rs"]
mod mbc_gb18030_4;
#[path = "mbc_iso2022_spec.rs"]
mod mbc_iso2022_spec;
#[path = "mbc_tables.rs"]
mod mbc_tables;
#[path = "mbc_utf7.rs"]
pub(crate) mod mbc_utf7;

use mbc_gb18030_4::{Gb4Run, ASTRAL_ANCHOR_CP, ASTRAL_ANCHOR_SEQ, GB18030_4_BMP_RUNS};

/// CPython's escape for the offending char in codec error messages: EVERY
/// code point <= 0xFF -> \\xNN (so 0x00..0x7F too, e.g. \\x7f); other BMP ->
/// \\uNNNN; astral -> \\UNNNNNNNN. Kept byte-identical to
/// `exc_hier::unicode_msg_escape`.
/// V016: cp-based variant (surrogates have no char).
fn msg_char_escape_cp(cp: u32) -> String {
    if cp <= 0xFF {
        format!("\\x{:02x}", cp)
    } else if cp <= 0xFFFF {
        format!("\\u{:04x}", cp)
    } else {
        format!("\\U{:08x}", cp)
    }
}

fn msg_char_escape(ch: char) -> String {
    let cp = ch as u32;
    if cp <= 0xFF {
        format!("\\x{:02x}", cp)
    } else if cp <= 0xFFFF {
        format!("\\u{:04x}", cp)
    } else {
        format!("\\U{:08x}", cp)
    }
}

use mbc_iso2022_spec::{spec_for, Cs, Iso2022Spec, MultibyteKind};

/// gh #70: CPython's decode-error text is derived from the SAME (start, end)
/// span that rides into `.args` — a one-byte span names the byte hex, a
/// longer span renders the range. Kept byte-identical to
/// `exc_hier::unicode_error_str` so an instance rebuilt from `.args` renders
/// the text the raise site produced.
fn decode_err_msg(canon: &str, b: &[u8], start: usize, end: usize, reason: &str) -> String {
    if end == start + 1 {
        format!(
            "'{}' codec can't decode byte 0x{:02x} in position {}: {}",
            canon,
            b.get(start).copied().unwrap_or(0),
            start,
            reason
        )
    } else {
        format!(
            "'{}' codec can't decode bytes in position {}-{}: {}",
            canon,
            start,
            end.saturating_sub(1),
            reason
        )
    }
}

/// gh #70: decode-error raise with the FULL input bytes as `.object` (what
/// CPython reports) plus the (start, end) span and reason that CPython's
/// five-field tuple carries.
fn decode_err(t: &CodecTables, b: &[u8], start: usize, end: usize, reason: &str) -> crate::Flow {
    decode_err_raw(t.canon, b, start, end, reason)
}

/// Codec-name-driven form of [`decode_err`] for engines without a
/// `CodecTables` (utf-7 keeps its own canon `'utf7'`, the C-level name
/// CPython reports). Same tuple shape: full input as `.object`.
fn decode_err_raw(canon: &str, b: &[u8], start: usize, end: usize, reason: &str) -> crate::Flow {
    let msg = decode_err_msg(canon, b, start, end, reason);
    crate::exc_hier::unicode_error_flow(
        "UnicodeDecodeError",
        msg,
        canon,
        Value::Bytes(Gc::new(b.to_vec())),
        start as i64,
        end as i64,
        reason,
    )
}

/// gh #70: encode-error raise with the FULL source string as `.object`
/// (CPython reports the whole str, not the failing run) and the
/// character-indexed span — multibytecodec raises per character, so `.end`
/// is `start + 1`, never the WTF-8 byte length.
fn encode_err(t: &CodecTables, text: &[u8], cp: u32, start: usize) -> crate::Flow {
    let msg = format!(
        // CPython escape rule for the offending char in the message:
        // U+007F..U+00FF -> \\xNN; everything else non-ASCII -> \\uNNNN
        // (astral chars -> \\UNNNNNNNN).
        "'{}' codec can't encode character '{}' in position {}: illegal multibyte sequence",
        t.canon,
        msg_char_escape_cp(cp),
        start
    );
    crate::exc_hier::unicode_error_flow(
        "UnicodeEncodeError",
        msg,
        t.canon,
        Value::Str(ap_obj::PyString::from_wtf8(text.to_vec())),
        start as i64,
        (start + 1) as i64,
        "illegal multibyte sequence",
    )
}

/// gh #70: CPython's decoders demand the full sequence LENGTH before they
/// validate the lead byte (only the shift_jis family validates first), so a
/// non-ASCII tail that cannot complete its sequence reports "incomplete
/// multibyte sequence" spanning everything consumed — even for a byte that
/// can never lead (probed: big5 b"\x80"/b"\xff", gbk b"\xff" and gb18030
/// b"\x81\x30\x81" are all "incomplete"). Returns CPython's `end`, or None
/// when the attempt had enough bytes and is simply illegal.
///
/// gb18030 4-byte mode is committed on ANY byte >= 0x80 followed by a DIGIT
/// (0x30..=0x39) — the digit can never be a 2-byte trail, so CPython fixes
/// the needed length at 4 BEFORE validating the lead. That matters for the
/// invalid leads 0x80 and 0xFF: e.g. b"\x80\x30" and b"\xff\x30" report
/// "incomplete" spanning the input, NOT "illegal" at (i, i+1) (probed vs
/// CPython 3.14.7). The pre-fix `(0x81..=0xFE)` lead guard rejected those
/// two leads here and mis-classified the shape as illegal at one byte.
fn tail_incomplete_end(t: &CodecTables, b: &[u8], i: usize) -> Option<usize> {
    let b0 = b[i];
    if b0 < 0x80 {
        return None;
    }
    let remaining = b.len() - i;
    // Longest sequence this byte could begin: gb18030's 4-byte digit shape,
    // else the longest multi-byte table row with this first byte.
    let mut need = 2usize;
    if t.gb4 && i + 1 < b.len() && (0x30..=0x39).contains(&b[i + 1]) {
        need = 4;
    } else {
        let hex = format!("{:02x}", b0);
        for k in t.dec.keys() {
            if k.len() > 4 && k.starts_with(&hex) {
                need = need.max(k.len() / 2);
            }
        }
    }
    if remaining >= need {
        return None;
    }
    if matches!(
        t.canon,
        "shift_jis" | "cp932" | "shift_jisx0213" | "shift_jis_2004"
    ) && !is_lead_byte(t, b0)
    {
        // shift_jis rejects a non-lead byte before looking at the length.
        return None;
    }
    Some(b.len())
}

// ===========================================================================
// Codec table registry
// ===========================================================================

/// The table set behind one codec name.
pub struct CodecTables {
    /// decode: byte sequence (hex key) -> Unicode scalar.
    pub dec: HashMap<&'static str, u32>,
    /// encode: char -> byte sequence.
    pub enc: HashMap<u32, &'static [u8]>,
    /// Longest key length (1..=3 bytes) — decode scan window.
    pub max_len: usize,
    /// gb18030-only: the 4-byte linear ranges.
    pub gb4: bool,
    /// HZ state machine (decoded via ~ escape sequences).
    pub hz: bool,
    /// ISO-2022 state machine with this designation table.
    pub iso: Option<&'static Iso2022Spec>,
    /// Kind name used in error messages (canonical codec name).
    pub canon: &'static str,
}

fn build_tables(raw: &'static [(&'static str, u32)], canon: &'static str) -> CodecTables {
    let mut dec = HashMap::with_capacity(raw.len());
    let mut enc = HashMap::with_capacity(raw.len());
    let mut max_len = 1usize;
    // Decode map: FIRST occurrence wins (CPython decode maps are unique);
    // encode map: LAST occurrence wins (built by forward iteration of the
    // decode map, mirroring CPython's encode-table construction where the
    // final mapping for a char wins).
    for (hex, cp) in raw {
        dec.entry(*hex).or_insert(*cp);
        let n = hex.len() / 2;
        if n > max_len {
            max_len = n;
        }
    }
    // Invert in REVERSE so the first writer (the last mapping in the table)
    // wins — CPython builds the forward map by scanning the decode map in
    // order with "don't overwrite existing" semantics for duplicates
    // arriving later; our tables are byte-sorted, so reversing reproduces
    // [allow(clippy::needless_range_loop)]
    for (hex, cp) in raw.iter().rev() {
        let mut bs: Vec<u8> = Vec::with_capacity(hex.len() / 2);
        let b = hex.as_bytes();
        let mut k = 0;
        while k + 1 < b.len() {
            let hi = (b[k] as char).to_digit(16).unwrap_or(0) as u8;
            let lo = (b[k + 1] as char).to_digit(16).unwrap_or(0) as u8;
            bs.push((hi << 4) | lo);
            k += 2;
        }
        let leaked: &'static [u8] = Box::leak(bs.into_boxed_slice());
        enc.entry(*cp).or_insert(leaked);
    }
    CodecTables {
        dec,
        enc,
        max_len,
        gb4: false,
        hz: false,
        iso: None,
        canon,
    }
}

#[allow(unused_macros)] // kept for parity with sibling codec fns; currently unreferenced
macro_rules! table_of {
    ($name:literal) => {
        &mbc_tables::$name
    };
}

fn cp932() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_CP932, "cp932"))
}

fn euc_jp() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_EUC_JP, "euc_jp"))
}

fn shift_jis() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_SHIFT_JIS, "shift_jis"))
}

fn shift_jisx0213() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_SHIFT_JISX0213, "shift_jisx0213"))
}

fn shift_jis_2004() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_SHIFT_JIS_2004, "shift_jis_2004"))
}

fn euc_jisx0213() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_EUC_JISX0213, "euc_jisx0213"))
}

fn euc_jis_2004() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_EUC_JIS_2004, "euc_jis_2004"))
}

fn euc_kr() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_EUC_KR, "euc_kr"))
}

fn cp949() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_CP949, "cp949"))
}

fn johab() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_JOHAB, "johab"))
}

fn gb2312() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_GB2312, "gb2312"))
}

fn gbk() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_GBK, "gbk"))
}

fn big5() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_BIG5, "big5"))
}

fn cp950() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_CP950, "cp950"))
}

fn big5hkscs() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| build_tables(mbc_tables::MAP_BIG5HKSCS, "big5hkscs"))
}

fn gb18030() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = build_tables(mbc_tables::MAP_GB18030_2, "gb18030");
        t.gb4 = true;
        t
    })
}

fn hz() -> &'static CodecTables {
    static T: OnceLock<CodecTables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = build_tables(mbc_tables::MAP_GB2312, "hz");
        t.hz = true;
        t
    })
}

fn tables_for(name: &str) -> Option<&'static CodecTables> {
    match name {
        "cp932" => Some(cp932()),
        "euc_jp" => Some(euc_jp()),
        "shift_jis" => Some(shift_jis()),
        "shift_jisx0213" => Some(shift_jisx0213()),
        "shift_jis_2004" => Some(shift_jis_2004()),
        "euc_jisx0213" => Some(euc_jisx0213()),
        "euc_jis_2004" => Some(euc_jis_2004()),
        "euc_kr" => Some(euc_kr()),
        "cp949" => Some(cp949()),
        "johab" => Some(johab()),
        "gb2312" => Some(gb2312()),
        "gbk" => Some(gbk()),
        "gb18030" => Some(gb18030()),
        "hz" => Some(hz()),
        "big5" => Some(big5()),
        "cp950" => Some(cp950()),
        "big5hkscs" => Some(big5hkscs()),
        "iso2022_jp" | "iso2022_jp_1" | "iso2022_jp_2" | "iso2022_jp_3" | "iso2022_jp_ext"
        | "iso2022_jp_2004" | "iso2022_kr" => {
            let spec = spec_for(name)?;
            // iso2022 codecs decode through the state machine; their tables
            // come from the underlying charset (JIS0208 via euc_jp rows,
            // KSC5601 via euc_kr rows, GB2312 via gb2312 rows).
            let _base: &'static CodecTables = match spec.multibyte {
                MultibyteKind::JisX0208 => euc_jp(),
                MultibyteKind::JisX0213 => euc_jis_2004(),
                MultibyteKind::JisX0212 => euc_jp(),
                MultibyteKind::Ksc5601 => euc_kr(),
                MultibyteKind::Gb2312 => gb2312(),
            };
            static ISO_TABLES: OnceLock<HashMap<&'static str, CodecTables>> = OnceLock::new();
            let map = ISO_TABLES.get_or_init(|| {
                let mut m = HashMap::new();
                for nm in [
                    "iso2022_jp",
                    "iso2022_jp_1",
                    "iso2022_jp_2",
                    "iso2022_jp_3",
                    "iso2022_jp_ext",
                    "iso2022_jp_2004",
                    "iso2022_kr",
                ] {
                    let spec = spec_for(nm).expect("spec");
                    let base: &'static CodecTables = match spec.multibyte {
                        MultibyteKind::JisX0208 => euc_jp(),
                        MultibyteKind::JisX0213 => euc_jis_2004(),
                        MultibyteKind::JisX0212 => euc_jp(),
                        MultibyteKind::Ksc5601 => euc_kr(),
                        MultibyteKind::Gb2312 => gb2312(),
                    };
                    m.insert(
                        nm,
                        CodecTables {
                            dec: base.dec.clone(),
                            enc: base.enc.clone(),
                            max_len: base.max_len,
                            gb4: false,
                            hz: false,
                            iso: Some(spec),
                            canon: nm,
                        },
                    );
                }
                m
            });
            map.get(name)
        }
        _ => None,
    }
}

// ===========================================================================
// Encode engine
// ===========================================================================

pub enum EncError {
    /// (start_char_index, end_char_index_exclusive, char)
    Encode(usize, usize, char),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EncHandler {
    Strict,
    Replace,
    Ignore,
    BackslashReplace,
    XmlCharrefReplace,
    Other,
}

fn enc_handler_of(errors: &str) -> EncHandler {
    match errors {
        "strict" => EncHandler::Strict,
        "replace" => EncHandler::Replace,
        "ignore" => EncHandler::Ignore,
        "backslashreplace" => EncHandler::BackslashReplace,
        "xmlcharrefreplace" => EncHandler::XmlCharrefReplace,
        _ => EncHandler::Other,
    }
}

/// Encode `text` under `t`. Returns the bytes, or raises via `raise()`
/// with CPython's exact message for strict-mode failures.
pub fn mbc_encode(t: &CodecTables, text: &[u8], errors: &str) -> Result<Vec<u8>, crate::Flow> {
    let handler = enc_handler_of(errors);
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut known_handler = true;
    let mut bad: Option<(usize, usize, u32)> = None;
    // V016: iterate CODE POINTS (WTF-8). char_indices() on a surrogate
    // sequence produces an invalid char -> UB-check abort (probed: gbk
    // encode of "\ud800" died with `invalid value for char`). Surrogates
    // are unmapped in every CJK table, so they flow to the error path
    // with the exact same message shape CPython emits.
    let cps = ap_obj::wtf8::code_points(text);
    for (i, ch_cp) in cps.iter().copied().enumerate() {
        let ch = char::from_u32(ch_cp).unwrap_or('\u{FFFD}');
        let ch_len = if ch_cp < 0x80 {
            1
        } else if ch_cp < 0x800 {
            2
        } else if ch_cp < 0x10000 {
            3
        } else {
            4
        };
        if let Some(bs) = t.enc.get(&ch_cp) {
            out.extend_from_slice(bs);
        } else if t.gb4 {
            // Issue #13: chars outside the 2-byte table fall to the 4-byte
            // runs engine (BMP runs + astral odometric anchor, both generated
            // from CPython 3.14). Unmapped cps still error/replace below.
            if let Some(seq) = gb4_encode_cp(ch_cp) {
                out.extend_from_slice(&seq);
            } else {
                match handler {
                    EncHandler::Strict => {
                        bad = Some((i, i + ch_len, ch_cp));
                        break;
                    }
                    EncHandler::Replace => {
                        // CPython multibytecodec replace emits ONE '?' per
                        // failing CHARACTER (not per byte).
                        out.push(b'?');
                    }
                    EncHandler::Ignore => {}
                    EncHandler::BackslashReplace => {
                        let s = if ch_cp < 0x100 {
                            format!("\\x{:02x}", ch_cp)
                        } else if ch_cp < 0x10000 {
                            format!("\\u{:04x}", ch_cp)
                        } else {
                            format!("\\U{:08x}", ch_cp)
                        };
                        out.extend_from_slice(s.as_bytes());
                    }
                    EncHandler::XmlCharrefReplace => {
                        let s = format!("&#{};", ch_cp);
                        out.extend_from_slice(s.as_bytes());
                    }
                    EncHandler::Other => {
                        known_handler = false;
                        bad = Some((i, i + ch_len, ch_cp));
                        break;
                    }
                }
            }
        } else {
            match handler {
                EncHandler::Strict => {
                    bad = Some((i, i + ch_len, ch_cp));
                    break;
                }
                EncHandler::Replace => {
                    // CPython multibytecodec replace emits ONE '?' per
                    // failing CHARACTER (not per byte).
                    out.push(b'?');
                }
                EncHandler::Ignore => {}
                EncHandler::BackslashReplace => {
                    let s = if ch_cp < 0x100 {
                        format!("\\x{:02x}", ch_cp)
                    } else if ch_cp < 0x10000 {
                        format!("\\u{:04x}", ch_cp)
                    } else {
                        format!("\\U{:08x}", ch_cp)
                    };
                    out.extend_from_slice(s.as_bytes());
                }
                EncHandler::XmlCharrefReplace => {
                    let s = format!("&#{};", ch_cp);
                    out.extend_from_slice(s.as_bytes());
                }
                EncHandler::Other => {
                    known_handler = false;
                    bad = Some((i, i + ch_len, ch_cp));
                    break;
                }
            }
        }
    }
    if let Some((start, _end, bad_cp)) = bad {
        if !known_handler {
            return Err(raise(
                "LookupError",
                "unknown error handler: non-builtin handler".to_string(),
            ));
        }
        // CPython raises UnicodeEncodeError with the standard message text;
        // the exception CLASS is UnicodeEncodeError (subclass of
        // UnicodeError/ValueError wired in exc_hier).
        // gh #70: the payload carries the FULL source string as `.object`
        // (CPython reports the whole str, not the failing run) and the
        // character-indexed span — multibytecodec raises per character, so
        // `.end` is `start + 1`, never the WTF-8 byte length.
        return Err(encode_err(t, text, bad_cp, start));
    }
    Ok(out)
}

// ===========================================================================
// Decode engine
// ===========================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum DecHandler {
    Strict,
    Replace,
    Ignore,
    BackslashReplace,
    Other,
}

fn dec_handler_of(errors: &str) -> DecHandler {
    match errors {
        "strict" => DecHandler::Strict,
        "replace" => DecHandler::Replace,
        "ignore" => DecHandler::Ignore,
        "backslashreplace" => DecHandler::BackslashReplace,
        _ => DecHandler::Other,
    }
}

/// CPython multibytecodec_decerror resume semantics (Modules/cjkcodecs/
/// multibytecodec.c, probed byte-exact vs 3.14.7): a custom decode handler
/// (`backslashreplace`) receives the codec's error span [i, end) and must
/// escape EACH of its bytes as \xNN, resuming at `end` — CPython does not
/// raise for backslashreplace, it escapes the reported span (including
/// incomplete-sequence tails) and continues. `replace`/`ignore` are handled
/// inline at each error site (one U+FFFD per / skip the whole span).
/// i70: the pre-fix code had no BackslashReplace variant, so 'backslashreplace'
/// fell into DecHandler::Other and RAISED UnicodeDecodeError like strict.
fn dec_apply_handler(
    handler: DecHandler,
    out: &mut Vec<u8>,
    b: &[u8],
    i: usize,
    end: usize,
) -> usize {
    match handler {
        DecHandler::BackslashReplace => {
            for byte in &b[i..end] {
                let s = format!("\\x{:02x}", byte);
                out.extend_from_slice(s.as_bytes());
            }
            end
        }
        DecHandler::Strict | DecHandler::Replace | DecHandler::Ignore | DecHandler::Other => {
            i // caller raises / inline-handled; unused
        }
    }
}

/// gh #186: CPython validates the handler NAME lazily — an unknown decode
/// handler raises LookupError "unknown error handler name '<name>'" at the
/// FIRST decode error, not at call time (probed: b'ab'.decode('gbk','xyz')
/// -> 'ab'; b'\x81'.decode('gbk','xyz') -> LookupError).
fn dec_unknown_handler_err(errors: &str) -> crate::Flow {
    raise(
        "LookupError",
        format!("unknown error handler name '{errors}'"),
    )
}

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn hex_decode(hex: &str) -> Vec<u8> {
    let b = hex.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut k = 0;
    while k + 1 < b.len() {
        let hi = (b[k] as char).to_digit(16).unwrap_or(0) as u8;
        let lo = (b[k + 1] as char).to_digit(16).unwrap_or(0) as u8;
        out.push((hi << 4) | lo);
        k += 2;
    }
    out
}

/// HZ decode: `~{ ... ~}` switches between ASCII and GB2312 modes; `~~` -> `~`,
/// `~\n` is a line continuation. Mirrors CPython's `DECODER(hz)` in
/// Modules/cjkcodecs/_codecs_cn.c one-for-one:
///
/// * `~` is special in ASCII mode for `~{`, `~~` and `~\n` only; in GB mode
///   only `~}` is (a `~` anywhere else is an ordinary GB lead byte).
/// * a high byte is rejected before the mode dispatch (7-bit payload).
/// * every error is reported over ONE byte (`start..start+1`), so
///   `errors='replace'`/`'ignore'` consume one byte per replacement — the
///   handler sees the same span CPython's UnicodeDecodeError carries.
fn hz_decode(
    t: &CodecTables,
    b: &[u8],
    errors: &str,
) -> Result<ap_obj::wtf8::Wtf8Bytes, crate::Flow> {
    let handler = dec_handler_of(errors);
    let mut out: Vec<u8> = Vec::new();
    let mut gb = false;
    let mut i = 0usize;
    let n = b.len();
    while i < n {
        let c = b[i];
        if c == 0x7E {
            // REQUIRE_INBUF(2) — a lone `~` at EOF is incomplete.
            if i + 1 >= n {
                match handler {
                    DecHandler::Strict | DecHandler::Other => {
                        return Err(decode_err(t, b, i, i + 1, "incomplete multibyte sequence"))
                    }
                    DecHandler::Replace => wtf8::push_cp(&mut out, ('\u{fffd}') as u32),
                    DecHandler::Ignore => {}
                    DecHandler::BackslashReplace => {
                        dec_apply_handler(handler, &mut out, b, i, i + 1);
                    }
                }
                i += 1;
                continue;
            }
            let c2 = b[i + 1];
            let accepted = if c2 == 0x7E && !gb {
                wtf8::push_cp(&mut out, ('~') as u32);
                true
            } else if c2 == 0x7B && !gb {
                gb = true;
                true
            } else if c2 == 0x0A && !gb {
                // line continuation
                true
            } else if c2 == 0x7D && gb {
                gb = false;
                true
            } else {
                false
            };
            if !accepted {
                match handler {
                    DecHandler::Strict | DecHandler::Other => {
                        return Err(decode_err(t, b, i, i + 1, "illegal multibyte sequence"))
                    }
                    DecHandler::Replace => wtf8::push_cp(&mut out, ('\u{fffd}') as u32),
                    DecHandler::Ignore => {}
                    DecHandler::BackslashReplace => {
                        dec_apply_handler(handler, &mut out, b, i, i + 1);
                    }
                }
                i += 1;
                continue;
            }
            i += 2;
            continue;
        }
        // HZ payload is 7-bit: a high byte errors at its own position, and
        // CPython checks it BEFORE requiring the mode's second byte.
        if c >= 0x80 {
            match handler {
                DecHandler::Strict | DecHandler::Other => {
                    return Err(decode_err(t, b, i, i + 1, "illegal multibyte sequence"))
                }
                DecHandler::Replace => wtf8::push_cp(&mut out, ('\u{fffd}') as u32),
                DecHandler::Ignore => {}
                DecHandler::BackslashReplace => {
                    dec_apply_handler(handler, &mut out, b, i, i + 1);
                }
            }
            i += 1;
            continue;
        }
        if !gb {
            wtf8::push_cp(&mut out, (c as char) as u32);
            i += 1;
            continue;
        }
        // GB mode: REQUIRE_INBUF(2), then the pair must map.
        if i + 1 >= n {
            match handler {
                DecHandler::Strict | DecHandler::Other => {
                    return Err(decode_err(t, b, i, i + 1, "incomplete multibyte sequence"))
                }
                DecHandler::Replace => wtf8::push_cp(&mut out, ('\u{fffd}') as u32),
                DecHandler::Ignore => {}
                DecHandler::BackslashReplace => {
                    dec_apply_handler(handler, &mut out, b, i, i + 1);
                }
            }
            i += 1;
            continue;
        }
        // Issue #13: HZ payload rows are 7-bit (high-bit STRIPPED) gb2312
        // pairs — re-add the 0x80 bit before the table lookup (encode
        // strips it; decode must mirror: 56 50 -> D6 D0 -> 中). A high TRAIL
        // byte cannot map (the C table is 7-bit keyed) — see gh #86.
        let mapped = if b[i + 1] >= 0x80 {
            None
        } else {
            let key = format!("{:02x}{:02x}", c | 0x80, b[i + 1] | 0x80);
            t.dec.get(key.as_str()).copied()
        };
        match mapped {
            Some(cp) => {
                wtf8::push_cp(&mut out, (char::from_u32(cp).unwrap_or('\u{fffd}')) as u32);
                i += 2;
            }
            None => match handler {
                DecHandler::Strict | DecHandler::Other => {
                    return Err(decode_err(t, b, i, i + 1, "illegal multibyte sequence"))
                }
                // gh #86: CPython replaces the ONE byte its error span
                // covers; the legacy arm consumed the whole pair, so
                // `b"~{\"!~}".decode("hz", "replace")` lost a byte per
                // replacement ('\ufffd' instead of '\ufffd\u3013\ufffd').
                DecHandler::Replace => {
                    wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                    i += 1;
                }
                DecHandler::Ignore => i += 1,
                DecHandler::BackslashReplace => {
                    dec_apply_handler(handler, &mut out, b, i, i + 1);
                    i += 1;
                }
            },
        }
    }
    Ok(ap_obj::wtf8::Wtf8Bytes::from(out))
}

/// HZ encode: ASCII stays; CJK -> ~{ gb2 ~}; literal ~ -> ~~.
fn hz_encode(t: &CodecTables, text: &[u8], _errors: &str) -> Result<Vec<u8>, crate::Flow> {
    let mut out = Vec::new();
    let mut gb = false;
    // V016: code points (WTF-8 safe); surrogates are unmapped -> error path.
    for cp in ap_obj::wtf8::code_points(text) {
        let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
        if (ch as u32) < 0x80 {
            if gb {
                out.extend_from_slice(b"~}");
                gb = false;
            }
            if ch == '~' {
                out.extend_from_slice(b"~~");
            } else {
                out.push(ch as u8);
            }
        } else if let Some(bs) = t.enc.get(&(ch as u32)) {
            if !gb {
                out.extend_from_slice(b"~{");
                gb = true;
            }
            // Issue #13 (orchestrator note): HZ payload rows are the 8-bit
            // gb2312 pairs with the HIGH BITS STRIPPED (0xA1.. → 0x21..);
            // emitting the raw 8-bit pair makes hz output raw GBK which is
            // wrong (ref: '中'.encode('hz') == 7e7b56507e7d).
            if bs.len() == 2 && bs[0] >= 0xA1 {
                out.push(bs[0] - 0x80);
                out.push(bs[1] - 0x80);
            } else {
                out.extend_from_slice(bs);
            }
        } else {
            // error path same as plain encode (strict message at cp pos)
            let pos = ap_obj::wtf8::code_points(text)
                .iter()
                .position(|&c| c == cp)
                .unwrap_or(0);
            return Err(encode_err(t, text, cp, pos));
        }
    }
    if gb {
        out.extend_from_slice(b"~}");
    }
    Ok(out)
}

/// ISO-2022 decode: ESC designations switch the G0 charset; payload bytes
/// resolve through the ACTIVE charset's table (2 bytes for CJK sets).
fn iso_decode(
    t: &CodecTables,
    b: &[u8],
    errors: &str,
) -> Result<ap_obj::wtf8::Wtf8Bytes, crate::Flow> {
    let spec = t.iso.expect("iso tables");
    let handler = dec_handler_of(errors);
    let mut out: Vec<u8> = Vec::new();
    // G0/G1 model (CPython _codecs_iso2022.c STATE_G0/STATE_G1 + F_SHIFTED):
    // an escape that carries ')' (ESC ) X / ESC $ ) X) designates G1 only; the
    // active payload charset is G1 while SO-shifted, else G0. Under NO_SHIFT
    // codecs SO/SI are plain C0 bytes and G1 is never selected.
    let mut g0: Cs = Cs::Ascii;
    let mut g1: Cs = Cs::Ascii;
    let mut shifted = false;
    // F_ESCTHROUGHOUT: after a literal ESC (one not followed by an ISO-2022
    // escape introducer) CPython emits the bytes as ISO-8859-1 until the next
    // designator FINAL byte.
    let mut esc_through = false;
    let mut i = 0usize;
    let n = b.len();
    let mut err_at: Option<(usize, usize, String)> = None; // (start, end, kind)
    while i < n {
        // F_ESCTHROUGHOUT: a literal ESC started an ISO-8859-1 passthrough run.
        if esc_through {
            let c = b[i];
            wtf8::push_cp(&mut out, c as u32);
            if (0x41..=0x5A).contains(&c) || c == 0x40 {
                esc_through = false;
            }
            i += 1;
            continue;
        }
        // escape matching
        if b[i] == 0x1B {
            // REQUIRE_INBUF(2): a trailing ESC is incomplete.
            if i + 1 >= n {
                match handler {
                    DecHandler::Strict | DecHandler::Other => {
                        err_at = Some((i, n, "incomplete".to_string()));
                        break;
                    }
                    DecHandler::Replace => wtf8::push_cp(&mut out, ('\u{fffd}') as u32),
                    DecHandler::Ignore => {}
                    DecHandler::BackslashReplace => {
                        dec_apply_handler(handler, &mut out, b, i, n);
                    }
                }
                i = n;
                continue;
            }
            let mut matched = false;
            'desig: for d in spec.designations {
                let db = d.bytes;
                if i + db.len() <= n && &b[i..i + db.len()] == db {
                    // 0x29 = ')' — the G1 designation forms (ESC ) X,
                    // ESC $ ) X) set G1 only, leaving the G0 payload charset
                    // alone (CPython STATE_SETG(designation, charset)).
                    if db.contains(&0x29) {
                        g1 = d.cs;
                    } else {
                        g0 = d.cs;
                    }
                    i += db.len();
                    matched = true;
                    break 'desig;
                }
            }
            // ASCII-return designations ESC ( B / ESC ( J accepted everywhere
            if !matched && i + 3 <= n && (&b[i..i + 3] == b"\x1b(B" || &b[i..i + 3] == b"\x1b(J") {
                g0 = Cs::Ascii;
                i += 3;
                matched = true;
            }
            if !matched {
                // CPython only enters the ISO-2022 escape machinery when the
                // byte after ESC is one of ( ) $ . & ; anything else emits a
                // literal ESC and passes bytes through until a FINAL byte.
                let iso_esc = matches!(b[i + 1], b'(' | b')' | b'$' | b'.' | b'&');
                if !iso_esc {
                    wtf8::push_cp(&mut out, 0x1B);
                    esc_through = true;
                    i += 1;
                    continue;
                }
                // gh #70: CPython's ISO-2022 decoder swallows bytes after an
                // ESC until it meets a designator FINAL byte (0x40..=0x5A) —
                // running out is "incomplete" (ESC, ESC(, ESC$, ESC$(), a
                // final byte that no designation accepts is "illegal" over
                // the whole consumed run. Probed against 3.14.7 across the
                // jp/kr families (b"\x1b(!A" -> illegal 0-4).
                let mut j = i + 1;
                while j < n && !(0x40..=0x5A).contains(&b[j]) {
                    j += 1;
                }
                let (end, kind) = if j >= n {
                    (n, "incomplete")
                } else {
                    (j + 1, "illegal")
                };
                match handler {
                    DecHandler::Strict => {
                        err_at = Some((i, end, kind.to_string()));
                        break;
                    }
                    // gh #86: CPython's error handler replaces/ignores the
                    // WHOLE span the tuple reports (probed: b"\x1b(X" with
                    // 'replace' yields one U+FFFD, not U+FFFD + "(X").
                    DecHandler::Replace => {
                        wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                        i = end;
                    }
                    DecHandler::Ignore => i = end,
                    DecHandler::BackslashReplace => {
                        dec_apply_handler(handler, &mut out, b, i, end);
                        i = end;
                    }
                    DecHandler::Other => {
                        err_at = Some((i, end, kind.to_string()));
                        break;
                    }
                }
            }
            continue;
        }
        // SO/SI shifts (iso2022_kr only). NO_SHIFT codecs fall through to the
        // C0 passthrough below — CPython's `NO_SHIFT` sends them to bypass.
        if spec.shifts && (b[i] == 0x0E || b[i] == 0x0F) {
            shifted = b[i] == 0x0E;
            i += 1;
            continue;
        }
        // C0 controls pass through as themselves (CPython: `if (c < 0x20)
        // goto bypass`); LF additionally clears the shifted state.
        if b[i] < 0x20 {
            if b[i] == 0x0A {
                shifted = false;
            }
            wtf8::push_cp(&mut out, b[i] as u32);
            i += 1;
            continue;
        }
        // gh #86: the ISO-2022 payload is 7-bit. A high LEAD byte is rejected
        // over ONE byte (CPython `else if (c >= 0x80) return 1`), before the
        // designated charset's width is even required.
        if b[i] >= 0x80 {
            match handler {
                DecHandler::Strict | DecHandler::Other => {
                    err_at = Some((i, i + 1, "illegal".to_string()));
                    break;
                }
                DecHandler::Replace => {
                    wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                    i += 1;
                }
                DecHandler::Ignore => i += 1,
                DecHandler::BackslashReplace => {
                    dec_apply_handler(handler, &mut out, b, i, i + 1);
                    i += 1;
                }
            }
            continue;
        }
        let payload_cs = if shifted { g1 } else { g0 };
        match payload_cs {
            Cs::Ascii => {
                wtf8::push_cp(&mut out, b[i] as u32);
                i += 1;
            }
            Cs::JisX0201Kana => {
                // halfwidth kana: single bytes 0x21..0x5F -> U+FF61..
                if (0x21..=0x5F).contains(&b[i]) {
                    wtf8::push_cp(
                        &mut out,
                        (char::from_u32(0xFF61 + (b[i] as u32 - 0x21)).unwrap_or('\u{fffd}'))
                            as u32,
                    );
                    i += 1;
                } else {
                    match handler {
                        DecHandler::Strict => {
                            err_at = Some((i, i + 1, "illegal".to_string()));
                            break;
                        }
                        DecHandler::Replace => {
                            wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                            i += 1;
                        }
                        DecHandler::Ignore => i += 1,
                        DecHandler::BackslashReplace => {
                            dec_apply_handler(handler, &mut out, b, i, i + 1);
                            i += 1;
                        }
                        DecHandler::Other => {
                            err_at = Some((i, i + 1, "illegal".to_string()));
                            break;
                        }
                    }
                }
            }
            _ => {
                if i + 1 >= n {
                    match handler {
                        DecHandler::Strict => {
                            err_at = Some((i, n, "incomplete".to_string()));
                            break;
                        }
                        DecHandler::Replace => {
                            wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                            i += 1;
                        }
                        DecHandler::Ignore => i += 1,
                        DecHandler::BackslashReplace => {
                            dec_apply_handler(handler, &mut out, b, i, n);
                            i = n;
                        }
                        DecHandler::Other => {
                            err_at = Some((i, n, "incomplete".to_string()));
                            break;
                        }
                    }
                    continue;
                }
                // Issue #13 (root fix, decode side): each payload charset
                // resolves through ITS OWN EUC table, never the codec base
                // table. JIS X 0212 lives in euc_jp's 0x8F 3-byte rows (its
                // 2-byte ISO payload pairs rehydrate to 8F-prefixed keys);
                // KSC/GB/X0213 use their own tables' 2-byte rows.
                // gh #86: a high TRAIL byte cannot map (CPython feeds the raw
                // 7-bit pair to the table), so it is unmappable over the full
                // width — b"\x1b$B!\xa1" -> illegal (3, 5).
                let hit = if b[i + 1] >= 0x80 {
                    None
                } else {
                    let cs_dec: &CodecTables = match payload_cs {
                        Cs::JisX0213P1 | Cs::JisX0213P2 => euc_jis_2004(),
                        Cs::Ksc5601 => euc_kr(),
                        Cs::Gb2312 => gb2312(),
                        _ => euc_jp(),
                    };
                    let hi = b[i] | 0x80;
                    let lo = b[i + 1] | 0x80;
                    // JIS X 0212 payload pairs sit in the 0x8F-prefixed 3-byte
                    // euc_jp rows (0xA1.. lead); 2-byte rows never contain them,
                    // so there is NO 2-byte fallback — CPython's jisx0212
                    // decoder rejects a plain JIS 0208 row, e.g.
                    // b"\x1b$(D!!" -> illegal (4, 6) (gh #86).
                    if payload_cs == Cs::JisX0212 {
                        let key = format!("8f{:02x}{:02x}", hi, lo);
                        cs_dec.dec.get(key.as_str()).copied()
                    } else {
                        let k1 = format!("{:02x}{:02x}", hi, lo);
                        let k2 = format!("8f{:02x}{:02x}", hi, lo);
                        cs_dec
                            .dec
                            .get(k1.as_str())
                            .or_else(|| cs_dec.dec.get(k2.as_str()))
                            .copied()
                    }
                };
                let _ = t;
                match hit {
                    Some(cp) => {
                        wtf8::push_cp(&mut out, (char::from_u32(cp).unwrap_or('\u{fffd}')) as u32);
                        i += 2;
                    }
                    None => match handler {
                        DecHandler::Strict => {
                            err_at = Some((i, i + 2, "illegal".to_string()));
                            break;
                        }
                        DecHandler::Replace => {
                            wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                            i += 2;
                        }
                        DecHandler::Ignore => i += 2,
                        DecHandler::BackslashReplace => {
                            dec_apply_handler(handler, &mut out, b, i, i + 2);
                            i += 2;
                        }
                        DecHandler::Other => {
                            err_at = Some((i, i + 2, "illegal".to_string()));
                            break;
                        }
                    },
                }
            }
        }
    }
    if let Some((start, end, kind)) = err_at {
        let reason = if kind == "incomplete" {
            "incomplete multibyte sequence"
        } else {
            "illegal multibyte sequence"
        };
        // gh #70: the text and the five-field payload come from the SAME
        // (start, end) span; `.object` is the whole input, as in CPython.
        return Err(decode_err(t, b, start, end, reason));
    }
    Ok(ap_obj::wtf8::Wtf8Bytes::from(out))
}

/// Plain (stateless) decode: longest-match over the byte-sequence table +
/// gb18030 4-byte linear ranges.
fn plain_decode(
    t: &CodecTables,
    b: &[u8],
    errors: &str,
) -> Result<ap_obj::wtf8::Wtf8Bytes, crate::Flow> {
    let handler = dec_handler_of(errors);
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0usize;
    let n = b.len();
    let mut err: Option<(usize, usize, &'static str)> = None; // (start, end, reason)
    while i < n {
        let mut matched = false;
        // gb18030 four-byte first (they may collide with 2-byte table rows
        // on the first byte; CPython's decoder commits per lead byte).
        if t.gb4 && n - i >= 4 {
            let b1 = b[i];
            let b2 = b[i + 1];
            let b3 = b[i + 2];
            let b4 = b[i + 3];
            let is4 = (0x81..=0xFE).contains(&b1)
                && (0x30..=0x39).contains(&b2)
                && (0x81..=0xFE).contains(&b3)
                && (0x30..=0x39).contains(&b4);
            if is4 {
                // Odometric linear lookup over the sibling's Gb4Run layout:
                // N(seq) = (b0-0x81)*12600 + (b1-0x30)*1260 + (b2-0x81)*10 +
                // (b3-0x30); within a run cp = cp_start + (N - N(seq_start)).
                let n_of = |s: &[u8; 4]| -> u32 {
                    (s[0].wrapping_sub(0x81) as u32) * 12600
                        + (s[1].wrapping_sub(0x30) as u32) * 1260
                        + (s[2].wrapping_sub(0x81) as u32) * 10
                        + (s[3].wrapping_sub(0x30) as u32)
                };
                let seq = [b1, b2, b3, b4];
                let n_seq = n_of(&seq);
                let mut cp: Option<u32> = None;
                for run in GB18030_4_BMP_RUNS.iter() {
                    let n0 = n_of(&run.seq_start);
                    let d = n_seq.wrapping_sub(n0);
                    if d <= run.cp_end - run.cp_start {
                        cp = Some(run.cp_start + d);
                        break;
                    }
                }
                if cp.is_none() {
                    // astral: single odometric walk anchored at 0x10000
                    let n_anchor = n_of(&ASTRAL_ANCHOR_SEQ);
                    let d = n_seq.wrapping_sub(n_anchor);
                    // bound the walk to the real astral allocation (avoids
                    // absurd codepoints from arbitrary 4-byte shapes)
                    if d <= 0x10_FFFF - ASTRAL_ANCHOR_CP {
                        cp = Some(ASTRAL_ANCHOR_CP + d);
                    }
                }
                match cp {
                    Some(c) => {
                        wtf8::push_cp(&mut out, (char::from_u32(c).unwrap_or('\u{fffd}')) as u32);
                        i += 4;
                        matched = true;
                    }
                    None => {
                        // 4-byte shape but unmapped: illegal at i
                        match handler {
                            DecHandler::Strict => {
                                err = Some((i, i + 1, "illegal multibyte sequence"));
                                break;
                            }
                            DecHandler::Replace => {
                                wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                                i += 1;
                            }
                            DecHandler::Ignore => i += 1,
                            DecHandler::BackslashReplace => {
                                dec_apply_handler(handler, &mut out, b, i, i + 4);
                                i += 4;
                            }
                            DecHandler::Other => {
                                err = Some((i, i + 1, "illegal multibyte sequence"));
                                break;
                            }
                        }
                        continue;
                    }
                }
            }
        }
        if !matched {
            let maxk = t.max_len.min(n - i);
            // Longest-first match.
            for k in (1..=maxk).rev() {
                if k == 1 && b[i] < 0x80 {
                    // single-byte ASCII rows are in the table; fall through
                }
                let mut key = String::with_capacity(k * 2);
                for j in 0..k {
                    key.push_str(&format!("{:02x}", b[i + j]));
                }
                if let Some(&cp) = t.dec.get(key.as_str()) {
                    wtf8::push_cp(&mut out, (char::from_u32(cp).unwrap_or('\u{fffd}')) as u32);
                    i += k;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            // gh #70: CPython's decoders demand the full sequence LENGTH
            // before they validate the lead byte, so a non-ASCII tail that
            // cannot complete its sequence reports "incomplete multibyte
            // sequence" spanning everything consumed (gb18030 b"\x81\x30\x81"
            // is (0, 3)); only a complete-but-unmapped attempt is "illegal".
            let tail = tail_incomplete_end(t, b, i);
            let end = tail.unwrap_or(i + 1);
            let reason = if tail.is_some() {
                "incomplete multibyte sequence"
            } else {
                "illegal multibyte sequence"
            };
            match handler {
                DecHandler::Strict => {
                    err = Some((i, end, reason));
                    break;
                }
                // gh #86: CPython's error handler resumes at the reported
                // span END — one U+FFFD (or nothing, for 'ignore') per
                // span, whatever its width. The old `i += 1` re-fed the
                // tail bytes of an INCOMPLETE multi-byte span as fresh
                // leads (b"\x81\x30".decode("gb18030","replace") gave
                // '\ufffd0' instead of CPython's '\ufffd').
                DecHandler::Replace => {
                    wtf8::push_cp(&mut out, ('\u{fffd}') as u32);
                    i = end;
                }
                DecHandler::Ignore => i = end,
                DecHandler::BackslashReplace => {
                    dec_apply_handler(handler, &mut out, b, i, end);
                    i = end;
                }
                DecHandler::Other => {
                    err = Some((i, end, reason));
                    break;
                }
            }
        }
    }
    if let Some((start, end, reason)) = err {
        return Err(decode_err(t, b, start, end, reason));
    }
    Ok(ap_obj::wtf8::Wtf8Bytes::from(out))
}

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn in_digit_span(b: u8, lo: u8, hi: u8) -> bool {
    (lo..=hi).contains(&b)
}

// ===========================================================================
// gb18030 four-byte engine (runs table generated from CPython 3.14)
// ===========================================================================

/// Odometric linear index of a 4-byte gb18030 sequence: digit bytes 0x30-0x39
/// at positions 1/3 (base 10), wide bytes 0x81-0xFE at positions 0/2 (base 126).
fn gb4_to_lin(b: [u8; 4]) -> u32 {
    ((b[0] - 0x81) as u32 * 10 + (b[1] - 0x30) as u32) * 1260
        + (b[2] - 0x81) as u32 * 10
        + (b[3] - 0x30) as u32
}

/// Inverse of `gb4_to_lin`.
fn gb4_from_lin(l: u32) -> [u8; 4] {
    let b4 = 0x30 + (l % 10) as u8;
    let q = l / 10;
    let b3 = 0x81 + (q % 126) as u8;
    let q = q / 126;
    let b2 = 0x30 + (q % 10) as u8;
    let q = q / 10;
    let b1 = 0x81 + q as u8;
    [b1, b2, b3, b4]
}

/// Encode one codepoint to its gb18030 4-byte sequence; None when the cp is
/// not 4-byte encodable (2-byte table coverage is checked by the caller).
pub fn gb4_encode_cp(cp: u32) -> Option<[u8; 4]> {
    if cp >= ASTRAL_ANCHOR_CP {
        return Some(gb4_from_lin(
            gb4_to_lin(ASTRAL_ANCHOR_SEQ) + (cp - ASTRAL_ANCHOR_CP),
        ));
    }
    // binary search BMP runs
    let mut lo = 0usize;
    let mut hi = GB18030_4_BMP_RUNS.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let r: &Gb4Run = &GB18030_4_BMP_RUNS[mid];
        if cp < r.cp_start {
            hi = mid;
        } else if cp > r.cp_end {
            lo = mid + 1;
        } else {
            return Some(gb4_from_lin(gb4_to_lin(r.seq_start) + (cp - r.cp_start)));
        }
    }
    None
}

/// Decode one gb18030 4-byte sequence to its codepoint; None when unmapped.
pub fn gb4_decode_seq(b: [u8; 4]) -> Option<u32> {
    let l = gb4_to_lin(b);
    // astral walk: single contiguous odometric span from the anchor
    let a_lin = gb4_to_lin(ASTRAL_ANCHOR_SEQ);
    if l >= a_lin {
        let cp = ASTRAL_ANCHOR_CP + (l - a_lin);
        if cp <= 0x10FFFF {
            return Some(cp);
        }
        return None;
    }
    // BMP runs: binary search by sequence index. A run spans linear
    // [to_lin(seq_start), to_lin(seq_start) + (cp_end - cp_start)].
    let mut lo = 0usize;
    let mut hi = GB18030_4_BMP_RUNS.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let r: &Gb4Run = &GB18030_4_BMP_RUNS[mid];
        let s = gb4_to_lin(r.seq_start);
        let e = s + (r.cp_end - r.cp_start);
        if l < s {
            hi = mid;
        } else if l > e {
            lo = mid + 1;
        } else {
            return Some(r.cp_start + (l - s));
        }
    }
    None
}

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn is_gb4_shape(b: &[u8]) -> bool {
    b.len() == 4
        && (0x81..=0xFE).contains(&b[0])
        && (0x30..=0x39).contains(&b[1])
        && (0x81..=0xFE).contains(&b[2])
        && (0x30..=0x39).contains(&b[3])
}

/// True when `b` could begin a multi-byte sequence under `t` (used to pick
/// the "incomplete" vs "illegal" reason at end-of-input).
fn is_lead_byte(t: &CodecTables, b: u8) -> bool {
    // Any table row longer than 1 byte starting with this byte value.
    let hex = format!("{:02x}", b);
    t.dec.keys().any(|k| k.len() > 2 && k.starts_with(&hex))
}

/// ISO-2022 encode: switch to the target charset, emit 2 payload bytes,
/// return to ASCII. Charsets chosen by the char's availability.
fn iso_encode(t: &CodecTables, text: &[u8], errors: &str) -> Result<Vec<u8>, crate::Flow> {
    let spec = t.iso.expect("iso tables");
    let handler = enc_handler_of(errors);
    let mut out = Vec::new();
    let mut active: Option<&'static [u8]> = None; // current designation bytes
    let mut active_cs: Cs = Cs::Ascii;
    // Issue #13 (orchestrator note): iso2022_kr emits the designation ONCE
    // before the first multibyte char, then SO(0x0E) before / SI(0x0F) after
    // each multibyte run (ref: 'a한b' -> 611b2429430e47510f62).
    let mut kr_desig_done = false;
    // V016: code points (WTF-8 safe); ci is the cp INDEX (used only in
    // the strict error message position — CPython counts code points).
    let cps_all = ap_obj::wtf8::code_points(text);
    for (ci, cp) in cps_all.iter().copied().enumerate() {
        let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
        let ch_cp = cp;
        if ch_cp < 0x80 && ch != '\n' && ch != '\r' {
            // iso2022_kr: SI closes the shifted run (never ESC-returns).
            if spec.shifts && active.is_some() {
                out.push(0x0F);
                active = None;
                active_cs = Cs::Ascii;
            }
            // ISO-2022 jp family returns to ASCII around every non-ASCII run
            // (CPython emits ESC(B before ASCII after multibyte).
            if !spec.shifts && active.is_some() {
                out.extend_from_slice(spec.ascii_return);
                active = None;
                active_cs = Cs::Ascii;
            }
            out.push(ch as u8);
            continue;
        }
        if ch == '\n' || ch == '\r' {
            if spec.shifts && active.is_some() {
                out.push(0x0F);
                active = None;
                active_cs = Cs::Ascii;
            } else if !spec.shifts && active.is_some() {
                out.extend_from_slice(spec.ascii_return);
                active = None;
                active_cs = Cs::Ascii;
            }
            out.push(ch as u8);
            continue;
        }
        // halfwidth katakana (iso2022_jp_ext only): ESC(I + 7-bit row
        // 0x21..0x5F (ref: ｡｢｣ -> 1b28492122231b2842).
        if spec.name == "iso2022_jp_ext" && (0xFF61..=0xFF9F).contains(&ch_cp) {
            if active_cs != Cs::JisX0201Kana {
                if active.is_some() {
                    out.extend_from_slice(spec.ascii_return);
                }
                out.extend_from_slice(b"\x1b(I");
                active = Some(&b"\x1b(I"[..]);
                active_cs = Cs::JisX0201Kana;
            }
            out.push((0x21 + (ch_cp - 0xFF61)) as u8);
            continue;
        }
        // find the charset that can encode this char
        let mut placed = false;
        // candidate designations: prefer ESC$B (JIS208 / base table) unless
        // a specific other charset owns the char.
        // Determine the char's canonical 2-byte row under each candidate:
        let candidates: Vec<(Cs, &'static [u8])> = match spec.name {
            "iso2022_jp" => vec![(Cs::JisX0208, b"\x1b$B")],
            // _1 adds JIS X 0212 via ESC$(D (ref: № -> 1b24284422711b2842)
            "iso2022_jp_1" => vec![(Cs::JisX0208, b"\x1b$B"), (Cs::JisX0212, b"\x1b$(D")],
            "iso2022_jp_ext" => vec![(Cs::JisX0208, b"\x1b$B"), (Cs::JisX0212, b"\x1b$(D")],
            // CPython's _3/_2004 have NO plane-2 support: ref rejects
            // 龥/2F800 encode AND $(P decode (only X0212 carries extra
            // planes, via _ext/_2's $(D). Keep P1 + JIS208 only.
            "iso2022_jp_3" => vec![(Cs::JisX0208, b"\x1b$B"), (Cs::JisX0213P1, b"\x1b$(O")],
            "iso2022_jp_2004" => vec![(Cs::JisX0208, b"\x1b$B"), (Cs::JisX0213P1, b"\x1b$(Q")],
            // _2 charset order per CPython: JIS208, X0212, KSC, GB; the
            // GB2312 designation is ESC$(A (ref: 纲 -> 1b24284138591b2842)
            "iso2022_jp_2" => vec![
                (Cs::JisX0208, b"\x1b$B"),
                (Cs::JisX0212, b"\x1b$(D"),
                (Cs::Ksc5601, b"\x1b$(C"),
                (Cs::Gb2312, b"\x1b$(A"),
            ],
            "iso2022_kr" => vec![(Cs::Ksc5601, b"\x1b$)C")],
            _ => vec![(Cs::JisX0208, b"\x1b$B")],
        };
        for (cs, desig) in candidates {
            // Under JIS-style charsets the payload bytes are the 2-byte row
            // with the high bits STRIPPED (0x21..0x7E); under gb/ksc same.
            // Issue #13 (root fix): each charset resolves through the EUC table of
            // ITS OWN charset, never the codec's base table. The base-table
            // shortcut made iso2022_jp_3 emit ESC$B rows for X0213-plane-1
            // chars (ref: № -> ESC$(O2d62, NOT ESC$B2d62) and broke _2's
            // KSC/GB arms (their chars live in OTHER charsets' tables).
            let cs_tables: &CodecTables = match cs {
                Cs::JisX0213P1 | Cs::JisX0213P2 => euc_jis_2004(),
                Cs::Ksc5601 => euc_kr(),
                Cs::Gb2312 => gb2312(),
                _ => euc_jp(),
            };
            let bs = match cs {
                Cs::JisX0208 => cs_tables.enc.get(&ch_cp).and_then(|b| {
                    // plain JIS X 0208 lives in euc_jp's 2-byte region only
                    if b.len() == 2 && b[0] >= 0xA1 {
                        Some([b[0] - 0x80, b[1] - 0x80])
                    } else {
                        None
                    }
                }),
                Cs::JisX0213P1 => cs_tables.enc.get(&ch_cp).and_then(|b| {
                    // plane 1 = 2-byte rows only. 0x8E rows are halfwidth
                    // kana in EUC form — CPython's _3/_2004 reject them.
                    if b.len() == 2 && b[0] >= 0xA1 && b[0] != 0x8E {
                        Some([b[0] - 0x80, b[1] - 0x80])
                    } else {
                        None
                    }
                }),
                Cs::JisX0213P2 => cs_tables.enc.get(&ch_cp).and_then(|b| {
                    // plane 2 = 0x8F-prefixed 3-byte rows ONLY (ref: 龥 is
                    // $(P6d63, never $(O — P1 must not steal plane-2 chars)
                    if b.len() == 3 && b[0] == 0x8F {
                        Some([b[1] - 0x80, b[2] - 0x80])
                    } else {
                        None
                    }
                }),
                Cs::JisX0212 => cs_tables.enc.get(&ch_cp).and_then(|b| {
                    // JIS X 0212 lives in euc_jp's 0x8F 3-byte region
                    if b.len() == 3 && b[0] == 0x8F {
                        Some([b[1] - 0x80, b[2] - 0x80])
                    } else {
                        None
                    }
                }),
                Cs::Ksc5601 | Cs::Gb2312 => cs_tables.enc.get(&ch_cp).and_then(|b| {
                    if b.len() == 2 && b[0] >= 0xA1 {
                        Some([b[0] - 0x80, b[1] - 0x80])
                    } else {
                        None
                    }
                }),
                Cs::JisX0201Roman | Cs::JisX0201Kana | Cs::Ascii => None,
            };
            if let Some([h, l]) = bs {
                if h == 0 && l == 0 {
                    continue; // not representable under this charset
                }
                if !(0x21..=0x7E).contains(&h) || !(0x21..=0x7E).contains(&l) {
                    continue;
                }
                if active_cs != cs || active != Some(desig) {
                    // iso2022_kr: designate ONCE before the first multibyte
                    // char, then SO before every run (never re-designate).
                    if spec.shifts {
                        if !kr_desig_done {
                            out.extend_from_slice(desig);
                            kr_desig_done = true;
                        }
                        out.push(0x0E);
                    } else {
                        out.extend_from_slice(desig);
                    }
                    active = Some(desig);
                    active_cs = cs;
                }
                out.push(h);
                out.push(l);
                placed = true;
                break;
            }
        }
        if !placed {
            match handler {
                EncHandler::Strict => return Err(encode_err(t, text, ch_cp, ci)),
                EncHandler::Replace => out.push(b'?'),
                EncHandler::Ignore => {}
                EncHandler::BackslashReplace => {
                    let s = format!("\\u{{{:x}}}", ch_cp);
                    out.extend_from_slice(s.as_bytes());
                }
                EncHandler::XmlCharrefReplace => {
                    let s = format!("&#{};", ch_cp);
                    out.extend_from_slice(s.as_bytes());
                }
                EncHandler::Other => return Err(encode_err(t, text, ch_cp, ci)),
            }
        }
    }
    // final return-to-ASCII if a multibyte run is still active
    if active.is_some() {
        if spec.shifts {
            out.push(0x0F); // SI (kr end-of-stream; no final ESC return)
        } else if !spec.ascii_return.is_empty() {
            out.extend_from_slice(spec.ascii_return);
        }
    }
    Ok(out)
}

/// Full engine entry: encode `text` under codec `name`.
pub fn encode(name: &str, text: &[u8], errors: &str) -> Result<Vec<u8>, crate::Flow> {
    let t = tables_for(name)
        .ok_or_else(|| raise("LookupError", format!("unknown encoding: {}", name)))?;
    if t.hz {
        return hz_encode(t, text, errors);
    }
    if t.iso.is_some() {
        return iso_encode(t, text, errors);
    }
    mbc_encode(t, text, errors)
}

/// Full engine entry: decode `bytes` under codec `name`.
pub fn decode(name: &str, b: &[u8], errors: &str) -> Result<ap_obj::wtf8::Wtf8Bytes, crate::Flow> {
    let t = tables_for(name)
        .ok_or_else(|| raise("LookupError", format!("unknown encoding: {}", name)))?;
    let known = matches!(errors, "strict" | "replace" | "ignore" | "backslashreplace");
    let r = if t.hz {
        hz_decode(t, b, errors)
    } else if t.iso.is_some() {
        iso_decode(t, b, errors)
    } else {
        plain_decode(t, b, errors)
    };
    // gh #186: an unknown handler name raises LookupError at the FIRST
    // error (probed 3.14.7), never the strict UnicodeDecodeError text.
    if r.is_err() && !known {
        return Err(dec_unknown_handler_err(errors));
    }
    r
}

/// Public table lookup (methods.rs encode/decode fallbacks).
pub fn tables_for_pub(name: &str) -> Option<&'static CodecTables> {
    tables_for(name)
}

/// The `_multibytecodec.<bridge>` markers (vendored _multibytecodec.py mixin
/// calls). Codec namespace rides args[0]; payload args[1]; errors args[2].
/// Returns:
///   encode_bridge          -> bytes
///   encode_bridge_prefix   -> (bytes, pending_str)
///   decode_bridge          -> str
///   decode_bridge_prefix   -> (str, pending_bytes)
#[allow(dead_code)]
pub fn call_bridge(fname: &str, args: &[Value], kwargs: &[(String, Value)]) -> Option<BResult> {
    let codec_v = match args.first() {
        Some(v) => v.clone(),
        None => {
            return Some(Err(raise(
                "TypeError",
                format!("{fname}() missing codec argument"),
            )))
        }
    };
    let codec_name = match &codec_v {
        Value::Obj(o) => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&s("name"))
            .and_then(|v| match v {
                Value::Str(x) => Some(x.as_str().to_string()),
                _ => None,
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    if codec_name.is_empty() {
        return Some(Err(raise(
            "LookupError",
            "bridge without a codec namespace",
        )));
    }
    let errors = match args.get(2) {
        Some(Value::Str(x)) => x.as_str().to_string(),
        _ => match kwargs.iter().find(|(k, _)| k == "errors") {
            Some((_, Value::Str(x))) => x.as_str().to_string(),
            _ => "strict".to_string(),
        },
    };
    let r: BResult = (|| match fname {
        "encode_bridge" => {
            // B2/F1 step 11: WTF-8 bytes straight from the PyString.
            let text: Vec<u8> = match args.get(1) {
                Some(Value::Str(x)) => x.as_bytes().to_vec(),
                _ => Vec::new(),
            };
            Ok(Value::Bytes(Gc::new(encode(&codec_name, &text, &errors)?)))
        }
        "encode_bridge_prefix" => {
            // Encode the longest clean prefix; return (bytes, pending_str).
            let cps: Vec<u32> = match args.get(1) {
                Some(Value::Str(x)) => x.code_points(),
                _ => Vec::new(),
            };
            let mut out = Vec::new();
            let mut consumed = 0usize; // CODE POINT count
            let mut it = cps.iter().copied();
            let mut pending: Vec<u32> = Vec::new();
            loop {
                pending.clear();
                let ch = match it.next() {
                    Some(c) => c,
                    None => break,
                };
                pending.push(ch);
                // try to encode the tail starting at this code point
                let tail = ap_obj::wtf8::from_code_points(pending.iter().copied());
                match encode(&codec_name, tail.as_bytes(), &errors) {
                    Ok(bs) => {
                        out.extend_from_slice(&bs);
                        consumed += 1;
                    }
                    Err(_) => {
                        // keep this char + everything after as pending
                        consumed += 1; // the failing char itself was not emitted
                        pending.extend(it.by_ref());
                        break;
                    }
                }
            }
            let _ = &pending;
            // pending holds chars from the first failing char onward; the
            // reported remainder starts AFTER it (pre-B2/F1 shape).
            let rest_start = consumed.min(cps.len());
            Ok(tuple(vec![
                Value::Bytes(Gc::new(out)),
                Value::Str(ap_obj::PyString::from_code_points(
                    cps[rest_start..].iter().copied(),
                )),
            ]))
        }
        "decode_bridge" => {
            let b: Vec<u8> = match args.get(1) {
                Some(Value::Bytes(bb)) => bb.iter().cloned().collect(),
                _ => Vec::new(),
            };
            Ok(crate::builtins_modules::s_wtf8(decode(
                &codec_name,
                &b,
                &errors,
            )?))
        }
        "decode_bridge_prefix" => {
            // Decode the longest clean prefix; return (str, pending_bytes).
            let b: Vec<u8> = match args.get(1) {
                Some(Value::Bytes(bb)) => bb.iter().cloned().collect(),
                _ => Vec::new(),
            };
            // find the largest prefix that decodes with errors=ignore
            let mut best = 0usize;
            for end in (0..=b.len()).rev() {
                if let Ok(txt) = decode(&codec_name, &b[..end], "ignore") {
                    // verify strict-clean: re-decode strictly would raise on
                    // errors; the prefix contract only needs decodability.
                    let _ = txt;
                    best = end;
                    break;
                }
            }
            let txt = decode(&codec_name, &b[..best], "strict").unwrap_or_default();
            let rest: Vec<u8> = b[best..].to_vec();
            Ok(tuple(vec![
                crate::builtins_modules::s_wtf8(txt),
                Value::Bytes(Gc::new(rest)),
            ]))
        }
        _ => {
            let _ = errors;
            Err(raise(
                "AttributeError",
                format!("module '_multibytecodec' has no attribute '{fname}'"),
            ))
        }
    })();
    Some(r)
}

/// Chars at index >= consumed (pending tail for the encoder).
fn pending_str_of(text: &str, consumed_chars: usize) -> String {
    text.chars().skip(consumed_chars).collect()
}

// ===========================================================================
// Native module builders (registration pattern per builtins_modules.rs)
// ===========================================================================

/// One `_codecs_<lang>.getcodec(name)` surface: returns a namespace object
/// with encode/decode bound-method markers `_mbc.<name>.encode|decode`.
fn getcodec_value(name: &str, canon: &str) -> Value {
    let o = PyObject::new(ObjKind::Namespace, format!("multibyte_codec_{}", name));
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(s("name"), s(canon));
        let _ = a.set(s("encode"), marker(&format!("_mbc.{}.encode", name)));
        let _ = a.set(s("decode"), marker(&format!("_mbc.{}.decode", name)));
    }
    Value::Obj(o)
}

fn build_lang_module(mod_name: &str, codecs: &[&str]) -> Value {
    let (m, ns) = new_module(mod_name);
    for name in codecs {
        let _ = ns.set(s(*name), getcodec_value(name, name));
    }
    // aliases that resolve to a codec of this module (CPython getcodec accepts
    // the canonical keys only; the vendored wrappers call with canonical keys).
    let _ = ns.set(s("getcodec"), marker(&format!("{}.getcodec", mod_name)));
    finish(m, ns)
}

pub fn build_codecs_jp(_i: &crate::frame::Interpreter) -> Value {
    build_lang_module(
        "_codecs_jp",
        &[
            "cp932",
            "euc_jp",
            "shift_jis",
            "shift_jisx0213",
            "shift_jis_2004",
            "euc_jisx0213",
            "euc_jis_2004",
        ],
    )
}

pub fn build_codecs_kr(_i: &crate::frame::Interpreter) -> Value {
    build_lang_module("_codecs_kr", &["euc_kr", "cp949", "johab"])
}

pub fn build_codecs_cn(_i: &crate::frame::Interpreter) -> Value {
    build_lang_module("_codecs_cn", &["gb2312", "gbk", "gb18030", "hz"])
}

pub fn build_codecs_tw(_i: &crate::frame::Interpreter) -> Value {
    build_lang_module("_codecs_tw", &["big5", "cp950"])
}

pub fn build_codecs_hk(_i: &crate::frame::Interpreter) -> Value {
    build_lang_module("_codecs_hk", &["big5hkscs"])
}

pub fn build_codecs_iso2022(_i: &crate::frame::Interpreter) -> Value {
    build_lang_module(
        "_codecs_iso2022",
        &[
            "iso2022_jp",
            "iso2022_jp_1",
            "iso2022_jp_2",
            "iso2022_jp_3",
            "iso2022_jp_ext",
            "iso2022_jp_2004",
            "iso2022_kr",
        ],
    )
}

/// `_multibytecodec`: the shared engine surface. The vendored wrappers use
/// MultibyteIncrementalEncoder/Decoder + StreamReader/Writer mixin classes;
/// the mixin BODIES live in the vendored _multibytecodec.py (importer
/// augmentation); this native surface carries the engine BRIDGES the
/// mixin calls + the interned type names.
pub fn build_multibytecodec(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("_multibytecodec");
    for f in [
        "encode_bridge",
        "encode_bridge_prefix",
        "decode_bridge",
        "decode_bridge_prefix",
    ] {
        let _ = ns.set(s(f), marker(&format!("_multibytecodec.{f}")));
    }
    let _ = ns.set(
        s("MultibyteIncrementalEncoder"),
        crate::threading::interned_type_pub("MultibyteIncrementalEncoder"),
    );
    let _ = ns.set(
        s("MultibyteIncrementalDecoder"),
        crate::threading::interned_type_pub("MultibyteIncrementalDecoder"),
    );
    let _ = ns.set(
        s("MultibyteStreamReader"),
        crate::threading::interned_type_pub("MultibyteStreamReader"),
    );
    let _ = ns.set(
        s("MultibyteStreamWriter"),
        crate::threading::interned_type_pub("MultibyteStreamWriter"),
    );
    let _ = ns.set(s("__getstate__"), marker("_multibytecodec.__getstate__"));
    finish(m, ns)
}

// ===========================================================================
// Dispatch (called from builtins_modules::call_native / call_native_marker)
// ===========================================================================

/// `getcodec` on a lang module: the codec key rides args[0].
pub fn call_getcodec(mod_name: &str, args: &[Value]) -> Option<BResult> {
    let key = match args.first() {
        Some(v) => match str_arg(v, "getcodec") {
            Ok(k) => k,
            Err(e) => return Some(Err(e)),
        },
        None => {
            return Some(Err(raise(
                "TypeError",
                format!(
                    "{}getcodec() missing required argument 'encoding'",
                    mod_name
                ),
            )))
        }
    };
    // which codecs does this module own?
    let owned: &[&str] = match mod_name {
        "_codecs_jp" => &[
            "cp932",
            "euc_jp",
            "shift_jis",
            "shift_jisx0213",
            "shift_jis_2004",
            "euc_jisx0213",
            "euc_jis_2004",
        ],
        "_codecs_kr" => &["euc_kr", "cp949", "johab"],
        "_codecs_cn" => &["gb2312", "gbk", "gb18030", "hz"],
        "_codecs_tw" => &["big5", "cp950"],
        "_codecs_hk" => &["big5hkscs"],
        "_codecs_iso2022" => &[
            "iso2022_jp",
            "iso2022_jp_1",
            "iso2022_jp_2",
            "iso2022_jp_3",
            "iso2022_jp_ext",
            "iso2022_jp_2004",
            "iso2022_kr",
        ],
        _ => &[],
    };
    if !owned.contains(&key.as_str()) {
        return Some(Err(raise(
            "LookupError",
            format!("unknown encoding: {}", key),
        )));
    }
    Some(Ok(getcodec_value(&key, &key)))
}

/// Bound-method dispatch for `_mbc.<codec>.encode|decode` markers. The
/// receiver (the getcodec namespace) rides args[0]; the payload is args[1];
/// errors is args[2] (encode: str, decode: bytes) / kwargs.
pub fn call_mbc(fname: &str, args: &[Value], kwargs: &[(String, Value)]) -> Option<BResult> {
    // fname shape: "<codec>.encode" | "<codec>.decode"
    let (codec, op) = fname.rsplit_once('.')?;
    if !matches!(op, "encode" | "decode") {
        return None;
    }
    // gh #186: the raw multibyte codec surfaces are METH_VARARGS|KEYWORDS with
    // the signature (input, errors=None): at most 2 POSITIONAL args, `errors`
    // must be str or None (a GIVEN None means the strict default on this
    // signature, unlike bytes.decode where None raises — probed 3.14.7:
    // dec(b'ab', None) runs strict, dec(b'ab', 1) -> TypeError). Reproduce
    // CPython's exact texts:
    //   {op}() takes at most 2 arguments ({n} given)
    //   {op}() missing required argument 'input' (pos 1)
    //   {op}() argument 'errors' must be str or None, not {type}
    //   {op}() got an unexpected keyword argument '{k}'
    if args.len() > 2 {
        return Some(Err(raise(
            "TypeError",
            format!("{}() takes at most 2 arguments ({} given)", op, args.len()),
        )));
    }
    let payload: &Value = match args.first() {
        Some(v) => v,
        None => {
            return Some(Err(raise(
                "TypeError",
                format!("{}() missing required argument 'input' (pos 1)", op),
            )))
        }
    };
    for (k, _) in kwargs {
        if k != "errors" {
            return Some(Err(raise(
                "TypeError",
                format!("{}() got an unexpected keyword argument '{}'", op, k),
            )));
        }
    }
    let errors = match kwargs.iter().find(|(k, _)| k == "errors") {
        Some((_, v)) => match v {
            Value::Str(es) => es.as_str().to_string(),
            Value::None => "strict".to_string(),
            other => {
                return Some(Err(raise(
                    "TypeError",
                    format!(
                        "{}() argument 'errors' must be str or None, not {}",
                        op,
                        other.type_name()
                    ),
                )))
            }
        },
        None => match args.get(1) {
            Some(Value::Str(es)) => es.as_str().to_string(),
            // gh #186: a positional errors=None IS the strict default on this
            // signature (probed: dec(b'\x81\x30', None) raises the strict
            // UnicodeDecodeError, not a TypeError).
            Some(Value::None) => "strict".to_string(),
            Some(other) => {
                return Some(Err(raise(
                    "TypeError",
                    format!(
                        "{}() argument 'errors' must be str or None, not {}",
                        op,
                        other.type_name()
                    ),
                )))
            }
            None => "strict".to_string(),
        },
    };
    let r: BResult = (|| {
        if op == "encode" {
            // B2/F1 step 11: WTF-8 bytes + code-point count (a lone
            // surrogate is one code point, never a U+FFFD fold).
            let (text, cp_count): (Vec<u8>, i64) = match payload {
                Value::Str(sv) => (sv.as_bytes().to_vec(), sv.len() as i64),
                other => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "encoding with a '{codec}' codec expect a str, got {}",
                            other.type_name()
                        ),
                    ))
                }
            };
            let bs = encode(codec, &text, &errors)?;
            Ok(tuple(vec![Value::Bytes(Gc::new(bs)), i(cp_count)]))
        } else {
            let b: Vec<u8> = match payload {
                Value::Bytes(bb) => bb.iter().cloned().collect(),
                Value::Str(sv) => sv.as_str().as_bytes().to_vec(),
                other => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "decoding with a '{codec}' codec expect bytes or bytearray, got {}",
                            other.type_name()
                        ),
                    ))
                }
            };
            let txt = decode(codec, &b, &errors)?;
            Ok(tuple(vec![
                crate::builtins_modules::s_wtf8(txt),
                i(b.len() as i64),
            ]))
        }
    })();
    Some(r)
}

/// Public entry for the mbc incremental instances (methods.rs dispatch).
pub fn mbc_incremental_method_pub(recv: &Value, method: &str, args: &[Value]) -> Option<BResult> {
    mbc_incremental_method(recv, method, args)
}

fn mbc_incremental_method(recv: &Value, method: &str, args: &[Value]) -> Option<BResult> {
    let codec_v = {
        let interp = crate::builtins_modules::current_interp()?;
        match crate::builtins::attr_get_pub(&interp, recv, "codec") {
            Ok(Some(v)) => v,
            _ => return None,
        }
    };
    let codec_name = match &codec_v {
        Value::Obj(o) => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&s("name"))
            .and_then(|v| match v {
                Value::Str(x) => Some(x.as_str().to_string()),
                _ => None,
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    if codec_name.is_empty() {
        return None;
    }
    let r: BResult = (|| match method {
        "encode" => {
            let text = match args.first() {
                Some(Value::Str(x)) => x.as_str().to_string(),
                _ => String::new(),
            };
            let final_flag = args.get(1).map(|v| v.is_truthy()).unwrap_or(false);
            // accumulate chars; emit on final
            incr_push_str(recv, &text)?;
            if final_flag {
                let acc = incr_take_str(recv);
                let bs = encode(&codec_name, acc.as_bytes(), incr_errors(recv))?;
                Ok(Value::Bytes(Gc::new(bs)))
            } else {
                Ok(Value::Bytes(Gc::new(Vec::new())))
            }
        }
        "decode" => {
            let b: Vec<u8> = match args.first() {
                Some(Value::Bytes(bb)) => bb.iter().cloned().collect(),
                _ => Vec::new(),
            };
            let final_flag = args.get(1).map(|v| v.is_truthy()).unwrap_or(false);
            incr_push_bytes(recv, &b)?;
            if final_flag {
                let acc = incr_take_bytes(recv);
                let txt = decode(&codec_name, &acc, incr_errors(recv))?;
                incr_reset(recv);
                Ok(crate::builtins_modules::s_wtf8(txt))
            } else {
                // Drain only a WHOLE-UNIT prefix: walk the table's unit
                // boundaries (1-byte ASCII rows + multi-byte rows); a tail
                // that could extend a multi-byte unit stays buffered. This
                // avoids CPython's mbc buffering contract violation where a
                // partial lead byte would be dropped.
                let acc = incr_get_bytes(recv);
                let mut consumed = 0usize;
                let _out = String::new();
                let t = tables_for(&codec_name);
                let mut i = 0usize;
                while i < acc.len() {
                    let mut unit = 1usize;
                    let mut is_lead = false;
                    if let Some(t) = t {
                        // longest COMPLETE table row starting at i
                        let maxk = t.max_len.min(acc.len() - i);
                        for k in (1..=maxk).rev() {
                            let key: String =
                                acc[i..i + k].iter().map(|x| format!("{x:02x}")).collect();
                            if t.dec.contains_key(key.as_str()) {
                                unit = k;
                                break;
                            }
                        }
                        // Issue #13 fix: a lead byte that STARTS a multi-byte
                        // row but lacks the bytes to complete it stays
                        // buffered (CPython mbc semantics — the partial
                        // sequence must not error until final=True).
                        if unit == 1 && !t.dec.contains_key(format!("{:02x}", acc[i]).as_str()) {
                            let hex = format!("{:02x}", acc[i]);
                            if t.dec.keys().any(|k| k.len() > 2 && k.starts_with(&hex)) {
                                is_lead = true;
                            }
                        }
                    }
                    // lead with incomplete tail (or unit extends beyond the
                    // available bytes): keep everything from i buffered
                    if is_lead || i + unit > acc.len() {
                        break;
                    }
                    i += unit;
                    consumed = i;
                }
                if consumed > 0 {
                    let txt = decode(&codec_name, &acc[..consumed], incr_errors(recv))?;
                    incr_drop_bytes(recv, consumed);
                    Ok(crate::builtins_modules::s_wtf8(txt))
                } else {
                    Ok(s(String::new()))
                }
            }
        }
        "reset" => {
            incr_reset(recv);
            Ok(Value::None)
        }
        _ => {
            let _ = codec_name;
            Ok(Value::None)
        }
    })();
    Some(r)
}

/// Decode a maximal decodable PREFIX; returns (text, consumed_bytes) or None
/// when nothing decodable yet. Strict errors on the prefix still raise.
#[allow(dead_code)]
fn decode_prefix(name: &str, b: &[u8], errors: &str) -> Option<(ap_obj::wtf8::Wtf8Bytes, usize)> {
    // find the longest prefix that decodes cleanly
    for end in (0..=b.len()).rev() {
        // try decoding b[..end] — prefer largest clean prefix; incomplete
        // tail must not raise
        if let Ok(txt) = decode(name, &b[..end], "ignore") {
            // re-decode with real errors handler only if clean at strict?
            // CPython's buffered decoder defers errors at the boundary.
            let _ = errors;
            return Some((txt, end));
        }
    }
    None
}

fn incr_attr_get(recv: &Value, key: &str) -> Option<Value> {
    if let Value::Obj(o) = recv {
        return o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&s(key));
    }
    None
}

fn incr_attr_set(recv: &Value, key: &str, v: Value) {
    if let Value::Obj(o) = recv {
        let _ = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(s(key), v);
    }
}

fn incr_get_bytes(recv: &Value) -> Vec<u8> {
    match incr_attr_get(recv, "<buf>") {
        Some(Value::Bytes(b)) => b.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

fn incr_push_bytes(recv: &Value, b: &[u8]) -> Result<(), crate::Flow> {
    let mut acc = incr_get_bytes(recv);
    acc.extend_from_slice(b);
    incr_attr_set(recv, "<buf>", Value::Bytes(Gc::new(acc)));
    Ok(())
}

fn incr_drop_bytes(recv: &Value, n: usize) {
    let acc = incr_get_bytes(recv);
    let rest: Vec<u8> = acc.into_iter().skip(n).collect();
    incr_attr_set(recv, "<buf>", Value::Bytes(Gc::new(rest)));
}

fn incr_take_bytes(recv: &Value) -> Vec<u8> {
    let acc = incr_get_bytes(recv);
    incr_attr_set(recv, "<buf>", Value::Bytes(Gc::new(Vec::new())));
    acc
}

fn incr_get_str(recv: &Value) -> String {
    match incr_attr_get(recv, "<sbuf>") {
        Some(Value::Str(x)) => x.as_str().to_string(),
        _ => String::new(),
    }
}

fn incr_push_str(recv: &Value, x: &str) -> Result<(), crate::Flow> {
    let mut acc = incr_get_str(recv);
    acc.push_str(x);
    incr_attr_set(recv, "<sbuf>", s(acc));
    Ok(())
}

fn incr_take_str(recv: &Value) -> String {
    let acc = incr_get_str(recv);
    incr_attr_set(recv, "<sbuf>", s(String::new()));
    acc
}

fn incr_errors(recv: &Value) -> &'static str {
    match incr_attr_get(recv, "errors") {
        Some(Value::Str(x)) => match x.as_str() {
            "replace" => "replace",
            "ignore" => "ignore",
            "strict" => "strict",
            other => Box::leak(other.to_string().into_boxed_str()) as &str,
        },
        _ => "strict",
    }
}

fn incr_reset(recv: &Value) {
    incr_attr_set(recv, "<buf>", Value::Bytes(Gc::new(Vec::new())));
    incr_attr_set(recv, "<sbuf>", s(String::new()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CPython renders every cp <= 0xFF as \xNN (incl. the control range
    /// 0x00..0x7F); the pre-fix `(0x80..0x100)` range wrongly emitted \u00NN
    /// for < 0x80. Must match `exc_hier::unicode_msg_escape` byte-for-byte.
    #[test]
    fn msg_char_escape_cp_low_range() {
        assert_eq!(msg_char_escape_cp(0x00), "\\x00");
        assert_eq!(msg_char_escape_cp(0x1f), "\\x1f");
        assert_eq!(msg_char_escape_cp(0x7f), "\\x7f");
        assert_eq!(msg_char_escape_cp(0x80), "\\x80");
        assert_eq!(msg_char_escape_cp(0xff), "\\xff");
        assert_eq!(msg_char_escape_cp(0x100), "\\u0100");
        assert_eq!(msg_char_escape_cp(0xffff), "\\uffff");
        assert_eq!(msg_char_escape_cp(0x10000), "\\U00010000");
        // The char variant must agree for scalars.
        assert_eq!(msg_char_escape('\u{7f}'), "\\x7f");
        assert_eq!(msg_char_escape('\u{9f}'), "\\x9f");
        assert_eq!(msg_char_escape('\u{e9}'), "\\xe9");
        assert_eq!(msg_char_escape('\u{100}'), "\\u0100");
    }

    /// gb18030 commits to 4-byte mode on ANY byte >= 0x80 followed by a
    /// DIGIT (0x30..=0x39) — including the invalid leads 0x80/0xFF — so the
    /// "incomplete" span reaches the input end; a non-digit tail with enough
    /// bytes is illegal (None). Probed vs CPython 3.14.7.
    #[test]
    fn gb18030_digit_tail_incomplete_span() {
        let t = tables_for("gb18030").expect("gb18030 tables");
        assert_eq!(tail_incomplete_end(t, b"\x81\x30", 0), Some(2)); // lead+digit
        assert_eq!(tail_incomplete_end(t, b"\x80\x30", 0), Some(2)); // invalid lead
        assert_eq!(tail_incomplete_end(t, b"\xff\x30", 0), Some(2));
        assert_eq!(tail_incomplete_end(t, b"\x80\x30\x00", 0), Some(3));
        assert_eq!(tail_incomplete_end(t, b"\x00\x80\x30\x00", 1), Some(4));
        assert_eq!(tail_incomplete_end(t, b"\x81\x30\x81", 0), Some(3));
        // non-digit tail with enough bytes -> illegal.
        assert_eq!(tail_incomplete_end(t, b"\x81\x20", 0), None);
        assert_eq!(tail_incomplete_end(t, b"\x80\x20", 0), None);
        // single trailing lead -> incomplete to input end.
        assert_eq!(tail_incomplete_end(t, b"\x81", 0), Some(1));
        assert_eq!(tail_incomplete_end(t, b"\xff", 0), Some(1));
    }
}
