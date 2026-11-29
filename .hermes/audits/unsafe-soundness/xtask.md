# Unsafe verdicts: xtask

All 4 sites are in `crates/xtask/tests/gate_watchdog.rs`, byte-identical to the
ap-conform / ap-obj copies (sha256 `bcf4951f…` across xtask, ap-conform, ap-obj;
`diff -q` rc=0). The SAFETY comments were bulk-inserted by
`.hermes/audits/add_safety_trunk.py` (MSG key "gate_watchdog"). The file is
`include!`d verbatim by `crates/xtask/tests/xtask_gates.rs:24` (and the same
mechanism in ap-cli/ap-obj consumers). Independently verified against the code.

### crates/xtask/tests/gate_watchdog.rs:83 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
check:
  The block wraps `std::mem::zeroed::<libc::proc_bsdinfo>()` (file:83).
  `std::mem::zeroed` is a SAFE fn in std — it only requires `0` to be a
  valid bit pattern for `T`. `libc::proc_bsdinfo` (libc-0.2.190
  `unix/bsd/apple/mod.rs:669`) is a plain C struct of `u32`/`i32`/`u64`/
  `uid_t`/`gid_t`/`[c_char; N]` fields: all-integer/char-array, no bool, no
  pointer, no padding invariants — zero is a valid bit pattern, so the call
  cannot panic or misbehave, and the `unsafe` block is a no-op wrapper
  (bulk-inserted to satisfy clippy::undocumented_unsafe_blocks). `info` is
  a stack local used only in the next block (file:87–100); no reference
  escapes. Claim holds.
verdict: SOUND
fix:

### crates/xtask/tests/gate_watchdog.rs:87 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
check:
  `libc::proc_pidinfo(pid as c_int, PROC_PIDTBSDINFO, 0,
  (&mut info as *mut proc_bsdinfo).cast(), size_of::<proc_bsdinfo>() as c_int)`
  (file:88–94). FFI contract: pointer valid for the call duration — `info`
  is a mutable stack local (file:83) borrowed for the whole call;
  `buffersize` = `size_of` matches exactly. Result check at file:96 guards
  the `pbi_start_tvsec` read (file:99). `pid: u32 as c_int` may wrap
  negative for values > i32::MAX; pid sources are `std::process::id()`
  (file:188) or a u32 parse of the lock-file record (file:169). A wrapped
  pid only makes the syscall fail/return short → `None` (file:96–98);
  not UB. No reference crosses the block. Claim holds.
verdict: SOUND
fix:

### crates/xtask/tests/gate_watchdog.rs:146 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
  (plus local comment file:140–142: on EPERM treat as Gone — "the takeover
  attempt is still protected by LOCK_NB")
check:
  `libc::kill(pid as c_int, 0)` (file:146). `kill` is a reference-free FFI
  (two integers); `sig = 0` probes, delivers no signal. `pid` is the u32
  from `read_holder_record` (file:158–180); any `as c_int` wrap is benign
  (failure → non-zero rc → `Gone` at file:149–151). Logic check of the
  local comment: `Gone`'s only effect is `try_flock_ex(&file)`
  (file:246) — a `LOCK_NB` attempt that can never clobber a live lock, so
  even a misread EPERM-foreign-pid case is harmless (loop keeps waiting).
  No reference crosses the block.
verdict: SOUND
fix:

### crates/xtask/tests/gate_watchdog.rs:205 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
check:
  `libc::flock(file.as_fd().as_raw_fd(), LOCK_EX | LOCK_NB)` (file:205).
  `flock` takes only two `c_int`s — the fd number, no references. The fd is
  valid for the call's duration because `try_flock_ex` borrows
  `&std::fs::File` (file:199) and every call site passes the harness's own
  lock file, opened via `OpenOptions` at file:225–231 and kept alive
  (stack, or `mem::forget` after acquisition at file:235/249/268 — forget
  only skips Drop; the fd stays open until process exit, which is the
  intended hold-to-exit design). The claim "fd the harness itself created"
  is literally true. No reference crosses the block.
verdict: SOUND
fix:

## Summary
- sites: 4
- SOUND: 4, NEEDS-PROOF: 0, UNSOUND: 0
- placeholders (non-SOUND needing follow-up): none
