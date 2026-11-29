# unsafe audit: ap-cli (14 sites)

Note on scope: the task sheet mentions "one src bin" site, but `crates/ap-cli/src/`
(`main.rs`, `lib.rs`, all 4 bins under `src/bin/`) is `#![forbid(unsafe_code)]`
with measured-zero-unsafe ratchets — grep confirms zero `unsafe {` blocks in src.
All 14 sheet sites are in tests/ as listed below.

Duplicate-copy note: `tests/gate_watchdog.rs` is byte-identical to
`tests/common/gate_watchdog.rs` (verified with diff). Verdicts on the common/
copy apply equally to the tests/ copy; each is listed per the sheet.

libc signatures verified against libc 0.2.191 (registry src):
`sysctlbyname(*const c_char, *mut c_void, *mut size_t, *mut c_void, size_t) -> c_int`;
`proc_pidinfo(c_int, c_int, u64, *mut c_void, c_int) -> c_int`;
`proc_pid_rusage(c_int, c_int, *mut rusage_info_t) -> c_int` with
`rusage_info_t = *mut c_void`; `flock(c_int, c_int) -> c_int`;
`kill(pid_t, c_int) -> c_int`.

### crates/ap-cli/tests/ast_getattr_fence.rs:19 [block]
claim: NONE — no `// SAFETY:` comment or `# Safety` doc.
check: macos-cfg'd `memory_pressure_ok()`; `libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr() as *const c_char, &mut level as *mut c_int, &mut size, null_mut(), 0)` — ast_getattr_fence.rs:19-26. Name: `c"..."` C-string literal is NUL-terminated (line 21). `level: libc::c_int` = i32, matching the 32-bit int type of this macOS sysctl; `size: usize` is a live `&mut` for `oldlenp`. rc != 0 → gate open (fail-open preflight, line 28-30). All pointers valid locals, no aliasing (fresh locals, single-threaded call site).
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/gate_watchdog.rs:80 [block]
claim: NONE — no SAFETY comment.
check: `let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };` — gate_watchdog.rs:80. `std::mem::zeroed` is a safe fn, so the `unsafe` block is a no-op wrapper (cosmetic `unused_unsafe` nit, not UB). Soundness property owed: `proc_bsdinfo` (repr(C), mirrors macOS `struct xuserbsdinfo`) must have no padding and an all-zero valid instance. Layout check from the libc definition (libc-0.2.191 apple/mod.rs:669-692): 9×u32 (36B) + c_char[16] (52B) + c_char[32] (84B) + 4×u32 (100B) + i32 (104B) + 2×u64 (120B) — all fields at natural offsets, zero padding on 64-bit aarch64/x86_64, so an all-zero value is a valid instance. The kernel fills the whole struct anyway (site at :81), so the zeroed init is only an error-path value.
verdict: SOUND.
fix: n/a (optional: drop the useless `unsafe` block).

### crates/ap-cli/tests/common/gate_watchdog.rs:81 [block]
claim: NONE — no SAFETY comment.
check: `libc::proc_pidinfo(pid as c_int, PROC_PIDTBSDINFO, 0, &mut info as *mut proc_bsdinfo, size_of::<proc_bsdinfo>())` — gate_watchdog.rs:81-89. Buffer is a live stack local of exactly the struct size; kernel writes at most the declared size. Return is checked: `n as usize != size_of::<proc_bsdinfo>()` → None (gate_watchdog.rs:90-92); error returns -1 → huge usize after cast → None, so `info` is only read on exact full fill. No aliasing (fresh local).
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/gate_watchdog.rs:137 [block]
claim: inline comment (gate_watchdog.rs:134-136): "On EPERM (a foreign-uid process with the same pid) treat as Gone — the takeover attempt is still protected by LOCK_NB." (not a formal SAFETY block).
check: `libc::kill(pid as c_int, 0)` — signal-0 liveness probe, delivers no signal, cannot modify the probed process. Code treats rc==0 as Reused, all errors (ESRCH and EPERM) as Gone (gate_watchdog.rs:137-142). EPERM-foreign-uid → Gone is safe: a foreign process never holds the repo's flock, and flock cannot outlive its holder (kernel closes fds on death), so the subsequent `try_flock_ex` (LOCK_NB) is the actual takeover guard (gate_watchdog.rs:234). Failing scenario checked: foreign uid holds no flock on aprun_gate_global.lock → LOCK_NB retry succeeds only if the original holder's lock was released → no takeover of a live owner.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/gate_watchdog.rs:193 [block]
claim: NONE — no SAFETY comment.
check: `libc::flock(file.as_fd().as_raw_fd(), LOCK_EX | LOCK_NB)` in `try_flock_ex(file: &File)` — gate_watchdog.rs:190-195. The `&File` borrow keeps the fd alive for the call; `as_raw_fd` returns the borrowed (not consumed) fd. flock operates on the open file description; non-blocking exclusive attempt, EWOULDBLOCK → rc != 0 → false. No aliasing issue (flock is not a read/write on memory).
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/mod.rs:166 [block]
claim: NONE — no SAFETY comment (doc comment at mod.rs:163-165 explains blocking semantics, not FFI safety).
check: `libc::flock(file.as_fd().as_raw_fd(), LOCK_EX)` blocking acquire in `HeavyGateLock::acquire()` — mod.rs:166-167. fd valid: `file` is freshly opened and moved into `Self` (mod.rs:168); borrow keeps it alive. `assert_eq!(rc, 0)` hard-fails on any error (including EINTR on signal delivery) — fail-closed in a test binary, no documented use case that signals the waiter mid-flock.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/mod.rs:174 [block]
claim: NONE — no SAFETY comment (mod.rs:175-178 explains the deliberate no-unlink decision).
check: `libc::flock(self.file.as_fd().as_raw_fd(), LOCK_UN)` in `Drop for HeavyGateLock` — mod.rs:173-175. `self.file` is alive through drop; `acquire()` only returns after `rc == 0` (mod.rs:167), so the struct is only ever constructed holding the lock → LOCK_UN targets a held lock. Kernel auto-release on close makes even a failed LOCK_UN benign.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/mod.rs:196 [block]
claim: NONE — no SAFETY comment (mod.rs:182-189 documents the fail-open gate policy).
check: `libc::sysctlbyname(sysctl_name.as_ptr(), &mut level as *mut c_int, &mut size, null_mut(), 0)` — mod.rs:196-204. `sysctl_name` is a live `CString` (NUL-terminated by construction, mod.rs:194-195); `level: c_int` matches the sysctl's 32-bit int type; `&mut size` valid for `oldlenp`; rc != 0 → gate open (mod.rs:205-207).
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/common/mod.rs:336 [block]
claim: NONE — no SAFETY comment (mod.rs:330-333 documents the fail-closed None policy).
check: `libc::proc_pid_rusage(pid, RUSAGE_INFO_V0, &mut info as *mut _ as *mut rusage_info_t)` — mod.rs:336-347. `info: rusage_info_v0` is a live stack local; kernel's RUSAGE_INFO_V0 region is exactly `ri_uuid [u8;16]` + 9×u64 = 88 bytes, equal to `size_of::<rusage_info_v0>()` (libc-0.2.191 apple/mod.rs:1090-1101), so the buffer is not undersized. `rc != 0` checked before `info` is read (mod.rs:343-345); `rusage_info_t` is `*mut c_void` so the cast is exact.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/gate_watchdog.rs:80 [block]
claim: NONE.
check: byte-identical duplicate of tests/common/gate_watchdog.rs:80 (diff verified); `unsafe { std::mem::zeroed() }` for `proc_bsdinfo` — same no-op wrapper + zero-padding analysis as the common/ site; kernel fills the struct via the :81 call.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/gate_watchdog.rs:81 [block]
claim: NONE.
check: byte-identical duplicate of tests/common/gate_watchdog.rs:81; `proc_pidinfo(PROC_PIDTBSDINFO)` into a same-size stack local, return checked `n as usize != size_of` → None on error/short fill.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/gate_watchdog.rs:137 [block]
claim: inline comment (same text as common/ copy): EPERM → Gone, "takeover attempt is still protected by LOCK_NB".
check: byte-identical duplicate of tests/common/gate_watchdog.rs:137; signal-0 probe delivers nothing; all-error → Gone is safe because a flock cannot outlive its holder, so the LOCK_NB retry (line 234) is the real guard.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/gate_watchdog.rs:193 [block]
claim: NONE.
check: byte-identical duplicate of tests/common/gate_watchdog.rs:193; `flock(LOCK_EX|LOCK_NB)` on a fd borrowed from `&File` held by the caller.
verdict: SOUND.
fix: n/a.

### crates/ap-cli/tests/tier_mode_differential.rs:51 [block]
claim: NONE — no SAFETY comment.
check: `libc::sysctlbyname(name.as_ptr() as *const c_char, &mut level as *mut c_int, &mut size, null_mut(), 0)` with `name = b"kern.memorystatus_vm_pressure_level\0": &'static [u8; 33]` — tier_mode_differential.rs:48-59. The byte literal is NUL-terminated (`\0` present) and static-lived, so the pointer is valid for the call. `level: c_int` / `&mut size` same as the other sysctl sites; rc != 0 → gate open (line 60-62).
verdict: SOUND.
fix: n/a.

## Summary
- Sites audited: 14 (sheet count matches; grep of the 5 files found no unsafe sites beyond the 14).
- SOUND: 14
- NEEDS-PROOF: 0
- UNSOUND: 0
- `src/` note: all 14 are test-harness FFI (flock / kill-0 / sysctlbyname / proc_pidinfo / proc_pid_rusage / mem::zeroed) — no production-code exposure; the src bin is `#![forbid(unsafe_code)]`, so the sheet's "one src bin" claim does not hold at HEAD.
- Placeholder-comment list: every one of the 14 sites has NO `// SAFETY:` comment and no `# Safety` doc section (only two adjacent prose comments: the EPERM/LOCK_NB note at gate_watchdog.rs:134-136 duplicated in both copies, and the blocking-flock rationale at common/mod.rs:163-165). If the repo's pre-commit unsafe-gate expects a documented invariant per unsafe block, all 14 need a one-line `// SAFETY:`; none currently claim one.
- Minor (non-verdict) nits: (a) the `unsafe` wrappers around `std::mem::zeroed` at gate_watchdog.rs:80/100 are no-ops since `mem::zeroed` is a safe fn; (b) the two gate_watchdog copies are byte-identical today but drift silently if the "re-copy" rule (header lines 34-42) is broken.
