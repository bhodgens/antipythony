import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

# The MISS row gains the KEY's +0x3c8 (dt_slots word) + +0x3b8 — the wrap
# product's own words, proving/disproving the walk-shell identity cheaply.
s = s.replace(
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
                }""",
"""                if MSEEN.load(std::sync::atomic::Ordering::Relaxed) < 20 {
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
                }""", 1)
open(p, "w").write(s)
print("miss row extended with kc8/kb8")
