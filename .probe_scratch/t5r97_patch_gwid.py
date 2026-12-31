import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# Trace the RECEIVER INSTANCE IDENTITY of gptd-word receivers across si and
# gir rows: print recv addresses for rows where the receiver is served
# layout dicts; and specifically name whether the gptd WORD content changes
# between the registration seam (si) and the walk (gir).
# Cheap: add to both arms a row printing [gptd word] at that instant.
s = s.replace(
"""            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            eprintln!("[r97] gptd gir class served_layout_dict={served}");""",
"""            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            let gw = crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd gir class served_layout_dict={served} gptdword={gw:#x} recv={:#x}",
                mp as usize
            );""", 1)
s = s.replace(
"""            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            eprintln!("[r97] gptd si class served_layout_dict={served}");""",
"""            let served = crate::exports_pyfunc::is_pydict_block(mp as crate::state::CeHandle);
            let gw = crate::state::gptd_dict_word();
            eprintln!(
                "[r97] gptd si class served_layout_dict={served} gptdword={gw:#x} recv={:#x}",
                mp as usize
            );""", 1)
open(p, "w").write(s)
print("gptdword identity rows patched")
