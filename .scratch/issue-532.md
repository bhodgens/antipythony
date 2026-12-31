CI run 50592950710: the #497 cross-thread suite's p03_future_handle_getattr_faces + p04_cross_thread_stress_no_faces fence-killed at 240s on ubuntu (job 48m vs usual 25m; earlier runs passed = race-dependent). Root: both tests drive asyncio across threads (loop.call_soon_threadsafe -> self-pipe wakeup). The #495 native fcntl band is cfg(macos)-only (constants are darwin sys/fcntl.h values); linux falls back to the inert vendored shim whose F_SETFL is a no-op -> _read_from_self drain blocks -> hang when the loop is idle. Not a product regression on darwin, not deterministic on linux.

## Fix shape (product)
Extend build_fcntl to linux/unix: per-OS constant tables (linux x86_64/aarch64: F_GETLK=5, F_SETLK=6, F_SETLKW=7, F_SETOWN=8, F_GETOWN=9, F_OFD_*=36/37/38, FD_CLOEXEC=1, LOCK_*=1/2/4/8, F_RDLCK/WRLCK/UNLCK=0/1/2, F_SETPIPE_SZ/F_GETPIPE_SZ=1031/1032); drop the cfg gate to unix + probe dir(fcntl) vs a linux CPython 3.14 (setup-python or python:3.14 container). Real fcntl(2) already routes through libc; only the constant table + module gate are darwin-shaped.

## Interim (landed with the CI fix)
p03/p04 carry an honest platform skip on non-macos citing this issue; the suite's other 12 race/isolation rows still run on linux.

## Acceptance
p03/p04 un-skipped and green on linux CI (2 consecutive runs); ce-s1 battery unchanged; dir(fcntl) oracle band pinned for linux.
