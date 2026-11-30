# NEXT-T5-OPENFD — gh #57 CLOSED: builtin open()/io.open accepts an int fd
# first argument per CPython 3.14.7 io.open semantics; torch chain advanced
# PAST the TypeError 3/3 to the subprocess spawn wall (gh #62, structural)

Leaf `fix-t5-openfd` (worktree `~/.git/worktrees/leaf-t5-openfd`, base main
@ 50aaf65b). Commits: `0ee8c625` (the fix: fd_open + lazy fd fills + close
semantics + get_exec_path + dirname(bytes) + type-surface), `6121da04`
(the differential pins).

## The prior-leaf stop, root-caused (traceback + minimal repro)

The REPRDEF leaf left the chain at `TypeError: open() argument must be
str, not int`. This leaf pinned the exact call site first:

- NOT in torch's own Python: the traceback showed
  `subprocess.py:555 run() → :1075 Popen.__init__ → raise` — i.e. torch's
  import chain calls `subprocess.run(...)`, Popen mints pipe fds with
  `os.pipe()` (the A-1 fd band), then wraps them:
  `vendored_stdlib/subprocess.py:1019 io.open(p2cwrite, 'wb', bufsize)`
  (+ :1024/:1029 for stdout/stderr). The runtime's `call_io "open"` arm
  did `str_arg(required(args, "open")?)` — int-first-arg → TypeError.
- Minimal repro (no torch): `subprocess.run(["/bin/echo","hi"],
  capture_output=True)` → same TypeError. 3/3 reproduced at session start
  on the fresh release binary.

## CPython 3.14.7 ground truth (probed live, first-hand — one correction
## to the leaf premise)

The kickoff said "dup per CPython default closefd=True" — WRONG, probed:

- `io.open(fd)` WRAPS the fd, no dup: `f.fileno() == fd` exactly; and
  `close()` CLOSES the original fd (probed: after `f.close()` on a pipe
  write-end, `os.close(fd)` raises EBADF) unless `closefd=False`
- `open(pipe_r)` → TextIOWrapper mode 'r', `.name ==` the int fd
- `open(fd,'rb')` → BufferedReader; `open(fd,'wb')` → BufferedWriter
- `io.open(fd,'wb',0)` → FileIO (buffering=0 unbuffered raw, write-through)
- `open(-1)` → ValueError("negative file descriptor"); `open(9999)` →
  OSError errno 9 (Bad file descriptor)
- NO drain-at-open: `open(0)` on live stdin returns immediately — CPython
  never touches the fd at open time (an early draft here drained the fd
  into `<buf>` and HUNG on a live stdin; fixed to lazy fills)

## Landed

1. **fd_open()** (`builtins_modules.rs` call_io "open"): int-first-arg
   dispatch; F_GETFD liveness probe (EBADF → io_flow OSError taxonomy);
   mode/buffering(3rd positional OR kwarg)/closefd/encoding parse; the
   stream-kind matrix (buffering=0 → FileIO both directions, buffered
   binary → BufferedReader/Writer, else TextIOWrapper); `<fd>`/`<fdopen>`/
   `<closefd>`/`<fdlazy>` markers; `name`/`mode` attrs = the int fd.
2. **fd_stream_fill()/fd_stream_fill_until()**: lazy read(2) refill (8 KiB
   chunks) in the read/readline arms — read(n) wants n past pos, readline
   wants a newline or EOF; blocking semantics match CPython (pipes block
   until the child writes/closes). NO drain-at-open.
3. **close()**: fd-opened streams close(2) the REAL fd when closefd=True;
   `<closed>` flag set (path-flush unchanged for path streams).
4. **os.get_exec_path(env=None)** (call_os + registry): subprocess's
   _execute_child walks it for PATH-relative executables; PATH from env
   dict (str or bytes key) or os.environ; empty → KeyError like CPython.
5. **posixpath dirname(bytes)→bytes** (+ splitext-family context): the
   subprocess fsencode(dirname(executable)) round-trip needs bytes-accept.
6. **Type surface** (interp.rs ×3 dispatch points + builtins.rs):
   `type(fdstream)`/`__class__`/`__name__` answer the REAL io class
   (TextIOWrapper/BufferedReader/BufferedWriter/FileIO) gated on the
   `<fdopen>` marker — pre-existing Opaque("TextIOWrapper") markers
   (sys.stdin etc.) keep their historical shape. This was the subtle one:
   the type() dispatch lives in THREE places (call_value_inner_impl
   BuiltinFn "type", class_protocol_builtin, attr_get __class__ tname
   walk) — each got the gated arm; first attempt patched only
   builtin_type's name-map and the differential stayed RED on
   `type(f).__name__` while `__class__` answered correctly.

## THE GATE

- OLD stop: `TypeError open() argument must be str, not int` 3/3.
- NEW stop: **`NotImplementedError: _posixsubprocess.fork_exec is not
  part of the v1 runtime surface`** 3/3, rc=0, on the mtime-verified
  release binary (01:27 MST 2026-11-30). The chain is now INSIDE
  Popen.__init__ past the fd wrapping, in _execute_child: darwin's
  `_USE_POSIX_SPAWN` fast path is skipped because
  `_HAVE_POSIX_SPAWN_CLOSEFROM` is false (macOS posix_spawn has no
  POSIX_SPAWN_CLOSEFROM; close_fds=True default), so it falls to
  `_fork_exec` = the v1 raise-stub. **Structural** — real fork/exec +
  child fd remap + errpipe handshake + real os.waitpid. Filed as gh #62
  with the full call-site walk and landable sub-piece decomposition.
- gh #57 CLOSED with the fix summary.

## Gates (first-hand, mtime-verified binary before every run)

- `cargo test -p ap-ce`: 95 passed / 0 failed (18 suites)
- `cargo test -p ap-run`: 266 passed / 0 failed (25 suites; helper bins
  DEBUG+RELEASE pre-built per the GOTCHA — the first run's 12 failures
  were the documented stale-bin class again, not code)
- Prior differentials byte-exact: t5_ctypes 7/0, build_ext 5/0,
  tier_seam 3/0 (tier_seam's one RED run was the memory-pressure
  preflight REFUSING during a build spike — kern.memorystatus_vm_pressure
  _level read 1 on retry, suite green; the gate working as designed)
- NEW: `t5_openfd_differential` 2/0 (committed 6121da04): 7-shape probe
  (pipe text read / buffered binary read / unbuffered FileIO
  write-through / closefd=False keep-alive / fd 1,0 class surfaces /
  OSError(9)+ValueError errors) + the type-surface probe — stdout + exit
  code byte-identical vs CPython 3.14.7

## Round accounting + honest gaps

- Rounds used: 2 (round 1 = fd_open + closes + fills; round 2 = the two
  follow-on subprocess gaps named by the advancing chain: os.get_exec_path
  + dirname(bytes)). Both small; chain then hit the structural wall.
- The lazy-fill buffer is a cache with the fd as truth — seek()/tell()
  on fd-opened streams still answer from the buffer (pipes don't seek;
  torch never seeks a pipe) — recorded, not byte-exact for seekable
  fd-open files.
- closed-stream read() doesn't raise ValueError("I/O operation on closed
  file") yet (torch/pytest don't exercise it; CPython does) — folded into
  the follow-up io-band work, not #62.
- GOTCHA re-hit: the reprdef leaf's binary was built in the MAIN checkout
  while this leaf worked in the worktree — first gate runs must rebuild
  IN THE WORKTREE (mtime 21:15 vs 01:27); the fresh main-checkout binary
  answered the OLD TypeError.
- Process note: the main checkout's working tree carried the SAME leaf's
  round-1 edits (strayed there during a build-hosting detour — the
  parked 68bed27a "WIP #2" commit captured them); the leaf ported the
  full round-1+2 diff onto the worktree and verified everything
  first-hand IN THE WORKTREE before committing. Main's stray working-tree
  edits were left uncommitted (not this leaf's lane to commit on main).
