/// gh #600 R114 — THE GUFUNC RE-ENTRY CENSUS (gated APX_CE_R114_RECEN,
/// read-only, capped). At the UFUNCCALL arm's SECOND+ crossing, walk the
/// native frame-pointer chain (the R80 FAULTPC fp-walk shape, but at a
/// live call site, not a fault) and dladdr every frame: names WHICH C
/// frame re-entered the interpreter at the np.matmul route (the R113
/// RecursionError census). Read-only: no stores, fault-free reads only
/// (monotonic-fp guard). Called from interp.rs's matmul arm before the
/// tp_call blr when crossing_count > 1.
pub fn r114_reentry_census(crossing: usize) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    static PRINTED: AtomicUsize = AtomicUsize::new(0);
    let n = crossing;
    if n < 2 || PRINTED.load(Ordering::Relaxed) >= 3 {
        let _ = COUNT.fetch_add(1, Ordering::Relaxed);
        return;
    }
    PRINTED.fetch_add(1, Ordering::Relaxed);
    let _ = COUNT.fetch_add(1, Ordering::Relaxed);
    // Frame pointer: read the current fp register inline (AArch64 fp = x29).
    // Inline asm is unstable in this profile; instead walk from a captured
    // address of a stack local — the address of a local IS the current
    // frame's stack region; scan upward for a plausible fp chain head.
    // SAFETY POSTURE (read-only): every deref is a read_unaligned of a
    // word guarded by the monotonic-fp check below (the R80 walk guard).
    let marker: u64 = 0x52413431_5245434E; // "R114RECEN"
    let marker_addr = &marker as *const u64 as u64;
    // Scan a small window above the marker's address for a chain head:
    // an fp whose [fp] is monotonic-up and [fp+8] is a code word (dladdr-
    // resolvable). Bound the scan (32 words) and every deref (never fault:
    // we cannot vm_read here cheaply, but stack words ARE mapped — the
    // window is our own live stack).
    let mut head: u64 = 0;
    unsafe {
        for off in 0..64u64 {
            let cand = unsafe { std::ptr::read_unaligned((marker_addr + off * 8) as *const u64) };
            if cand > marker_addr && cand - marker_addr < 0x100000 && cand & 0xf == 0 {
                // plausible fp: check its own frame linkage
                let cfp = unsafe { std::ptr::read_unaligned(cand as *const u64) };
                if cfp > cand && cfp - cand < 0x100000 {
                    head = cand;
                    break;
                }
            }
        }
    }
    let mut chain = format!("[r114] RECEN crossing={n} head={head:#x}:");
    // gh #600 R114 — the Rust-side capture: the re-entry path INTO call_value
    // (which our-side seam the C frame crossed through). Symbolized frames
    // only; capped 3 prints by the caller.
    if n == 2 {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        // UNFILTERED: the C frames (numpy's ufunc_call callers) are the
        // census target; print every frame line verbatim.
        eprintln!("[r114] RECEN-BT-FULL\n{bt}");
    }
    if head > 0x1000 {
        let mut fp = head;
        let mut frame = 0usize;
        while fp > 0x1000 && frame < 12 {
            let (cfp, clr) = unsafe {
                (
                    std::ptr::read_unaligned(fp as *const u64),
                    std::ptr::read_unaligned((fp + 8) as *const u64),
                )
            };
            if cfp < fp {
                chain.push_str(&format!(" f{frame}:stop(fp={fp:#x} cfp={cfp:#x})"));
                break;
            }
            // Region jump (Rust frame -> C stack frame): allowed once, the
            // monotonic check still applies within the C chain. The 0x100000
            // window only guards WITHIN a frame chain; a single jump onto the
            // C stack (the runtime_pycall -> numpy caller boundary) is the
            // census's whole point.
            if cfp - fp > 0x100000 && frame > 0 {
                chain.push_str(&format!(" f{frame}:stop(bigjump={:#x})", cfp - fp));
                break;
            }
            #[allow(clippy::uninit_assumed_init)]
            let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
            let okdl = unsafe { libc::dladdr(clr as *const libc::c_void, &mut info) };
            if okdl != 0 {
                let base = info.dli_fbase as u64;
                let fname: String = if info.dli_fname.is_null() {
                    "?".to_string()
                } else {
                    unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }
                        .to_string_lossy()
                        .into_owned()
                };
                let img = fname.rsplit('/').next().unwrap_or(&fname).to_string();
                let sname: String = if info.dli_sname.is_null() {
                    String::new()
                } else {
                    unsafe { std::ffi::CStr::from_ptr(info.dli_sname) }
                        .to_string_lossy()
                        .into_owned()
                };
                if sname.is_empty() {
                    chain.push_str(&format!(" f{frame}:{img}+{}", clr - base));
                } else {
                    let soff = clr - info.dli_saddr as u64;
                    chain.push_str(&format!(" f{frame}:{img}!{sname}+{soff:#x}"));
                }
            } else {
                chain.push_str(&format!(" f{frame}:lr={clr:#x}"));
            }
            fp = cfp;
            frame += 1;
        }
    } else {
        chain.push_str(" no-head");
    }
    eprintln!("{chain}");
}

/// gh #600 R114 — the re-entrant OPERAND census: dump the first 10 words of
/// each ndarray operand block reaching the re-entering arm (the descr word
/// the gufunc arg-conversion mis-resolves). Read-only, fault-free
/// (foreign_block_word_dump).
pub fn r114_operand_dump(label: &str, a0: usize, a1: usize) {
    if a0 > 0x10000 {
        let d = crate::exports_pyfunc::foreign_block_word_dump(a0 as crate::state::CeHandle, 10);
        eprintln!("[r114] OPDUMP {label} a0={a0:#x} words10={d:016x?}");
        // The descr word (+0x38 per ndarraytypes.h PyArrayObject_fields: data@0x10,
        // nd@0x18, dimensions@0x20, strides@0x28, base@0x30, descr@0x38).
        let descr = if d.len() > 7 { d[7] } else { 0 };
        if descr > 0x10000 {
            let dd =
                crate::exports_pyfunc::foreign_block_word_dump(descr as crate::state::CeHandle, 8);
            eprintln!("[r114] DESCRDUMP descr={descr:#x} words8={dd:016x?}");
        }
    }
    if a1 > 0x10000 && a1 != a0 {
        let d = crate::exports_pyfunc::foreign_block_word_dump(a1 as crate::state::CeHandle, 10);
        eprintln!("[r114] OPDUMP {label} a1={a1:#x} words10={d:016x?}");
    }
}
