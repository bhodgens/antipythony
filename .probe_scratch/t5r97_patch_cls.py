import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# Extend the gir/si census arms: print the RESULT/insert VERDICT row after
# the served op — for gir: the return code + found handle; for si: the
# return code. Cap rows separately. This tells us whether numpy's gptd
# lookups are served (0/1) or errored (-1).
s = s.replace(
"""            eprintln!(
                "[r97] gptd gir recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );""",
"""            eprintln!(
                "[r97] gptd gir recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );
            // verdict row (printed at the fn's return is impossible here —
            // mark the lookup class by re-reading dict_of's shape)
            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            eprintln!("[r97] gptd gir class served_layout_dict={served}");""", 1)
s = s.replace(
"""            eprintln!(
                "[r97] gptd si recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );""",
"""            eprintln!(
                "[r97] gptd si recv={:#x} gptd={} rw0={rw:#x} rob={rot:#x} key={:#x} kw0={kw:#x} kob={kot:#x}",
                mp as usize, is_gptd, key as usize
            );
            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            eprintln!("[r97] gptd si class served_layout_dict={served}");""", 1)
open(p, "w").write(s)
print("verdict class rows patched")
