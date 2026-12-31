import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# R98 lever 1: answer [key+0x3b8] (the census-exact numpy band static word
# the wrap product carries) instead of the key itself. Shape-gated identical
# to the ident face; the answered value must be descr-plausible: probe
# [candidate] word0/refcnt shape before answering.
a = """                    *result = key;
                    // the ref bump is numpy's contract on rc=1; our handles
                    // are process-lifetime (the campaign mint posture), and
                    // the key handle is numpy's own live block.
                    return 1;"""
r = """                    // gh #600 R98 lever-1 (this round): answer the meta's
                    // DTYPE, not the meta — the census-exact [key+0x3b8]
                    // band-static word (the wrap product's own scalar-type
                    // descr pointer; kb8 = base+0x2f91a8 decoded live).
                    // Plausibility gate: the candidate must be a numpy
                    // image pointer (not heap, not 0) — a descr-shaped
                    // answer survives CheckCastSafety's dtype walk (the
                    // ident face's pc=0 proved the RAW meta does not).
                    let cand = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x3b8) as *const usize)
                    };
                    let cand_in_image = cand > base
                        && cand < base + 0x400000
                        && cand & 0x7 == 0;
                    if cand_in_image {
                        if std::env::var_os("APX_CE_R97_GPTD").is_some() {
                            static CSEEN: std::sync::atomic::AtomicUsize =
                                std::sync::atomic::AtomicUsize::new(0);
                            if CSEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
                                CSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                eprintln!(
                                    "[r97] gptd gir DTYPE-ANSWER key={:#x} -> cand={cand:#x} rc=1",
                                    key as usize
                                );
                            }
                        }
                        *result = cand as PyObjPtr;
                        return 1;
                    }
                    *result = key;
                    // the ref bump is numpy's contract on rc=1; our handles
                    // are process-lifetime (the campaign mint posture), and
                    // the key handle is numpy's own live block.
                    return 1;"""
assert a in s
s = s.replace(a, r, 1)
open(p, "w").write(s)
print("dtype-answer lever patched")
