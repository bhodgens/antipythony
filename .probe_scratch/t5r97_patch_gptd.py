import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# 1) GPTD trace in PyDict_GetItemRef (read-only, R97-gated)
a1 = """    *result = std::ptr::null_mut();
    // gh #600 R84 — THE CASTING-DICT LAZY MINT (GetCastingImpl @e5f38 seam):"""
r1 = """    *result = std::ptr::null_mut();
    // gh #600 R97 — THE GPTD-CROSSING CENSUS (read-only, APX_CE_R97_GPTD):
    // _discover_dtype_from_pyobject's FALLBACK band (@0xd4c78-0xd4c90,
    // stock-700142ac disasm first-hand) is
    // PyDict_GetItemRef([base+0x32c9c8] -> +0x9c8, [obj+0x8], &out) —
    // the __global_pytype_to_type_dict accept band for the dot walk.
    // Our import registers the scalar-type rows through MapPyTypeToDType
    // (the R20/R23 common-cache re-arm family). This census names every
    // crossing: receiver, key handle/word/ob_type — with rows where
    // numpy ASKS for a type row our answer (0/-1) IS the decline the
    // dtype-resolution wall rides.
    if std::env::var_os("APX_CE_R97_GPTD").is_some()
        && crate::state::numpy_image_base() > 0x10000
    {
        static GSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if GSEEN.load(std::sync::atomic::Ordering::Relaxed) < 40 {
            GSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let kw = if key.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(key as *const usize) }
            };
            let kot = if key.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((key as usize + 0x8) as *const usize) }
            };
            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd gir recv={:#x} gptd={} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );
        }
    }
    // gh #600 R84 — THE CASTING-DICT LAZY MINT (GetCastingImpl @e5f38 seam):"""
assert a1 in s
s = s.replace(a1, r1, 1)
open(p, "w").write(s)
print("ec GetItemRef trace patched")
