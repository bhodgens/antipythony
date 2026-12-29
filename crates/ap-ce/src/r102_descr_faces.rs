//! gh #600 R102 — TWO FACES for the descr band.
//!
//! FACE A — THE DESCR-IDENTITY REPR FACE (APX_CE_R102_DESCRREPR, default-OFF).
//! CENSUS (oracle ctypes live + stock 700142ac disasm, first-hand):
//! CPython renders %R on a descr via PyArrayDescr_Type.tp_repr =
//! _arraydescr_repr (@0x1026ec stock): imports "numpy._core._dtype",
//! gets "__repr__", calls it with the descr ('O' fmt); the PYTHON fn
//! builds f"dtype({arg_str})" where arg_str for the 17-band =
//! dtype.name (kind-stem + bits). The descr IDENTITY fields (oracle
//! live census, float32): +0x18 packed bytes 'f','f','=','\0' (kind,
//! type, byteorder, flags) and +0x1c u32 type_num; +0x28 elsize.
//! int32: 'i','i',0,0 tnum 5. OUR render walks +0x18 as a tp_name
//! pointer (a descr is not a type block) -> '<foreign>'.
//! THE FACE: at the foreign-text seam, when the block is descr-shaped
//! (ob_type == base+descr_type_full AND the +0x18 kind byte is a numpy
//! kind char), render the oracle-exact dtype('name') text from numpy's
//! OWN fields (no synthesis — the same mapping _dtype.py performs).
//!
//! FACE B — THE FLOAT-ROW RUNTIME-MIRROR FACE (APX_CE_R102_FLOATROW,
//! default-OFF). CENSUS (live, this round's [r86census] ds60 dump):
//! numpy's OWN runtime InitializeCasts fill WORKS on our image for the
//! band statics — e.g. float32 (band k=12, descr base+0x2f5470) row
//! ds+0x60 = a heap ArrayMethod with +0x38 = base+0xe8e90
//! (_legacy_same_dtype_resolve_descriptors) and +0x40 = base+0xe9194
//! (_get_byteswap_loop) — the right-family numeric copy/byteswap
//! product; the OBJECT rows carry +0x38 = base+0xeb718
//! (_object_to_any_resolve_descriptors). Our WALK/wrap product metas'
//! dt_slots+0x60 rows were seeded by the R99 repair with the OBJECT
//! method (wrong family). THE FACE: mirror numpy's OWN runtime row —
//! when a served meta's ds+0x60 carries the OBJECT-family resolve word
//! while the meta's descr type_num is numeric (<= 0x14), replace it
//! with the band static's runtime product for that type_num (probe-
//! before-STORE, never clobber a right-family row).

use crate::state::numpy_image_base;

/// The Object-family resolve word offset (object_to_any_resolve_descriptors
/// @0xeb718 stock 700142ac) — identifies the wrong-family +0x60 row.
pub const OBJECT_RESOLVE_OFF: usize = 0xeb718;
/// The legacy same-dtype resolve word offset (legacy_same_dtype_resolve_
/// descriptors @0xe8e90) — the right-family numeric row marker.
pub const SAME_DTYPE_RESOLVE_OFF: usize = 0xe8e90;

/// FACE A: is this block a descr whose repr we can render identity-exact?
/// Shape gates only (fault-free pointer-shape reads; the campaign posture).
fn descr_shape(h: usize) -> Option<(u8, u32, u64)> {
    let base = numpy_image_base();
    if base <= 0x10000 || h <= 0x10000 || h & 0x7 != 0 {
        return None;
    }
    // SAFETY: pointer-shape-gated reads only.
    let ob = unsafe { std::ptr::read_unaligned((h + 0x8) as *const usize) };
    if ob != base + crate::numpy_image::descr_type_full() {
        return None;
    }
    let packed = unsafe { std::ptr::read_unaligned((h + 0x18) as *const u32) };
    let kind = (packed & 0xff) as u8;
    // numpy kind chars (numpy/_core/_dtype.py _kind_to_stem keys + 'b','M','m','S','U')
    if !b"buifcmMOSUV".contains(&kind) {
        return None;
    }
    let tnum = unsafe { std::ptr::read_unaligned((h + 0x1c) as *const u32) };
    let elsize = unsafe { std::ptr::read_unaligned((h + 0x28) as *const u64) };
    Some((kind, tnum, elsize))
}

/// FACE A render: the oracle-exact dtype('...') identity text.
/// Ground truth (oracle live): repr(dtype('float32')) == "dtype('float32')",
/// bool -> dtype('bool'), datetime64 -> dtype('datetime64'),
/// <U8 -> dtype('<U8') (flexible: the descr .str form — byteorder prefix
/// + kind char + elsize; the census bytes carry byteorder '=' at +0x1a).
pub fn descr_repr_text(h: usize) -> Option<String> {
    if std::env::var_os("APX_CE_R102_DESCRREPR").is_none() {
        return None;
    }
    let (kind, _tnum, elsize) = descr_shape(h)?;
    let name = match kind {
        b'b' => "bool".to_string(),
        b'u' => format!("uint{}", elsize * 8),
        b'i' => format!("int{}", elsize * 8),
        b'f' => format!("float{}", elsize * 8),
        b'c' => format!("complex{}", elsize * 4),
        b'M' => "datetime64".to_string(),
        b'm' => "timedelta64".to_string(),
        b'O' => "object".to_string(),
        // flexible: the .str form (oracle: dtype('<U8')); the byteorder
        // byte +0x1a carries '=' on native descrs — oracle renders '<U8'
        // with the '<' little-endian prefix regardless (its .str field).
        b'S' => format!("S{}", elsize),
        b'U' => format!("<U{}", elsize / 4),
        b'V' => format!("V{}", elsize),
        _ => return None,
    };
    Some(format!("dtype('{name}')"))
}

/// FACE B: the wrong-family probe — is `p` the Object-family cast method
/// (+0x38 == base+object_to_any_resolve_descriptors)?
fn is_object_family(p: usize) -> bool {
    let base = numpy_image_base();
    if p <= 0x10000 || base <= 0x10000 {
        return false;
    }
    // SAFETY: pointer-shape-gated read.
    let r38 = unsafe { std::ptr::read_unaligned((p + 0x38) as *const usize) };
    r38 == base + OBJECT_RESOLVE_OFF
}

/// FACE B main: mirror the band static's runtime +0x60 row onto `meta`'s
/// dt_slots row when it carries the wrong-family Object method. Called at
/// the same seams as the R99 shortcut repair (the gptd MIRROR-HIT arm).
pub fn mirror_family_cast(meta: usize, trace: bool) {
    if std::env::var_os("APX_CE_R102_FLOATROW").is_none() {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 || meta <= 0x10000 || meta & 0x7 != 0 {
        return;
    }
    // SAFETY: shape-gated reads from here (campaign posture).
    let ds = unsafe { std::ptr::read_unaligned((meta + 0x3c8) as *const usize) };
    if ds <= 0x10000 || ds & 0x7 != 0 {
        return;
    }
    let cur = unsafe { std::ptr::read_unaligned((ds + 0x60) as *const usize) };
    if cur <= 0x10000 || !is_object_family(cur) {
        if trace {
            static DSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if DSEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
                DSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let base0 = numpy_image_base();
                let (r38, r40) = if cur > 0x10000 {
                    (
                        unsafe { std::ptr::read_unaligned((cur + 0x38) as *const usize) },
                        unsafe { std::ptr::read_unaligned((cur + 0x40) as *const usize) },
                    )
                } else {
                    (0, 0)
                };
                eprintln!(
                    "[r102] floatrow decline ds={ds:#x} cur={cur:#x} r38={r38:#x} (r38o={:#x}) r40={r40:#x} (r40o={:#x})",
                    if r38 > base0 { r38 - base0 } else { 0 },
                    if r40 > base0 { r40 - base0 } else { 0 }
                );
            }
        }
        return; // 0 / right-family / unknown — never touch
    }
    // The meta's descr type_num: prefer the meta's own +0x3b0, else the
    // descr the meta serves (the wrap product's +0x3a8 singleton).
    let mut tnum = unsafe { std::ptr::read_unaligned((meta + 0x3b0) as *const u32) };
    if tnum > 0x14 {
        let singleton = unsafe { std::ptr::read_unaligned((meta + 0x3a8) as *const usize) };
        if singleton > base && singleton < base + 0x400000 {
            tnum = unsafe { std::ptr::read_unaligned((singleton + 0x1c) as *const u32) };
        }
    }
    if tnum > 0x14 {
        return; // numeric band only
    }
    // numpy's OWN runtime row: the band static for type_num tnum —
    // base+0x2f4ed0 + 0x78*k where the static's descr carries that tnum
    // (k order == tnum order for the 24-entry band; the R87 census).
    // Walk the band and take the descr whose +0x1c tnum matches.
    let mut src_row = 0usize;
    for k in 0..24usize {
        let d = base + 0x2f4ed0 + 0x78 * k;
        let dt = unsafe { std::ptr::read_unaligned((d + 0x1c) as *const u32) };
        if dt as usize == tnum as usize {
            let dm = unsafe { std::ptr::read_unaligned((d + 0x8) as *const usize) };
            if dm <= 0x10000 || dm & 0x7 != 0 {
                continue;
            }
            let dds = unsafe { std::ptr::read_unaligned((dm + 0x3c8) as *const usize) };
            if dds <= 0x10000 || dds & 0x7 != 0 {
                continue;
            }
            let row = unsafe { std::ptr::read_unaligned((dds + 0x60) as *const usize) };
            if row > 0x10000
                && crate::r99_castmethod::plausible_row_marker(row, SAME_DTYPE_RESOLVE_OFF, base)
            {
                src_row = row;
                break;
            }
        }
    }
    if src_row == 0 {
        return;
    }
    if crate::state::probe_store_u64(ds + 0x60, src_row) && trace {
        static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if SEEN.load(std::sync::atomic::Ordering::Relaxed) < 16 {
            SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "[r102] FLOATROW MIRROR meta={meta:#x} ds={ds:#x} +0x60 {cur:#x} (object-family) -> {src_row:#x} (tnum {tnum:#x} right-family runtime row)"
            );
        }
    }
}
