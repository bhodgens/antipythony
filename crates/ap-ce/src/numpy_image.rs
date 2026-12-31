//! gh #448 — PER-IMAGE numpy `_multiarray_umath` offset re-derivation.
//!
//! ROOT CAUSE (class A, homebrew numpy 2.4.6 sha e664840d): every descr-band
//! word offset in this campaign was derived ONCE against the venv numpy 2.4.3
//! image (sha 700142ac). The homebrew 2.4.6 build carries the SAME symbols at
//! SHIFTED addresses (data statics +8, text fns +0x42c/+0x43c), so the
//! hardcoded `base + 0x2f5218`-style constants read the WRONG statics: on 2.4.6
//! `[base+0x2f5218 + 0x3c8]` lands on CFLOAT_Descr's word0 = the static-immortal
//! TAG `0x50000c0000000`, which the R23 gate passes as a heap block (aligned,
//! out-of-image), and the `[{tag}+0x38]` read SIGSEGV'd at
//! 0x50000c0000038 — the faulting frame `seed_cast_info_loop_slot`.
//! Class B (venv SIGBUS `discover_descriptor_from_pylong` at +0xd106f) is the
//! same family: the R13-era repair gates hardcode that image's function entry
//! and mid-label window as constants.
//!
//! THE FACE (campaign precedent: R44 pointer-shape gate BEFORE any deref,
//! R21 live re-derivation discipline): at the dlopen seam we know the .so
//! PATH and the slide BASE. Parse the Mach-O LC_SYMTAB from the file (pure
//! std; symtab/stroff are file offsets, NOT mapped into memory) and re-derive
//! every word offset by SYMBOL NAME, live, per image. When a symbol is absent
//! or the file is unreadable, every accessor falls back to the 2.4.3-verified
//! constant (the proven posture for that image) so behavior there is
//! bit-identical to before this module existed.
//!
//! Layout ground truth (both images): a dylib's preferred first-segment
//! vmaddr is 0, so for symbol value v (a vmaddr) the LIVE address is
//! `base + v`. nlist_64 entries are 16 bytes; LC_SYMTAB carries
//! symoff/nsyms/stroff/strsize.

use std::sync::OnceLock;

/// The 2.4.3 (venv) verified constants — the fallback posture.
pub const V243_LONG_DESCR: usize = 0x2f5218;
pub const V243_PYLONG_ARRTYPE: usize = 0x2f9828;
pub const V243_DTYPEMETA_TYPE: usize = 0x302468;
pub const V243_DESCR_TYPE_FULL: usize = 0x301510;
pub const V243_WRAP_PROTO: usize = 0x302080;
pub const V243_PYLONG_SLOTS: usize = 0x2ffd78;
pub const V243_COMMON_CACHE: usize = 0x32c9c8;
pub const V243_DISCOVER: usize = 0xd1038;
pub const V243_OBJECT_ARRTYPE_CALL: usize = 0x8c4b8;
/// The OBJECT DType's getitem (dt_slots+0x118; nm-verified on 700142ac).
pub const V243_OBJECT_GETITEM: usize = 0x17ea4;
/// The float32-family dt_slots +0x8 is_known_scalar_type (R97 census:
/// dladdr-named on the live 700142ac image; the shared
/// python-builtins band fn — the walk-slots shell's +0x8 wire source).
pub const V243_BUILTINS_IS_KNOWN_SCALAR_TYPE: usize = 0x1084c0;
/// The signed-integers family dt_slots +0x8 (int8/int64; the subtype-walk
/// band fn). The census pairs this with the builtins fn — the shell
/// carries BOTH (the probe CALLS the +0x8 word; numpy's own families
/// differ per band).
pub const V243_SIGNED_IS_KNOWN_SCALAR_TYPE: usize = 0x108df0;
/// gh #600 R99 census (stock .so nm first-hand): the shared cast-impl
/// resolve_descriptors — the FromSpec default AND the legacy
/// same-dtype cast products carry it at ArrayMethod+0x38. The R99
/// block-identity probe pairs this with the +0x40 fn to prove a
/// candidate ArrayMethod is a numpy-built CAST method before mirroring.
pub const V243_DEFAULT_RESOLVE_DESCRIPTORS: usize = 0xd8844;
/// gh #600 R129 census (oracle ctypes + nm first-hand, both images): the
/// legacy numeric dt_slots +0x10 (default_descr) fn — the fn
/// _PyArray_CastDescrToDType tail-calls through. Oracle int64 meta
/// dt_slots+0x10 dladdr-named `_nonparametric_default_descr`; the stock
/// 2.4.3 image carries the same fn at 0x108b38 (nm 700142ac first-hand).
pub const V243_NONPARAMETRIC_DEFAULT_DESCR: usize = 0x108b38;
/// The OBJECT DType's legacy setitem (nm-verified on 700142ac).
/// R96 CENSUS CORRECTION (oracle ctypes first-hand, 2026-12-28): numpy
/// 2.4.3's ObjectDType dt_slots carries setitem at **+0x120** =
/// `_OBJECT_legacy_setitem` (0x17ed4), with **+0x110 = 0x0 (unused)** and
/// +0x118 = getitem (0x17ea4 — the R94-verified read). The R96 WIP's
/// "+0x110 = _OBJECT_setitem (0xdc24)" premise is DISPROVED on both
/// counts (0xdc24 is the ndim-1 SETITEM fallback fn, never in dt_slots).
pub const V243_OBJECT_LEGACY_SETITEM: usize = 0x17ed4;
/// gh #600 R97 census (oracle ctypes + dladdr + otool first-hand): the
/// legacy numeric dt_slots +0x8 words carry TWO shared fns —
/// `python_builtins_are_known_scalar_types` (float32/float64/uint8/bool/
/// object) and `signed_integers_is_known_scalar_types` (int8/int64; falls
/// back to PyType_IsSubtype against the LONG ArrType static). The probe
/// site _discover_dtype_from_pyobject @0xd4c2c-0xd4c40 CALLS the word
/// (x0 = the meta arg — UNUSED by both bodies — x1 = [pyobj+0x8] the
/// scalar's ob_type TYPE word; w0 npy_bool nonzero = ACCEPT).
/// The FromSpec_int default +0x38 seed: `_boundarraymethod__simple_strided_call`
/// + 0x2a0 (venv: 0xd81a8+0x2a0 == 0xd8448 — the PyErr_SetString
/// "cannot perform method call with the given dtypes." epilogue return row,
/// R23 disassembly ground truth). The in-function delta is re-proven on the
/// 2.4.6 image by this module's own gate (see `fromspec_default_guard`).
pub const V243_FROMSPEC_GUARD_DELTA: usize = 0x2a0;
pub const V243_BOUND_SIMPLE_STRIDED: usize = 0xd81a8;
/// The walk-band cell table starts __MergedGlobals (descr module's) + 0x168
/// (venv: 0x2f58a8 + 0x168 == 0x2f5a10). 24 cells, stride 8.
pub const V243_MERGED_GLOBALS: usize = 0x2f58a8;
pub const V243_BAND_LO: usize = 0x2f4ec8;
pub const V243_CELL_LO: usize = 0x2f5a10;
pub const V243_CELL_END_PLUS: usize = 0xc0; // band_hi = cell_lo + 0xc0
pub const V243_DISCOVER_EXTENT: usize = 0x78; // R22 lldb symbol size (120)

/// Derived per-image offsets (file vmaddrs; add `numpy_image_base()` for the
/// live address).
pub struct Offsets {
    pub long_descr: usize,
    pub pylong_arrtype: usize,
    pub dtype_meta_type: usize,
    pub descr_type_full: usize,
    pub wrap_proto: usize,
    pub pylong_slots: usize,
    pub common_cache: usize,
    pub discover: usize,
    /// Length of the discover fn (the mid-label repair window) — next text
    /// symbol distance, clamped to [0x40, 0x200]; fallback 0x78.
    pub discover_extent: usize,
    pub object_arrtype_call: usize,
    pub fromspec_guard: usize,
    /// The OBJECT DType's getitem fn (dt_slots+0x118; the any->object
    /// auxdata+0x20 source — the R94 pc=0 wall).
    pub object_getitem: usize,
    /// The OBJECT DType's legacy setitem fn (dt_slots+0x120; the object
    /// cast WRITE path — the R96 face; census-corrected from the WIP's
    /// +0x110/0xdc24 premise, oracle-verified).
    pub object_setitem: usize,
    /// The float32-family dt_slots +0x8 is_known_scalar_type fn (R97).
    pub builtins_is_known_scalar_type: usize,
    /// The signed-integers-family dt_slots +0x8 fn (R97).
    pub signed_is_known_scalar_type: usize,
    /// The shared cast-impl resolve_descriptors (FromSpec + legacy defaults
    /// carry it at ArrayMethod+0x38; the R99 block-identity probe).
    pub default_resolve_descriptors: usize,
    /// The legacy numeric dt_slots +0x10 default_descr fn (R129; the
    /// CastDescr tail-call target).
    pub nonparametric_default_descr: usize,
    /// The cell-table lo (= __MergedGlobals(descr module) + 0x168).
    pub cell_lo: usize,
    /// band_lo = BOOL_Descr - 8.
    pub band_lo: usize,
    /// band_hi = cell_lo + 0xc0.
    pub band_hi: usize,
    /// True when EVERY required symbol resolved in the file (no fallbacks).
    pub complete: bool,
    /// Image fingerprint for the trace line: the LONG_Descr file offset (only
    /// two are known: 0x2f5218 = 2.4.3 family, 0x2f5220 = 2.4.6 family).
    pub fingerprint_long: usize,
}

const DEFAULTS: Offsets = Offsets {
    long_descr: V243_LONG_DESCR,
    pylong_arrtype: V243_PYLONG_ARRTYPE,
    dtype_meta_type: V243_DTYPEMETA_TYPE,
    descr_type_full: V243_DESCR_TYPE_FULL,
    wrap_proto: V243_WRAP_PROTO,
    pylong_slots: V243_PYLONG_SLOTS,
    common_cache: V243_COMMON_CACHE,
    discover: V243_DISCOVER,
    discover_extent: V243_DISCOVER_EXTENT,
    object_arrtype_call: V243_OBJECT_ARRTYPE_CALL,
    object_getitem: V243_OBJECT_GETITEM,
    object_setitem: V243_OBJECT_LEGACY_SETITEM,
    builtins_is_known_scalar_type: V243_BUILTINS_IS_KNOWN_SCALAR_TYPE,
    signed_is_known_scalar_type: V243_SIGNED_IS_KNOWN_SCALAR_TYPE,
    default_resolve_descriptors: V243_DEFAULT_RESOLVE_DESCRIPTORS,
    nonparametric_default_descr: V243_NONPARAMETRIC_DEFAULT_DESCR,
    fromspec_guard: V243_BOUND_SIMPLE_STRIDED + V243_FROMSPEC_GUARD_DELTA,
    cell_lo: V243_CELL_LO,
    band_lo: V243_BAND_LO,
    band_hi: V243_CELL_LO + V243_CELL_END_PLUS,
    complete: false,
    fingerprint_long: V243_LONG_DESCR,
};

static OFFSETS: OnceLock<Offsets> = OnceLock::new();

fn le32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
}
fn le64(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o + 8)
        .map(|s| usize::try_from(u64::from_le_bytes(s.try_into().unwrap())).unwrap_or(usize::MAX))
}

/// Parse the Mach-O symtab of `path` and derive the offsets. Returns None on
/// any structural failure (caller keeps the fallback constants).
fn parse_file(path: &str) -> Option<Offsets> {
    let data = std::fs::read(path).ok()?;
    if le32(&data, 0)? != 0xfeed_facf {
        return None; // not mach-o 64
    }
    let ncmds = le32(&data, 16)? as usize;
    let mut off = 32usize;
    let mut symoff = 0usize;
    let mut nsyms = 0usize;
    let mut stroff = 0usize;
    let mut strsize = 0usize;
    let mut first_vmaddr: Option<usize> = None;
    for _ in 0..ncmds {
        let cmd = le32(&data, off)?;
        let cmdsize = le32(&data, off + 4)? as usize;
        if cmdsize < 8 {
            return None;
        }
        if cmd == 0x2 {
            // LC_SYMTAB: symoff nsyms stroff strsize
            symoff = le32(&data, off + 8)? as usize;
            nsyms = le32(&data, off + 12)? as usize;
            stroff = le32(&data, off + 16)? as usize;
            strsize = le32(&data, off + 20)? as usize;
        } else if cmd == 0x19 {
            // LC_SEGMENT_64: name[16] vmaddr vmsize fileoff filesize
            let vmaddr = le64(&data, off + 24)?;
            if first_vmaddr.is_none() {
                first_vmaddr = Some(vmaddr);
            }
        }
        off += cmdsize;
    }
    if nsyms == 0 || symoff == 0 || stroff == 0 {
        return None;
    }
    let slide = first_vmaddr.unwrap_or(0);
    let str_end = stroff.checked_add(strsize).unwrap_or(0);
    if symoff.checked_add(nsyms.checked_mul(16)?)? > data.len() {
        return None;
    }

    // Collect the wanted symbols + the nearest NEXT text symbol after the
    // discover fn (for the extent window).
    let mut want: [Option<usize>; 16] = [None; 16];
    // names: 0 LONG_Descr 1 PyLongArrType_Type 2 PyArrayDTypeMeta_Type
    //        3 PyArrayDescr_TypeFull 4 wrap prototype 5 pylongdtype_slots
    //        6 __global_pytype_to_type_dict 7 discover 8 object_arrtype_call
    //        9 BOOL_Descr 10 OBJECT_getitem 11 OBJECT_legacy_setitem
    //        12 builtins_is_known_scalar_type 13 signed_is_known_scalar_type
    //        14 default_resolve_descriptors (the R99 block-identity probe)
    //        15 nonparametric_default_descr (the R129 dt_slots+0x10 fn)
    let mut merged_first: Option<usize> = None;
    let mut bound_simple: Option<usize> = None;
    let mut next_text_after_discover: Option<usize> = None;
    let mut discover: Option<usize> = None;
    let mut discover_sect = 0u8;

    for i in 0..nsyms {
        let e = symoff + i * 16;
        let n_strx = le32(&data, e)? as usize;
        if n_strx == 0 || n_strx >= strsize {
            continue;
        }
        // read the name
        let ns = &data[stroff + n_strx..str_end.min(data.len())];
        let name = match ns.iter().position(|&c| c == 0) {
            Some(p) => &ns[..p],
            None => continue,
        };
        let n_type = data.get(e + 4).copied()?;
        // N_STAB (0xe0 set) entries carry no symbol value semantics we want.
        if n_type & 0xe0 != 0 {
            continue;
        }
        let n_sect = data.get(e + 5).copied().unwrap_or(0);
        let value = le64(&data, e + 8)?.wrapping_sub(slide);
        let name = if let Ok(s) = std::str::from_utf8(name) {
            s
        } else {
            continue;
        };
        match name {
            "_LONG_Descr" => want[0] = Some(value),
            "_PyLongArrType_Type" => want[1] = Some(value),
            "_PyArrayDTypeMeta_Type" => want[2] = Some(value),
            "_PyArrayDescr_TypeFull" => want[3] = Some(value),
            "_dtypemeta_wrap_legacy_descriptor.prototype" => want[4] = Some(value),
            "_pylongdtype_slots" => want[5] = Some(value),
            "__global_pytype_to_type_dict" => want[6] = Some(value),
            "_discover_descriptor_from_pylong" => {
                want[7] = Some(value);
                discover = Some(value);
                discover_sect = n_sect;
            }
            "_object_arrtype_call" => want[8] = Some(value),
            "_OBJECT_getitem" => want[10] = Some(value),
            "_OBJECT_legacy_setitem" => want[11] = Some(value),
            "_BOOL_Descr" => want[9] = Some(value),
            "_python_builtins_are_known_scalar_types" => {
                want[12] = Some(value);
            }
            "_signed_integers_is_known_scalar_types" => {
                want[13] = Some(value);
            }
            "_default_resolve_descriptors" => want[14] = Some(value),
            "_nonparametric_default_descr" => want[15] = Some(value),
            "_boundarraymethod__simple_strided_call" => bound_simple = Some(value),
            "__MergedGlobals" => {
                // the descr-module merged-globals is the LOWEST one in the
                // static-descr band (0x2f5.. range on both images).
                if value > 0x2f0000 && value < 0x300000 && merged_first.map_or(true, |m| value < m)
                {
                    merged_first = Some(value);
                }
            }
            _ => {}
        }
        // nearest next text symbol in the SAME section after discover
        // (for the repair-window extent clamp).
        if let Some(d) = discover {
            if n_sect == discover_sect && n_sect != 0 && value > d {
                if next_text_after_discover.map_or(true, |n| value < n) {
                    next_text_after_discover = Some(value);
                }
            }
        }
    }

    let long_descr = want[0]?;
    let complete = want.iter().all(|w| w.is_some());
    let get = |i: usize, fallback: usize| want[i].unwrap_or(fallback);

    let cell_lo = merged_first.map_or(V243_CELL_LO, |m| m + 0x168);
    let discover_entry = get(7, V243_DISCOVER);
    // extent: next-text distance clamped [0x40, 0x200]; fallback 0x78.
    let discover_extent = match next_text_after_discover {
        Some(n) if n > discover_entry => (n - discover_entry).clamp(0x40, 0x200),
        _ => V243_DISCOVER_EXTENT,
    };
    // The guard seed = the shared error epilogue INSIDE simple_strided_call.
    // Only trust the +0x2a0 delta when the symbol resolved (else keep the
    // venv constant pair so the fallback stays the 2.4.3 posture exactly).
    let fromspec_guard = bound_simple
        .map_or(V243_BOUND_SIMPLE_STRIDED + V243_FROMSPEC_GUARD_DELTA, |b| {
            b + V243_FROMSPEC_GUARD_DELTA
        });

    Some(Offsets {
        long_descr,
        pylong_arrtype: get(1, V243_PYLONG_ARRTYPE),
        dtype_meta_type: get(2, V243_DTYPEMETA_TYPE),
        descr_type_full: get(3, V243_DESCR_TYPE_FULL),
        wrap_proto: get(4, V243_WRAP_PROTO),
        pylong_slots: get(5, V243_PYLONG_SLOTS),
        common_cache: get(6, V243_COMMON_CACHE),
        discover: discover_entry,
        discover_extent,
        object_arrtype_call: get(8, V243_OBJECT_ARRTYPE_CALL),
        object_getitem: get(10, V243_OBJECT_GETITEM),
        object_setitem: get(11, V243_OBJECT_LEGACY_SETITEM),
        builtins_is_known_scalar_type: get(12, V243_BUILTINS_IS_KNOWN_SCALAR_TYPE),
        signed_is_known_scalar_type: get(13, V243_SIGNED_IS_KNOWN_SCALAR_TYPE),
        default_resolve_descriptors: get(14, V243_DEFAULT_RESOLVE_DESCRIPTORS),
        nonparametric_default_descr: get(15, V243_NONPARAMETRIC_DEFAULT_DESCR),
        fromspec_guard,
        cell_lo,
        band_lo: want[9].map_or(V243_BAND_LO, |b| b - 8),
        band_hi: cell_lo + V243_CELL_END_PLUS,
        complete,
        fingerprint_long: long_descr,
    })
}

/// Derive and publish the per-image offsets at the dlopen seam. Idempotent
/// (OnceLock — single numpy image per process, the R13 assumption preserved).
/// `trace` prints the derivation so an A/B run names the image family.
pub fn derive_and_set(path: &str, trace: bool) {
    let _ = OFFSETS.set(match parse_file(path) {
        Some(o) => {
            if trace {
                eprintln!(
                    "[npband] offsets derived: long={:#x} arrtype={:#x} typefull={:#x} proto={:#x} slots={:#x} cache={:#x} discover={:#x}(+{:#x}) guard={:#x} cell_lo={:#x} complete={}",
                    o.long_descr, o.pylong_arrtype, o.descr_type_full, o.wrap_proto,
                    o.pylong_slots, o.common_cache, o.discover, o.discover_extent,
                    o.fromspec_guard, o.cell_lo, o.complete
                );
            }
            o
        }
        None => {
            if trace {
                eprintln!("[npband] symtab parse FAILED for {path} — 2.4.3 fallback constants kept");
            }
            Offsets { complete: false, ..DEFAULTS }
        }
    });
}

/// The live per-image offsets (fallback: the 2.4.3-verified constants).
pub fn offs() -> &'static Offsets {
    OFFSETS.get().unwrap_or(&DEFAULTS)
}

// Accessor helpers so call sites read as intent, not hex.
pub fn long_descr() -> usize {
    offs().long_descr
}
pub fn pylong_arrtype() -> usize {
    offs().pylong_arrtype
}
pub fn dtype_meta_type() -> usize {
    offs().dtype_meta_type
}
pub fn descr_type_full() -> usize {
    offs().descr_type_full
}
pub fn wrap_proto() -> usize {
    offs().wrap_proto
}
pub fn pylong_slots() -> usize {
    offs().pylong_slots
}
pub fn common_cache() -> usize {
    offs().common_cache
}
pub fn discover() -> usize {
    offs().discover
}
pub fn discover_extent() -> usize {
    offs().discover_extent
}
pub fn object_arrtype_call() -> usize {
    offs().object_arrtype_call
}
pub fn object_getitem() -> usize {
    offs().object_getitem
}
pub fn object_setitem() -> usize {
    offs().object_setitem
}
pub fn builtins_is_known_scalar_type() -> usize {
    offs().builtins_is_known_scalar_type
}
pub fn signed_is_known_scalar_type() -> usize {
    offs().signed_is_known_scalar_type
}
pub fn default_resolve_descriptors() -> usize {
    offs().default_resolve_descriptors
}

/// gh #600 R129 — the legacy numeric dt_slots +0x10 default_descr fn
/// (the _PyArray_CastDescrToDType tail-call target).
pub fn nonparametric_default_descr() -> usize {
    offs().nonparametric_default_descr
}
pub fn fromspec_guard() -> usize {
    offs().fromspec_guard
}
pub fn cell_lo() -> usize {
    offs().cell_lo
}
pub fn band_lo() -> usize {
    offs().band_lo
}
pub fn band_hi() -> usize {
    offs().band_hi
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parser must reproduce the 2.4.3 constants EXACTLY on the stock venv
    /// image (the campaign's re-derivation-live discipline, pinned).
    #[test]
    fn derives_venv_243_constants() {
        let p = "/Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so";
        let Ok(o) = std::fs::metadata(p).map(|_| ()) else {
            return;
        }; // skip-guard
        let o = parse_file(p).expect("venv 2.4.3 parse");
        assert!(o.complete, "not all symbols resolved");
        assert_eq!(o.long_descr, V243_LONG_DESCR);
        assert_eq!(o.pylong_arrtype, V243_PYLONG_ARRTYPE);
        assert_eq!(o.descr_type_full, V243_DESCR_TYPE_FULL);
        assert_eq!(o.wrap_proto, V243_WRAP_PROTO);
        assert_eq!(o.pylong_slots, V243_PYLONG_SLOTS);
        assert_eq!(o.common_cache, V243_COMMON_CACHE);
        assert_eq!(o.discover, V243_DISCOVER);
        assert_eq!(o.object_arrtype_call, V243_OBJECT_ARRTYPE_CALL);
        assert_eq!(
            o.fromspec_guard,
            V243_BOUND_SIMPLE_STRIDED + V243_FROMSPEC_GUARD_DELTA
        );
        assert_eq!(o.cell_lo, V243_CELL_LO);
        assert_eq!(o.band_lo, V243_BAND_LO);
    }

    /// The homebrew 2.4.6 image must DERIVE shifted offsets (class A's root
    /// cause pin: the crash was reading the 2.4.3 words on the 2.4.6 image).
    #[test]
    fn derives_hb_246_shifted_offsets() {
        let p = "/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so";
        let Ok(()) = std::fs::metadata(p).map(|_| ()) else {
            return;
        }; // skip-guard
        let o = parse_file(p).expect("homebrew 2.4.6 parse");
        assert!(o.complete);
        // nm ground truth (this leaf): LONG 0x2f5220, arrtype 0x2f9830,
        // TypeFull 0x301518, proto 0x302088, slots 0x2ffd80, cache 0x32c9d0,
        // discover 0xd1464, object_arrtype_call 0x8c8e4, merged 0x2f58b0.
        assert_eq!(o.long_descr, 0x2f5220);
        assert_eq!(o.pylong_arrtype, 0x2f9830);
        assert_eq!(o.descr_type_full, 0x301518);
        assert_eq!(o.wrap_proto, 0x302088);
        assert_eq!(o.pylong_slots, 0x2ffd80);
        assert_eq!(o.common_cache, 0x32c9d0);
        assert_eq!(o.discover, 0xd1464);
        assert_eq!(o.object_arrtype_call, 0x8c8e4);
        assert_eq!(o.cell_lo, 0x2f5a18);
    }
}

/// R102 CENSUS (read-only): the live image base for the shim's fmt census.
#[no_mangle]
pub extern "C" fn apx_np_image_base() -> usize {
    crate::state::numpy_image_base()
}

/// R103 CENSUS (read-only): is this handle one of OUR mints (the shim's
/// Cannot-interpret census names who owns the %R arg).
#[no_mangle]
pub extern "C" fn apx_is_minted_probe(h: usize) -> i32 {
    crate::state::is_minted(h as crate::state::CeHandle) as i32
}
