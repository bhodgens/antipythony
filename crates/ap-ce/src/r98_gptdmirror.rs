//! gh #600 R98 — THE GPTD REGISTRATION MIRROR (the R92 rule shape,
//! applied to the __global_pytype_to_type_dict rows).
//!
//! Census ground truth (stock 2.4.3 venv .so 700142ac, this round's
//! disasm first-hand + the oracle ctypes census):
//! - numpy's MapPyTypeToDType (@0xd44e0) registers EVERY type->dtype
//!   row through ONE store: `PyDict_SetItem([gptd], type, meta)` at
//!   its tail @0xd45e0 — served by OUR PyDict_SetItem export.
//! - The oracle dict's rows: key = the scalar TYPE (np.object_,
//!   np.float32, int, float, ...), value = the family _DTypeMeta
//!   (numpy.dtypes.ObjectDType, ...). NO row is meta-keyed.
//! - THE WALL-MOMENT MISS (R97 census, reproduced r98_off1): the dot
//!   band's fallback lookup asks with key = a HALF-APPLIED WRAP
//!   PRODUCT dtypemeta whose scalar_type word (+0x3b8) = base+
//!   0x2f91a8 = PyObjectArrType_Type = numpy.object_ (nm-verified).
//!   On a real image that obj's ob_type IS numpy.object_ (the OBJECT
//!   arrtype static), so the SAME walk code hits the registered row
//!   `<numpy.object_> -> <ObjectDType meta>` — a HIT our served dict
//!   can never have (the wrap product is not a dict key anywhere).
//!
//! THE FACE (APX_CE_R98_GPTDMIRROR, default-OFF; the R92 RULE):
//! when the gptd-dict registration crosses OUR PyDict_SetItem /
//! pydict_setitem_served seams (mp == the gptd dict word), MIRROR the
//! row — probe-before-STORE (read-back idempotence + writability
//! probe), never-clobber (only when the mirrored key word is absent),
//! NO synthesis, NO answers. Additionally (the census-named second
//! half, APX_CE_R98_OBTYPE): when a MISS key's shape matches the wrap
//! product EXACTLY (ob_type == base+dtypemeta_type AND word0 inside
//! [discover, discover+0x200) AND +0x3b8 = an in-image static), the
//! lookup serves the registered row FOR THE STATIC the product wraps
//! — the read numpy itself performs on a healthy image (its ob_type
//! read lands on the wrapped static). This is a MIRROR-SHAPE lookup
//! (the row value is numpy's own registered product), never an
//! unwired answer (the DNR-21 hazard class: the answer here is the
//! FULLY REGISTERED meta numpy itself put in the dict, not a raw
//! static or the raw key).
use crate::state::numpy_image_base;

/// The registration mirror: called from BOTH SetItem seams when
/// `mp == gptd_dict_word()` (the gptd dict is the receiver). `key` is
/// the scalar-type static, `item` the registered meta — numpy's own
/// row. Stores the ORIGINAL addresses in the gptd foreign-value
/// registry so the GetItemRef hit path answers numpy's own blocks
/// (the identity-preserving dict contract, the R23/R86 shape).
pub fn mirror_gptd_registration(mp: usize, key: usize, item: usize) {
    if std::env::var_os("APX_CE_R98_GPTDMIRROR").is_none() {
        return;
    }
    if mp == 0 || key <= 0x10000 || item <= 0x10000 {
        return;
    }
    if mp != crate::state::gptd_dict_word() {
        return;
    }
    let trace = std::env::var_os("APX_CE_R98_TRACE").is_some();
    crate::state_r98_gptdmirror::gptd_mirror_register(key, item, trace);
}

/// The wall-moment lookup helper: called from the GetItemRef MISS arm
/// when the key carries the census wrap-product shape. Returns the
/// registered row address (numpy's own) for the scalar-type static the
/// product wraps, or 0 when no mirrored row exists (caller answers
/// 0/decline as before — NEVER an unwired product, DNR-21).
pub fn gptd_lookup_for_wrap_product(key: usize) -> usize {
    if std::env::var_os("APX_CE_R98_GPTDMIRROR").is_none() {
        return 0;
    }
    let base = numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 || key <= 0x10000 {
        return 0;
    }
    // SAFETY: pointer-shape-gated reads only (campaign posture).
    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
    let kot = unsafe { std::ptr::read_unaligned((key + 0x8) as *const usize) };
    let kb8 = unsafe { std::ptr::read_unaligned((key + 0x3b8) as *const usize) };
    // The census-exact wrap-product shape (R97/r98_off1 bytes):
    // word0 = base+discover+delta (inside the discover fn body — the
    // R79/R80 wrong-class product), ob_type = the DTypeMeta type
    // static, scalar_type = an in-image band static.
    let disc = crate::numpy_image::discover();
    if !(kw >= base + disc && kw < base + disc + 0x200) {
        return 0;
    }
    if kot != base + crate::numpy_image::dtype_meta_type() {
        return 0;
    }
    if !(kb8 > base && kb8 < base + 0x400000 && kb8 & 0x7 == 0) {
        return 0;
    }
    crate::state_r98_gptdmirror::gptd_mirror_lookup(kb8)
}
