import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# The receiver identity decode: rob=0x107382498 (the same type word on every
# receiver). Print the KEY's tp_name probe... too risky; instead print the
# KEY word w0 fully and the RECEIVER's dict-shape words (PyDict_VERSION
# tag?). The classifier: dict_of ALREADY DECIDED — trace its verdict by
# printing whether dict_of hit the LAYOUT dict face. Add to BOTH arms after
# the dict_of decision... simplest: in the gir arm after `let Some(d) =
# dict_of(...)`, on the None branch print the decline row.
a = """    let Some(d) = dict_of(mp as CeHandle) else {
        // gh #600 R88 — the receiver word is unwired/garbage on the
        // half-applied image ([meta+0x3c8] = 0 mid-exec): seed the meta's
        // dt_slots word from the KEY (the to-leg dtype meta) and retry.
        let hd = crate::state::r88_lazy_meta_cast_dict(key as usize);
        if hd > 0x10000 {
            return PyDict_GetItemRef(hd as PyObjPtr, key, result);
        }
        bad_internal("Objects/dictobject.c:2468");
        return -1;
    };"""
b = """    let Some(d) = dict_of(mp as CeHandle) else {
        // gh #600 R97 — the GPTD-DECLINE census row: the receiver never
        // classified as OUR dict — the op is answered -1 (error) unless
        // the r88 mint claims the key. THIS IS THE DTYPE-RESOLUTION
        // DECLINE when the receiver is the gptd image static.
        if std::env::var_os("APX_CE_R97_GPTD").is_some()
            && crate::state::numpy_image_base() > 0x10000
        {
            static DSEEN: std::sync::atomic::AtomicUsize =
                std::sync::atomic::AtomicUsize::new(0);
            if DSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                DSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                eprintln!(
                    "[r97] gptd gir DECLINE recv={:#x} key={:#x} — dict_of miss",
                    mp as usize,
                    key as usize
                );
            }
        }
        // gh #600 R88 — the receiver word is unwired/garbage on the
        // half-applied image ([meta+0x3c8] = 0 mid-exec): seed the meta's
        // dt_slots word from the KEY (the to-leg dtype meta) and retry.
        let hd = crate::state::r88_lazy_meta_cast_dict(key as usize);
        if hd > 0x10000 {
            return PyDict_GetItemRef(hd as PyObjPtr, key, result);
        }
        bad_internal("Objects/dictobject.c:2468");
        return -1;
    };"""
assert a in s
s = s.replace(a, b, 1)
open(p, "w").write(s)
print("decline census patched")
