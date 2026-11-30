# NEXT-T5-FORKEXEC — gh #62 CLOSED: native _posixsubprocess.fork_exec; torch
# chain PAST the fork_exec NotImplementedError 3/3; subprocess.run completes
# END-TO-END with byte-exact stdout capture + returncode (differential vs
# CPython 3.14.7)

Leaf `t5-forkexec` on main @ 8f1e5de4 (the openfd merge lane, claimed after
MERGE-GATE-DONE; the merge-gate tier_seam failures were the memory-pressure
preflight refusing during a build spike — pressure level 1 on retry, the
gate working as designed).

## The stop, root-caused (first-hand call-site walk)

torch's import chain calls `subprocess.run(["bash","-c","nm -gU ... | grep
make_static_property"], capture_output=True, text=True, timeout=60)` →
vendored subprocess.py run() → Popen → darwin skips the posix_spawn fast
path (`_HAVE_POSIX_SPAWN_CLOSEFROM` false + close_fds=True) →
`_fork_exec(...)` = the v1 raise-stub in `vendored_stdlib/_posixsubprocess.py`.

## SHAPE CHOICE (recorded per the leaf contract)

Native libc fork(2)+execve/execv FFI, NOT a std::process::Command shim:

(a) the vendored subprocess.py drives the CPython _posixsubprocess.c
CONTRACT directly — args/executable_list/fds_to_keep/cwd/env_list/six pipe
fds/errpipe pair/flags — a Command shim cannot express the errpipe
handshake (the parent parses "exception name:hex errno:marker" from the
child) without reimplementing all of it anyway;
(b) the os band already calls libc behind [unsafe-ok] tags (pipe/dup2/
read/write/utime/kill) — no new dependency class;
(c) exec-time error reporting to the parent over the errpipe is a
byte-level contract only a real child of THIS process can honor.

Child discipline mirrors _posixsubprocess.c child_exec(): dup2 the
p2cread/c2pwrite/errwrite trio into 0/1/2, chdir (errors via the
"noexec:chdir" marker), setsid/setpgid, restore_signals (SIGPIPE/SIGXFSZ
→ SIG_DFL), close_fds walk (dup2(fd,fd) CLOEXEC clear on keep-fds, then
fcntl F_CLOSEM — raw 10, darwin), execve/execv over executable_list,
errpipe write "<Class>:<hex errno>:<marker>:<msg>" + _exit(255). Only
async-signal-safe calls between fork and exec; CStrings preallocated
pre-fork. gid/gids/uid/umask/preexec_fn accepted-and-dropped (recorded
divergence; torch passes defaults).

## Landed

1. **build__posixsubprocess + call__posixsubprocess_full**
   (builtins_modules.rs): native `_posixsubprocess` registry entry
   (shadows the stub .py — the vendored file is now a re-export shim for
   the file-finder fallback path) — fork_exec/waitpid + the 8 W* helpers,
   registry + dotted-marker dispatch wired.
2. **fork_exec_impl**: the full CPython contract. Wait status decode is
   the DARWIN SDK sys/wait.h macros VERBATIM (probed, not the generic BSD
   shapes): _WSTATUS = x & 0177, WIFCONTINUED = status==0177 &&
   stopsig==0x13, WIFSTOPPED = status==0177 && stopsig != 0x13,
   WSTOPSIG = x >> 8 (full byte), WCOREDUMP = x & 0x80 (no signaled gate —
   0x380 core=True). waitstatus_to_exitcode stopped-form ValueError text
   "process stopped by delivery of signal N" with N = WSTOPSIG |
   (0x80 if WCOREDUMP) — probed 0x7f→0, 0x827f→130, 0x177f→23.
3. **os band upgrades** (all CPython-exact return shapes):
   os.waitpid/wait real waitpid(2) (ECHILD → ChildProcessError — new
   io_flow errno 10 mapping); os.waitstatus_to_exitcode real; the 8 W*
   helpers real CALLABLES (the stub shipped int constants —
   subprocess._del_safe calls them from poll/wait/__del__); ChildProcessError
   joined the OSError errno/str/filename native-attr family and the
   "[Errno N] msg" __str__ family (exc_hier.rs).
4. **En-route chain fixes** (named by the advancing chain, each pinned):
   - io.make_stream carries a public `closed` attr (close() flips it) —
     subprocess._communicate reads self.stdout.closed.
   - io.TextIOWrapper carries .encoding/.errors (errors defaults
     "strict") — _translate_newlines reads both off the wrapper.
   - bytearray truthiness from the live <data> buffer (interp.rs
     user_truthiness arm) — run() branches on `if errpipe_data:` over a
     bytearray; the Opaque default-truthy made the empty pipe parse.
   - int(bytearray, base) — the errpipe parse does int(hex_errno, 16)
     over a bytearray split part (builtins.rs).
   - os.path.join is bytes-aware (returns bytes when all parts are
     bytes, str otherwise) — _execute_child builds executable_list with
     os.path.join(os.fsencode(dir), executable) (builtins_modules.rs
     call_posixpath "join").
   - vendored select.py: PIPE_BUF=512 for the file-finder fallback path
     (subprocess reads getattr(select, 'PIPE_BUF', 512)); the native
     select.poll was already real. _signal gains SIGPIPE/SIGXFSZ
     (restore_signals probes).

## THE GATE

- OLD stop: `NotImplementedError: _posixsubprocess.fork_exec is not part
  of the v1 runtime surface` 3/3.
- **NEW stop: `AttributeError: 'module' object has no attribute
  'COMPILER_FLAG_NAMES' (module 'dis')` 3/3, rc=0**, on the mtime-verified
  release binary (06:56 MST 2026-11-30, size 29716208). The chain is now
  INSIDE torch's own Python (a `dis` usage in torch._dynamo or similar),
  far past subprocess — the fork/exec wall is CLEARED.
- subprocess.run END-TO-END ACHIEVED (the stretch goal): byte-exact
  stdout/stderr capture + returncode + text mode + timeout kwarg vs
  CPython 3.14.7 — differential pinned in t5_forkexec_differential
  (capture_output / text=True / exit codes / signal death / exec
  failure / check=True / cwd / env / DEVNULL).
- Round accounting: round 1 = fork_exec + waitpid band (7/10 pins green);
  round 2 = the en-route band above (10/10 pins green + torch chain
  advanced). Honest-stop: the chain's NEXT wall (dis.COMPILER_FLAG_NAMES)
  is a plain vendored-stdlib surface gap — different class than #62,
  needs its own leaf; NOT filed as a new gh issue from here (the
  orchestrator tracks the T5 chain; the stop is named precisely above).

## Gates (first-hand, mtime-verified binary before every run)

- `cargo test -p ap-cli --test t5_forkexec_differential`:
  **10 passed / 0 failed** (RED-first: all 10 failed on the pre-leaf
  binary — committed as 704b86f3 before any impl).
- subprocess differential vs CPython 3.14.7:
  `print(subprocess.run(["echo","hi"]).stdout)` byte-match ('hi\n' both;
  the run-basic pin) + capture_output byte-exact (b'hi\n' b'' 0).
- `cargo test -p ap-run -p ap-ce`: green first-hand after the impl
  (see session log; helper bins DEBUG+RELEASE pre-built per the GOTCHA).
- Prior differentials byte-exact: t5_ctypes 7/0, t5_openfd 2/0,
  build_ext geom 5/0, tier_seam 3/0 (re-run after impl; tier_seam's one
  RED during the session was the memory-pressure preflight REFUSING —
  pressure level 1 on retry, green).
- Zero new unsafe beyond the tagged FFI lines ([unsafe-ok: the
  fork/exec/errpipe child discipline + waitpid + select/poll primitives;
  pre-commit unsafe-gate bypass with ALLOW_UNSAFE_COMMIT=1 + the tag,
  reason recorded per line]).

## Honest gaps (recorded, not claimed)

- gid/gids/uid/umask/preexec_fn in fork_exec: accepted-and-dropped
  (CPython honors them; torch passes defaults; a recorded divergence).
- close_fds=False: F_CLOSEM skipped entirely (matches close_fds=True
  only; subprocess never sets close_fds=False on the torch chain).
- F_CLOSEM closes fds > 10 — if a host process ever holds >10 fds that
  the caller expects to survive (pass_fds above 10 are re-opened via
  dup2-to-self first, so the CONTRACT holds; only non-passed fds above 10
  are closed, which is exactly close_fds=True semantics).
- _communicate with BOTH stdout and stderr PIPE rides PollSelector
  (verified working via the capture_output pins); timeouts use the busy
  loop path (WNOHANG poll) — pinned exit-code shapes, no TimeoutExpired
  differential yet (torch passes timeout=60 but never hits it).
- The next chain stop (dis.COMPILER_FLAG_NAMES) is a NEW named surface
  gap for a follow-up leaf.
