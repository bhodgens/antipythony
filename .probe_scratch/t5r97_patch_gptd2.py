import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/state.rs")
s = open(p).read()

# gptd_dict_word() helper: reads [base+common_cache + 0x9c8]
anchor = """pub fn wire_castfn_window(walk_slots: usize) {"""
helper = '''/// gh #600 R97 — the __global_pytype_to_type_dict WORD (the dict pointer
/// cell at [base+common_cache+0x9c8]; the disasm load `ldr x0,[x8,#0x9c8]`
/// with x8 = the common-cache static). The _discover_dtype_from_pyobject
/// fallback band's receiver (the dot walk's dtype-accept dict).
pub fn gptd_dict_word() -> usize {
    let base = numpy_image_base();
    if base <= 0x10000 {
        return 0;
    }
    let cell = base + crate::numpy_image::common_cache() + 0x9c8;
    // SAFETY: pointer-shape-gated reads only (campaign posture).
    let w = unsafe { std::ptr::read_unaligned(cell as *const usize) };
    if w > 0x10000 && w & 0x7 == 0 {
        w
    } else {
        0
    }
}

pub fn wire_castfn_window(walk_slots: usize) {'''
assert anchor in s
s = s.replace(anchor, helper, 1)
open(p, "w").write(s)
print("state.rs gptd_dict_word patched")
