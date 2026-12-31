import os, subprocess
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# Extend BOTH census arms to print the RECEIVER's word0 + ob_type (identity
# class of the receiver dict) — 1 extra line each, cheap.
s = s.replace(
"""            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd gir recv={:#x} gptd={} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );""",
"""            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            let rw = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(mp as *const usize) }
            };
            let rot = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((mp as usize + 0x8) as *const usize) }
            };
            eprintln!(
                "[r97] gptd gir recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );""", 1)
s = s.replace(
"""            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd si recv={:#x} gptd={} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );""",
"""            let is_gptd = (mp as usize) == crate::state::gptd_dict_word();
            let rw = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned(mp as *const usize) }
            };
            let rot = if mp.is_null() {
                0
            } else {
                unsafe { std::ptr::read_unaligned((mp as usize + 0x8) as *const usize) }
            };
            eprintln!(
                "[r97] gptd si recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );""", 1)
open(p, "w").write(s)
print("receiver identity added")
