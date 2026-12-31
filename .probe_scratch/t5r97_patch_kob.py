import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# R98-lever-1 decode NOW (cheap): extend the MISS row with the key's
# ob_type word + tp_name fault-free probe (vm_read-style guarded read).
s = s.replace(
"""                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    MSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    eprintln!("[r97] gptd gir MISS(0) key={:#x} kw0={kw:#x}", key as usize);
                }""",
"""                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
                    MSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let kw = unsafe { std::ptr::read_unaligned(key as *const usize) };
                    let kot = unsafe {
                        std::ptr::read_unaligned((key as usize + 0x8) as *const usize)
                    };
                    eprintln!(
                        "[r97] gptd gir MISS(0) key={:#x} kw0={kw:#x} kob={kot:#x}",
                        key as usize
                    );
                }""", 1)
open(p, "w").write(s)
print("miss row extended with kob")
