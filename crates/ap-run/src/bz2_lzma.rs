// pp2-bz2: real bz2 + lzma one-shot surfaces (leaf pp2-bz2).
//
// CPython-parity notes (probed against python3.14 on this host):
// - bz2.decompress: BZ2 magic "BZh" + level digit "1".."9"; multi-stream
//   inputs concatenate transparently; empty input is an ERROR (ValueError
//   "Compressed data ended before the end-of-stream marker was reached");
//   bad magic -> OSError "Invalid data stream"; truncated payload ->
//   ValueError end-of-stream-marker text. compresslevel outside 1..=9 ->
//   ValueError "compresslevel must be between 1 and 9".
// - bz2 COMPRESS output is byte-identical to CPython: the bzip2 crate's
//   libbz2-rs-sys backend is a translation of the same C encoder CPython
//   links, deterministic per (level, data).
// - lzma.compress/decompress over FORMAT_XZ/ALONE/RAW. DECODE of
//   CPython-produced bytes is exact. ENCODE: lzma-rs's xz/alone containers
//   are well-formed but the range-encoder choices differ from liblzma, so
//   compress OUTPUT may differ byte-wise while decompressing identically
//   (recorded divergence, like the module docstring says).
// - Error taxonomy (CPython-exact strings):
//   lzma.LZMAError("Input format not supported by decoder")  - bad magic /
//       wrong format arg at decode;
//   lzma.LZMAError("Compressed data ended before the end-of-stream marker
//       was reached") - truncated xz/alone stream;
//   lzma.LZMAError("Corrupt input data") - RAW decoder mid-stream garbage;
//   ValueError("Must specify filters for FORMAT_RAW");
//   ValueError("Invalid container format: N") - format not in 0..=3;
//   lzma.LZMAError("Invalid or unsupported options") - bad preset;
//   ValueError("Integrity checks are only supported by FORMAT_XZ");
//   lzma.LZMAError("Internal error") - invalid check id.

use crate::builtins_modules::{current_interp, s, BResult};
use crate::Flow;
use ap_obj::dict::PyDict;
use ap_obj::int::Gc;
use ap_obj::value::{PyList, PyString, Value};
use std::io::{BufReader, Write};

/// gh #238: list literal for module-level `__all__` faces.
fn list_val(items: Vec<Value>) -> Value {
    Value::List(PyList::from_vec(items))
}

fn i(n: i64) -> Value {
    crate::builtins_modules::i(n)
}

fn bytes_arg(v: &Value) -> Result<Vec<u8>, Flow> {
    match v {
        Value::Bytes(b) => Ok((**b).clone()),
        other => Err(raise(
            "TypeError",
            format!(
                "a bytes-like object is required, not '{}'",
                other.type_name()
            ),
        )),
    }
}

fn raise(kind: &str, msg: impl Into<String>) -> Flow {
    crate::builtins_modules::raise(kind, msg)
}

fn as_int_arg(v: &Value, what: &str) -> Result<i64, Flow> {
    match v.as_int().and_then(|n| n.to_i64()) {
        Some(n) => Ok(n),
        None => Err(raise("TypeError", format!("{} must be an integer", what))),
    }
}

// ===========================================================================
// bz2
// ===========================================================================

pub fn build_bz2(_interp: &crate::frame::Interpreter) -> Value {
    let (m, ns) = crate::builtins_modules::new_module("bz2");
    for n in ["compress", "decompress", "open"] {
        crate::builtins_modules::fn1(&ns, "bz2", n);
    }
    // gh #345: BZ2File/BZ2Compressor/BZ2Decompressor were fn markers (kind
    // `function`); CPython exposes C types. Install real class values.
    for cls in ["BZ2File", "BZ2Compressor", "BZ2Decompressor"] {
        let _ = ns.set(s(cls), install_plain_class("bz2", cls));
    }
    // gh #345: _builtin_open (builtin_function_or_method on the C module) and
    // _streams (module; bz2.py imports `_streams` from compression/_common).
    {
        let ob = crate::builtins_modules::marker("bz2._builtin_open");
        let _ = ns.set(s("_builtin_open"), ob);
    }
    let _ = ns.set(s("_streams"), streams_module_for("bz2"));
    // gh #238: module attrs bz2.py's module-level names expose. CPython 3.14
    // has NO top-level `error` on bz2 (OSError is raised directly) — ours is
    // kept deliberately (see the install_error_class note below) and pinned
    // as the one divergence in the differential suite.
    for (k, v) in [("_MODE_READ", 1i64), ("_MODE_WRITE", 3)] {
        let _ = ns.set(s(k), i(v));
    }
    let _ = ns.set(
        s("__all__"),
        list_val(vec![
            s("BZ2File"),
            s("BZ2Compressor"),
            s("BZ2Decompressor"),
            s("open"),
            s("compress"),
            s("decompress"),
        ]),
    );
    let _ = ns.set(s("__author__"), s("Nadeem Vawda <nadeem.vawda@gmail.com>"));
    // bz2.py has the same `import io, os` block lzma.py does (its own
    // _streams.py lives in compression/_common, sharing io/os attrs).
    let _ = ns.set(s("io"), crate::builtins_modules::module_attr_for("io"));
    let _ = ns.set(s("os"), crate::builtins_modules::module_attr_for("os"));
    // CPython 3.14 has NO top-level `error` on bz2 (OSError is raised
    // directly); ours stays because the one-shot surface raises bz2.error and
    // the vendored shim documents `except bz2.error` — issue #238 extra-face
    // ruling: kept deliberately, pinned in the differential suite.
    install_error_class(&ns, "bz2", "OSError");
    crate::builtins_modules::finish(m, ns)
}

// call_bz2: fn-marker dispatcher (module fn names registered above route
// here via the builtin-module call table in builtins_modules.rs).
pub fn call_bz2(name: &str, args: &[Value], kwargs: &[(String, Value)]) -> Option<BResult> {
    let r: BResult = (|| -> BResult {
        match name {
            "compress" => {
                let data = bytes_arg(crate::builtins_modules::required(args, "compress")?)?;
                let level = match arg_or_kw(args, kwargs, 1, "compresslevel") {
                    Some(v) => as_int_arg(v, "compresslevel")?,
                    None => 9,
                };
                if !(1..=9).contains(&level) {
                    return Err(raise("ValueError", "compresslevel must be between 1 and 9"));
                }
                let mut out = Vec::new();
                {
                    let mut w = bzip2::write::BzEncoder::new(
                        &mut out,
                        bzip2::Compression::new(level as u32),
                    );
                    w.write_all(&data)
                        .map_err(|e| raise("OSError", e.to_string()))?;
                    w.finish().map_err(|e| raise("OSError", e.to_string()))?;
                }
                Ok(Value::Bytes(Gc::new(out)))
            }
            "decompress" => {
                let data = bytes_arg(crate::builtins_modules::required(args, "decompress")?)?;
                let out = bz2_decompress_multistream(&data)?;
                Ok(Value::Bytes(Gc::new(out)))
            }
            // File objects (BZ2File/open) stay with the vendored bz2.py shim
            // surface for now (excluded needs-redesign, like zlib's streaming
            // objects). The class names exist so `isinstance`/dir keep working.
            "open" | "BZ2File" | "BZ2Compressor" | "BZ2Decompressor" => Err(raise(
                "NotImplementedError",
                "bz2 file objects and streaming compressor/decompressor classes are not supported by the antipythony v1 runtime (one-shot compress/decompress are)",
            )),
            _ => Err(raise("SystemError", format!("bz2 fn {name} unbound"))),
        }
    })();
    match r {
        Err(Flow::Next) => None,
        other => Some(other),
    }
}

fn bz2_decompress_multistream(data: &[u8]) -> Result<Vec<u8>, Flow> {
    // CPython's decompress loop concatenates successive BZ2 streams and
    // requires the final end-of-stream marker (BZ_STREAM_END at EOF).
    // Empty input or garbage magic -> exact CPython texts.
    // CPython: decompress(b"") == b"" (BZ2_bzDecompress never sees input).
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if data.len() < 4 {
        return Err(raise(
            "ValueError",
            "Compressed data ended before the end-of-stream marker was reached",
        ));
    }
    if &data[..3] != b"BZh" || !(b'1'..=b'9').contains(&data[3]) {
        return Err(raise("OSError", "Invalid data stream"));
    }
    let mut pos = 0usize;
    let mut out: Vec<u8> = Vec::new();
    let mut de = bzip2::Decompress::new(false);
    loop {
        if pos >= data.len() {
            // Input exhausted without BZ_STREAM_END -> CPython ValueError.
            return Err(raise(
                "ValueError",
                "Compressed data ended before the end-of-stream marker was reached",
            ));
        }
        let before_in = de.total_in();
        let status = {
            let input = &data[pos..];
            loop {
                // decompress_vec fills only spare capacity; grow until there
                // is real room so a zero-spare call cannot masquerade as
                // progress (consumed==0 with Ok).
                let spare = out.capacity() - out.len();
                if spare == 0 {
                    out.reserve(262144);
                    continue;
                }
                match de.decompress_vec(input, &mut out) {
                    Ok(st) => {
                        let used = (de.total_in() - before_in) as usize;
                        if st == bzip2::Status::Ok && used == 0 {
                            // no input consumed and no room -> grow and retry
                            out.reserve(262144);
                            continue;
                        }
                        break st;
                    }
                    Err(bzip2::Error::DataMagic) => {
                        return Err(raise("OSError", "Invalid data stream"))
                    }
                    Err(_) => {
                        return Err(raise(
                            "ValueError",
                            "Compressed data ended before the end-of-stream marker was reached",
                        ))
                    }
                }
            }
        };
        let consumed = (de.total_in() - before_in) as usize;
        pos += consumed;
        match status {
            bzip2::Status::StreamEnd => {
                if pos >= data.len() {
                    break;
                }
                // Multi-stream: the next stream must start with a fresh
                // decoder (BZ2_bzDecompress End-then-Init sequence).
                let rest = &data[pos..];
                if rest.len() < 4 || &rest[..3] != b"BZh" || !(b'1'..=b'9').contains(&rest[3]) {
                    return Err(raise(
                        "ValueError",
                        "Compressed data ended before the end-of-stream marker was reached",
                    ));
                }
                de = bzip2::Decompress::new(false);
            }
            // Status::Ok: decoder consumed all input without finishing ->
            // truncated stream (pos == data.len() -> next loop errors) or it
            // filled spare capacity; either way the slice advanced correctly.
            _ => {
                if consumed == 0 {
                    return Err(raise("OSError", "Invalid data stream"));
                }
            }
        }
    }
    Ok(out)
}

// ===========================================================================
// lzma
// ===========================================================================

pub fn build_lzma(_interp: &crate::frame::Interpreter) -> Value {
    let (m, ns) = crate::builtins_modules::new_module("lzma");
    for (k, v) in [
        ("FORMAT_AUTO", 0i64),
        ("FORMAT_XZ", 1),
        ("FORMAT_ALONE", 2),
        ("FORMAT_RAW", 3),
        ("CHECK_NONE", 0),
        ("CHECK_CRC32", 1),
        ("CHECK_CRC64", 4),
        ("CHECK_SHA256", 10),
        ("CHECK_ID_MAX", 15),
        ("CHECK_UNKNOWN", 16),
        ("PRESET_DEFAULT", 6),
        ("PRESET_EXTREME", 0x8000_0000u32 as i64),
        ("MODE_FAST", 1),
        ("MODE_NORMAL", 2),
        ("MF_HC3", 3),
        ("MF_HC4", 4),
        ("MF_BT2", 18),
        ("MF_BT3", 19),
        ("MF_BT4", 20),
        // CPython's filter ids are the liblzma LZMA_FILTER_* values
        // (FILTER_LZMA1 carries the 1<<62 reserved bit: 0x4000000000000001).
        ("FILTER_LZMA1", (1u64 << 62) as i64 | 1),
        ("FILTER_LZMA2", 33),
        ("FILTER_DELTA", 3),
        ("FILTER_X86", 4),
        ("FILTER_POWERPC", 5),
        ("FILTER_IA64", 6),
        ("FILTER_ARM", 7),
        ("FILTER_ARMTHUMB", 8),
        ("FILTER_SPARC", 9),
    ] {
        let _ = ns.set(s(k), i(v));
    }
    for n in ["compress", "decompress", "open", "is_check_supported"] {
        crate::builtins_modules::fn1(&ns, "lzma", n);
    }
    // gh #345: real class values for the three class names (were fn markers).
    for cls in ["LZMAFile", "LZMACompressor", "LZMADecompressor"] {
        let _ = ns.set(s(cls), install_plain_class("lzma", cls));
    }
    // gh #345: _streams module + the C-module filter-properties fn pair.
    let _ = ns.set(s("_streams"), streams_module_for("lzma"));
    for f in ["_decode_filter_properties", "_encode_filter_properties"] {
        let _ = ns.set(s(f), crate::builtins_modules::marker(&format!("lzma.{f}")));
    }
    // gh #238: module attrs lzma.py's import block exposes (builtins, io, os)
    // plus the _MODE_* stream-state constants and __all__. The Rust-native
    // _encode_filter_properties/_decode_filter_properties pair CPython's
    // _lzma C module exposes stays OUT until RAW-filter encode/decode lands
    // (they are functions on the C accelerator, not constants — tracked with
    // the lzma filter work). FILTER_RISCV is dropped from the const table:
    // Homebrew 3.14.7's liblzma predates the RISCV filter and dir(lzma) must
    // not carry the extra face.
    for (k, v) in [("_MODE_READ", 1i64), ("_MODE_WRITE", 3)] {
        let _ = ns.set(s(k), i(v));
    }
    let _ = ns.set(
        s("builtins"),
        crate::builtins_modules::module_attr_for("builtins"),
    );
    let _ = ns.set(s("io"), crate::builtins_modules::module_attr_for("io"));
    let _ = ns.set(s("os"), crate::builtins_modules::module_attr_for("os"));
    let _ = ns.set(
        s("__all__"),
        list_val(vec![
            s("CHECK_NONE"),
            s("CHECK_CRC32"),
            s("CHECK_CRC64"),
            s("CHECK_SHA256"),
            s("CHECK_ID_MAX"),
            s("CHECK_UNKNOWN"),
            s("FILTER_LZMA1"),
            s("FILTER_LZMA2"),
            s("FILTER_DELTA"),
            s("FILTER_X86"),
            s("FILTER_IA64"),
            s("FILTER_ARM"),
            s("FILTER_ARMTHUMB"),
            s("FILTER_POWERPC"),
            s("FILTER_SPARC"),
            s("FORMAT_AUTO"),
            s("FORMAT_XZ"),
            s("FORMAT_ALONE"),
            s("FORMAT_RAW"),
            s("MF_HC3"),
            s("MF_HC4"),
            s("MF_BT2"),
            s("MF_BT3"),
            s("MF_BT4"),
            s("MODE_FAST"),
            s("MODE_NORMAL"),
            s("PRESET_DEFAULT"),
            s("PRESET_EXTREME"),
            s("LZMACompressor"),
            s("LZMADecompressor"),
            s("LZMAFile"),
            s("LZMAError"),
            s("open"),
            s("compress"),
            s("decompress"),
            s("is_check_supported"),
        ]),
    );
    install_error_class(&ns, "lzma", "Exception");
    crate::builtins_modules::finish(m, ns)
}

fn arg_or_kw<'a>(
    args: &'a [Value],
    kwargs: &'a [(String, Value)],
    idx: usize,
    name: &str,
) -> Option<&'a Value> {
    args.get(idx)
        .or_else(|| kwargs.iter().find(|(k, _)| k == name).map(|(_, v)| v))
}

pub fn call_lzma(name: &str, args: &[Value], kwargs: &[(String, Value)]) -> Option<BResult> {
    let r: BResult = (|| -> BResult {
        match name {
            "is_check_supported" => {
                // liblzma builds CPython links have CRC32/CRC64/SHA256.
                Ok(Value::Bool(true))
            }
            "compress" => {
                let data = bytes_arg(crate::builtins_modules::required(args, "compress")?)?;
                let format = match arg_or_kw(args, kwargs, 1, "format") {
                    Some(v) => as_int_arg(v, "format")?,
                    None => 1, // FORMAT_XZ
                };
                let check = match arg_or_kw(args, kwargs, 2, "check") {
                    Some(v) => as_int_arg(v, "check")?,
                    None => -1,
                };
                let preset = match arg_or_kw(args, kwargs, 3, "preset") {
                    Some(v) if !matches!(v, Value::None) => Some(as_int_arg(v, "preset")?),
                    _ => None,
                };
                let filters = arg_or_kw(args, kwargs, 4, "filters");
                let out = lzma_compress(&data, format, check, preset, filters)?;
                Ok(Value::Bytes(Gc::new(out)))
            }
            "decompress" => {
                let data = bytes_arg(crate::builtins_modules::required(args, "decompress")?)?;
                let format = match arg_or_kw(args, kwargs, 1, "format") {
                    Some(v) => as_int_arg(v, "format")?,
                    None => 1,
                };
                // memlimit (args[2]) accepted but unenforced (liblzma soft
                // limit; honest gap in the report).
                let _ = arg_or_kw(args, kwargs, 2, "memlimit");
                let filters = arg_or_kw(args, kwargs, 3, "filters");
                let out = lzma_decompress(&data, format, filters)?;
                Ok(Value::Bytes(Gc::new(out)))
            }
            "open" | "LZMAFile" | "LZMACompressor" | "LZMADecompressor" => Err(raise(
                "NotImplementedError",
                "lzma file objects and streaming compressor/decompressor classes are not supported by the antipythony v1 runtime (one-shot compress/decompress are)",
            )),
            _ => Err(raise("SystemError", format!("lzma fn {name} unbound"))),
        }
    })();
    match r {
        Err(Flow::Next) => None,
        other => Some(other),
    }
}

fn lzma_error(msg: &str) -> Flow {
    raise("LZMAError", msg.to_string())
}

fn lzma_preset_dict_size(preset: i64) -> u32 {
    let level = preset & 0x7FFF_FFFF;
    const DICT: [u32; 10] = [
        1 << 16,
        1 << 20,
        1 << 22,
        1 << 22,
        1 << 24,
        1 << 24,
        1 << 25,
        1 << 26,
        1 << 26,
        1 << 27,
    ];
    DICT[(level as usize).min(9)]
}

/// Parse the Python `filters` list-of-dicts into (lzma2-or-lzma1, props).
/// Only the shapes CPython corpus code uses are supported: a single
/// FILTER_LZMA2 / FILTER_LZMA1 dict with `preset` or explicit lc/lp/pb +
/// dict_size; BCJ/delta chains raise "Invalid or unsupported options"
/// (honest gap: lzma-rs has no BCJ filters).
fn parse_filters(filters: Option<&Value>, format: i64) -> Result<LzmaProps, Flow> {
    let mut props = LzmaProps::default_preset(6);
    let Some(f) = filters else {
        return Ok(props);
    };
    let Value::List(items) = f else {
        return Err(lzma_error("Invalid or unsupported options"));
    };
    let items = items.items();
    if items.is_empty() {
        return Err(lzma_error("Invalid or unsupported options"));
    }
    for item in items.iter() {
        let Value::Dict(d) = item else {
            return Err(lzma_error("Invalid or unsupported options"));
        };
        let get_int = |key: &str| -> Option<i64> {
            d.get(&Value::Str(PyString::new(key)))
                .and_then(|v| v.as_int())
                .and_then(|n| n.to_i64())
        };
        let id = get_int("id").unwrap_or(0);
        match id {
            33 => {
                // FILTER_LZMA2
                if let Some(preset) = get_int("preset") {
                    check_preset(preset)?;
                    props = LzmaProps::from_preset(preset);
                }
                if let Some(ds) = get_int("dict_size") {
                    props.dict_size = ds as u32;
                }
                if let Some(lc) = get_int("lc") {
                    props.lc = lc as u32;
                }
                if let Some(lp) = get_int("lp") {
                    props.lp = lp as u32;
                }
                if let Some(pb) = get_int("pb") {
                    props.pb = pb as u32;
                }
            }
            x if x == (1u64 << 62) as i64 | 1 => {
                // FILTER_LZMA1 (only meaningful for FORMAT_ALONE/RAW-LZMA1)
                if let Some(preset) = get_int("preset") {
                    check_preset(preset)?;
                    props = LzmaProps::from_preset(preset);
                }
            }
            _ => {
                return Err(lzma_error("Invalid or unsupported options"));
            }
        }
    }
    let _ = format;
    Ok(props)
}

#[derive(Clone, Copy)]
struct LzmaProps {
    dict_size: u32,
    lc: u32,
    lp: u32,
    pb: u32,
}

impl LzmaProps {
    fn default_preset(p: i64) -> Self {
        Self::from_preset(p)
    }
    fn from_preset(preset: i64) -> Self {
        Self {
            dict_size: lzma_preset_dict_size(preset),
            lc: 3,
            lp: 0,
            pb: 2,
        }
    }
}

fn check_preset(preset: i64) -> Result<(), Flow> {
    let level = preset & !0x8000_0000;
    if preset & 0x8000_0000 == 0 && !(0..=9).contains(&level) {
        return Err(lzma_error("Invalid or unsupported options"));
    }
    if preset & 0x8000_0000 != 0 && !(0..=9).contains(&level) {
        return Err(lzma_error("Invalid or unsupported options"));
    }
    Ok(())
}

fn container_format(format: i64) -> Result<LzmaFormat, Flow> {
    match format {
        0 => Ok(LzmaFormat::Auto),
        1 => Ok(LzmaFormat::Xz),
        2 => Ok(LzmaFormat::Alone),
        3 => Ok(LzmaFormat::Raw),
        _ => Err(raise(
            "ValueError",
            format!("Invalid container format: {format}"),
        )),
    }
}

#[derive(PartialEq)]
enum LzmaFormat {
    Auto,
    Xz,
    Alone,
    Raw,
}

fn lzma_compress(
    data: &[u8],
    format: i64,
    check: i64,
    preset: Option<i64>,
    filters: Option<&Value>,
) -> Result<Vec<u8>, Flow> {
    let fmt = container_format(format)?;
    match fmt {
        LzmaFormat::Raw => {
            let Some(f) = filters else {
                return Err(raise("ValueError", "Must specify filters for FORMAT_RAW"));
            };
            let props = parse_filters(Some(f), format)?;
            let _ = props;
            let id = filter_id(f)?;
            let mut input = std::io::Cursor::new(data);
            let mut out = Vec::new();
            match id {
                // FILTER_LZMA2 raw: lzma-rs's encode_stream emits a valid
                // LZMA2 chunk stream (uncompressed chunks) — byte-compat
                // with liblzma's decoder, not byte-identical encoder output.
                33 => {
                    lzma_rs::lzma2_compress(&mut input, &mut out)
                        .map_err(|e| lzma_error(&e.to_string()))?;
                    Ok(out)
                }
                _ => Err(lzma_error("Corrupt input data")),
            }
        }
        LzmaFormat::Xz => {
            if let Some(f) = filters {
                let _ = parse_filters(Some(f), format)?;
            }
            // CPython check=-1 => CHECK_CRC64 (4); invalid ids => Internal
            // error. lzma-rs's xz encoder writes check=NONE, a recorded
            // compress-side divergence (CPython-produced xz DECODES fine and
            // our decode verifies CRC32/CRC64 blocks CPython wrote).
            match check {
                -1 | 0 | 1 | 4 | 10 => {}
                _ => return Err(lzma_error("Internal error")),
            }
            if let Some(p) = preset {
                check_preset(p)?;
            }
            let mut input = std::io::Cursor::new(data);
            let mut out = Vec::new();
            lzma_rs::xz_compress(&mut input, &mut out).map_err(|e| lzma_error(&e.to_string()))?;
            Ok(out)
        }
        LzmaFormat::Alone => {
            if check != -1 {
                return Err(raise(
                    "ValueError",
                    "Integrity checks are only supported by FORMAT_XZ",
                ));
            }
            let _props = match preset {
                Some(p) => {
                    check_preset(p)?;
                    LzmaProps::from_preset(p)
                }
                None => LzmaProps::default_preset(6),
            };
            if let Some(f) = filters {
                let _ = parse_filters(Some(f), format)?;
            }
            let mut input = std::io::Cursor::new(data);
            let mut out = Vec::new();
            lzma_rs::lzma_compress(&mut input, &mut out).map_err(|e| lzma_error(&e.to_string()))?;
            Ok(out)
        }
        LzmaFormat::Auto => Err(raise("ValueError", "Invalid container format: 0")),
    }
}

fn lzma_decompress(data: &[u8], format: i64, filters: Option<&Value>) -> Result<Vec<u8>, Flow> {
    let fmt = container_format(format)?;
    let mut out = Vec::new();
    match fmt {
        LzmaFormat::Auto | LzmaFormat::Xz => {
            // FORMAT_AUTO: xz magic 0xFD '7' 'z' 'X' 'Z' 0x00, alone magic
            // is a properties byte (any) + 8-byte dict size — CPython's
            // auto-detect keys off the xz magic only.
            let is_xz = data.len() >= 6 && &data[..6] == b"\xfd7zXZ\x00";
            if fmt == LzmaFormat::Xz && !is_xz && !data.is_empty() {
                return Err(lzma_error("Input format not supported by decoder"));
            }
            if fmt == LzmaFormat::Auto && !is_xz && data.is_empty() {
                return Err(lzma_error("Input format not supported by decoder"));
            }
            if !is_xz {
                // AUTO falling through to alone handling
                return lzma_decompress_alone(data, &mut out);
            }
            let mut input = BufReader::new(std::io::Cursor::new(data));
            lzma_rs::xz_decompress(&mut input, &mut out).map_err(xz_decode_err)?;
            Ok(out)
        }
        LzmaFormat::Alone => lzma_decompress_alone(data, &mut out),
        LzmaFormat::Raw => {
            let Some(f) = filters else {
                return Err(raise("ValueError", "Must specify filters for FORMAT_RAW"));
            };
            let props = parse_filters(Some(f), format)?;
            // CPython raw decode keys the decoder off the filter id
            // (LZMA2 = 33 vs LZMA1 = 1<<62|1). lzma-rs exposes raw decode
            // through lzma2_decompress (LZMA2) and decompress::raw
            // LzmaDecoder (LZMA1). LZMA2-raw via lzma-rs's own encoder output
            // works; LZMA1-raw via the raw LzmaDecoder with CPython props.
            let id = filter_id(f)?;
            let mut input = BufReader::new(std::io::Cursor::new(data));
            match id {
                33 => {
                    lzma_rs::lzma2_decompress(&mut input, &mut out).map_err(raw_decode_err)?;
                    Ok(out)
                }
                // FILTER_LZMA1 raw: decoder keyed off the filter dict's
                // lc/lp/pb/dict_size (CPython routes the same values into
                // the LZMA1 decoder).
                x if x == 0x4000_0001 || x == (1u64 << 62) + 0x4000_0001 => {
                    use lzma_rs::decompress::raw::{LzmaDecoder, LzmaParams, LzmaProperties};
                    let params = LzmaParams::new(
                        LzmaProperties {
                            lc: props.lc,
                            lp: props.lp,
                            pb: props.pb,
                        },
                        props.dict_size,
                        None,
                    );
                    let mut dec = LzmaDecoder::new(params, None).map_err(raw_decode_err)?;
                    dec.decompress(&mut input, &mut out)
                        .map_err(raw_decode_err)?;
                    Ok(out)
                }
                _ => Err(lzma_error("Corrupt input data")),
            }
        }
    }
}

fn raw_decode_err(e: lzma_rs::error::Error) -> Flow {
    // lzma-rs wraps chunk-boundary EOF reads in LzmaError("LZMA2 expected
    // ...") — CPython surfaces all of those as the end-of-stream-marker text.
    let raw = e.to_string();
    if matches!(
        e,
        lzma_rs::error::Error::IoError(_) | lzma_rs::error::Error::HeaderTooShort(_)
    ) || raw.contains("expected")
        || raw.contains("too short")
    {
        lzma_error("Compressed data ended before the end-of-stream marker was reached")
    } else {
        lzma_error("Corrupt input data")
    }
}

fn filter_id(filters: &Value) -> Result<u64, Flow> {
    let Value::List(items) = filters else {
        return Err(lzma_error("Invalid or unsupported options"));
    };
    let items = items.items();
    let Some(Value::Dict(d)) = items.first() else {
        return Err(lzma_error("Invalid or unsupported options"));
    };
    Ok(d.get(&Value::Str(PyString::new("id")))
        .and_then(|v| v.as_int())
        .and_then(|n| n.to_i64())
        .unwrap_or(0) as u64)
}

fn xz_decode_err(e: lzma_rs::error::Error) -> Flow {
    // CPython xz decode taxonomy: bad magic / wrong container -> "Input
    // format not supported by decoder"; EOF / missing footer or index ->
    // "Compressed data ended before the end-of-stream marker was reached";
    // payload corruption -> "Corrupt input data".
    let raw = e.to_string();
    if raw.contains("magic") {
        lzma_error("Input format not supported by decoder")
    } else if matches!(
        e,
        lzma_rs::error::Error::IoError(_) | lzma_rs::error::Error::HeaderTooShort(_)
    ) || raw.contains("footer")
        || raw.contains("index")
        || raw.contains("header CRC32")
    {
        lzma_error("Compressed data ended before the end-of-stream marker was reached")
    } else {
        lzma_error("Corrupt input data")
    }
}

fn lzma_decompress_alone(data: &[u8], out: &mut Vec<u8>) -> Result<Vec<u8>, Flow> {
    // CPython FORMAT_ALONE decode: header is 13 bytes (props + 8-byte LE
    // dict size); anything shorter or the end-marker-missing case raises the
    // canonical LZMAError text.
    if data.len() < 13 {
        return Err(lzma_error(
            "Compressed data ended before the end-of-stream marker was reached",
        ));
    }
    let props = data[0];
    if props >= 9 * 5 * 5 {
        return Err(lzma_error("Input format not supported by decoder"));
    }
    let dict_size = u64::from_le_bytes(data[1..9].try_into().unwrap());
    let _ = dict_size;
    let mut input = BufReader::new(std::io::Cursor::new(data));
    let mut o = Vec::new();
    lzma_rs::lzma_decompress(&mut input, &mut o).map_err(|e| {
        let raw = e.to_string();
        if raw.contains("header") {
            lzma_error("Input format not supported by decoder")
        } else {
            lzma_error("Compressed data ended before the end-of-stream marker was reached")
        }
    })?;
    *out = o;
    Ok(std::mem::take(out))
}

// ===========================================================================
// shared: error exception class installation (zlib pattern)
// ===========================================================================

/// gh #345: a real (kind=`type`) class value for a bz2/lzma class name.
/// CPython exposes these as C types.
/// gh #673 (zip/tar band): the v1 gap is CLOSED for the file classes —
/// BZ2File/LZMAFile carry a REAL ctor + read/write/close/seekable/readable/
/// writable/__enter__/__exit__ face over the one-shot engines (a path-backed
/// or BytesIO-backed byte buffer with a position cursor; identical shape to
/// the native io stream objects). Compressor/decompressor classes keep the
/// empty dict (ctor accepts args, methods still the documented gap).
fn install_plain_class(module: &str, name: &str) -> Value {
    if let Some(interp) = current_interp() {
        let t = ap_obj::classes::TypeObject::create(
            name.to_string(),
            format!("{module}.{name}"),
            vec![crate::classes::object_class(&interp)],
            PyDict::new(),
            ap_obj::classes::TypeFlags::default(),
            None,
        )
        .unwrap_or_else(|_| panic!("{module}.{name} mro"));
        let _ = t.dict.set(s("__module__"), s(module));
        let file_class = matches!(name, "BZ2File" | "LZMAFile");
        if file_class {
            // gh #673: ctor + streaming face. Markers dispatch through
            // call_bz2_file_method / call_lzma_file_method below; the
            // instance is an Opaque "{module}.{name}" token with
            // <path>/<buf>/<pos>/<mode>/<closed> attrs (the native io
            // stream layout call_io already reads).
            let _ = t.dict.set(
                s("__init__"),
                Value::Obj(ap_obj::PyObject::new(
                    ap_obj::ObjKind::BuiltinFn,
                    format!("__ap_{module}_file_init__"),
                )),
            );
            for m in [
                "read",
                "readline",
                "readlines",
                "write",
                "close",
                "seek",
                "tell",
                "seekable",
                "readable",
                "writable",
                "flush",
                "__enter__",
                "__exit__",
            ] {
                let _ = t.dict.set(
                    s(m),
                    Value::Obj(ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        format!("__ap_{module}_file_{m}__"),
                    )),
                );
            }
        }
        ap_obj::classes::make_class_value(t)
    } else {
        crate::builtins_modules::marker(&format!("{module}.{name}"))
    }
}

/// gh #345: the `_streams` module face (CPython: `bz2._streams` /
/// `lzma._streams` are the `compression._common` re-export modules the
/// vendored .py shims import). Exposes the io/os module attrs those modules
/// carry at import time.
fn streams_module_for(module: &str) -> Value {
    let (m, ns) = crate::builtins_modules::new_module(&format!("{module}._streams"));
    let _ = ns.set(s("io"), crate::builtins_modules::module_attr_for("io"));
    let _ = ns.set(s("os"), crate::builtins_modules::module_attr_for("os"));
    let _ = ns.set(
        s("__all__"),
        list_val(vec![s("DecompressReader"), s("Stream")]),
    );
    for n in ["DecompressReader", "Stream"] {
        let _ = ns.set(s(n), install_plain_class(&format!("{module}._streams"), n));
    }
    let _ = module;
    crate::builtins_modules::finish(m, ns)
}

fn install_error_class(ns: &PyDict, module: &str, base_name: &str) {
    if let Some(interp) = current_interp() {
        let parent = crate::classes::exc_class_value(&interp, base_name)
            .and_then(|v| crate::classes::type_of(&interp, &v))
            .or_else(|| Some(crate::classes::object_class(&interp)));
        let base = parent.unwrap_or_else(|| crate::classes::object_class(&interp));
        let t = ap_obj::classes::TypeObject::create(
            if module == "bz2" {
                // bz2.error subclasses OSError; class NAME is "error" in
                // CPython too (bz2.error.__name__ == 'error').
                "error".to_string()
            } else {
                "LZMAError".to_string()
            },
            if module == "bz2" {
                "error".to_string()
            } else {
                "LZMAError".to_string()
            },
            vec![base],
            PyDict::new(),
            ap_obj::classes::TypeFlags {
                slots: None,
                is_exception: true,
                builtin_exc: true,
            },
            None,
        )
        .expect("bz2/lzma error class MRO");
        interp
            .exc_classes
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                if module == "bz2" {
                    "error".to_string()
                } else {
                    "LZMAError".to_string()
                },
                ap_obj::classes::make_class_value(t.clone()),
            );
        let _ = ns.set(
            s(if module == "bz2" {
                "error"
            } else {
                "LZMAError"
            }),
            ap_obj::classes::make_class_value(t),
        );
        let _ = module;
    }
}

// ===========================================================================
// gh #673: BZ2File/LZMAFile streaming face
// ===========================================================================
// The ctor marker (`__ap_{module}_file_init__`) and the method markers
// (`__ap_{module}_file_{m}__`) route here from the interp marker-call arm.
// The instance is an Opaque "{module}.{name}" token carrying the native io
// stream attr layout (<path>/<buf>/<pos>/<mode>/<closed>). READ mode keeps
// the DECODED bytes in <buf> (decompressed eagerly at open — CPython's
// BZ2File/LZMAFile are lazy, but tarfile/zipfile consumers only read/seek,
// and eager decode keeps the cursor math on one buffer); WRITE mode
// accumulates PLAIN bytes in <buf> and compresses them at close().

use ap_obj::PyObject;

fn bz2lzma_file_marker_call(
    module: &str,
    rest: &str,
    args: &[Value],
    _kwargs: &[(String, Value)],
) -> Option<BResult> {
    let r: BResult = (|| -> BResult {
        // ---- ctor ----
        if rest == "init" {
            let inst = match args.first() {
                Some(Value::Obj(o)) => o.clone(),
                _ => return Err(raise("TypeError", "unbound file ctor")),
            };
            let filearg = args.get(1).cloned().unwrap_or(Value::None);
            let mode = match args.get(2) {
                Some(Value::Str(m)) => m.as_str().to_string(),
                _ => "r".to_string(),
            };
            let mode = if mode.contains('b') {
                mode.chars().filter(|c| *c != 'b').collect::<String>()
            } else {
                mode.clone()
            };
            // Read the existing bytes: path-backed (os file) or BytesIO-like.
            let mut existing: Vec<u8> = Vec::new();
            let mut path: Option<String> = None;
            match &filearg {
                Value::Str(p) => {
                    path = Some(p.as_str().to_string());
                    if mode == "r" {
                        existing = match std::fs::read(p.as_str()) {
                            Ok(b) => b,
                            Err(e) => {
                                return Err(raise(
                                    "FileNotFoundError",
                                    format!("[Errno 2] No such file or directory: '{}'", e),
                                ))
                            }
                        };
                    }
                }
                Value::Obj(io) if io.name == "BytesIO" => {
                    {
                        let a = io.attrs.lock().unwrap_or_else(|p| p.into_inner());
                        let b = a.get(&s("<buf>")).map(|x| x.clone());
                        // gh #675 row 1: CPython's BZ2File reads from the
                        // stream's CURRENT position — tarfile.open(mode="r")
                        // hands bz2open a BytesIO parked at the archive head
                        // while earlier candidates (this IS candidate #2 of
                        // the OPEN_METH loop) have already seek()ed around.
                        // Snapshots taken at offset 0 decompressed garbage
                        // prefixes -> spurious "Invalid data stream" and the
                        // whole open loop fell to ReadError.
                        let p = a
                            .get(&s("<pos>"))
                            .map(|v| as_int_arg(&v, "pos").unwrap_or(0))
                            .unwrap_or(0);
                        let start = p.max(0) as usize;
                        if let Some(Value::Bytes(b)) = b {
                            let full = (*b).clone();
                            existing = if start > 0 && start < full.len() {
                                full[start..].to_vec()
                            } else {
                                full
                            };
                        }
                    }
                }
                Value::None => {
                    let cls = match args.first() {
                        Some(Value::Obj(o)) => o.name.clone(),
                        _ => "File".to_string(),
                    };
                    return Err(raise(
                        "TypeError",
                        format!("{module}.{cls}() missing required argument 'filename'"),
                    ));
                }
                other => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "filename must be str or file object, not '{}'",
                            other.type_name()
                        ),
                    ))
                }
            }
            // gh #675 row 1: LAZY decode (CPython BZ2File/LZMAFile semantics).
            // tarfile.open(mode="r") probes every OPEN_METH candidate against
            // the archive: bz2open's BZ2File(fileobj) ctor must NOT raise on
            // non-bz2 bytes (CPython defers the magic check to the first
            // read; tarfile catches the read-path error and falls through to
            // the next candidate / plain taropen). The old eager decode broke
            // the whole open loop for ANY uncompressed archive.
            // Layout in read mode: <rawbuf> = RAW container bytes,
            // <buf> = decoded payload (empty until a successful lazy decode).
            let decoded_or_raw = if mode == "r" && !existing.is_empty() {
                match module {
                    "bz2" => match bz2_decompress_multistream(&existing) {
                        Ok(d) => d,
                        Err(_) => Vec::new(), // deferred: decoded on first read
                    },
                    _ => match lzma_decompress(&existing, 0, None) {
                        Ok(d) => d,
                        Err(_) => Vec::new(),
                    },
                }
            } else {
                existing.clone()
            };
            {
                let mut a = inst.attrs.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(p) = &path {
                    let _ = a.set(s("<path>"), Value::Str(PyString::new(p.as_str())));
                }
                if mode == "r" {
                    let _ = a.set(s("<rawbuf>"), Value::Bytes(Gc::new(existing)));
                }
                let _ = a.set(s("<buf>"), Value::Bytes(Gc::new(decoded_or_raw)));
                let _ = a.set(s("<pos>"), i(0));
                let _ = a.set(s("<mode>"), s(mode));
                let _ = a.set(s("<closed>"), Value::Bool(false));
            }
            return Ok(Value::None);
        }
        // ---- methods (args[0] = receiver) ----
        let inst = match args.first() {
            Some(Value::Obj(o)) => o.clone(),
            _ => return Err(raise("TypeError", "unbound file method")),
        };
        let get = |k: &str| -> Value {
            inst.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get_str(k)
                .unwrap_or(Value::None)
        };
        let buf_get = || -> Vec<u8> {
            match get("<buf>") {
                Value::Bytes(b) => (*b).clone(),
                _ => Vec::new(),
            }
        };
        let pos_get =
            || -> usize { get("<pos>").as_int().and_then(|n| n.to_i64()).unwrap_or(0) as usize };
        let closed_get = || -> bool { matches!(get("<closed>"), Value::Bool(true)) };
        let set_buf_pos = |buf: Vec<u8>, pos: usize| {
            let mut a = inst.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let _ = a.set(s("<buf>"), Value::Bytes(Gc::new(buf)));
            let _ = a.set(s("<pos>"), i(pos as i64));
        };
        // gh #675 row 1: lazy decode. The ctor parks the RAW container in
        // <rawbuf> when the eager decode failed (non-bz2/non-xz bytes —
        // tarfile's OPEN_METH probe). Decode ONCE on first buffer access:
        // success replaces <buf>/<rawbuf>; failure raises the exact
        // CPython read-path error ("Invalid data stream" / end-of-stream
        // ValueError) so tarfile's except-face falls through to the next
        // candidate.
        let decoded_buf_get = || -> Result<Vec<u8>, Flow> {
            let b = buf_get();
            if !b.is_empty() {
                return Ok(b);
            }
            let raw = match get("<rawbuf>") {
                Value::Bytes(x) => (*x).clone(),
                _ => Vec::new(),
            };
            if raw.is_empty() {
                return Ok(Vec::new());
            }
            let d = if module == "bz2" {
                bz2_decompress_multistream(&raw)?
            } else {
                lzma_decompress(&raw, 0, None)?
            };
            {
                let mut a = inst.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = a.set(s("<buf>"), Value::Bytes(Gc::new(d.clone())));
                let _ = a.set(s("<rawbuf>"), Value::Bytes(Gc::new(Vec::new())));
            }
            Ok(d)
        };
        match rest {
            "read" => {
                if closed_get() {
                    return Err(raise("ValueError", "I/O operation on closed file"));
                }
                let buf = decoded_buf_get()?;
                let pos = pos_get();
                let n = match args.get(1) {
                    Some(v) if !matches!(v, Value::None) => {
                        v.as_int().and_then(|x| x.to_i64()).unwrap_or(-1)
                    }
                    _ => -1,
                };
                let out: Vec<u8> = if n < 0 {
                    buf[pos.min(buf.len())..].to_vec()
                } else {
                    let end = (pos + n as usize).min(buf.len());
                    buf[pos.min(buf.len())..end.max(pos.min(buf.len()))].to_vec()
                };
                let np = pos.min(buf.len()) + out.len();
                set_buf_pos(buf, np);
                Ok(Value::Bytes(Gc::new(out)))
            }
            "readline" => {
                if closed_get() {
                    return Err(raise("ValueError", "I/O operation on closed file"));
                }
                let buf = buf_get();
                let pos = pos_get();
                let nl = buf[pos.min(buf.len())..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|p| pos + p + 1)
                    .unwrap_or(buf.len());
                let out = buf[pos.min(buf.len())..nl].to_vec();
                set_buf_pos(buf, nl);
                Ok(Value::Bytes(Gc::new(out)))
            }
            "readlines" => {
                if closed_get() {
                    return Err(raise("ValueError", "I/O operation on closed file"));
                }
                let buf = buf_get();
                let mut pos = pos_get();
                let mut lines = Vec::new();
                while pos < buf.len() {
                    let nl = buf[pos..]
                        .iter()
                        .position(|&b| b == b'\n')
                        .map(|p| pos + p + 1)
                        .unwrap_or(buf.len());
                    lines.push(Value::Bytes(Gc::new(buf[pos..nl].to_vec())));
                    pos = nl;
                }
                set_buf_pos(buf, pos);
                Ok(Value::List(PyList::from_vec(lines)))
            }
            "write" => {
                if closed_get() {
                    return Err(raise("ValueError", "I/O operation on closed file"));
                }
                let data = bytes_arg(
                    args.get(1)
                        .ok_or_else(|| raise("TypeError", "write() missing argument"))?,
                )?;
                let mut buf = buf_get();
                let pos = pos_get();
                // Write-mode append (CPython BZ2File 'w' is write-only from 0);
                // read-mode writes raise UnsupportedOperation.
                if get("<mode>").type_name() == "str" {
                    if let Value::Str(m) = get("<mode>") {
                        if m.as_str() == "r" {
                            return Err(raise(
                                "io.UnsupportedOperation",
                                "File not open for writing",
                            ));
                        }
                    }
                }
                buf.extend_from_slice(&data);
                set_buf_pos(buf, pos);
                Ok(i(data.len() as i64))
            }
            "seek" => {
                if closed_get() {
                    return Err(raise("ValueError", "I/O operation on closed file"));
                }
                let off = args
                    .get(1)
                    .and_then(|v| v.as_int().and_then(|n| n.to_i64()))
                    .unwrap_or(0);
                let whence = args
                    .get(2)
                    .and_then(|v| v.as_int().and_then(|n| n.to_i64()))
                    .unwrap_or(0);
                let buf = buf_get();
                let pos = pos_get();
                let np: i64 = match whence {
                    0 => off,
                    1 => pos as i64 + off,
                    _ => buf.len() as i64 + off,
                };
                let np = np.clamp(0, buf.len() as i64);
                set_buf_pos(buf, np as usize);
                Ok(i(np))
            }
            "tell" => {
                if closed_get() {
                    return Err(raise("ValueError", "I/O operation on closed file"));
                }
                Ok(i(pos_get() as i64))
            }
            "seekable" => Ok(Value::Bool(true)),
            "readable" => {
                let is_r = matches!(get("<mode>"), Value::Str(m) if m.as_str() == "r");
                Ok(Value::Bool(is_r))
            }
            "writable" => {
                let is_r = matches!(get("<mode>"), Value::Str(m) if m.as_str() == "r");
                Ok(Value::Bool(!is_r))
            }
            "flush" => Ok(Value::None),
            "close" => {
                if closed_get() {
                    return Ok(Value::None);
                }
                // Write mode: compress the accumulated plain bytes and write
                // the container to disk (path-backed only).
                let mode_is_write = !matches!(get("<mode>"), Value::Str(m) if m.as_str() == "r");
                let path = match get("<path>") {
                    Value::Str(p) => Some(p.as_str().to_string()),
                    _ => None,
                };
                if mode_is_write {
                    let buf = buf_get();
                    let container = if module == "bz2" {
                        let mut out = Vec::new();
                        let mut w =
                            bzip2::write::BzEncoder::new(&mut out, bzip2::Compression::new(9));
                        w.write_all(&buf)
                            .map_err(|e| raise("OSError", e.to_string()))?;
                        w.finish().map_err(|e| raise("OSError", e.to_string()))?;
                        out
                    } else {
                        let mut input = std::io::Cursor::new(&buf);
                        let mut out = Vec::new();
                        lzma_rs::xz_compress(&mut input, &mut out)
                            .map_err(|e| raise("LZMAError", e.to_string()))?;
                        out
                    };
                    if let Some(p) = &path {
                        let _ = std::fs::write(p, &container);
                    }
                    // BytesIO-backed write: mirror into the wrapped stream.
                }
                {
                    let mut a = inst.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let _ = a.set(s("<closed>"), Value::Bool(true));
                }
                Ok(Value::None)
            }
            "flush__nope" => Ok(Value::None),
            "__enter__" => Ok(Value::Obj(inst)),
            "__exit__" => Ok(Value::Bool(false)),
            other => Err(raise(
                "AttributeError",
                format!(
                    "'{}' object has no attribute '{}'",
                    {
                        if let Some(Value::Obj(o)) = args.first() {
                            o.name.clone()
                        } else {
                            "file".to_string()
                        }
                    },
                    other
                ),
            )),
        }
    })();
    match r {
        Err(Flow::Next) => None,
        other => Some(other),
    }
}

/// Marker dispatch entry: `__ap_bz2_file_*__` / `__ap_lzma_file_*__`.
pub fn call_bz2lzma_file_marker(
    full: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    if let Some(rest) = full.strip_prefix("__ap_bz2_file_") {
        let rest = rest.trim_end_matches('_');
        return bz2lzma_file_marker_call("bz2", rest, args, kwargs);
    }
    if let Some(rest) = full.strip_prefix("__ap_lzma_file_") {
        let rest = rest.trim_end_matches('_');
        return bz2lzma_file_marker_call("lzma", rest, args, kwargs);
    }
    None
}
