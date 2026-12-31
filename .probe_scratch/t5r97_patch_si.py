import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# Add SetItem trace on the numpy-resident path (R97-gated): the rearm seam +
# the served dict inserts — census what numpy REGISTERS into the gptd during
# PyInit (MapPyTypeToDType rows).
a = """    let d = match dict_of(mp as CeHandle) {
        Some(d) => d,"""
b = """    // gh #600 R97 — the GPTD-REGISTRATION census (read-only,
    // APX_CE_R97_GPTD): numpy's MapPyTypeToDType registers the scalar-type
    // rows into __global_pytype_to_type_dict through THIS export (the
    // PyDict_SetItem @0xd45e0 tail). Name receiver + key identity per row.
    if std::env::var_os("APX_CE_R97_GPTD").is_some()
        && crate::state::numpy_image_base() > 0x10000
    {
        static SSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if SSEEN.load(std::sync::atomic::Ordering::Relaxed) < 40 {
            SSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
                "[r97] gptd si recv={:#x} gptd={} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );
        }
    }
    let d = match dict_of(mp as CeHandle) {
        Some(d) => d,"""
assert a in s
s = s.replace(a, b, 1)
open(p, "w").write(s)
print("SetItem trace patched")
