# Unsafe verdicts: ap-conform

All 4 sites are in `crates/ap-conform/tests/gate_watchdog.rs`, byte-identical to the
xtask / ap-obj canonical copies (sha256 `bcf4951f…` across ap-conform, xtask, ap-obj).
The SAFETY comments were bulk-inserted by `.hermes/audits/add_safety_trunk.py` (MSG key
"gate_watchdog"). Independently verified against the actual code.

### crates/ap-conform/tests/gate_watchdog.rs:83 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
check:
  The block wraps `std::mem::zeroed::<libc::proc_bsdinfo>()` (file:83).
  `std::mem::zeroed` is a SAFE fn in std — it only requires `0` to be a valid
  bit pattern for `T`. `libc::proc_bsdinfo` (libc-0.2.190
  `unix/bsd/apple/mod.rs:669`) is a plain C struct of `u32`/`i32`/`u64`/
  `uid_t`/`gid_t`/`[c_char; N]` fields: all-integer/char-array, no bool, no
  pointer, no padding invariants, no `repr(Rust)` self-reference — zero is a
  valid bit pattern, so the call cannot panic or misbehave, and the `unsafe`
  block is a harmless no-op wrapper (the bulk script inserted the comment to
  satisfy clippy::undocumented_unsafe_blocks, not because UB is possible).
  No reference escapes the block; `info` is a stack local, used only in the
  next block (file:87–100). Claim holds.
verdict: SOUND
fix:

### crates/ap-conform/tests/gate_watchdog.rs:87 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
check:
  `libc::proc_pidinfo(pid as c_int, PROC_PIDTBSDINFO, 0,
  (&mut info as *mut proc_bsdinfo).cast(), size_of::<proc_bsdinfo>() as c_int)`
  (file:88–94). FFI contract: pointer argument must be valid for the call
  duration. `info` is a mutable stack local (file:83) and `&mut info` is
  borrowed for the entire call, so the pointer is valid and aligned;
  `buffersize` = `size_of` exactly matches the buffer. Result check at
  file:96 guards the `pbi_start_tvsec` read (file:99). The pid is `u32 as
  c_int` — a value > i32::MAX wraps negative; pid sources are
  `std::process::id()` (file:188) or a u32 parse of the lock-file record
  (file:169). A negative/foreign pid only makes the syscall fail/return
  short → `n != size_of` → `None` (file:96–98); passing it is not UB.
  No reference crosses the block. Claim holds (loose wording "created or
  probed" — pid may be read from a record another harness process wrote,
  but that does not affect the FFI soundness argument).
verdict: SOUND
fix:

### crates/ap-conform/tests/gate_watchdog.rs:146 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
  (plus local comment file:140–142: signal-0 probing; EPERM treated as Gone,
  "the takeover attempt is still protected by LOCK_NB")
check:
  `libc::kill(pid as c_int, 0)` (file:146). `kill` is a reference-free FFI
  (two integers); `sig = 0` probes only — the kernel checks permission, no
  signal is delivered. `pid` is the u32 from `read_holder_record`
  (file:158–180); `as c_int` wrap is benign (negative pid → `kill` fails,
  code treats any non-zero rc as Gone at file:149–151). The local comment's
  logic is sound: on EPERM (foreign-uid same pid) the verdict is `Gone`,
  but the only consequence of `Gone` is `try_flock_ex(&file)`
  (file:246), which is `LOCK_NB` and can never clobber a live lock — a
  fresh holder's flock is still held, so the attempt just fails and the
  loop keeps waiting (file:246–251). No reference crosses the block.
verdict: SOUND
fix:

### crates/ap-conform/tests/gate_watchdog.rs:205 [block]
claim:
  // SAFETY: test-only harness — libc flock/proc_bsdinfo/kill calls
  // on fds and pid values this harness itself created or probed;
  // no lifetime crosses the block.
check:
  `libc::flock(file.as_fd().as_raw_fd(), LOCK_EX | LOCK_NB)` (file:205).
  `flock` takes only two `c_int`s — the fd number. The fd is valid for the
  call's duration because `try_flock_ex` borrows `&std::fs::File`
  (file:199), and every call site passes the harness's own lock file,
  opened via `OpenOptions` at file:225–231 and still alive (on the stack, or
  `mem::forget`-ed after acquisition at file:235/249/268 — forget only
  skips Drop, the fd stays open until process exit, exactly what the
  watchdog wants). The claim "fd the harness itself created" is literally
  true. No reference crosses the block.
verdict: SOUND
fix:

## Summary
- sites: 4
- SOUND: 4, NEEDS-PROOF: 0, UNSOUND: 0
- placeholders (non-SOUND needing follow-up): none
