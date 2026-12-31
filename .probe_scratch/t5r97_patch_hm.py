import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# gir verdict rows: MISS(0)/HIT(1) on the numpy-resident path (R97-gated)
a = """            if let Some(orig) = hit {
                // gh #600 R92 — the impl loop-fn wire: the value crossing
                // the casting dict IS the impl numpy's GetCastingImpl
                // hands GDTS; wire its NULL +0x60 legacy loop fn here
                // (gated APX_CE_R92_IMPLLOOP, probe-before-STORE inside).
                crate::r92_implloop::wire_impl_loop_fn(orig);
                *result = orig as PyObjPtr;
                return 1;
            }
            *result = h_from_value(&v) as PyObjPtr;
            1
        }
        None => 0,
    }
}"""
b = """            if let Some(orig) = hit {
                // gh #600 R92 — the impl loop-fn wire: the value crossing
                // the casting dict IS the impl numpy's GetCastingImpl
                // hands GDTS; wire its NULL +0x60 legacy loop fn here
                // (gated APX_CE_R92_IMPLLOOP, probe-before-STORE inside).
                crate::r92_implloop::wire_impl_loop_fn(orig);
                *result = orig as PyObjPtr;
                return 1;
            }
            if std::env::var_os("APX_CE_R97_GPTD").is_some()
                && crate::state::numpy_image_base() > 0x10000
            {
                static HSEEN: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if HSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    HSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    eprintln!("[r97] gptd gir HIT(1) key={:#x}", key as usize);
                }
            }
            *result = h_from_value(&v) as PyObjPtr;
            1
        }
        None => {
            if std::env::var_os("APX_CE_R97_GPTD").is_some()
                && crate::state::numpy_image_base() > 0x10000
            {
                static MSEEN: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    MSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    eprintln!("[r97] gptd gir MISS(0) key={:#x} kw0={kw:#x}", key as usize);
                }
            }
            0
        }
    }
}"""
assert a in s
s = s.replace(a, b, 1)
open(p, "w").write(s)
print("hit/miss rows patched")
