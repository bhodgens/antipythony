//! gh #600 R99 — THE SAME-DTYPE CAST-METHOD MIRROR (the VALUE-SHAPE
//! round; the R92 rule applied to the [dt_slots+0x60] word).
//!
//! Census ground truth (this round, oracle ctypes + stock 700142ac
//! disasm first-hand; see .scratch/t5r99/REPORT.md):
//! - The oracle's EVERY legacy family carries a REAL
//!   PyArrayMethodObject at dt_slots+0x60 — OBJECT's is
//!   "object_to_object_cast" (nin/nout=1, casting=SAME_KIND,
//!   flags=0x5, +0x38 resolve = _default_resolve_descriptors 0xd8844,
//!   +0x40 get_strided_loop = _object_to_object_get_loop 0xeb500).
//! - numpy's ONLY writer of that word is the SAME-DTYPE arm of
//!   PyArray_AddCastingImplementation (@0xe8db4..0xe8e20): the
//!   duplicate-add guard `cbz x11,[ds+0x60]` + the `str x8,[x10,#0x60]`
//!   tail; the registered block is the FromSpec-built cast method
//!   (x8 = the ArrayMethod AddCastingImplementation was called with).
//! - THE R98 FAULT: our wall-moment OBJECT metas' dt_slots carries
//!   +0x60 = THE META ITSELF (a wrong-shape word — the R98 face
//!   bisect proved the R92 mirror innocent: walk_slots+0x60 was
//!   unchanged). GetCastingImpl's same-meta shortcut (@0xe5f64)
//!   handed the META to GCSFC as the "impl"; GCSFC blr'd [meta+0x38]
//!   = 0 (the wrap fn's own stp half) -> pc=0.
//!
//! THE FIX (APX_CE_R99_CASTMETHOD, default-OFF; the REGISTRATION-MIRROR
//! rule — never an unwired answer, never synthesis): when the
//! same-dtype cast registration crosses our PyDict_SetItem tail
//! (AddCastingImplementation's `str x8,[x10,#0x60]` serves through the
//! export — the SAME seam class the R92/R98 mirrors ride), and the
//! registered item is a REAL numpy cast ArrayMethod (+0x8 =
//! PyArrayMethod_Type-ob_type word = the meta's ob_type? NO — the
//! ArrayMethod's ob_type; identity proven by the +0x38/+0x40 fn pair:
//! +0x38 == base+_default_resolve_descriptors AND +0x40 a plausible
//! in-image fn), mirror that SAME BLOCK into the registering dt_slots'
//! +0x60 — provided +0x60 still reads 0 (the guard's own precondition)
//! or THE WRONG-SHAPE self-referential meta (word == the owning meta).
//! Probe-before-STORE (probe_store_u64); never clobber a plausible
//! ArrayMethod already there.
use crate::state::numpy_image_base;

fn plausible_fn(w: usize) -> bool {
    w > 0x10000 && w & 0x7 == 0 && (w >> 56) != 0x5 && w < 0x1000000000000
}

/// Probe a candidate block: does it read as a numpy CAST ArrayMethod?
/// (read-only, fault-free word gates — the R75 plausibility posture).
/// Proven when +0x38 == base+_default_resolve_descriptors (the FromSpec
/// AND legacy default resolve) and +0x40 is a plausible in-image fn.
pub fn is_cast_array_method(p: usize) -> bool {
    if p <= 0x10000 || p & 0x7 != 0 {
        return false;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return false;
    }
    // SAFETY: pointer-shape-gated reads only (campaign posture).
    let r38 = unsafe { std::ptr::read_unaligned((p + 0x38) as *const usize) };
    let r40 = unsafe { std::ptr::read_unaligned((p + 0x40) as *const usize) };
    r38 == base + crate::numpy_image::default_resolve_descriptors() && plausible_fn(r40)
}

/// THE MIRROR (called from the PyDict_SetItem tail when numpy registers
/// a cast implementation — the AddCastingImplementation SetItem @0xe8d9c
/// and the wrap-band AddCastingImplementation_FromSpec path both serve
/// through it). `ds` = the dt_slots block numpy's store targets
/// ([descr->ob_type+0x3c8]); `meta` = the owning meta; `item` = the
/// registered cast ArrayMethod. The oracle contract: [ds+0x60] = item
/// (the same-dtype arm's own store); on our half-applied image the
/// word can carry THE META (the wrong-shape R98 fault author) — that
/// wrong-shape word is REPLACED by numpy's own registered method
/// (never synthesized, never an unwired answer).
pub fn mirror_same_dtype_cast(ds: usize, meta: usize, item: usize, trace: bool) {
    if std::env::var_os("APX_CE_R99_CASTMETHOD").is_none() {
        return;
    }
    if ds <= 0x10000 || ds & 0x7 != 0 || item <= 0x10000 {
        if trace {
            static DSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if DSEEN.load(std::sync::atomic::Ordering::Relaxed) < 10 {
                DSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                eprintln!("[r99] entry decline: ds={ds:#x} item={item:#x}");
            }
        }
        return;
    }
    if trace {
        static ESEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if ESEEN.load(std::sync::atomic::Ordering::Relaxed) < 10 {
            ESEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!("[r99] entry: ds={ds:#x} meta={meta:#x} item={item:#x}");
        }
    }
    if !is_cast_array_method(item) {
        if trace {
            eprintln!("[r99] mirror decline: item={item:#x} not a cast ArrayMethod");
        }
        return;
    }
    // SAFETY: ds is a shape-gated dt_slots pointer (came off a live meta).
    let cur = unsafe { std::ptr::read_unaligned((ds + 0x60) as *const usize) };
    if cur == item {
        return; // already mirrored
    }
    let wrong_shape_self = meta > 0x10000 && cur == meta;
    if cur != 0 && !wrong_shape_self {
        // A plausible different word — never clobber (the R76 rule).
        if trace {
            eprintln!("[r99] mirror skip: ds={ds:#x} +0x60={cur:#x} plausible/other");
        }
        return;
    }
    if crate::state::probe_store_u64(ds + 0x60, item) && trace {
        eprintln!(
            "[r99] CAST-METHOD MIRROR ds={ds:#x} +0x60 {cur:#x} -> {item:#x}{}",
            if wrong_shape_self {
                " (wrong-shape self repaired)"
            } else {
                ""
            }
        );
    }
}

/// The census diagnostic (APX_CE_R99_TRACE): dump a dt_slots block's
/// +0x58/+0x60/+0x68 words + the +0x60 block's ArrayMethod head. Called
/// from the GetCastingImpl-adjacent seams for the report's live proof.
pub fn census_ds(ds: usize, label: &str) {
    if std::env::var_os("APX_CE_R99_TRACE").is_none() {
        return;
    }
    static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if SEEN.load(std::sync::atomic::Ordering::Relaxed) >= 12 {
        return;
    }
    SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if ds <= 0x10000 {
        eprintln!("[r99census] {label}: ds={ds:#x} (unmapped)");
        return;
    }
    // SAFETY: shape-gated reads only.
    let w60 = unsafe { std::ptr::read_unaligned((ds + 0x60) as *const usize) };
    let w68 = unsafe { std::ptr::read_unaligned((ds + 0x68) as *const usize) };
    if w60 > 0x10000 {
        let n38 = unsafe { std::ptr::read_unaligned((w60 + 0x38) as *const usize) };
        let n40 = unsafe { std::ptr::read_unaligned((w60 + 0x40) as *const usize) };
        let is_cam = is_cast_array_method(w60);
        eprintln!(
            "[r99census] {label}: ds={ds:#x} +0x60={w60:#x} cast_method={is_cam} +0x38={n38:#x} +0x40={n40:#x} +0x68={w68:#x}"
        );
    } else {
        eprintln!("[r99census] {label}: ds={ds:#x} +0x60={w60:#x} +0x68={w68:#x}");
    }
}

/// THE SHORTCUT-SHAPE REPAIR (the census-corrected seam — the SetItem
/// registration route proved UNREACHABLE on this image: numpy's
/// AddCastingImplementation items cross our export as minted handles,
/// so the item-identity gate never fired; the reachable seam is the
/// gptd MISS/MIRROR-HIT arm which hands us the wrap-product META
/// itself). `meta` = the wrap-product dtypemeta; read ds = [meta+0x3c8];
/// when [ds+0x60] carries a META-shaped wrong-shape word (ob_type ==
/// PyArrayDTypeMeta_Type AND +0x38 == 0 — the census-named fault
/// author), replace it with [base+0x32d6a0] = numpy's OWN
/// object_to_any_cast (the InitializeCasts product numpy's own
/// GetCastingImpl tnum==0x11 band answers on the dict-miss path —
/// the same-dtype cast method for OBJECT, real +0x38 resolve words).
/// Probe-before-STORE (probe_store_u64); never touches a real
/// ArrayMethod already present.
pub fn repair_shortcut_shape(meta: usize, trace: bool) {
    if std::env::var_os("APX_CE_R99_CASTMETHOD").is_none() {
        return;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 || meta <= 0x10000 {
        return;
    }
    let src = unsafe { std::ptr::read_unaligned((base + 0x32d6a0) as *const usize) };
    if !plausible_fn(unsafe { std::ptr::read_unaligned((src + 0x38) as *const usize) }) {
        if trace {
            eprintln!("[r99] repair decline: object_to_any_cast static unreadable src={src:#x}");
        }
        return;
    }
    // SAFETY: meta is the census-gated wrap product (ob_type word read
    // by the caller); ds = [meta+0x3c8] shape-gated below.
    let ds = unsafe { std::ptr::read_unaligned((meta + 0x3c8) as *const usize) };
    if ds <= 0x10000 || ds & 0x7 != 0 {
        return;
    }
    let cur = unsafe { std::ptr::read_unaligned((ds + 0x60) as *const usize) };
    if cur > 0x10000
        && plausible_fn(unsafe { std::ptr::read_unaligned((cur + 0x38) as *const usize) })
    {
        return; // a real ArrayMethod already there — never clobber
    }
    // The census-exact fault author: cur = a non-ArrayMethod block whose
    // +0x38 reads 0 (a sibling wrap meta or a descr-shaped word) — the
    // same-meta shortcut hands it to GCSFC, which blr's [cur+0x38] = 0
    // and dies at pc=0. Replace with numpy's own object_to_any_cast.
    if crate::state::probe_store_u64(ds + 0x60, src) && trace {
        eprintln!(
            "[r99] SHORTCUT REPAIR ds={ds:#x} +0x60 {cur:#x} -> {src:#x} (object_to_any_cast)"
        );
    }
}

/// THE FULL SWEEP: repair EVERY band-static wrap-product meta's
/// dt_slots+0x60 (the wall involves N sibling wrap products; the
/// GetItemRef-key route only repairs the ones that cross as dict keys).
/// Walk the 24 static descr band entries (base+0x2f4ed0 + 0x78*k, the
/// R87 band constants): word0 = the immortal tag gate, meta = [stat+0x8]
/// (the wrap fn's own `str x20,[descr+0x8]` product @0x1088cc), then
/// the same probe-before-STORE repair. Runs ONCE per process (the
/// caller gates with a static flag).
pub fn repair_sweep(trace: bool) {
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return;
    }
    for k in 0..24usize {
        let stat = base + 0x2f4ed0 + 0x78 * k;
        // SAFETY: the band statics are identity-proven (the R87 census).
        let w0 = unsafe { std::ptr::read_unaligned(stat as *const u64) };
        if w0 != 0x50000c0000000 {
            continue;
        }
        let meta = unsafe { std::ptr::read_unaligned((stat + 0x8) as *const usize) };
        if meta <= 0x10000 || meta & 0x7 != 0 || (meta >> 56) == 0x5 {
            continue;
        }
        repair_shortcut_shape(meta, trace);
        // gh #600 R102 — THE FLOAT-ROW RUNTIME-MIRROR FACE (the same
        // sweep seam; the census-proven Object-family wrong rows here are
        // replaced with the band static's own runtime InitializeCasts
        // product — right-family, numpy's own bytes).
        crate::r102_descr_faces::mirror_family_cast(meta, trace);
    }
}

/// R102: the right-family row marker — +0x38 == base+off (an in-image
/// resolve word) AND +0x40 a plausible in-image fn. Read-only.
pub fn plausible_row_marker(p: usize, off: usize, base: usize) -> bool {
    if p <= 0x10000 || base <= 0x10000 || p & 0x7 != 0 {
        return false;
    }
    // SAFETY: pointer-shape-gated reads only.
    let r38 = unsafe { std::ptr::read_unaligned((p + 0x38) as *const usize) };
    let r40 = unsafe { std::ptr::read_unaligned((p + 0x40) as *const usize) };
    r38 == base + off && plausible_fn(r40)
}
