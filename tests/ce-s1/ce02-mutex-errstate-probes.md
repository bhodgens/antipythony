# C-API cluster 02 probes — threading + error-state (G2, G5, G7)

Regression artifacts for leaf `plans/bughunt-opens-20261128/05-c-api/02-capi-mutex-errors.md`.
Each finding has one C extension + one driver + one pinned stdout, in the ce-s1
convention (compile against `include/apx_python.h`; where CPython defines the
same calls, the identical source also compiles against `apx_cpython_compat.h`
with `-DAPX_CPYTHON_BUILD` as the differential oracle).

| Finding | Source | Driver | Pinned output | Oracle |
|---|---|---|---|---|
| G2 contended PyMutex | `g2_mutex_stress.c` | `g2_mutex_driver.py` | `expected/g2_mutex_antipythony_stdout.txt` | **none** — under the GIL a thread parked in `PyMutex_Lock` holds the GIL, so CPython itself deadlocks on this shape |
| G5 shared handle / refcnt | `g5_sharedhandle.c` | `g5_sharedhandle_driver.py` | `expected/g5_sharedhandle_cpython314_stdout.txt` | CPython 3.14, byte-exact |
| G7 error-state discipline | `g7_errstate.c` | `g7_errstate_driver.py` | `expected/g7_errstate_cpython314_stdout.txt` | CPython 3.14, byte-exact |
| G7b import boundary | `g7_init_stale.c` | `g7_init_stale_driver.py` | `expected/g7_init_stale_cpython314_stdout.txt` | CPython 3.14, byte-exact |

## Running them

```bash
export APX_INCLUDE=$PWD/include
for n in g2_mutex_stress g5_sharedhandle g7_errstate g7_init_stale; do
    ./target/debug/antipythony build-ext tests/ce-s1/$n.c -o tests/ce-s1/lib$n.so
done
timeout 20 ./target/debug/antipythony tests/ce-s1/g2_mutex_driver.py
timeout 120 ./target/debug/antipythony tests/ce-s1/g5_sharedhandle_driver.py
./target/debug/antipythony tests/ce-s1/g7_errstate_driver.py
./target/debug/antipythony tests/ce-s1/g7_init_stale_driver.py
```

`g2_mutex_driver.py` accepts `G2_TRACE=1`: the runtime's stdout is
block-buffered until exit, so a RED (hung) run would otherwise lose every row;
the env var mirrors each row to the unbuffered stderr.

The CPython arm (oracle regeneration):

```bash
cc -shared -fPIC -DAPX_CPYTHON_BUILD -Itests/ce-s1 $(python3.14-config --includes) \
   -O2 tests/ce-s1/g5_sharedhandle.c -o g5_sharedhandle.so $(python3.14-config --ldflags --embed)
python3.14 tests/ce-s1/g5_sharedhandle_driver.py
```

## RED (pre-fix, base commit 17ed8ef) → GREEN (post-fix)

G2 — `g2_mutex_driver.py`, rc 124 (the process never returns; run under
`timeout 20`); with `G2_TRACE=1` the two control rows are visible and the
contended handoff hangs:

```
locked: True
after unlock: False
rc=124
```

The survey probe (`p5/run5.py`, stderr-logging) pins the exact hang point:

```
main: locked = 1
B: entering contended PyMutex_Lock
main: calling PyMutex_Unlock ...
rc=124
```

Post-fix (rc 0, byte-exact pin): `contended handoff: ACQUIRED`,
`stress errors: []`, `stress finished: True`, `stress under 5s: True`, and
`p5/run5.py` completes with `B: ACQUIRED` / `main: unlock returned`.

G5 — `g5_sharedhandle_driver.py`, rc 134:

```
thread 'ap-worker-1' (123376681) panicked at crates/ap-ce/src/exports.rs:456:63:
RefCell already borrowed
...
thread caused non-unwinding panic. aborting.
```

Post-fix (rc 0, byte-exact vs CPython): `workers done: 6 of 6`, `errors: []`.

G7 — `g7_errstate_driver.py`, rc 0 but wrong semantics (the stale indicator
leaks into the next unrelated call):

```
A val_with_err -> 42
B occurred_on_entry after -> 1
D val_with_err again -> 42
E dict_lookup after stale -> SystemError: lookup failed
G null_no_err -> SystemError: C function returned NULL without setting an error
```

Post-fix (rc 0, byte-exact vs CPython): row A/D raise
`SystemError: <built-in function val_with_err> returned a result with an
exception set`, row B/I report `0`, row E answers `None`.

G7b — `g7_init_stale_driver.py` RED: `import: OK g7_init_stale` (PyInit returned
a module with the ValueError still set, which then poisoned the next C call).
Post-fix: `import: SystemError: initialization of g7_init_stale raised
unreported exception` — the CPython 3.14 text, verified against the real
interpreter.

## Deliberate divergences from CPython (recorded, not accidental)

1. **G2: no CPython differential pin.** With the GIL, a thread blocked inside
   `PyMutex_Lock` holds the GIL, so the main thread can never run the matching
   `PyMutex_Unlock`; CPython deadlocks on this probe shape. Our no-GIL runtime
   must actually block. The pin is termination + the deterministic rows.
2. **G2: PyMutex_Unlock does not install registry state.** Unlocking a mutex
   that was never locked stays a no-op (the registry only grows from Lock),
   matching the pre-fix behaviour; CPython's build asserts the lock was held.
3. **G5: the emulated refcount is an `AtomicIsize` with the immortal sentinel
   `isize::MAX`.** CPython 3.14 uses a 32-bit biased scheme with
   `_Py_IMMORTAL_REFCNT` and immortalizes at a threshold. We keep the S0
   sentinel contract (the three singletons are immortal, real handles count
   from 1) and read `Py_Refcnt` with a relaxed load.
4. **G7: chained exceptions.** CPython attaches the original error as
   `__cause__` ("direct cause") of the boundary SystemError; we do the same
   (`ExceptionValue::cause`), so tracebacks show the chain. The probe prints
   only `type: str` so stdout stays byte-exact.
5. **G7b: the "stale" indicator is per-thread** (`state::ERR`), like CPython's
   per-thread exception state, so a stale error is only observable on the
   thread that produced it.
