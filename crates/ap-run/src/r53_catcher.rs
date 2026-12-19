//! T5-R53 — THE IN-RUNTIME SIGACTION FAULT CATCHER + SIDE-FILE MARKER PROTOCOL.
//!
//! The residual crash (NEXT-T5-SCALAR-R52.md RESIDUAL): a silent SIGSEGV at
//! ~1/100 face-live runs on BOTH profiles producing NO .ips (the CrashReporter
//! pipeline emits nothing for this crash shape). SIGSEGV loses buffered
//! stdout, and stderr eprintln from inside a signal handler is not async-safe
//! — so the catcher (a) appends one-line ASCII markers to a SIDE FILE via
//! raw write(2) (signal-async-safe) at install time and at decode time, and
//! (b) decodes the machine state through the R30-CORRECTED uc_mcontext
//! layout: on this host `uc_mcontext` is a POINTER at uctx+0x30 (not an
//! embedded struct): es.far @mc+0x0, es.esr @mc+0x8, ss.x[i] @mc+0x10+i*8,
//! fp @0xF8, lr @0x100, sp @0x108, pc @0x110 (empirically pinned by
//! /Volumes/tmp/r30_probe/mcprobe.c, NEXT-T5-SCALAR-R30.md finding 1).
//!
//! Env-gated: APX_R53_CATCH=1 installs; APX_R53_MARKER=<path> selects the
//! side file (default /tmp/apx_r53_markers.txt). Handlers run on a dedicated
//! 1 MiB sigaltstack so a stack-blow fault still decodes. Decode = one
//! side-file line (signum, far, esr, pc, lr, sp, fp, x0..x7) + a bounded
//! fp-chain walk (max 16 frames) read through vm_read_overwrite so a corrupt
//! chain cannot double-fault inside the handler; then SIG_DFL restore +
//! re-raise (the signal-exit discipline: rc unchanged, parent behavior
//! preserved).
//!
//! GuardMalloc whole-process is UNUSABLE for this hunt (R52: it aborts on
//! unrelated guards long before the residual fires) — this catcher is the
//! only instrument.

#![cfg(unix)]

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

static CATCHER_INSTALLED: AtomicBool = AtomicBool::new(false);
/// The faulting signal number, written by the handler before re-raise.
static LAST_FAULT_SIG: AtomicI32 = AtomicI32::new(0);
///Monotonic run tag so parallel batch runs don't interleave marker lines.
static RUN_TAG: AtomicI32 = AtomicI32::new(0);

fn marker_path() -> &'static str {
    static P: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        std::env::var("APX_R53_MARKER").unwrap_or_else(|_| "/tmp/apx_r53_markers.txt".to_string())
    })
}

/// Async-signal-safe marker append: open(O_APPEND|O_CREAT|O_WRONLY) + write +
/// close, all raw syscalls. No allocator, no locks, no stdio.
unsafe fn write_marker_raw(msg: *const u8, len: usize) {
    let path = marker_path();
    let mut pathbuf = [0i8; 256];
    let plen = path.len().min(pathbuf.len() - 1);
    for (i, b) in path.as_bytes().iter().take(plen).enumerate() {
        pathbuf[i] = *b as i8;
    }
    pathbuf[plen] = 0;
    // open(path, O_WRONLY|O_CREAT|O_APPEND, 0644)
    let fd = {
        let c = pathbuf.as_ptr();
        #[cfg(target_os = "macos")]
        {
            libc::open(
                c,
                libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC,
                0o644,
            )
        }
        #[cfg(not(target_os = "macos"))]
        {
            libc::open(c, libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND, 0o644)
        }
    };
    if fd >= 0 {
        let _ = libc::write(fd, msg as *const libc::c_void, len);
        libc::close(fd);
    }
}

/// Format a hex word into buf without the allocator; returns the length.
fn hex_into(mut v: u64, buf: &mut [u8; 32]) -> usize {
    if v == 0 {
        buf[0] = b'0';
        return 1;
    }
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut tmp = [0u8; 16];
    let mut n = 0;
    while v != 0 && n < 16 {
        tmp[n] = DIGITS[(v & 0xf) as usize];
        v >>= 4;
        n += 1;
    }
    let mut i = 0;
    for j in (0..n).rev() {
        buf[i] = tmp[j];
        i += 1;
    }
    i
}

fn push_str(out: &mut [u8; 1024], used: &mut usize, s: &[u8]) {
    let room = out.len() - *used;
    let n = s.len().min(room);
    out[*used..*used + n].copy_from_slice(&s[..n]);
    *used += n;
}

fn push_hex(out: &mut [u8; 1024], used: &mut usize, v: u64) {
    let mut b = [0u8; 32];
    let n = hex_into(v, &mut b);
    push_str(out, used, &b[..n]);
}

/// Read one word fault-free. macOS: mach_vm_read_overwrite via a locally
/// declared extern (libc's exposure of the symbol is version-dependent —
/// the build must not depend on libc's cfg). Returns 0 on any failure (the
/// fp-chain walk treats it as chain end).
#[cfg(target_os = "macos")]
unsafe fn vm_read_word(addr: u64) -> u64 {
    if addr < 0x1000 || addr > 0x0000_8000_0000_0000 || addr & 0x7 != 0 {
        return 0;
    }
    #[allow(non_snake_case)]
    mod mach_ffi {
        extern "C" {
            pub fn mach_vm_read_overwrite(
                target_task: libc::mach_port_t,
                address: u64,
                size: u64,
                data: u64,
                out_size: *mut u64,
            ) -> libc::kern_return_t;
        }
    }
    let mut out: u64 = 0;
    let mut sz: u64 = 8;
    let kr = unsafe {
        mach_ffi::mach_vm_read_overwrite(
            libc::mach_task_self(),
            addr,
            8,
            &mut out as *mut u64 as u64,
            &mut sz,
        )
    };
    if kr != 0 || sz != 8 {
        0
    } else {
        out
    }
}

/// Non-macOS unix fallback: plain read through a raw pointer (our own
/// address space; the fp-chain plausibility gates bound the deref).
#[cfg(not(target_os = "macos"))]
unsafe fn vm_read_word(addr: u64) -> u64 {
    if addr < 0x1000 || addr > 0x0000_8000_0000_0000 || addr & 0x7 != 0 {
        return 0;
    }
    unsafe { *(addr as *const u64) }
}

/// The handler. Decode + marker + SIG_DFL + re-raise.
extern "C" fn r53_catcher(signum: libc::c_int) {
    LAST_FAULT_SIG.store(signum, Ordering::SeqCst);
    // Decode via the third arg (ucst) is what sigaction gives us; Rust's
    // libc::sigaction handler type passes (c_int, *mut siginfo_t,
    // *mut ucontext_t) with SA_SIGINFO — but we registered a bare
    // handler without SA_SIGINFO, so the ucontext arrives as the third
    // arg per the x86_64/arm64 SysV ABI anyway (the kernel pushes it).
    // Rust's `extern "C" fn(c_int)` signature reads only the first arg;
    // to reach the ucontext we need the real signature. This handler is
    // registered WITH SA_SIGINFO below, so declare it accordingly —
    // this fn body is only reached through that registration; keep the
    // three-arg decode in r53_catcher_siginfo.
    unreachable!("r53_catcher must not be registered bare");
}

/// The real handler (SA_SIGINFO shape): decode the R30-corrected machine
/// state, append the marker line, restore SIG_DFL, re-raise.
extern "C" fn r53_catcher_siginfo(
    signum: libc::c_int,
    _info: *mut libc::siginfo_t,
    uctx: *mut libc::ucontext_t,
) {
    let tag = RUN_TAG.load(Ordering::SeqCst);
    let mut line = [0u8; 1024];
    let mut used = 0usize;

    // The R30-corrected layout: uc_mcontext is a POINTER at uctx+0x30
    // (BYTE offset — cast through *const u8; pointer::add is element-wise).
    let mc = unsafe { *(uctx.cast::<u8>().add(0x30) as *const u64) } as usize;
    let mut far = 0u64;
    let mut esr = 0u64;
    let mut pc = 0u64;
    let mut lr = 0u64;
    let mut sp = 0u64;
    let mut fp = 0u64;
    let mut xs = [0u64; 8];
    if mc > 0x1000 && mc & 0x7 == 0 {
        // es.far @mc+0x0, es.esr @mc+0x8, ss.x[i] @mc+0x10+i*8,
        // fp @0xF8, lr @0x100, sp @0x108, pc @0x110 (all BYTE offsets).
        let mcb = mc as *const u8;
        far = unsafe { *(mcb.add(0x0) as *const u64) };
        esr = unsafe { *(mcb.add(0x8) as *const u64) };
        for i in 0..8 {
            xs[i] = unsafe { *(mcb.add(0x10 + i * 8) as *const u64) };
        }
        fp = unsafe { *(mcb.add(0xF8) as *const u64) };
        lr = unsafe { *(mcb.add(0x100) as *const u64) };
        sp = unsafe { *(mcb.add(0x108) as *const u64) };
        pc = unsafe { *(mcb.add(0x110) as *const u64) };
    }
    push_str(&mut line, &mut used, b"[r53-catch] tag=");
    push_hex(&mut line, &mut used, tag as u64);
    push_str(&mut line, &mut used, b" sig=");
    push_hex(&mut line, &mut used, signum as u64);
    push_str(&mut line, &mut used, b" pc=0x");
    push_hex(&mut line, &mut used, pc);
    push_str(&mut line, &mut used, b" far=0x");
    push_hex(&mut line, &mut used, far);
    push_str(&mut line, &mut used, b" esr=0x");
    push_hex(&mut line, &mut used, esr);
    push_str(&mut line, &mut used, b" lr=0x");
    push_hex(&mut line, &mut used, lr);
    push_str(&mut line, &mut used, b" sp=0x");
    push_hex(&mut line, &mut used, sp);
    push_str(&mut line, &mut used, b" fp=0x");
    push_hex(&mut line, &mut used, fp);
    for (i, x) in xs.iter().enumerate() {
        push_str(&mut line, &mut used, b" x");
        push_hex(&mut line, &mut used, i as u64);
        push_str(&mut line, &mut used, b"=0x");
        push_hex(&mut line, &mut used, *x);
    }
    // pc image-relative offset probe: the .so base is unknown in-handler,
    // so dump the RAW pc and let the parent decode against the image list.
    // Bounded fp-chain walk (max 16 frames), vm_read-guarded:
    push_str(&mut line, &mut used, b" chain=");
    let mut f = fp;
    let mut frames = 0u32;
    while frames < 16 {
        let next = unsafe { vm_read_word(f) };
        if next == 0 {
            break;
        }
        let ret = unsafe { vm_read_word(f + 8) };
        push_str(&mut line, &mut used, b"0x");
        push_hex(&mut line, &mut used, ret);
        push_str(&mut line, &mut used, b",");
        if next <= f {
            break; // corrupt/unwinding chain: stop before a loop
        }
        f = next;
        frames += 1;
    }
    push_str(&mut line, &mut used, b"\n");
    unsafe { write_marker_raw(line.as_ptr(), used) };

    // Restore SIG_DFL and re-raise so the process exits with the exact
    // signal (rc unchanged — the parent-exact discipline).
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_sigaction = libc::SIG_DFL;
        sa.sa_flags = 0;
        libc::sigaction(signum, &sa, std::ptr::null_mut());
        libc::raise(signum);
    }
}

/// Marker appended at install time (normal path — buffered I/O is fine here).
pub fn install_marker(msg: &str) {
    let tag = RUN_TAG.fetch_add(1, Ordering::SeqCst);
    let path = marker_path();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "[r53-start] tag={tag} {msg}");
        // The dyld image list at install time: maps raw handler-decoded
        // pc/lr/chain words -> (image, vm-offset) offline. One-time cost.
        unsafe {
            let n = images_count();
            for i in 0..n {
                let hdr = images_header(i) as usize;
                let name_ptr = images_name(i);
                let name = if (name_ptr as usize) > 0x1000 {
                    std::ffi::CStr::from_ptr(name_ptr)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    String::new()
                };
                let _ = writeln!(f, "[r53-img] tag={tag} hdr=0x{hdr:x} {name}");
            }
        }
    }
}

#[cfg(target_os = "macos")]
unsafe fn images_count() -> u32 {
    unsafe { libdyld_ffi::_dyld_image_count() }
}
#[cfg(target_os = "macos")]
unsafe fn images_header(i: u32) -> *const std::ffi::c_void {
    unsafe { libdyld_ffi::_dyld_get_image_header(i) }
}
#[cfg(target_os = "macos")]
unsafe fn images_name(i: u32) -> *const std::ffi::c_char {
    unsafe { libdyld_ffi::_dyld_get_image_name(i) }
}

#[cfg(target_os = "macos")]
#[allow(non_snake_case)]
mod libdyld_ffi {
    extern "C" {
        pub fn _dyld_image_count() -> u32;
        pub fn _dyld_get_image_header(i: u32) -> *const std::ffi::c_void;
        pub fn _dyld_get_image_name(i: u32) -> *const std::ffi::c_char;
    }
}
#[cfg(not(target_os = "macos"))]
unsafe fn images_count() -> u32 {
    0
}
#[cfg(not(target_os = "macos"))]
unsafe fn images_header(_i: u32) -> *const std::ffi::c_void {
    std::ptr::null()
}
#[cfg(not(target_os = "macos"))]
unsafe fn images_name(_i: u32) -> *const std::ffi::c_char {
    std::ptr::null()
}

/// Install the catcher. Env-gated: APX_R53_CATCH=1. Returns whether the
/// handlers were installed. Idempotent per process.
pub fn install_from_env() -> bool {
    if !std::env::var_os("APX_R53_CATCH")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return false;
    }
    if CATCHER_INSTALLED.swap(true, Ordering::SeqCst) {
        return true;
    }
    install_marker(&format!(
        "install pid={} catch=on marker={}",
        std::process::id(),
        marker_path()
    ));
    // Dedicated sigaltstack: a stack-blow fault still decodes.
    unsafe {
        let sz = 1 << 20;
        let mem = libc::mmap(
            std::ptr::null_mut(),
            sz,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        );
        if mem as isize != -1 {
            let mut ss: libc::stack_t = std::mem::zeroed();
            ss.ss_sp = mem;
            ss.ss_size = sz;
            ss.ss_flags = 0;
            libc::sigaltstack(&ss, std::ptr::null_mut());
        }
        let mut sa: libc::sigaction = std::mem::zeroed();
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_sigaction = r53_catcher_siginfo as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER;
        for sig in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL] {
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
    true
}

/// The last faulting signal (0 = none this process). For batch summaries.
pub fn last_fault_sig() -> i32 {
    LAST_FAULT_SIG.load(Ordering::SeqCst)
}

/// APX_R53_SELFTEST=1: after install, deref a NULL word on the main thread
/// (the interpreter runs on a spawned thread in the bins — this self-test
/// runs on the CALLING thread deliberately, to validate the sigaltstack +
/// decode + re-raise path end-to-end before any hunt). The process must die
/// with the raw signal (rc 139 via bash) and the side file must carry one
/// [r53-catch] line with pc/far/esr/x0 shapes.
pub fn selftest_from_env() -> bool {
    if !std::env::var_os("APX_R53_SELFTEST")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return false;
    }
    install_marker("selftest: about to deref NULL");
    unsafe {
        let p = 0x10usize as *const u64;
        #[allow(unused_variables)]
        let w = std::ptr::read_volatile(p);
    }
    true
}

/// Suppress the unused warning on the never-registered bare handler.
#[allow(dead_code)]
fn _keep_catcher_referenced() {
    let _ = r53_catcher as extern "C" fn(libc::c_int);
}
