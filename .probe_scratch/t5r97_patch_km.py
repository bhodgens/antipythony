import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# gir verdict: print the LOOKUP OUTCOME (rc) — wrap the tail. Simplest: add
# after the hash check + lookup, before return paths... The tail of the fn
# needs reading. Instead: extend the DECLINE face to the v_of miss branch too
# (currently returns -1 silently): a v_of(key) miss on the gptd crossing IS
# a decline row.
a = """    let Some(kv) = v_of(key as CeHandle) else {
        return -1;
    };
    if dict_key_hash(&kv).is_err() {
        return -1;
    }"""
b = """    let Some(kv) = v_of(key as CeHandle) else {
        // gh #600 R97 — the KEY-UNMINTED decline row: the gptd crossing's
        // key never classified (numpy's static type objects) — the lookup
        // answers -1. This is the dtype-resolution accept band's MISS.
        if std::env::var_os("APX_CE_R97_GPTD").is_some()
            && crate::state::numpy_image_base() > 0x10000
        {
            static KSEEN: std::sync::atomic::AtomicUsize =
                std::sync::atomic::AtomicUsize::new(0);
            if KSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                KSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let kw = if key.is_null() {
                    0
                } else {
                    unsafe { std::ptr::read_unaligned(key as *const usize) }
                };
                eprintln!(
                    "[r97] gptd gir KEY-MISS recv={:#x} key={:#x} kw0={kw:#x} rc=-1",
                    mp as usize,
                    key as usize
                );
            }
        }
        return -1;
    };
    if dict_key_hash(&kv).is_err() {
        return -1;
    }"""
assert a in s
s = s.replace(a, b, 1)
open(p, "w").write(s)
print("key-miss row patched")
