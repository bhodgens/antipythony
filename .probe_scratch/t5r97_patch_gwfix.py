import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/state.rs")
s = open(p).read()

a = """    let cell = base + crate::numpy_image::common_cache() + 0x9c8;"""
r = """    // DISASM CORRECTION (this round): the adrp/ldr pair gives the dict
    // cell AT base+0x32c9c8 — the common_cache static itself — not at
    // +0x9c8 from it (adrp x8,600 => 0x32c000; ldr x0,[x8,#0x9c8] =>
    // 0x32c9c8). The oracle census confirmed: [base+0x32c9c8] holds the
    // live dict pointer.
    let cell = base + crate::numpy_image::common_cache();"""
assert a in s
s = s.replace(a, r, 1)
open(p, "w").write(s)
print("gptd_dict_word cell fixed")
