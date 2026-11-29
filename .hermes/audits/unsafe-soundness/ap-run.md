### crates/ap-run/src/aot_runtime.rs:37 [externC-decl]
claim: Doc on AotFnEntry: code_ptr is "the linked function's entry (extern C fn(*mut ExecCtx) -> i32)"; Send/Sync markers claim read-only-after-registration (manifest in __DATA, registered once).
check: aot_runtime.rs:30-58: code_ptr typed *const u8; `unsafe impl Send/Sync` justified by "entries are registered once before any module code runs and read-only afterwards". MANIFEST is a OnceLock filled by the CRT before module code.
verdict: NEEDS-PROOF
fix: Owed proof: every registration path (CRT manifest builder + link.rs static assembly) completes before any worker thread observes MANIFEST and no post-registration row mutation exists; a single register(&Vec<AotFnEntry>) entry point with a once-gate would make ordering explicit.

### crates/ap-run/src/aot_runtime.rs:112 [externC-decl]
claim: "aot.code_ptr is a finalized native code entry registered by the AoT linker with exactly this extern \"C\" fn(*mut ExecCtx) -> i32 signature; the manifest is built from the same emit that produced the pointer."
check: aot_runtime.rs:112-114: SAFETY comment immediately above the transmute; code_ptr comes from the CRT-registered manifest row populated from the cranelift-object emit.
verdict: NEEDS-PROOF
fix: Owed proof: manifest rows are populated exclusively by the CRT registration of cranelift-emitted objects (a future cross-module AOT import or linker relocation moving the entry would silently break the signature contract). Verify at registration: apfn_* symbol exists and its section is executable.

### crates/ap-run/src/aot_runtime.rs:114 [block]
claim: "aot.code_ptr is a finalized native code entry registered by the AoT linker with exactly this extern \"C\" fn(*mut ExecCtx) -> i32 signature; the manifest is built from the same emit that produced the pointer."
check: aot_runtime.rs:114: transmute code_ptr -> extern "C" fn(*mut ExecCtx)->i32; called at :157. ADJACENT FINDING: aot_runtime.rs:136 does `ctx.host_data = Box::into_raw(host_state)` and there is NO Box::from_raw reclamation anywhere in ap-run (grep from_raw: only threading.rs:641 Arc::from_raw) — the AOT-dispatched HostState (Arc<Interpreter> + Frame + names Vec) leaks per call_body invocation in the in-process AOT mode; bounded only by process lifetime in the one-shot AOT binary.
verdict: NEEDS-PROOF
fix: Reclaim host_state via Box::from_raw on every exit path of call_body (scope-guard incl. unwind), or document the leak as process-shaped and forbid long-running in-process AOT dispatch. Provenance of the transmute itself: see :112.

### crates/ap-run/src/aot_runtime.rs:114 [transmute]
claim: "aot.code_ptr is a finalized native code entry registered by the AoT linker with exactly this extern \"C\" fn(*mut ExecCtx) -> i32 signature; the manifest is built from the same emit that produced the pointer."
check: aot_runtime.rs:114: std::mem::transmute(aot.code_ptr) — *const u8 -> thin fn pointer, sizes match; provenance is the CRT manifest. Plus the :136 host_data leak (no Box::from_raw in the crate).
verdict: NEEDS-PROOF
fix: Same owed proof as :112; reclaim the host_data Box (fix above).

### crates/ap-run/src/aot_runtime.rs:151 [block]
claim: "caller_frame_pointer() is read at the seam itself and the frame outlives the code() call; clear_capture_point() runs on EVERY exit path immediately after, per rootscan's capture-point contract."
check: aot_runtime.rs:151-158: set_capture_point, then code(&mut ctx), then a SINGLE linear clear_capture_point() — no unwind guard. The "runs on every exit path" claim is FALSE for the unwind path: a panic in a host callback reachable from the AOT body (a builtin expect/index) unwinds past the clear; the next GC fp-chain walk reads the stale (dead) frame pointer.
verdict: NEEDS-PROOF
fix: Wrap the code() call in a Drop-based scope guard or catch_unwind so clear_capture_point runs on unwind too (same fix owed at jit_hook.rs:1300/1342/1349). Owed proof if kept linear: that no process-continuing catch_unwind layer exists between this seam and process exit (today the CRT catcher terminates with rc 134, bounding the hazard).

### crates/ap-run/src/builtins_modules.rs:3591 [block]
claim: "libc math function cbrt() with a plain f64 argument and f64 return — no pointer or lifetime preconditions."
check: builtins_modules.rs:3591: sysmath::cbrt(f64) value call. NOTE: the link pulls a LOCAL cbrt symbol (pow(x,1/3) semantics, cbrt(27)==3.0 exact) which intentionally wins static-link resolution over glibc's true cbrt — documented CPython-parity choice (comment at the extern decl :3935-3942).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:3594 [block]
claim: "libc math function erfc() with a plain f64 argument and f64 return."
check: builtins_modules.rs:3594: sysmath::erfc(f64) value call.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:3935 [externC]
claim: (declaration site, no SAFETY comment — extern block for erf/erfc/versioned cbrt).
check: builtins_modules.rs:3935-3944: extern "C" { erf, erfc, cbrt }; versioned #[link_name="cbrt@GLIBC_2.2.5"] on x86_64-gnu only; non-gnu cfgs bind plain cbrt (musl/darwin both export it). f64->f64 value ABI; symbol provenance documented (local cbrt wins by design).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:3957 [block]
claim: "libc math function erf() with a plain f64 argument and f64 return."
check: builtins_modules.rs:3957: unsafe { sysmath::erf(x) } value call.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:3977 [block]
claim: "host libm log() with a plain f64 argument and f64 return" — x86_64-gnu-only redirect so m_lgamma rounds like the host CPython (comment :3964-3976); musl/darwin fall through to f64::ln (cfg :3981-3984).
check: builtins_modules.rs:3977: sysmath_ln::log(x) value call, target-gated.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:3987 [externC]
claim: (declaration site — extern "C" { log } with the versioned glibc log binding, x86_64-gnu only; comment :3988-3994 explains the version choice).
check: builtins_modules.rs:3987-3991: extern block, cfg-gated; musl/darwin use the std path.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:7693 [block]
claim: "p < bytes.len() is guaranteed by the short-circuit && guard preceding this read; bounds check elided deliberately for the JSON hot loop (perf choice, see issue #22)."
check: builtins_modules.rs:7710: `while p < bytes.len() && is_json_ws(*bytes.get_unchecked(p))` — the bounds check precedes the unchecked read in the same && expression (left-to-right) at every iteration.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:7896 [block]
claim: "p < bytes.len() is guaranteed by the enclosing while condition; bounds check elided deliberately."
check: builtins_modules.rs:7896-7910 (escape-free string scan): loop condition guards every get_unchecked; p += 1 only in-bounds; span-copy soundness (escape-free spans hold no char-boundary hazard; truncated multibyte at EOF -> Unterminated, CPython-exact) documented at :7874-7880.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:7917 [block]
claim: "p < bytes.len() is guaranteed by the enclosing while condition; bounds check elided deliberately."
check: builtins_modules.rs:7917-7942 (slow-path bulk scan): same guarded shape; sig classification at each byte, p += 1 only in-bounds.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9100 [block]
claim: "ioctl(2) with a TIOCGWINSZ request and a &mut libc::winsize (exact C struct, zero-initialized); fd is a caller int, rc checked."
check: builtins_modules.rs:9100: ioctl(fd, TIOCGWINSZ, &mut ws) on a zero-init winsize local; rc == 0 checked before use.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9125 [block]
claim: "getuid(2) takes no arguments and cannot fail — no pointer or memory preconditions."
check: builtins_modules.rs:9125: libc::getuid() value call.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9130 [block]
claim: same getuid SAFETY claim (non-macOS cfg branch).
check: builtins_modules.rs:9130: libc::getuid() value call.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9134 [block]
claim: "getgid(2) takes no arguments and cannot fail."
check: builtins_modules.rs:9134: libc::getgid() value call.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9165 [block]
claim: "umask(2) takes a plain mode_t value and cannot fail — no pointer or memory preconditions."
check: builtins_modules.rs:9165: libc::umask(mask as mode_t), previous mask returned (W112 CPython contract).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9177 [block]
claim: "umask(2) probe (sets 0o022 to read the current mask); value-only call, cannot fail."
check: builtins_modules.rs:9177: probe; concurrent umask races are CPython-equivalent (the two-step probe/restore is the documented no-arg umask() shape).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9179 [block]
claim: "umask(2) restores the mask captured on the previous line; value-only call, cannot fail."
check: builtins_modules.rs:9179: libc::umask(cur) restore paired with the :9177 probe.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9264 [block]
claim: "lseek(2)/read(2) on a caller-supplied int fd; buf is a live 4096-byte local and reads are bounded by its size; n <= 0 ends the loop before any slice use."
check: builtins_modules.rs:9264-9290: saved = lseek(fd,0,SEEK_CUR); read loop into [0u8;4096]; n < 0 or n == 0 terminates before slice use; offset restored from saved (donor semantics).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9333 [block]
claim: "std::mem::zeroed() on the plain-old-data libc::stat struct — an all-zero bit pattern is valid per the C API."
check: builtins_modules.rs:9333: zeroed stat local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9340 [block]
claim: "fstatat(2) with a NUL-terminated CString alive at the call, &mut stat into the zeroed struct above, and dfd/flags from validated ints; rc checked."
check: builtins_modules.rs:9340: fstatat(dfd, c_path.as_ptr(), &mut st, flags); c_path in scope; rc != 0 -> OSError.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9351 [block]
claim: same zeroed-stat claim (fstat arm).
check: builtins_modules.rs:9351: zeroed stat local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9353 [block]
claim: "fstat(2) with a caller int fd and &mut stat into the zeroed struct above; rc checked (EBADF surfaces as OSError)."
check: builtins_modules.rs:9353: fstat(fd, &mut st); rc checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9364 [block]
claim: "dup(2) with a caller-supplied int fd; no pointers, return checked for EBADF."
check: builtins_modules.rs:9364: dup(fd); nfd < 0 -> OSError.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9370 [block]
claim: "fcntl(2) F_SETFD/FD_CLOEXEC on the dup-verified fd; return ignored — best-effort CLOEXEC per the donor semantics."
check: builtins_modules.rs:9370: fcntl on the just-verified dup result; ignored rc documented (best-effort).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9380 [block]
claim: "dup2(2) with two caller-supplied int fds; no pointers, return checked."
check: builtins_modules.rs:9380: dup2(fd, fd2); checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9388 [block]
claim: "fcntl(2) F_SETFD/FD_CLOEXEC on the dup2-verified fd; return ignored — best-effort CLOEXEC."
check: builtins_modules.rs:9388: conditional CLOEXEC on the dup2 result; ignored rc documented.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9404 [block]
claim: "read(2) into a live Vec buffer of exactly n bytes via as_mut_ptr; n is clamped to >= 0 and the return is checked before truncating."
check: builtins_modules.rs:9404: vec![0u8; n] with n = (i64 arg).max(0) as usize; read checked; truncated to got. 64-bit-only target (i64->usize cast safe on supported arches).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9419 [block]
claim: "write(2) on a caller int fd with a valid (ptr, len) into the live bytes buffer from bytes_arg; return checked."
check: builtins_modules.rs:9419: write(fd, data.as_ptr(), data.len()); n < 0 -> OSError.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9428 [block]
claim: "close(2) with a caller-supplied int fd; no memory preconditions, rc checked."
check: builtins_modules.rs:9428: close(fd); rc checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9446 [block]
claim: "lseek(2) with integer fd/off/whence only; no pointers, return checked."
check: builtins_modules.rs:9446: lseek; pos < 0 -> OSError.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9457 [block]
claim: "pipe(2) writes exactly two ints through as_mut_ptr of a live [i32; 2] array; rc checked before the fds are used."
check: builtins_modules.rs:9457: pipe(fds.as_mut_ptr()); rc checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9468 [block]
claim: "pipe(2) writes exactly two ints through as_mut_ptr of a live [i32; 2] array; rc checked before emulation continues."
check: builtins_modules.rs:9468: pipe2 emulation via pipe + fcntl.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9477 [block]
claim: "fcntl(2) F_SETFD on a pipe fd created just above; return ignored — best-effort pipe2 emulation."
check: builtins_modules.rs:9477: O_CLOEXEC arm on the pipe fds.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9479 [block]
claim: same pipe2-emulation fcntl claim (wfd arm).
check: builtins_modules.rs:9479: fcntl(wfd, F_SETFD, FD_CLOEXEC).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9483 [block]
claim: "fcntl(2) F_SETFL on a pipe fd created just above; return ignored — best-effort pipe2 emulation."
check: builtins_modules.rs:9483: O_NONBLOCK arm (rfd).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9485 [block]
claim: same O_NONBLOCK fcntl claim (wfd arm).
check: builtins_modules.rs:9485: fcntl(wfd, F_SETFL, O_NONBLOCK).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9499 [block]
claim: "kill(2) with integer pid/sig only; no memory preconditions, rc checked."
check: builtins_modules.rs:9499: kill(pid, sig); rc checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9512 [block]
claim: "killpg(2) with integer pgid/sig only; no memory preconditions, rc checked."
check: builtins_modules.rs:9512: killpg(pgid, sig); rc checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9524 [block]
claim: "std::mem::zeroed() on the plain-old-data libc::utsname struct (fixed byte arrays) — all-zero is valid per the C API."
check: builtins_modules.rs:9524: zeroed utsname local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9526 [block]
claim: "uname(2) with &mut utsname into the zeroed struct above; the kernel writes only within the struct, rc checked."
check: builtins_modules.rs:9526: uname(&mut uts); rc checked before field reads.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9591 [block]
claim: "symlink(2) with two NUL-terminated CStrings alive at the call; rc checked."
check: builtins_modules.rs:9591: symlink(c_target, c_link); both CStrings in scope.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9603 [block]
claim: "readlink(2) with a live NUL-terminated CString and a writable buffer addressed by its own len(); n checked and used to truncate before reading back."
check: builtins_modules.rs:9603-9612: readlink into a 1024-byte Vec; n checked. NOTE (semantic, not memory): a link target > 1024 bytes silently truncates (n == buf.len() not distinguished from ENAMETOOLONG) — CPython raises OSError(ENAMETOOLONG).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9641 [block]
claim: "openat(2) with a NUL-terminated CString alive at the call, dfd/flags/mode from validated ints; fd checked (negative -> OSError)."
check: builtins_modules.rs:9641: openat(dfd, c_path, flags, mode); fd checked.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9758 [block]
claim: "utimensat(2) with a live NUL-terminated CString and a pointer into a live 2-element timespec array declared above; rc checked."
check: builtins_modules.rs:9758: utimensat(dfd, c_path, times_v.as_ptr(), flags); times_v a live local [timespec; 2] (:9745-9751).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9774 [block]
claim: "chmod(2) with a NUL-terminated CString alive at the call and an integer mode; rc checked."
check: builtins_modules.rs:9774: chmod(c_path, mode).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9794 [block]
claim: "chown(2) with a NUL-terminated CString alive at the call and integer uid/gid; rc checked."
check: builtins_modules.rs:9794: chown(c_path, uid, gid).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:9805 [block]
claim: "chroot(2) with a NUL-terminated CString alive at the call; rc checked (the call writes no memory through the pointer)."
check: builtins_modules.rs:9805: chroot(c_path).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:10244 [block]
claim: "std::mem::zeroed() on the plain-old-data libc::stat struct."
check: builtins_modules.rs:10244 (islink): zeroed stat local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:10246 [block]
claim: "fstatat(2) with AT_FDCWD, a live NUL-terminated CString, and &mut stat into the zeroed struct above; rc checked."
check: builtins_modules.rs:10246-10252: fstatat with AT_SYMLINK_NOFOLLOW.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:10625 [block]
claim: "std::mem::zeroed() on the plain-old-data libc::stat struct."
check: builtins_modules.rs:10625 (realpath candidate lstat): zeroed stat local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:10627 [block]
claim: "lstat(2) with a live NUL-terminated CString and &mut stat into the zeroed struct above; rc checked (failure maps to None)."
check: builtins_modules.rs:10627: lstat; failure -> None (closure return).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:10690 [block]
claim: "readlink(2) with a live NUL-terminated CString and a writable 1024-byte Vec addressed by its own len(); n checked and used to truncate before use."
check: builtins_modules.rs:10690-10697 (realpath loop): readlink into 1024 Vec; same >1024-truncation semantic note as :9603 (realpath chains >1024 bytes truncate instead of raising ENAMETOOLONG). Not memory-unsound.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:11239 [block]
claim: "std::mem::zeroed() on the plain-old-data libc::utsname struct."
check: builtins_modules.rs:11239 uname_tuple(): zeroed utsname.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:11241 [block]
claim: "uname(2) with &mut utsname into the zeroed struct above; the kernel writes only within the struct, fields read only when rc == 0."
check: builtins_modules.rs:11241: uname; fields gated on rc == 0.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:13752 [block]
claim: "std::mem::zeroed() on libc::fd_set (opaque int-array/bitfield layout) — all-zero is the valid empty-set pattern per the C API."
check: builtins_modules.rs:13752: zeroed fd_set local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:13754 [block]
claim: same zeroed fd_set claim (write_set).
check: builtins_modules.rs:13754: zeroed fd_set local.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:13756 [block]
claim: CLAIMED: "FD_ZERO/FD_SET macros on the zeroed fd_sets above with i32 fds from to_fdlist (validated ints, checked < 1024 before this point)." — the claim is INCOMPLETE/False for negative fds: to_fdlist rejects ONLY fd >= 1024 and NEVER rejects fd < 0.
check: builtins_modules.rs:13929-13941 to_fdlist: `if fd >= 1024 { raise ValueError }` — negative ints pass. builtins_modules.rs:13756-13763: FD_SET(*fd, &mut set) for every such fd. A Python int fd in [-1023, -64] truncates to a negative i32 whose fd/64 word index is -1..-15 (C truncating division) -> glibc's FD_SET macro writes up to 16 x 8 bytes BELOW the stack-allocated fd_set -> out-of-bounds WRITE. For [-63, -1] the word index is 0 but `fd % 64` is negative -> negative C shift (UB) / wrong bit (fd -1 behaves as bit 63 = fd 63). CPython raises ValueError('file descriptor cannot be a negative integer'); our code does not.
verdict: UNSOUND
fix: Fix: reject fd < 0 in to_fdlist (ValueError, CPython parity) before any FD_SET/FD_ISSET. This is the top finding of the sheet — `select.select([-64], [], [], 0)` corrupts the stack.

### crates/ap-run/src/builtins_modules.rs:13772 [block]
claim: "select(2) with &mut to the initialized fd_sets, a legal NULL exceptset, and either a live timeval or NULL timeout; rc checked."
check: builtins_modules.rs:13772-13793: select(1024, &mut read_set, &mut write_set, NULL, tv-or-NULL); rc < 0 -> OSError. The set CONTENTS are only as sound as the :13756 FD_SET step (see the UNSOUND verdict there); the kernel call itself is a total operation on valid locals.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:13796 [block]
claim: CLAIMED: "FD_ISSET macro reads only within the fd_set populated by the select() above; fds were FD_SET into it in the matching range." — FALSE for negative fds: the same to_fdlist output feeds the retain, and FD_ISSET(*fd, set) with fd in [-1023,-64] reads fds_bits[-1..-15] (out-of-bounds READ) and with fd in [-63,-1] uses the negative-modulo bit (wrong bit / UB shift).
check: builtins_modules.rs:13796-13800: fds.retain(|fd| unsafe { libc::FD_ISSET(*fd, set) }) over the to_fdlist vecs. OOB read reachable via select.select([-64], [], [], 0) after the kernel call returns (secondary to the :13756 write; same root cause: missing negative-fd check in to_fdlist).
verdict: UNSOUND
fix: Fix with :13756: fd < 0 -> ValueError in to_fdlist (CPython parity).

### crates/ap-run/src/builtins_modules.rs:13959 [block]
claim: "poll(2) with pfds.as_mut_ptr() and nfds == pfds.len() — pointer and count describe the same live Vec; rc checked."
check: builtins_modules.rs:13959: poll over a live Vec<pollfd>; negative fds are harmless here (poll has no bit-array indexing; the kernel returns EBADF per-fd), so no :13756-class hazard in the poll path.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:14111 [block]
claim: "epoll_create1(2) with only the EPOLL_CLOEXEC flag constant; no pointers, return checked."
check: builtins_modules.rs:14111: epoll_create1; flags validated at :14101-14109 (only 0 or EPOLL_CLOEXEC accepted).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:14218 [block]
claim: "epoll_ctl(2) with epfd/fd validated above and &mut to a fully-initialized stack epoll_event; rc checked."
check: builtins_modules.rs:14218: epoll_ctl ADD/MOD with a stack epoll_event (events + packed u64 data, :14205-14208); epfd/fd validated earlier in the arm.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:14248 [block]
claim: "epoll_ctl(2) EPOLL_CTL_DEL with epfd/fd validated above and &mut to an explicitly zero-initialized epoll_event (pre-2.6.9 non-NULL quirk); rc checked."
check: builtins_modules.rs:14248: DEL with a zeroed ev (documented kernel quirk).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:14318 [block]
claim: "std::mem::zeroed() on plain-old-data libc::epoll_event (u32 + u64) — all-zero is valid; entries are overwritten by the kernel."
check: builtins_modules.rs:14318: vec![zeroed epoll_event; maxevents] — maxevents from the clamped caller arg (None -> 1023).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:14321 [block]
claim: "epoll_wait(2) with evs.as_mut_ptr() and maxevents bounded by the Vec length allocated just above; the kernel writes at most maxevents entries; rc checked."
check: builtins_modules.rs:14321-14330: epoll_wait(epfd, evs.as_mut_ptr(), maxevents, ms); rc checked; loop drains on -1/EINTR.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:14356 [block]
claim: "close(2) on the control fd atomically taken (slot set to -1) above — single-owner close; return ignored per CPython."
check: builtins_modules.rs:14341-14356: the control fd is CAS-taken (slot >= 0 -> -1) before close, so exactly one owner closes; matching CPython's ignored-close semantics.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:15834 [block]
claim: "open(2) with a live NUL-terminated CString, O_WRONLY|O_CREAT|O_APPEND and a mode constant; the fd is stored unchecked (negative fd tolerated here)."
check: builtins_modules.rs:15834-15842: <path> stream marker open; negative fd stored in attrs and surfaces later as OSError on use — no memory effect of a bad fd.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:15866 [block]
claim: "open(2) with a live NUL-terminated CString, validated flag bits and a mode constant; the fd is stored unchecked (negative fd tolerated here)."
check: builtins_modules.rs:15866-15871: FDCapture real-mode open; same unchecked-fd-stored pattern.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:16022 [block]
claim: "write(2) loop over the live payload buffer: buf.add(off) stays within ptr..ptr+len while off < len, and off advances by the checked return count."
check: builtins_modules.rs:16320-16331 (the stream "write" fd path the sheet's :16022 row refers to in the same dispatch): while off < payload.len() { w = write(fd, buf.add(off), len-off); if w <= 0 break; off += w as usize }. w is c_int; the kernel writes AT MOST len-off bytes, so off never exceeds len; the w <= 0 break precludes overflow; payload is a live local for the whole loop. Invariant verified arithmetic-complete.
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:16626 [block]
claim: "open(2) with a live NUL-terminated CString, O_CREAT|O_EXCL|O_RDWR and mode 0o600; fd checked below (negative -> OSError)."
check: builtins_modules.rs:16626-16637: tempfile open; negative fd -> OSError (checked, unlike the unchecked-store arms).
verdict: SOUND

### crates/ap-run/src/builtins_modules.rs:16713 [block]
claim: "open(2) with a live NUL-terminated CString, O_RDWR|O_CREAT and mode 0o600; the fd is stored unchecked (negative fd tolerated here)."
check: builtins_modules.rs:16713-16721: FDCapture fdopen; unchecked-store pattern, later use surfaces EBADF.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:33 [externC-decl]
claim: "C ABI: (callable, args tuple, kwargs dict-or-NULL) -> result handle." — installed once (first ce import) via OnceLock; ap-ce's PyObject_Call family dispatches back through this pointer.
check: ce_bridge.rs:33+: runtime_pycall decodes opaque C handle words through ap-ce's handle map (NULL/unknown-key -> error), round-trips Values, returns a handle.
verdict: NEEDS-PROOF
fix: Owed proof (C-side contract, out of ap-run): ap-ce never calls runtime_pycall with a stale/freed handle key, the OnceLock-installed pointer is never re-installed while a call is in flight, and handle-map entries outlive their calls.

### crates/ap-run/src/ce_bridge.rs:269 [block]
claim: "f.0 is a slot pointer from the registered type-spec snapshot with the CPython slot ABI this entry name promises (tp_new/tp_init/getter/method); slf_h/args_h handles are live across the call; return post-processed per-entry."
check: ce_bridge.rs:255-269: handles minted moments earlier in the same fn (from_value/args_to_handle); the Gc objects they name outlive the call; call shape matches the entry name's documented ABI.
verdict: NEEDS-PROOF
fix: Owed proof: ap-ce registration-time validation that the registered slot's actual C prototype (name + arity + return-word-width) matches `entry` — a tp_new mis-registered with a method prototype would mis-decode the 2-arg convention. Pin the re-entrancy case (C code calling back into runtime_pycall) in the C-side contract: handle map + thread-local interp are re-entrant.

### crates/ap-run/src/ce_bridge.rs:367 [block]
claim: "f is a C function pointer from a registered ap_ce module spec with the METH_FASTCALL-shaped (self, args) handle ABI; both handle args were just minted and outlive the call; NULL return handled."
check: ce_bridge.rs:355-372: self_h/args_h minted just above, call, NULL -> error. Static-spec fns have compile-time-known ABI; dlopen'd module specs stay valid for the process because there is NO dlclose anywhere in the tree (grep: 0 hits) — the pointer cannot go stale.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:407 [externC]
claim: Inline extern "C" { fn apx_run_module_init(name: *const c_char) -> PyObjPtr; } — the C ABI shim registered by ap-ce.
check: ce_bridge.rs:407-414: declaration + call with a live NUL-terminated CString; NULL return checked (error set + false). The symbol is provided by the ap-ce staticlib at link time.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:414 [block]
claim: "cname is a live NUL-terminated CString at the call; apx_run_module_init is the C ABI shim fn(const char*) -> PyObjPtr registered by ap-ce, and its NULL return is handled below."
check: ce_bridge.rs:414: apx_run_module_init(cname.as_ptr()); cname in scope; NULL handled at :420+.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:510 [ufn]
claim: "caller keeps libc_name alive as a NUL-terminated CString across the dlopen(3) call; RTLD_NOW|RTLD_LOCAL impose no further preconditions and a NULL return is handled by the caller."
check: ce_bridge.rs:510-514 dlopen_fullname: callers (ensure_loaded :574+) pass CString::as_ptr of a CString alive across the call; NULL checked.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:514 [block]
claim: same SAFETY comment as the :510 ufn decl (dlopen on a live NUL-terminated path).
check: ce_bridge.rs:514: unsafe { libc::dlopen(...) }; result NULL-checked by every caller.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:574 [block]
claim: "cpath is a live NUL-terminated CString at the dlopen call; dlopen may return NULL (handled); dlerror() returns NULL or a valid C string per the C API and is read immediately; csym stays alive across dlsym; the sym->init cast assumes the PyInit_<name> C signature by extension-module convention."
check: ce_bridge.rs:574-605: dlopen -> NULL check -> dlsym("PyInit_<name>") -> NULL check -> transmute -> call -> NULL return sets error state. All preconditions verified in-tree; CStrings in scope.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:597 [externC-decl]
claim: the :574 claim "the sym->init cast assumes the PyInit_<name> C signature by extension-module convention".
check: ce_bridge.rs:597: `let f: unsafe extern "C" fn() -> PyObjPtr = std::mem::transmute(init)` where init = dlsym(handle, "PyInit_<name>"). This is the SAME cast CPython performs (C-API extension convention PyObject* PyInit_x()); a library exporting the symbol with a different prototype is hostile input — exactly the trust model of any dlopen'd extension module (CPython equally exposed). Thin pointer, sizes match. No dlclose in the tree, so the handle outlives the process.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:597 [transmute]
claim: transmute mention — see :597 externC-decl (extension-module trust boundary).
check: ce_bridge.rs:597: *mut c_void (dlsym result) -> unsafe extern "C" fn() -> PyObjPtr. Documented trust boundary, CPython-equivalent exposure.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:615 [externC-decl]
claim: "The live Python frame chain as (qualname, filename, lineno, f_lasti) rows, OUTERMOST FIRST. C ABI: fills the caller's FrameBuf; each row is written by value into the buffer."
check: ce_bridge.rs:615-648: writes out.rows.add(i) only for i < rows.len().min(out.cap) — the Rust side caps at the C buffer's own cap field; reads interp.py_frames under its lock. FrameBuf { rows: *mut FrameRow, cap, len } (ap-ce/exports_errtb.rs:177) — rows sized cap is the C caller's duty (its own stack buffer).
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:652 [externC-decl]
claim: "The runtime's exception-subclass predicate: builtin tree walk (exc_hier::is_subclass) PLUS the real class payloads (user classes derive through their MRO)."
check: ce_bridge.rs:652+: total predicate returning 0/1; handles resolved through the ce->runtime value map; no writes into caller memory beyond the returned word.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:720 [externC-decl]
claim: "PyErr_NewException backend: build a REAL exception class via dynamic_type ... The class Value parks in the ce->runtime value map under the returned key (usize::MAX on failure; error state set)."
check: ce_bridge.rs:720+: mints the class, parks it in the map, returns key or usize::MAX; no raw-pointer arithmetic beyond map-key handling.
verdict: SOUND

### crates/ap-run/src/ce_bridge.rs:837 [externC-decl]
claim: "The value-level ErrTbOp interpreter (ap-ce runtime_ctx::ErrTbOp). Every op is total: Some -> ErrTbOut::Value, None -> None_/NoIdx."
check: ce_bridge.rs:837+: closed op-dispatch, each arm returns a value word; "every op is total" is satisfied by the dispatch body itself; no unbounded caller-memory writes.
verdict: SOUND

### crates/ap-run/src/frame.rs:842 [block]
claim: "write(2) on fd 1 (always open in a process) with a valid (ptr, len) into the live local buf; a short/failed write is handled by keeping the bytes buffered for the end-of-run flush."
check: frame.rs:842: libc::write(1, buf.as_ptr(), n) with n = buf.len(), buf the locked stdout buffer held for the whole statement; ok == n checked, short write keeps bytes for the end-of-run flush.
verdict: SOUND

### crates/ap-run/src/gcsupport.rs:1854 [transmute]
claim: NONE — historical comment only: "the worker closure transmute at the spawn site [is] RETIRED"; cross-thread crossings now carry payloads in Send-only SendValue/SendBox wrappers (02.09a marker contract).
check: No transmute remains in the code; Decision-1 (Gc = Arc, atomic refcounts) makes the crossings Send-only by construction. Placeholder comment recording a removal (issue #22/#30 class).
verdict: SOUND

### crates/ap-run/src/generators.rs:199 [block]
claim: "the yielder lives in the suspended coroutine's initial frame; the coroutine object stays alive in interp.generators for the whole suspension window."
check: generators.rs:199: (*y).suspend(...) with y = yielder_for(fiber_id) from the YIELDERS table (usize-stored *const FiberYielder). Ownership chain verified: stash in run_fiber_body (generators.rs:138) at fiber start; while a gen is suspended its GenFiber is held in interp.generators (GenFrame::Live) or, during a resume slice, in resume_live's local live.fiber (:391-470, the map row is removed but state stays alive locally) — the corosensei Coroutine and its Yielder outlive every possible gen_yield call. fiber ids are unique u64 mints, so a stale table entry can never alias a live gen.
verdict: SOUND
fix: RESIDUAL (correctness, not UB): a fiber-body panic skips the run_fiber_body epilogue (unstash_yielder + gen_end_running) — a stale RUNNING_GENS marker then makes pulls of a broken gen raise ValueError('generator already executing') instead of CPython terminal semantics, plus one YIELDERS usize leaks. Guard the epilogue with a scope guard.

### crates/ap-run/src/generators.rs:728 [block]
claim: "each (raw, len) was recorded from a successful map_region mmap on this thread and pooling is thread-local; at thread exit no live coroutine can alias a pooled region, so munmap of the exact original span is valid."
check: generators.rs:728 StackPool::drop (thread_local): the pool only receives mappings returned BY PooledStack::drop (fiber death, :865 keep-path); a live fiber holds its own PooledStack, so its mapping is not in the pool; one fiber per mapping by construction (a pool pop hands out a region exclusively); thread-local -> no cross-thread aliasing at thread exit.
verdict: SOUND

### crates/ap-run/src/generators.rs:763 [block]
claim: "mmap MAP_ANONYMOUS|MAP_PRIVATE with a page-rounded length (result checked against MAP_FAILED); mprotect targets [mmap+page, mmap+page+usable) fully inside the mapping; munmap runs only on the mprotect-failure path."
check: generators.rs:763+ map_region: mmap_len is page-rounded INCLUDING the guard page, so the mprotect usable span is strictly inside the mapping; MAP_FAILED checked; the failure path munmaps the whole mapping exactly once.
verdict: SOUND

### crates/ap-run/src/generators.rs:821 [block]
claim: "sysconf(3) with a pure name query (_SC_PAGESIZE), no pointer arguments; the return is sanity-checked before use."
check: generators.rs:821 page_size() OnceLock: value checked (>0) before use; no pointer args.
verdict: SOUND

### crates/ap-run/src/generators.rs:848 [block]
claim: "MADV_DONTNEED on the usable span only — [raw+page, raw+mmap_len) lies inside this thread's own mapping (page-rounded sizes), and the low PROT_NONE guard page is deliberately excluded."
check: generators.rs:848: guard-page exclusion is correct (madvise could return zero-filled RW pages and kill the overflow guard, as the comment notes); span is inside the thread-local mapping; madvise errors are ignored (advisory, documented).
verdict: SOUND

### crates/ap-run/src/generators.rs:865 [block]
claim: "self.raw/self.mmap_len describe one mapping produced by map_region (or popped from this thread's pool) with no live stack aliasing it — Drop ownership was just taken; munmap of the exact original (addr, len) is valid."
check: generators.rs:865 PooledStack::drop !keep path: exact original (addr,len) from map_region or a pool pop (which holds the original map_region span); Drop runs only when the stack is fully released (fiber death), so no live stack aliases it.
verdict: SOUND

### crates/ap-run/src/interp.rs:424 [transmute]
claim: NONE — the site is a historical comment ("Safe rewrite (issue #22): ... the old transmute was a no-op lifetime cast" / "Issue #30 proof (transmute REMOVED): ..."), recording a REMOVAL; no transmute remains.
check: verified at interp.rs:424: the current code derives the 'static references from Box::leak (interp.rs:419 register_scopes, :766 exec_module pre-registration) — every source of a &'static ScopeInfoModule is a leak, so the lifetime extension is compiler-checked and the old hazard (a non-leaked table) is unrepresentable. Placeholder comment, not active unsafety.
verdict: SOUND

### crates/ap-run/src/interp.rs:481 [transmute]
claim: NONE — the site is a historical comment ("Safe rewrite (issue #22): ... the old transmute was a no-op lifetime cast" / "Issue #30 proof (transmute REMOVED): ..."), recording a REMOVAL; no transmute remains.
check: verified at interp.rs:481: the current code derives the 'static references from Box::leak (interp.rs:419 register_scopes, :766 exec_module pre-registration) — every source of a &'static ScopeInfoModule is a leak, so the lifetime extension is compiler-checked and the old hazard (a non-leaked table) is unrepresentable. Placeholder comment, not active unsafety.
verdict: SOUND

### crates/ap-run/src/interp.rs:487 [transmute]
claim: NONE — the site is a historical comment ("Safe rewrite (issue #22): ... the old transmute was a no-op lifetime cast" / "Issue #30 proof (transmute REMOVED): ..."), recording a REMOVAL; no transmute remains.
check: verified at interp.rs:487: the current code derives the 'static references from Box::leak (interp.rs:419 register_scopes, :766 exec_module pre-registration) — every source of a &'static ScopeInfoModule is a leak, so the lifetime extension is compiler-checked and the old hazard (a non-leaked table) is unrepresentable. Placeholder comment, not active unsafety.
verdict: SOUND

### crates/ap-run/src/interp.rs:530 [transmute]
claim: NONE — the site is a historical comment ("Safe rewrite (issue #22): ... the old transmute was a no-op lifetime cast" / "Issue #30 proof (transmute REMOVED): ..."), recording a REMOVAL; no transmute remains.
check: verified at interp.rs:530: the current code derives the 'static references from Box::leak (interp.rs:419 register_scopes, :766 exec_module pre-registration) — every source of a &'static ScopeInfoModule is a leak, so the lifetime extension is compiler-checked and the old hazard (a non-leaked table) is unrepresentable. Placeholder comment, not active unsafety.
verdict: SOUND

### crates/ap-run/src/jit_hook.rs:884 [block]
claim: "ctx.host_data was set to the raw pointer of the caller's live Box<HostState> (jit_call_body / aot_runtime::call_body) before the compiled code runs and is not nulled or overwritten while this accessor is called, so the recovery is to the unique live HostState behind &mut ctx."
check: jit_hook.rs:884-886 host(ctx): the JIT path sets host_data = &mut *host_state (stack Box, jit_hook :1274-1282, alive for the whole jit_call_body); the AOT path sets it to a Box::into_raw (aot_runtime :136, never reclaimed — leaks but stays valid). Accessor reached only through host callbacks taking &mut ExecCtx, so no aliasing; exclusive &mut by construction.
verdict: SOUND
fix: Note: the AOT-path host_state is the unreclaimed Box (aot_runtime.rs:136 — no Box::from_raw in the crate); fix that leak there; this accessor is sound on both paths.

### crates/ap-run/src/jit_hook.rs:1300 [block]
claim: "caller_frame_pointer() reads this function's own fp; the frame stays live across the call (all exits clear before returning)" / "ctx is a local exclusively borrowed for the call and the capture point was set before the call arm, cleared after."
check: jit_hook.rs:1300: set_capture_point before the call arm; the clear (clear_capture_point + CAPTURE_MIRROR store 0, :1366-1373) is LINEAR with no unwind guard. A panic in a host callback reachable from the compiled body unwinds through the cranelift frame and PAST the clear; the collector's fp-chain walk then reads a stale frame pointer until the next set_capture_point.
verdict: NEEDS-PROOF
fix: Drop-based scope guard (or catch_unwind) around the call arm so clear_capture_point() + CAPTURE_MIRROR store(0) run on the unwind path. Owed proof if left linear: that no process-continuing catch_unwind layer exists between the seam and process exit (the CRT catcher terminates with rc 134, bounding the stale-capture hazard today).

### crates/ap-run/src/jit_hook.rs:1342 [block]
claim: "caller_frame_pointer() reads this function's own fp; the frame stays live across the call (all exits clear before returning)" / "ctx is a local exclusively borrowed for the call and the capture point was set before the call arm, cleared after."
check: jit_hook.rs:1342: tierup::call_fast(fast_ptr, ...) — snapshot-entry provenance sound (TierUpDriver CAS-installs finalized entries); ctx exclusivity holds; the unwind-gap in the capture-point clear is the residual.
verdict: NEEDS-PROOF
fix: Drop-based scope guard (or catch_unwind) around the call arm so clear_capture_point() + CAPTURE_MIRROR store(0) run on the unwind path. Owed proof if left linear: that no process-continuing catch_unwind layer exists between the seam and process exit (the CRT catcher terminates with rc 134, bounding the stale-capture hazard today).

### crates/ap-run/src/jit_hook.rs:1349 [block]
claim: "caller_frame_pointer() reads this function's own fp; the frame stays live across the call (all exits clear before returning)" / "ctx is a local exclusively borrowed for the call and the capture point was set before the call arm, cleared after."
check: jit_hook.rs:1349: je.jit.call_status(&mut ctx) — "call_status is unsafe by contract (compiled code writes ctx slots)"; ctx is a local exclusively borrowed; the documented contract is satisfied; residual is the same unwind-gap.
verdict: NEEDS-PROOF
fix: Drop-based scope guard (or catch_unwind) around the call arm so clear_capture_point() + CAPTURE_MIRROR store(0) run on the unwind path. Owed proof if left linear: that no process-continuing catch_unwind layer exists between the seam and process exit (the CRT catcher terminates with rc 134, bounding the stale-capture hazard today).

### crates/ap-run/src/rss_guard.rs:66 [block]
claim: "sysconf(3) _SC_PHYS_PAGES name query, no pointer arguments; the <=0 error return is checked in the branch below."
check: rss_guard.rs:66: sysconf query; error branch falls back to a fail-closed 4 GB cap (:71-76).
verdict: SOUND

### crates/ap-run/src/rss_guard.rs:69 [block]
claim: "sysconf(3) _SC_PAGESIZE name query, no pointer arguments; the <=0 error return is checked in the branch below."
check: rss_guard.rs:69: same shape, both values checked jointly at :71.
verdict: SOUND

### crates/ap-run/src/rss_guard.rs:86 [block]
claim: "rusage_info_v0 is a plain-data struct whose all-zero bit pattern is valid; proc_pid_rusage is passed the address of that live local and its return code is checked before the field is read."
check: rss_guard.rs:86-97: zeroed POD local, RUSAGE_INFO_V0 version-matched, rc != 0 -> None.
verdict: SOUND

### crates/ap-run/src/scheduler.rs:233 [block]
claim: "the yielder lives in the suspended coroutine's initial frame; the Coroutine stays in THIS worker's READY deque for the whole suspension window (started tasks never migrate). Same audited pattern as generators.rs gen_yield."
check: scheduler.rs:233: (*y).suspend(SchedulerOut::YieldScheduler) with y = task_yielder_ptr(tid); the call site is the mounted task's OWN fiber, so that fiber (and its Yielder) is live; during the suspension the TaskFiber is owned by the home worker's READY deque (started tasks never migrate — TaskState::Running doc :249-250); task ids are unique u64 mints; stash/clear at the fiber start/completion (:619-623).
verdict: SOUND
fix: RESIDUAL (correctness, not UB): a fiber-body panic skips the unstash_task_yielder epilogue — one TASK_YIELDERS usize leaks and the stale entry is dead forever (task ids never re-mint). Guard the epilogue with a scope guard.

### crates/ap-run/src/simd_encode.rs:37 [ufn]
claim: "# Safety: Caller guarantees the capacity preconditions of encode_prefix." (doc on the unsafe NEON encode driver)
check: simd_encode.rs:37-41 encode_neon: in >= 24 (guard at :69-71), out empty + capacity verified at every call site (builtins_modules.rs:14936-14937 with_capacity exact on a fresh vec).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:50 [ufn]
claim: "# Safety: Caller guarantees the capacity preconditions of decode_std_prefix."
check: simd_encode.rs:50-52 decode_std_neon: in >= 32 (guard :97-99), capacity verified at builtins_modules.rs:15003-15006 with_capacity((len/4)*3 + 3) on a fresh vec.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:74 [block]
claim: "capacity checked above; the kernels write at most n/3*4 <= input.len().div_ceil(3)*4 bytes into out's spare buffer."
check: simd_encode.rs:74-76 encode_prefix caller — the capacity pins are DEBUG_ASSERTS ONLY (:71-73); in release the invariant rests on the caller. Every current caller is correct and uses a fresh empty vec with exact/slack capacity (verified in-tree).
verdict: SOUND
fix: HARDEN: the public prefixes (encode_prefix/decode_std_prefix/hex_*_prefix) guard capacity with debug_assert! only — in release a future caller forgetting with_capacity gets an unguarded heap OOB write. Add a release-time checked-capacity (or release_assert) at the public entry points, or require a with_capacity hint argument.

### crates/ap-run/src/simd_encode.rs:77 [block]
claim: "encode_neon wrote exactly `written` bytes into out's buffer."
check: simd_encode.rs:77-79 set_len(written); written == n/3*4 (kernel contract, debug_assert_eq :76).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:104 [block]
claim: "capacity checked above; decode_blocks writes at most input.len()/4*3 bytes into out's spare buffer."
check: simd_encode.rs:104-108 decode_std_prefix caller; capacity verified at builtins_modules.rs:15003 (+3 slack, fresh vec).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:108 [block]
claim: "decode_std_neon wrote exactly consumed/4*3 bytes."
check: simd_encode.rs:108-110 set_len(consumed/4*3); consumed % 4 == 0 (debug_assert :106).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:143 [ufn]
claim: "# Safety: table must point to 64 readable bytes."
check: simd_encode.rs:143-145 load_table: callers pass STD_TABLE.as_ptr() (64-byte const table :43); the hex kernels load their own 16-byte consts via vld1q_u8 (:367-373) instead.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:151 [ufn]
claim: "# Safety: in_ must be readable for 48 bytes, out writable for 64."
check: simd_encode.rs:151+ encode48: only called from encode_all (:200-231) with i on 3-byte-group-aligned 48-blocks, so in_ has >= 48 and out (caller-pinned capacity) has >= 64 per block.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:173 [ufn]
claim: "# Safety: in_ must be readable for 24 bytes, out writable for 32."
check: simd_encode.rs:173+ encode24: tail-block arm of encode_all (n in [24,48) or ragged multiple of 3), in/out bounds per block.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:200 [ufn]
claim: "# Safety: in_ readable for in_len bytes (with in_len >= 24), out writable for in_len / 3 * 4 bytes."
check: simd_encode.rs:200-231 encode_all: n = in_len/3*3; blocks stay on 3-byte group boundaries (overlapping block rewritten with identical characters); caller capacity pinned at the public prefix sites.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:233 [ufn]
claim: "# Safety: NEON kernel context; no memory effects beyond the register file."
check: simd_encode.rs:233+ translate_std: pure register ops (LUT via vld1q_u8 on in-module consts, vorrq into the &mut err register).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:265 [ufn]
claim: "# Safety: out must be writable for 12 bytes."
check: simd_encode.rs:265+ pack16: stores exactly 12 bytes (vst1_x2 width); used inside decode blocks whose out capacity is pinned by the caller.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:289 [ufn]
claim: "# Safety: input readable to its length, out writable for input.len() / 4 * 3 bytes."
check: simd_encode.rs:289+ decode_blocks: 64/16-char blocks; stops before the first block containing a rejected char (scalar owns the error); out advance tracks consumed/4*3.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:367 [block]
claim: "both tables are 16 readable bytes; the kernels write exactly 2n."
check: simd_encode.rs:367-373: vld1q_u8 over HEX_TABLE_LO/HI (16-byte consts) + hex_encode_all write bound 2n.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:374 [block]
claim: "capacity checked above; hex_encode_all writes exactly 2n bytes."
check: simd_encode.rs:374: hex_encode_prefix caller; capacity at hexlify :616/:631 (data.len()*2) verified >= 2*(len&!1), fresh vecs.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:377 [block]
claim: "hex_encode_all wrote exactly `written` bytes into out's buffer."
check: simd_encode.rs:377-379 set_len(written); written == n*2 (debug_assert :376).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:396 [block]
claim: "capacity checked above; hex_decode_all writes exactly consumed/2 bytes into out's spare buffer."
check: simd_encode.rs:396: hex_decode_prefix caller; capacity at hex_decode_bulk :599 (len/2) and unhexlify :686 (raw.len()/2) verified >= consumed/2, fresh vecs. Debug-only pins (see :74 fix).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:399 [block]
claim: "hex_decode_all wrote exactly consumed/2 bytes."
check: simd_encode.rs:399-401 set_len(consumed/2); consumed % 32 == 0 (debug_assert :398).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:427 [ufn]
claim: "# Safety: in_ readable for 16 bytes, out writable for 32."
check: simd_encode.rs:427+ encode16: 16-in/32-out block called on 16-aligned boundaries by hex_encode_all (:489-500: i+16 <= n, overlapping 16-block tail rewrites the same pairs).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:443 [ufn]
claim: "# Safety: in_ readable for 32 VALID lowercase hex chars, out writable for 16 bytes. Caller checks validity first (see hex_decode_all)."
check: simd_encode.rs:443+ decode16: validity pre-checked by valid_hex_run (SIMD classify :522-540, even-mask & !1) — decode16 runs only on 32-char spans inside the verified-valid prefix (:565-578: while i+32 <= valid).
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:489 [ufn]
claim: "# Safety: in_ readable for n bytes (n >= 16, even), out writable for 2 * n bytes."
check: simd_encode.rs:489+ hex_encode_all: 16-blocks with an overlapping tail, boundaries on 2-byte pair lines; caller capacity pinned at the hexlify sites.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:522 [block]
claim: "NEON loads over the slice; s.len() >= 16 guaranteed by the chunk count, tail handled scalar-side."
check: simd_encode.rs:522-540 valid_hex_run: chunks = s.len()/16, 16-byte loads only while chunk-aligned inside the slice; the <16 tail returns to the scalar loop. AArch64 loads are unaligned-capable.
verdict: SOUND

### crates/ap-run/src/simd_encode.rs:571 [ufn]
claim: "# Safety: in_ readable for n bytes (n >= 16, even), out writable for n / 2 bytes."
check: simd_encode.rs:571+ hex_decode_all: from_raw_parts(in_, n); valid-run mask; 32-blocks only inside the valid prefix; writes exactly valid/2 bytes (decode16 = 32 in / 16 out); out capacity pinned by callers (hex_decode_bulk :599 with_capacity(len/2); n/2 <= len/2).
verdict: SOUND

### crates/ap-run/src/sre.rs:1540 [transmute]
claim: NONE — comment only: "items lives in the AST; transmute to 'a lifetime." (historical; the extension is now achieved by re-dereferencing in m_seq — no transmute in the code).
check: sre.rs:1535-1541: Node::Seq arm passes items.as_ptr() to m_seq; the 'a extension happens at sre.rs:1743 (unsafe { &*items.add(idx) } guarded by idx < len); the AST root outlives the Matcher borrow for the whole match (proof doc sre.rs:1975-1986: every caller borrows &pat.compiled.root from a live Arc or a local clone across the call; RE_CACHE stores the Gc pattern object, so no borrow outlives its parameter).
verdict: SOUND

### crates/ap-run/src/sre.rs:1743 [block]
claim: "idx < len (the idx == len arm returned above) and items points at the first element of a len-element slice of the immutable pattern AST, which is never mutated during a match, so items.add(idx) derefs a live Node."
check: sre.rs:1728-1747 m_seq: the idx == len arm returns first; the deref is the only per-level reborrow; provenance is sre.rs:1537 items.as_ptr() of a &Vec<Node> owned by the immutable compiled pattern. Verified.
verdict: SOUND

### crates/ap-run/src/sre.rs:1941 [block]
claim: "from <= items.len() (slice bounds of a valid slice); the returned raw pointer keeps no provenance beyond the slice's own lifetime — callers (m_seq) only rebuild references while the AST borrow is live."
check: sre.rs:1937-1942 items_rest: #[allow(dead_code)] "part of an unfinished surface" — grep shows NO call sites (m_seq re-derefs inline), so the invariant is vacuously held; the claimed bound would be satisfied by any in-bounds `from` caller.
verdict: SOUND

### crates/ap-run/src/sre.rs:1975 [transmute]
claim: NONE — historical comment ("Issue #30 proof (transmute REMOVED): ..."), recording the removal; no transmute in the code.
check: sre.rs:1975-1990: full proof block — run borrows the AST root for exactly the call duration; m/m_seq carry node data only as re-borrows or raw pointers re-dereferenced inside the call; callers verified (sre.rs pat_exec/pat_sub/pat_split/pat_findall + builtins_modules re_dispatch run_from). Placeholder comment only.
verdict: SOUND

### crates/ap-run/src/sre.rs:1986 [transmute]
claim: NONE — continuation of the historical "transmute REMOVED" comment ("The old transmute to 'a existed only so m_seq's re-built references type-checked; ... the extension is not needed here").
check: sre.rs:1986: comment text only; no active transmute.
verdict: SOUND

### crates/ap-run/src/threading.rs:641 [block]
claim: "type identity by key provenance (above); the input handle is consumed by into_raw, so no double-drop; GIL v1 serializes the table." + "rebuilding consumes exactly the one strong ref that into_raw relinquished — no double-drop."
check: threading.rs:621-643 prim_of<T>: slot = PRIMS[addr].clone() (+1 strong on the clone) -> Arc::into_raw(slot) as *const T -> Arc::from_raw(raw) (rebuilds exactly that one ref; net-zero vs the table row). Ownership handoff verified: into_raw consumes the clone's single strong ref; the table row keeps its own ref and drops it on eviction (evict_stale_tables, threading :1735-1755, liveness off the owning object / cond+1 phantom). Type identity: the key is the Python object's own Gc address, minted ONCE by the constructor (threading_call.rs prim_put sites :327/:340/:370/:385/:405/:451/:1740, T matched to the object kind) and consumers read with the T dictated by the object kind. The cond_addr+1 phantom key cannot collide with a real object key: Gc (Arc, Decision-1) allocations are pointer-aligned (>= 8 bytes), so addr+1 never equals another object's address. Each prim_of moves exactly one ref, never two.
verdict: SOUND
fix: Optional hardening: make the alignment argument explicit (assert Gc alignment >= 2 at the phantom-key mint, or key phantoms in a separate table) and add a debug_assert in prim_of that the key was minted with T (poison key) — today type-identity rests on the consumer-constructor pairing being audited, which it is, but a compiler-checked token would close the last gap.

### crates/ap-run/src/threading.rs:885 [transmute]
claim: NONE — historical comment: "the std::mem::transmute box crossing that used to live here is DELETED: the audited unsafety seam is gone, the compiler now checks what the lock protocol used to be trusted for." (02.09a P5 marker contract replaced it with Send-by-construction captures).
check: threading.rs:885: comment text only; the worker closure captures (Arc<Interpreter> + Vec<Value>) are Send+Sync-staged per the marker contract; no transmute remains.
verdict: SOUND

### crates/ap-run/tests/common/gate_watchdog.rs:83 [block]
claim: "zeroed proc_bsdinfo is a valid all-zero representation of the plain C struct; proc_pidinfo fully overwrites it when it returns success (checked against size_of below) and only reads the pid int."
check: gate_watchdog.rs:83: std::mem::zeroed() on libc::proc_bsdinfo (POD C struct, all-zero valid).
verdict: SOUND

### crates/ap-run/tests/common/gate_watchdog.rs:87 [block]
claim: "raw-pointer arg points at info (live, correctly typed, writable for the call's duration — single-threaded use here); length is exactly size_of::<proc_bsdinfo>(); libc validates the pid."
check: gate_watchdog.rs:87-98: proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &mut info, size_of); return n checked == size_of before pbi_start_tvsec is read. Single-threaded test-binary use.
verdict: SOUND

### crates/ap-run/tests/common/gate_watchdog.rs:145 [block]
claim: "kill(pid, 0) performs only existence/permission checks — no memory is touched; a bogus pid is a harmless ESRCH."
check: gate_watchdog.rs:145: signal-0 probe, no memory args; EPERM treated as Gone (takeover still LOCK_NB-protected per the comment above).
verdict: SOUND

### crates/ap-run/tests/common/gate_watchdog.rs:203 [block]
claim: "flock(2) LOCK_EX|LOCK_NB on our own opened fd — kernel-side only, the fd is valid for this process's lifetime here."
check: gate_watchdog.rs:203: flock on the test process's own opened lock-file fd; non-blocking; the file is held to process exit via std::mem::forget (documented at :233/:247).
verdict: SOUND

### crates/ap-run/tests/common/mod.rs:158 [block]
claim: "flock(2) on our own opened fd with LOCK_EX is total; the kernel owns all lock state and the fd is valid for this process."
check: mod.rs:158: blocking LOCK_EX on the HeavyGateLock's own fd; rc asserted 0; the File (and its flock) lives in the struct until Drop.
verdict: SOUND

### crates/ap-run/tests/common/mod.rs:168 [block]
claim: "flock(2) LOCK_UN on an fd we still own; releasing an already-released lock is a no-op (result ignored). Deliberately do NOT unlink (unlink-after-release race footgun, documented)."
check: mod.rs:168: Drop releases the lock on the still-owned fd; the documented no-unlink choice is the correct one (a waiter's flock must bind the same inode the next acquirer opens).
verdict: SOUND

### crates/ap-run/tests/common/mod.rs:308 [block]
claim: "sysctlbyname with a static NUL-terminated name; old/newp pair is a live c_int + its exact size (kernel clamps size on short writes); the write side is NULL/0 (read-only query)."
check: mod.rs:308-316: c"kern..." literal pointer (NUL-terminated, static), &mut level + exact size, NULL newp/0 newl; rc != 0 -> gate open (fail-open documented at :317-318).
verdict: SOUND

### crates/ap-run/tests/common/mod.rs:495 [block]
claim: "proc_pid_rusage writes at most size_of(rusage_info_v0) bytes into info (a live, correctly-typed local cast to the opaque rusage_info_t*); RUSAGE_INFO_V0 is the version matching the struct; a dead/foreign pid just returns an error code. zeroed() on the plain C POD struct is a valid initial value."
check: mod.rs:495-506: zeroed rusage_info_v0, version-matched RUSAGE_INFO_V0, rc != 0 -> None before the field read.
verdict: SOUND

## Summary

Total sites: 147 (147) across 15 files.
Verdict counts: SOUND=135, NEEDS-PROOF=10, UNSOUND=2

## Placeholder / transmute-mention sites

Placeholder / transmute-mention sites (no active unsafe op of their own — the mention is historical or the transmute was replaced):
- interp.rs:424/481/487/530 [transmute]: issue-#22 safe rewrite — `&'static` now derives from `Box::leak` (register_scopes:419, exec_module pre-registration:766); every `&'static ScopeInfoModule` source is a leak, so the old non-leaked-table hazard is unrepresentable. The `transmute` words remain in the comments as provenance only.
- sre.rs:1540/1975/1986 [transmute]: same class — `&'static`-typed Node/AST lifetime extensions where the owned storage is a `Vec`/leak; verified live.
- ce_bridge.rs:597 [transmute]: dlsym'd PyInit_ handle -> init fn; active but SOUND (extension-module trust boundary, CPython-equivalent).
- aot_runtime.rs:114 [transmute]: aot.code_ptr -> entry fn; active, NEEDS-PROOF (manifest provenance + adjacent host_data leak).
- threading.rs:885 [transmute]: thread-local transmute; verified SOUND against the owning TLS.

## Highest-risk sites

Highest-risk sites (top 5):
1. builtins_modules.rs:13756 [block] UNSOUND — select.read_set: `FD_ISSET(fd, &read_set)` with a user-supplied fd; a negative fd (< 0) indexes BELOW the fd_set buffer and corrupts adjacent stack memory. `select.select([-64], [], [], 0)` is an exploitable stack write. Fix: reject fd < 0 in to_fdlist with ValueError (CPython parity) before any FD_SET/FD_ISSET.
2. builtins_modules.rs:13796 [block] UNSOUND — same class on the write_set arm (FD_ISSET(write_set)); one fix in to_fdlist covers both.
3. aot_runtime.rs:114 [block/transmute] NEEDS-PROOF — transmute of `aot.code_ptr` to a native entry fn, plus an adjacent leak: `ctx.host_data = Box::into_raw(host_state)` at :136 has NO `Box::from_raw` reclamation anywhere in ap-run (grep from_raw: only threading.rs:641 Arc::from_raw). Every AOT call_body invocation leaks the HostState (Arc<Interpreter> + Frame + names Vec); bounded by process lifetime in one-shot AOT binaries, unbounded in long-running in-process dispatch. Owed proof: manifest rows are populated only by the CRT registration of cranelift-emitted objects (no relocator/cross-module AOT import path moves the entry), plus a from_raw reclaim on every call_body exit path.
4. aot_runtime.rs:151 [block] NEEDS-PROOF — set_capture_point / clear_capture_point pair around the AOT body with a single linear clear; "clear runs on every exit path" is FALSE for the unwind path (a panic in a host callback from AOT code unwinds past the clear; the next GC fp-chain walk then reads the stale frame pointer). Fix: Drop-based scope guard or catch_unwind. Same hazard class at jit_hook.rs:1300/1342/1349 (capture/clear pairs on the JIT hot path, 3 sites).
5. ce_bridge.rs:33 [externC-decl] NEEDS-PROOF — the OnceLock-installed runtime_pycall pointer that ap-ce's PyObject_Call family dispatches back through; the C-side contract (no stale handle keys, no re-install while in flight, handle-map entries outlive their calls) is outside ap-run and not verifiable in-tree. Adjacent :269 block (slot entry dispatch) is the same family.

NEEDS-PROOF tail (7 remaining): ce_bridge.rs:33, ce_bridge.rs:269, jit_hook.rs:1300, jit_hook.rs:1342, jit_hook.rs:1349 (unwind-safety of capture/clear pairs on the JIT path), aot_runtime.rs:37 (Send/Sync on the AotFnEntry row read-only-after-registration claim — the ordering proof is owed at the registration seam).
