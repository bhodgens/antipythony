# C-API cluster 04 probes — lifecycle (G4, G6, G8, G10, G12)

Regression artifacts for leaf `plans/bughunt-opens-20261128/05-c-api/04-capi-lifecycle.md`.
Same ce-s1 convention as the cluster 02/03 docs: one C extension + one driver +
one pinned stdout per finding, dual-compiled where CPython defines the same
surface (`-DAPX_CPYTHON_BUILD` against `apx_cpython_compat.h`).

| Finding | Source | Driver | Pinned output | Oracle |
|---|---|---|---|---|
| G4 extension-controlled lengths | `g4_bounds.c` | `g4_bounds_driver.py` | `expected/g4_bounds_antipythony_stdout.txt` | CPython messages measured via `ctypes.pythonapi` (see table below) |
| G6 dynamic exception classes | `g6_dynexc.c` | `g6_dynexc_driver.py` | `expected/g6_dynexc_cpython314_stdout.txt` (oracle) + `expected/g6_dynexc_antipythony_stdout.txt` (1 recorded divergence) | CPython 3.14.7, byte-exact except the noted line |
| G8 uninitialised frame rows | `g8_frame_rows.c` | `g8_frame_rows_driver.py` | `expected/g8_frame_rows_antipythony_stdout.txt` | none (CPython has no `apx_errtb_frame_rows_len`) |
| G10 discarded tp_new return | `g10_tp_new.c` | `g10_tp_new_driver.py` | `expected/g10_tp_new_cpython314_stdout.txt` | CPython 3.14.7, **byte-exact on both arms** |
| G12 instance payload lifetime | `g12_payload_leak.c` | `g12_payload_leak_driver.py`, `g12_payload_leak_check.py`, `g12_payload_leak_control.py`, `g12_rss.sh` | `expected/g12_payload_leak_check_antipythony_stdout.txt` | none (leak shape is runtime-specific) |

Unit pins (no runtime needed): `crates/ap-ce/tests/ce04_lifecycle_units.rs`
(8 tests — G4 messages/limits, G12 block free, weak park, rekey).

## Build / run

```bash
BIN=$PWD/target/debug/antipythony       # or your CARGO_TARGET_DIR
for n in g4_bounds g6_dynexc g8_frame_rows g10_tp_new g12_payload_leak; do
  APX_INCLUDE=$PWD/include $BIN build-ext tests/ce-s1/$n.c -o tests/ce-s1/lib$n.so
done
cd tests/ce-s1                              # the loader looks beside the driver
$BIN run g4_bounds_driver.py                # every row in one process (post-fix)
G4_ROW=tuple_huge $BIN run g4_bounds_driver.py   # one row (pre-fix: aborts)
$BIN run g6_dynexc_driver.py
$BIN run g8_frame_rows_driver.py            # run 5x: `for i in 1 2 3 4 5; do ...; done`
$BIN run g10_tp_new_driver.py
KIND=Big  N=20000 $BIN run g12_payload_leak_check.py
tests/ce-s1/g12_rss.sh $BIN                 # the RSS table
```

CPython arms (oracle side; the same C source):

```bash
cc -shared -fPIC -DAPX_CPYTHON_BUILD -Itests/ce-s1 \
   $(python3.14-config --includes) -O2 -Wl,-undefined,dynamic_lookup \
   tests/ce-s1/g10_tp_new.c -o /tmp/cpy/g10_tp_new.so
cp tests/ce-s1/g10_tp_new_driver.py /tmp/cpy/ && cd /tmp/cpy && python3.14 g10_tp_new_driver.py
# repeat with g6_dynexc.c / g6_dynexc_driver.py
```

## G4 — extension-controlled lengths (RED → GREEN)

All five owned pattern sites, both halves. RED for the huge half was a process
abort (rc 134), RED for the negative half was a silent empty object:

```
== uni_neg rc=134        thread panicked at crates/ap-ce/src/exports.rs:244:17:
                         unsafe precondition(s) violated: slice::from_raw_parts ...
== uni_huge rc=134       memory allocation of 4611686018427387904 bytes failed
== tuple_neg rc=0        tuple_neg -> ok tuple len=0          <- silent clamp
== tuple_huge rc=134     panicked at library/alloc/src/raw_vec/mod.rs:28:5: capacity overflow
== list_neg rc=0         list_neg -> ok list len=0            <- silent clamp
== list_huge rc=134      capacity overflow
== pack_huge rc=134      panicked at crates/ap-ce/src/exports_containers.rs:1252:9:
                         unsafe precondition(s) violated: slice::from_raw_parts ...
== lw_huge rc=134        capacity overflow
```

GREEN (one process, rc 0) — `expected/g4_bounds_antipythony_stdout.txt`:

```
uni_neg -> SystemError: Negative size passed to PyUnicode_FromStringAndSize
uni_huge -> MemoryError: 
tuple_neg -> SystemError: Objects/tupleobject.c:40: bad argument to internal function
tuple_huge -> MemoryError: 
list_neg -> SystemError: Objects/listobject.c:238: bad argument to internal function
list_huge -> MemoryError: 
pack_neg -> SystemError: Objects/tupleobject.c:207: bad argument to internal function
pack_huge -> MemoryError: 
lw_neg -> ValueError: ndigits must be positive
lw_huge -> OverflowError: too many digits in integer
bytes_neg -> ok bytes len=0 b''
G4 SURVIVED
```

CPython 3.14.7 ground truth (measured on this host with `ctypes.pythonapi`):

| call | CPython result |
|---|---|
| `PyTuple_New(-1)` | `SystemError 'Objects/tupleobject.c:40: bad argument to internal function'` |
| `PyList_New(-1)` | `SystemError 'Objects/listobject.c:238: bad argument to internal function'` |
| `PyUnicode_FromStringAndSize("hello", -1)` | `SystemError 'Negative size passed to PyUnicode_FromStringAndSize'` |
| `PyTuple_New(1<<62)` / `PyList_New(1<<62)` | `MemoryError ''` |
| `PyUnicode_FromStringAndSize("hello", 1<<62)` | `MemoryError ''` |
| `PyLongWriter_Create(0, 0, &d)` | `ValueError 'ndigits must be positive'` |
| `PyLongWriter_Create(0, 1<<62, &d)` | `OverflowError 'too many digits in integer'` |
| `PyLongWriter_Create(0, 307445734561825860, &d)` | `MemoryError ''` (the exact ceiling: `PY_SSIZE_T_MAX/30`) |
| `PyLongWriter_Create(0, 307445734561825861, &d)` | `OverflowError 'too many digits in integer'` |
| `PyBytes_FromStringAndSize("hello", -1)` | `SystemError 'Negative size passed to PyBytes_FromStringAndSize'` |

**Cross-cluster hand-off (open, `bytes_neg`).** `PyBytes_FromStringAndSize`
lives in `crates/ap-ce/src/exports_pydantic.rs` (cluster 03's file, off-limits
here), so its negative half is still the silent clamp — the `bytes_neg` row
pins that. Required patch for the owner:

```rust
// exports_pydantic.rs, PyBytes_FromStringAndSize: before reading the buffer
if n < 0 {
    err_set("SystemError", "Negative size passed to PyBytes_FromStringAndSize");
    return std::ptr::null_mut();
}
let mut buf: Vec<u8> = Vec::new();
if buf.try_reserve_exact(n as usize).is_err() {
    err_set("MemoryError", "");
    return std::ptr::null_mut();
}
```

## G6 — dynamically created exception classes (RED → GREEN)

Two shapes, each run in its own process pre-fix (shape B's escape exits 1).

RED:

```
# shape A (name collision with the FromSpec type g6_dynexc.Box)
A name Box
A roundtrip is cls True
A issubclass ValueError False
TypeError: catching classes that do not inherit from BaseException is not allowed
rc=1

# shape B (othermod.Dyn, no collision)
B except cls MATCHED
Dyn: dyn boom                       <- `except ValueError` / `except Exception` MISSED; escaped
rc=1
```

GREEN (both shapes, one process, rc 0) vs CPython — identical except one line:

```
B name Dyn ... B except cls/ValueError/Exception MATCHED ... B instance isinstance cls True
A name Box
A roundtrip is cls False            <- RECORDED DIVERGENCE (CPython: True)
A issubclass ValueError True
A except cls MATCHED
A except ValueError MATCHED
A except Exception MATCHED
A instance isinstance cls True
G6 SURVIVED
```

**Open `state.rs` change (cluster 02 owns the file — reported, not applied).**
The remaining `roundtrip is cls False` is `state::from_value`'s name-based
UserClass → spec reverse lookup: passing the exception class back into C turns
it into the colliding FromSpec type's handle. Patch:

```rust
// crates/ap-ce/src/state.rs, from_value's UserClass arm
Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
    let name = o.name.clone();
    // G6: only a class that IS a PyType_FromSpec type may reverse-resolve to
    // its spec handle; a PyErr_NewException class that merely shares the bare
    // name must round-trip faithfully (identity).
    let is_spec_type = o
        .class_ref
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|t| t.flags.slots.is_some())
        .unwrap_or(false);
    if is_spec_type {
        match crate::slots::spec_index_for_class_name(&name) {
            Some(idx) => new_handle(CeKind::Type, CePayload::Type { spec_index: idx }),
            None => new_handle(CeKind::Opaque, CePayload::Opaque(o.clone())),
        }
    } else {
        new_handle(CeKind::Opaque, CePayload::Opaque(o.clone()))
    }
}
```

(The catchability half of G6 — the leaf's actual finding — is fixed and pinned
above: both shapes catch `cls`, its base and `Exception`.)

## G8 — uninitialised frame-row write (RED → GREEN)

RED (deterministic, 1 run):

```
$BIN run g8_frame_rows_driver.py
Abort trap: 6                       rc=134
```
with the allocator's report on stderr (`malloc: pointer being freed was not
allocated`) — the survey's lldb capture of the same shape.

GREEN, stable across 5 consecutive runs (5/5, rc 0):

```
G8 rows=5 survived=True
rows -> n1=5 n2=5
```

## G10 — tp_new's return value (RED → GREEN, byte-exact vs CPython)

RED:

```
A is None: False | type: A | inits: 1
B identity: False | type: B | inits: 3
```

GREEN == CPython 3.14.7, byte-identical (`diff` clean):

```
A is None: True | type: NoneType | inits: 0
B identity: True | type: B | inits: 2
```

The `return cls` shape every older ap-ce probe uses (payload.c, g12) still
allocates: the bridge only changes behaviour when tp_new hands back `Py_None`
or a real instance handle.

## G12 — instance payload + value_map lifetime

Deterministic pin (RSS is allocator-noisy in this runtime — see the analysis):

```
# BEFORE                     # AFTER
kind Big N 20000             kind Big N 20000
  before 206                   before 206
  after-loop 20187             after-loop 8107
  after-collect 20186          after-collect 187     <- back to baseline
```

Same for `KIND=Small`. Block half, measured with the (now removed) alloc/free
trace at N=2000: `payload_alloc` 2000, `payload_take` 2000 — every block freed;
pre-fix `payload_take` had zero call sites.

### RSS table (`g12_rss.sh`, maxrss via `/usr/bin/time -l`, MB)

| N | Big before | Big after | Small before | Small after | Control (pure Python) |
|---|---|---|---|---|---|
| 5000 | 105.9 | 105.8 | 58.9 | 58.4 | 30.8 / 30.6 |
| 20000 | **355.4** | **299.7** | **166.7** | **149.6** | 40.3 / 39.7 |

(Before-column numbers reproduce the survey's 355.5 / 166.0 / 40.0.)

### Why peak RSS does not reach the leaf's "Big ≈ Small" bar

The leak is gone (post-collect tracked objects return to baseline; blocks are
freed), but `maxrss` is a *pages-touched* high-water mark:

* this runtime frees at GC-sweep time, not at refcount zero, so a construction
  loop always holds a young frontier (~8k objects) live, and the allocator
  refaults freed pages instead of reusing them;
* per-construction cost measured with `gc.disable()` (live set == N):
  Small 7.2 KB, Mid (`tp_basicsize` 512) 13.2 KB, Big (4096) 18.2 KB → the
  *block* term is accounted for (Big − Mid = 5.0 KB ≈ 4096 − 512);
* a ~5-6 KB per-construction overhead exists for types WITH a `tp_init` slot
  (Mid/Big vs Small) and is present identically at the base commit (base:
  Big 17.4 KB, Mid 13.9 KB, Small 7.9 KB) — a separate, pre-existing
  per-marker-call cost, filed as a new finding, not introduced here.

So the leaf's absolute RSS bar cannot be met by a peak-RSS loop in this
runtime; the pinned pass criteria are the retention counts + the alloc/free
parity above, with the RSS table recorded for the trend (Big −55.7 MB,
Small −17.1 MB at N=20000).

## Cross-cluster regression check (same binary)

The ap-obj `PyObject::drop` seam and the ce_bridge changes are process-wide, so
the already-landed cluster 02/03 pins were re-run on this build — all still
byte-exact (`g1_vectorcall`, `g3_doubleconv`, `g7_errstate`,
`g11_nullargs`, `containers`, plus the `payload`, `errtb` and
`pydantic_core` emulation drivers, rc 0).

## Deliberate divergences from CPython (recorded, not accidental)

1. **G4 `MemoryError` message is empty** — CPython's is empty too (`MemoryError ''`),
   so the pinned line `MemoryError: ` (trailing space from the driver format) matches.
2. **G4 huge-but-allocatable lengths.** CPython lazily `malloc`s `PyTuple_New(1<<40)`
   and is OOM-killed by the OS; we reserve eagerly and answer `MemoryError`. Same
   class for `PyLongWriter_Create` digit buffers: our `Vec` is zero-initialised,
   CPython's `PyMem_Malloc` block is not, so a huge-but-under-ceiling digit count
   commits memory here and stays lazy there.
3. **G4 `apx_PyTuple_Pack(n<0)` message** keeps the pre-existing
   `Objects/tupleobject.c:207: bad argument to internal function` wording (CPython
   routes PyTuple_Pack through a different assertion path; the call is UB there).
4. **G4 `PyBytes_FromStringAndSize(n<0)`** is still the silent clamp — the site
   lives in cluster 03's file (patch above, open).
5. **G6 class identity round-trip** (`A roundtrip is cls False`) — `state.rs`
   patch above, open by ownership.
6. **G6 name-based registration** puts the dynamic class in `interp.exc_classes`
   under its BARE name, the same keying the layer's exception matching already
   uses. Two different modules creating `Foo` would share the entry (CPython
   keys on identity). Recorded as a known approximation of this C-API layer.
7. **G8 no CPython arm**: `apx_errtb_frame_rows_len` is an antipythony-only seam.
8. **G12 peak RSS** analysis above: the runtime's reclamation policy makes peak
   RSS a pages-touched metric, so the leaf's absolute numbers are not reachable;
   the retention counters are the authoritative pin.
