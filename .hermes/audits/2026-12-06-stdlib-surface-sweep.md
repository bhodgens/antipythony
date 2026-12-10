# Stdlib surface sweep — 2026-12-06

Mechanical `dir()` diff of every native-registry module face
(crates/ap-run/src/builtins_modules.rs `registry()`, 62 stdlib faces) plus 12
core builtin types: antipythony release binary
(`~/.git/worktrees/fix-189/target-f189/release/antipythony`, current at
0a8d5b53) vs CPython 3.14.7 (homebrew, this host).

Sweep tool: `probes/stdlib_surface_sweep.py` (committed alongside this
report). Raw diff data: `2026-12-06-stdlib-surface-sweep.md.json`.

## Headline numbers

- **0 import failures** — all 62 faces import.
- **805 public-name gaps** across 41 modules (public = not `_`-prefixed).
- Type surface: most core-type `dir()` gaps are **dir-fidelity artifacts**
  (the methods work; only `dir(type)` under-reports) — verified functionally,
  see classification below. The REAL type gaps are small but sharp:
  numbers-ABC members on int/bool/float, bool-receiver method dispatch, and
  `range.count/index`.

## Classification discipline

Every cluster below was verified with functional probes against the binary
before filing; `dir()` presence alone was NOT treated as truth in either
direction. "REAL" = reproduces with a one-liner on the release binary.
"DIR-ONLY" = method works; only `dir(type)`/`dir(module)` under-reports.

## REAL gap clusters (filed as issues)

### 1. random — distribution methods + state API absent (HIGH)
Missing on module and on `Random` instances: `gauss`, `choices`,
`getstate`, `setstate`, `randbytes`, `SystemRandom`, `triangular`,
`expovariate`, `gammavariate`, `betavariate`, `lognormvariate`,
`normalvariate`, `paretovariate`, `vonmisesvariate`, `weibullvariate`,
`binomialvariate`, + constants `BPF LOG4 NV_MAGICCONST RECIP_BPF
SG_MAGICCONST TWOPI`. Registry builds only 9 module fns + `Random` marker.
Repro: `random.Random(1).gauss(0,1)` → AttributeError 'object' object has no
attribute 'gauss'. Consumers: anything stochastic (testing, simulation,
secrets-adjacent).

### 2. hashlib — pbkdf2_hmac / scrypt / file_digest absent (HIGH)
`hashlib.pbkdf2_hmac("sha256",b"p",b"s",2)` → AttributeError. Consumers:
password hashing (werkzeug/passlib/itertools-free crypto paths), Django TOTP
chains. `file_digest` (3.14) also absent.

### 3. time — clock/timezone face ~60% absent (HIGH)
Missing: `process_time(_ns)`, `thread_time(_ns)`, `clock_getres`,
`clock_gettime_ns`, `clock_settime(_ns)`, `asctime`, `ctime`, `tzname`,
`altzone`, `daylight`, `tzset`, 6 `CLOCK_*` constants (MONOTONIC_RAW,
PROCESS_CPUTIME_ID, THREAD_CPUTIME_ID, UPTIME_RAW + APPROX pairs).
Consumers: profiling, timeouts, sched, logging.

### 4. os / posix — 186 public names missing (HIGH)
Process (execv family, fork, posix_spawn, wait3/4, waitid, spawn*),
descriptors (fchdir/fchmod/fchown/fsync/ftruncate/pread/pwrite/readv/
writev/sendfile), groups/sessions (getgroups/setgroups/setsid/setpgid/
getpriority/setpriority), confstr/sysconf/pathconf + *_names, EX_* exit
codes, CLD_* wait constants, P_* spawn constants, O_* flags (ACCMODE,
DIRECTORY, DSYNC, SYMLINK, NOCTTY, …), DirEntry (scandir returns bare
objects, not os.DirEntry type), terminal (ctermid/isatty/
get_terminal_size/ttyname), tty/pty helpers (openpty/forkpty/login_tty),
SCHED_*, ST_RDONLY/ST_NOSUID, SEEK_DATA/SEEK_HOLE, RTLD_NODELETE/NOLOAD.
Also **os.path**: `splitroot` (3.14 pathlib dependency!), `isjunction`,
`isdevdrive`, `supports_unicode_filenames` absent.
Extra-vs-3.14 noise: AP `posix` exposes `walk/makedirs/getenv/environb/
fdopen/…` (os-level names) and os/posix carry full SIG* sets that
CPython keeps only on `_signal`.

### 5. unicodedata — 13 public names absent (HIGH for scrapy/w3lib)
`name`, `lookup`, `bidirectional`, `combining`, `decimal`, `digit`,
`numeric`, `decomposition`, `east_asian_width`, `mirrored`,
`is_normalized`, `ucd_3_2_0`, `UCD`. Registry builds only
`normalize` + `category`. w3lib uses normalize (present); anything doing
slugification/IDNA needs `name/lookup/east_asian_width`.

### 6. bool receiver dispatch + numbers-ABC members (HIGH — correctness)
- `True.bit_length()` / `True.to_bytes(1,"big")` / `True.bit_count()` →
  `SystemError: bad receiver for pydict fn bit_length (recv=bool` — int
  method table rejects bool receivers. `True.real` → AttributeError.
- `int`/`float` missing `real`, `imag`, `numerator`, `denominator`,
  `conjugate` (numbers ABC contract; `issubclass(int, numbers.Integral)`
  is True, so the ABC claims members the type lacks). `bool.from_bytes`
  absent. `float.from_number` (3.14) absent.
- Instance-level int.to_bytes works (`(5).to_bytes(2,"big")` → b'\x00\x05').

### 7. range.count / range.index absent (MED)
`range(3).count(1)` / `range(3).index(2)` → AttributeError. `start/stop/
step` attrs work (dir() under-reports them — dir-only).

### 8. _signal — alarm/itimer/sigmask face absent (MED)
Missing 44 public names: `SIGUSR1/2`, `SIGHUP`, `SIGWINCH`, `SIGINFO`,
… (SIG set incomplete), `alarm`, `setitimer/getitimer`,
`pthread_sigmask/pthread_kill`, `sigpending/sigwait`, `strsignal`,
`set_wakeup_fd`, `valid_signals`, `raise_signal`, `pause`,
`siginterrupt`, `ITIMER_*`, `SIG_BLOCK/SETMASK/UNBLOCK`, `NSIG`,
`ItimerError`. Consumers: asyncio on non-darwin paths, sched, workers
using signal masks.

### 9. importlib.metadata — Distribution/EntryPoint/files/… (MED)
Module-level helpers `version/metadata/entry_points/distributions` work,
but `Distribution`, `EntryPoint`, `EntryPoints`, `files`, `requires`,
`packages_distributions`, `FastPath`, `PathDistribution`, `PackagePath`,
`Sectioned`, `Lookup`, `FileHash` and the vendored-file import block
(`os/re/sys/typing/…` module attrs) are absent — plugins that subclass
Distribution or parse EntryPoint objects break. (Verified `imd.version`
raises PackageNotFoundError with no dists, as CPython would without
installed dists — the read-path exists.)

### 10. select — kqueue face absent (MED, darwin-relevant)
`kevent`, 24 `KQ_EV_*`/`KQ_FILTER_*`/`KQ_NOTE_*` constants,
`POLLRDNORM/POLLRDBAND/POLLWRNORM/POLLWRBAND`, `PIPE_BUF`. poll() itself
works. asyncio/kqueue selectors and anything polling writability masks
break.

### 11. locale — localeconv/nl_langinfo/… absent (MED)
`localeconv`, `nl_langinfo`, `Error`, `str`, `atof`, `atoi`, `currency`,
`format_string`, `delocalize`, `localize`, `LC_MESSAGES`, ~50 `LC_*`/
`DAY_*/MON_*/ABMON_*` constants, `locale_alias`, `localeconv`-dependent
vendored `_format` internals. Any Babel/gettext/date-formatting consumer
breaks.

### 12. platform — 27 public names absent (MED)
`libc_ver`, `architecture`, `python_version_tuple`, `python_build`,
`python_branch`, `python_compiler`, `python_revision`, `release`,
`version`, `system_alias`, `uname_result`, `java_ver`, `win32_ver`,
`win32_edition`, `win32_is_iot`, `freedesktop_os_release`, `ios_ver`,
`android_ver`, `invalidate_caches` (+ module-attr imports `os/re/sys/
collections/functools/itertools`). setuptools/pip-adjacent tooling and
AnythingLLM-style env probes use these.

### 13. shutil — 25 public names absent (LOW-MED)
`copyfileobj`, `copymode`, `copystat`, `chown`, `SameFileError`,
`ignore_patterns`, archive/unpack registry (get_archive_formats,
register_*), `ReadError/RegistryError/SpecialFileError/ Error`.
Core copy/rmtree/which/move work (verified).

### 14. tempfile — 7 public names absent (LOW)
`gettempprefix(_b)`, `gettempdirb`, `mktemp`, `TMP_MAX`, `tempdir`,
`template`. `mkdtemp/mkdtemp` work (verified).

### 15. operator — call/ifloordiv/indexOf/is_none/is_not_none absent (LOW-MED)
`operator.call(len,("ab",))` → AttributeError; `indexOf` (used by
unittest/mock, pip vendored code); `itemgetter` with str keys broken —
`operator.itemgetter("a")({"a":5})` → TypeError 'str' object cannot be
interpreted as an integer (REAL BUG — itemgetter only does ints).

### 16. codeop — Compile/CommandCompiler absent (LOW)
`codeop.Compile`, `CommandCompiler`, `warnings`, `__future__`,
`_compile`. IPython-ish REPL consumers.

### 17. zlib/bz2/lzma — module-level constants face (LOW)
zlib: `ZLIB_VERSION`, `ZLIB_RUNTIME_VERSION`, `Z_NO_COMPRESSION`,
`Z_PARTIAL_FLUSH`, `Z_TREES`, `Z_BLOCK` absent (AP additionally exports
`Z_OK/ZSTORED/…` that 3.14 doesn't — harmless extra but not byte-exact).
bz2/lzma: `io`/`os` module attrs absent (vendored stdlib consumers that
reach into bz2.io break); lzma `_encode_filter_properties`/
`_decode_filter_properties` absent.

### 18. base64 — encode/decode/main absent (LOW)
`base64.encode(b"ab")` / `decode(b"YWJ=")` → AttributeError (legacy CLI
helpers, used by quopri-adjacent code). b32/a85/b85 from gh #202 present
(verified dir-complete).

### 19. threading — deprecated aliases + profiling hooks absent (LOW)
`currentThread`, `activeCount`, `getprofile`, `gettrace`, `WeakSet`
module attr. Old codebases (twisted paths) use the aliases.

### 20. Small medley (LOW, batch into one issue)
- `_io`: `StringIO`, `BufferedRandom`, `BufferedRWPair`,
  `UnsupportedOperation`, `text_encoding`, `BlockingIOError` absent on the
  `_io` face (io.StringIO works — io wraps vendored _io? verified
  io.StringIO True, _io.StringIO False).
- `io.open_code` absent.
- `gc.is_finalized`, `gc.get_freeze_count` absent.
- `queue._PySimpleQueue` absent (SimpleQueue present).
- `weakref` module attrs `sys`, `itertools` absent.
- `textwrap` module attr `re` absent; `collections` module attr `heapq`
  absent; `json` module attr `codecs` absent (all module-attr re-exports
  the vendored chain provides in CPython).
- `re` face: `RegexFlag`, `copyreg`, `enum`, `functools` attrs absent.
- `heapq._heapify_max/_heappop_max/_heappush_max/_heappushpop_max`
  absent (vendored heapq.py consumers use them).
- `_collections`: `deque` absent on the `_collections` face (collections.deque
  present; vendored typing/_collections consumers import `_collections.deque`).
- `_codecs`: `charmap_encode/decode/build`, `escape_encode/decode`,
  `raw_unicode_escape_*`, `unicode_escape_*`, `readbuffer_encode`,
  `unregister` absent (extra: BOM_* constants CPython doesn't expose here).
- `_imp`: `create_dynamic`, `exec_dynamic`, `find_frozen`, `init_frozen`.
- `_opcode`: `is_valid`, `ENABLE_SPECIALIZATION(_FT)`,
  `get_specialization_stats`.
- `_ast`: `TypeIgnore`, `type_param` absent (extra NodeVisitor/
  NodeTransformer exposed on _ast — CPython keeps those on ast.py).
- `_ctypes`: 20 public names (addressof/byref/sizeof/alignment/resize/
  get_errno/set_errno/call_function/…) — CDLL present.
- `_posixsubprocess`: extra `WIFEXITED/…` wait macros (CPython keeps
  those on os/_posixsubprocess differ).
- `atexit` extra `exit` name.
- `importlib` face: `sys` attr absent; `importlib.util`: LazyLoader/
  Loader/cache_from_source/source_hash/decode_source/
  source_from_cache absent; `importlib._bootstrap`: spec_from_loader/sys.
- `enum`/`_colorize`: `_colorize` face largely divergent (24 missing, 2
  extra) — the vendored _colorize consumer (traceback colorize) may
  degrade silently.
- Out-of-scope but noticed: `decimal.Decimal("1.5") + 1` → AttributeError
  'NoneType' object has no attribute 'rounding' (vendored _pydecimal
  context path) — separate bug, NOT filed as part of this sweep's
  clusters (needs its own repro trace).

### 21. DIR-ONLY fidelity (single batch issue, cosmetic)
`dir(type)` under-reports working methods on str/bytes/bytearray/dict/
set/frozenset/tuple/range (e.g. `dir(str)` lists 0 methods but
`"abc".upper()` works; `dir(set)` lacks `add` yet `s.add(3)` works;
`range.start/stop/step` work but are missing from `dir(range)`). Also
`dir(instance)` returns [] for builtin instances. Consumers: REPL
completion, inspect, IDE tooling, help().

## Ranked top-5 by consumer impact

1. **random** distributions/state/SystemRandom — huge share of pure-Py
   code touches random; TOTP-adjacent and test-data paths use choices/gauss.
2. **hashlib.pbkdf2_hmac** — password/TOTP chains (werkzeug, passlib).
3. **time** clock face (process_time/thread_time/tzname/tzset/CLOCK_*) —
   profiling, sched, timeouts, logging all consume these.
4. **os/posix 186-name face + os.path.splitroot** — subprocess-heavy
   tooling, pathlib 3.14 (splitroot), packaging libs.
5. **unicodedata 13-name face** — scrapy/w3lib, IDNA, slugification.

## Sweep tool notes

- `antipythony run` takes no extra argv — module/type lists are embedded
  in the generated probe file.
- antipythony `dir(builtin_instance)` returns [] and `dir(builtin_type)`
  omits method names — the report separates REAL gaps (functionally
  verified) from DIR-ONLY gaps (see classification above).
