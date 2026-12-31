import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# THE R98 LEVER, TRIED THIS ROUND (env-gated OFF): the served-MISS identity
# answer — when the gptd receiver's dict misses AND the key is a wrap-product
# dtypemeta (ob_type == base+PyArrayDTypeMeta_Type) whose +0x3b8 carries a
# numpy static word (band-plausible), answer HIT with the KEY ITSELF as the
# value (rc=1). Grounding: on real numpy this lookup resolves [type] -> the
# REGISTERED META; for a meta-key that IS the product the identity answer is
# the only CPython-plausible dtype (the dtype of a dtype-meta object is its
# own meta per numpy's DType-as-object contract: np.dtype classes answer
# themselves). This un-declines the wall-moment lookup without synthesis
# (the key handle is numpy's own product; we mint no new block).
a = """        None => {
            if std::env::var_os("APX_CE_R97_GPTD").is_some()
                && crate::state::numpy_image_base() > 0x10000
            {
                static MSEEN: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    MSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    let kot = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x8) as *const usize)
                    };
                    let kc8 = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x3c8) as *const usize)
                    };
                    let kb8 = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x3b8) as *const usize)
                    };
                    eprintln!(
                        "[r97] gptd gir MISS(0) key={:#x} kw0={kw:#x} kob={kot:#x} kc8={kc8:#x} kb8={kb8:#x}",
                        key as usize
                    );
                }
            }
            0
        }
    }
}"""
b = """        None => {
            // gh #600 R97/R98 — THE WRAP-PRODUCT META IDENTITY ANSWER
            // (APX_CE_R97_GPTDIDENT, default-OFF): the wall-moment MISS key
            // (census r97_gptd11) is a numpy HALF-APPLIED WRAP-PRODUCT
            // dtypemeta: heap block, ob_type = base+PyArrayDTypeMeta_Type,
            // word0 = base+discover+delta (a code-word INSIDE the discover
            // fn body — the R79/R80 wrong-class shape), +0x3c8 = a heap
            // dt_slots, +0x3b8 = a numpy band-static word. On a real image
            // this lookup resolves [type] -> its registered meta; for a
            // meta-key the identity answer (the key itself) is the dtype
            // numpy's walk needs to ACCEPT (np.dtype classes answer their
            // own meta per numpy's DType-as-object contract). Shape-gated:
            // ob_type == base+dtypemeta_type AND word0 inside
            // [discover, discover+0x200) — the exact census shape; no
            // synthesis (the value IS numpy's own block handle).
            if std::env::var_os("APX_CE_R97_GPTDIDENT").is_some()
                && crate::state::numpy_image_base() > 0x10000
                && !key.is_null()
            {
                let base = crate::state::numpy_image_base();
                let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                let kot = unsafe {
                    std::ptr::read_unaligned((key as usize + 0x8) as *const usize)
                };
                if kot == base + crate::numpy_image::dtype_meta_type()
                    && kw >= base + crate::numpy_image::discover()
                    && kw < base + crate::numpy_image::discover() + 0x200
                {
                    if std::env::var_os("APX_CE_R97_GPTD").is_some() {
                        static ISEEN: std::sync::atomic::AtomicUsize =
                            std::sync::atomic::AtomicUsize::new(0);
                        if ISEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
                            ISEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            eprintln!(
                                "[r97] gptd gir IDENT-ANSWER key={:#x} kw0={kw:#x} -> rc=1 (identity)",
                                key as usize
                            );
                        }
                    }
                    *result = key;
                    // the ref bump is numpy's contract on rc=1; our handles
                    // are process-lifetime (the campaign mint posture), and
                    // the key handle is numpy's own live block.
                    return 1;
                }
            }
            if std::env::var_os("APX_CE_R97_GPTD").is_some()
                && crate::state::numpy_image_base() > 0x10000
            {
                static MSEEN: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    MSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    let kot = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x8) as *const usize)
                    };
                    let kc8 = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x3c8) as *const usize)
                    };
                    let kb8 = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x3b8) as *const usize)
                    };
                    eprintln!(
                        "[r97] gptd gir MISS(0) key={:#x} kw0={kw:#x} kob={kot:#x} kc8={kc8:#x} kb8={kb8:#x}",
                        key as usize
                    );
                }
            }
            0
        }
    }
}"""
assert a in s
s = s.replace(a, b, 1)
open(p, "w").write(s)
print("gptdident face patched")
