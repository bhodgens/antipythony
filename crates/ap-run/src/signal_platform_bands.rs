// ---------------------------------------------------------------------------
// Platform SIG bands (signal.h, fixed per platform; oracle-pinned).
//
// gh #396: the face previously served the darwin band on every platform.
// Two explicit arms now; target_os = "macos" stays byte-identical to the
// gh #220 landing.
//
// LINUX values — verified three ways:
//   1. libc 0.2.190 source: new/glibc/bits/signum_generic.rs (HUP 1, INT 2,
//      QUIT 3, ILL 4, TRAP 5, ABRT 6, FPE 8, KILL 9, PIPE 13, ALRM 14, TERM 15)
//      + new/glibc/sysdeps/unix/linux/bits/signum_arch.rs (BUS 7, SYS 31,
//      URG 23, STOP 19, TSTP 20, CONT 18, CHLD 17, TTIN 21, TTOU 22, POLL 29,
//      XFSZ 25, XCPU 24, VTALRM 26, PROF 27, USR1 10, USR2 12, WINCH 28,
//      IO = POLL 29) + signum_arch STKFLT 16 / PWR 30 (mirror of
//      glibc bits/signum-arch.h).
//   2. Live probe: pinned rust:1.94.0 container, `use libc::*;` printed every
//      value above plus SIGIOT 6 (= SIGABRT), SIGRTMIN() 34 / SIGRTMAX() 64.
//   3. Ubuntu CI oracle (run 49557921926): CPython 3.14 dir(_signal) +
//      values band — NSIG 65, SIGBUS 7, SIGCHLD 17, SIGCONT 18, SIGCLD 17,
//      SIGPOLL 29, SIGPWR 30, SIGSTKFLT 16, SIGRTMIN 34, SIGRTMAX 64.
//      SIGIOT=SIGABRT, SIGCLD=SIGCHLD, SIGIO=SIGPOLL aliases match glibc.
//   NSIG: CPython Py_NSIG on linux = _NSIG = 65 (glibc signal.h).
//   SIGEMT / SIGINFO / SIGBREAK / SIGXFZ do not exist on linux (compile-
//   probed: libc 0.2.190 exports none of them for x86_64-unknown-linux-gnu;
//   the CPython oracle band also lacks them).
//   SIGRTMIN/SIGRTMAX are libc FUNCTIONS on glibc; CPython pins the compile-
//   time macro values (34/64 on x86_64 glibc) — we pin the same constants.
// ---------------------------------------------------------------------------

/// The signal-number table for THIS platform: (name, value) pairs.
#[allow(non_upper_case_globals)]
pub(crate) fn sig_table() -> &'static [(&'static str, i32)] {
    #[cfg(target_os = "macos")]
    {
        // darwin band (gh #220, byte-identical).
        &[
            ("SIGHUP", 1),
            ("SIGINT", 2),
            ("SIGQUIT", 3),
            ("SIGILL", 4),
            ("SIGTRAP", 5),
            ("SIGABRT", 6),
            ("SIGIOT", 6),
            ("SIGEMT", 7),
            ("SIGFPE", 8),
            ("SIGKILL", 9),
            ("SIGBUS", 10),
            ("SIGSEGV", 11),
            ("SIGSYS", 12),
            ("SIGPIPE", 13),
            ("SIGALRM", 14),
            ("SIGTERM", 15),
            ("SIGURG", 16),
            ("SIGSTOP", 17),
            ("SIGTSTP", 18),
            ("SIGCONT", 19),
            ("SIGCHLD", 20),
            ("SIGTTIN", 21),
            ("SIGTTOU", 22),
            ("SIGIO", 23),
            ("SIGXCPU", 24),
            ("SIGXFSZ", 25),
            ("SIGVTALRM", 26),
            ("SIGPROF", 27),
            ("SIGWINCH", 28),
            ("SIGINFO", 29),
            ("SIGUSR1", 30),
            ("SIGUSR2", 31),
        ]
    }
    #[cfg(not(target_os = "macos"))]
    {
        // linux band (values verified against libc 0.2.190 glibc bindings;
        // see the block comment above for the three-way verification).
        &[
            ("SIGHUP", 1),
            ("SIGINT", 2),
            ("SIGQUIT", 3),
            ("SIGILL", 4),
            ("SIGTRAP", 5),
            ("SIGABRT", 6),
            ("SIGIOT", 6),
            ("SIGBUS", 7),
            ("SIGFPE", 8),
            ("SIGKILL", 9),
            ("SIGUSR1", 10),
            ("SIGSEGV", 11),
            ("SIGUSR2", 12),
            ("SIGPIPE", 13),
            ("SIGALRM", 14),
            ("SIGTERM", 15),
            ("SIGSTKFLT", 16),
            ("SIGCHLD", 17),
            ("SIGCLD", 17),
            ("SIGCONT", 18),
            ("SIGSTOP", 19),
            ("SIGTSTP", 20),
            ("SIGTTIN", 21),
            ("SIGTTOU", 22),
            ("SIGURG", 23),
            ("SIGXCPU", 24),
            ("SIGXFSZ", 25),
            ("SIGVTALRM", 26),
            ("SIGPROF", 27),
            ("SIGWINCH", 28),
            ("SIGPOLL", 29),
            ("SIGIO", 29),
            ("SIGPWR", 30),
            ("SIGSYS", 31),
            ("SIGRTMIN", 34),
            ("SIGRTMAX", 64),
        ]
    }
}

/// NSIG for this platform: darwin 32, linux 65 (glibc _NSIG).
pub(crate) fn nsig() -> i32 {
    #[cfg(target_os = "macos")]
    {
        32
    }
    #[cfg(not(target_os = "macos"))]
    {
        65
    }
}

pub(crate) fn sig_num(name: &str) -> Option<i32> {
    sig_table()
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
}

/// The platform valid-signal set, matching CPython's valid_signals()
/// (sigfillset + sigset_to_set over 1..Py_NSIG):
///   darwin: 1..=31 (oracle pin: set(range(1,32))).
///   linux: 1..=64 minus the two NPTL-reserved numbers 32/33 — live-probed
///   in the pinned container: sigfillset membership over 1..65 is 62 with
///   exactly {32, 33} unfilled (SIGCANCEL/SIGSETWID are excluded by the
///   kernel headers' "real-time and standard" fill).
pub(crate) fn valid_signal_nums() -> Vec<i32> {
    #[cfg(target_os = "macos")]
    {
        (1..32).collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        (1..65).filter(|n| *n != 32 && *n != 33).collect()
    }
}
