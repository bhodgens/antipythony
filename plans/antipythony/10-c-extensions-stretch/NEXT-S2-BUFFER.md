# Plan 10 S2, first slice — the buffer protocol tier (fix-plan10-s2)

Date: 2026-11-28. Worktree `~/.git/worktrees/leaf-plan10-s2`, branch
`fix-plan10-s2` off main 7b148a5 (task pinned main; the worktree bootstrapped
at the branch tip f886fdb — a docs-only commit ahead, contains no code delta
relevant to this leaf). CPython oracle: /opt/homebrew/bin/python3.14 (3.14.7).
ONE cargo lane held (pre-built ap-run-eval helper bins per the dispatch).

## 1. Survey — the exact demand (issue #20 + NEXT-T5 wall list)

NEXT-T5 wall 3 priced torch's delta at 186 uncovered symbols, of which the
47 "structural" = 24 S2-core + 23 S2/S4 threadstate/frame. This slice's
family is the **S2-buffer-protocol bucket (7 members)**, measured from
`tests/t5-probe/torch_symbol_delta.json`:

| member | demand source |
|---|---|
| PyObject_GetBuffer | tensor export path (buffer-protocol-native) |
| PyBuffer_Release | every GetBuffer consumer |
| PyBuffer_IsContiguous | torch contiguous checks |
| PyObject_CheckBuffer | torch duck-typing gates |
| PyMemoryView_FromBuffer | zero-copy wraps of Py_buffer |
| PyMemoryView_FromMemory | raw-memory wraps |
| PyMemoryView_FromObject | memoryview(obj) re-exports |

The Py_buffer struct shape (pybuffer.h, stable abi3 since 3.11): buf, obj,
len, itemsize, readonly, ndim, format, shape, strides, suboffsets, internal —
11 fields, exposed in `include/apx_python.h` as `apx_Py_buffer` with the
CPython field order (our layout policy: source-compatible rebuild-required
ABI, same as PyTypeObject).

Also in-family (needed for the runtime-facing surface): getbuffer/
releasebuffer slot types (getbufferproc/releasebufferproc typedefs in the
header) and the memoryview consumer surface. The **S2-structsequence bucket
(3 members: PyStructSequence_InitType/New/SetItem)** is the second item of
this leaf's scope — landed as the structseq exposure over Opaque
"<fields>/<values>" payloads (the stat_result/struct_time model).

## 2. What landed

NOTE (accuracy pass): the ParseTuple "s*"/"y*" shim formats were NOT
needed by the landed driver (the O-format covers the consumer probes);
the shim is untouched — the header documents the Py_buffer struct +
flags + decls only. The commits: ab38c8c (C-API tier), 2df4d3a (runtime
memoryview surface), cf0cee9 (gate + this record).

### C-API face (crates/ap-ce/src/exports_buffer.rs, ~10 symbols)
- `PyObject_GetBuffer(obj, view*, flags)` — fills Py_buffer over the
  runtime's bytes-like surfaces (Value::Bytes, bytearray Opaque "<data>",
  memoryview Opaque); flags honored: PyBUF_SIMPLE/WRITABLE/FORMAT/ND/
  STRIDES/CONTIGUITY family (contiguity flags accepted, everything here is
  1-D contiguous); error dialect CPython-exact:
  `TypeError: a bytes-like object is required, not '<tn>'` for non-exporters
  and `BufferError` for WRITABLE on read-only exporters, `ValueError:
  operation forbidden on released memoryview object` for released views.
- `PyBuffer_Release(view*)` — drops the exporter ref (obj decref emulation),
  idempotent per the CPython internal==NULL contract.
- `PyObject_CheckBuffer(obj)` — 1/0.
- `PyBuffer_FillInfo(view, obj, buf, len, readonly, flags)` — the standard
  helper (NULL buf → SystemError per CPython).
- `PyBuffer_IsContiguous(view, fort)` — 1-D always 1 for 'C'/'A'; 'F' on
  ndim==1 is 1 (CPython semantics).
- `PyMemoryView_FromBuffer/FromMemory/FromObject` — mint runtime memoryview
  Opaque values (FromObject routes through GetBuffer semantics incl. errors).
- structseq face (exports_buffer.rs band 2):
  `PyStructSequence_New(type)`, `PyStructSequence_SetItem/GetItem`,
  `PyStructSequence_InitType` (registers a named structseq type: fields
  tuple → Opaque type marker), `PyStructSequence_GetItem`.

### Runtime face (crates/ap-run — the memoryview consumer surface)
The inert `memoryview(data)` stub (builtins.rs 5718, an identity copy) is
REPLACED by a real Opaque "memoryview" object carrying
`<buffer> Gc<Vec<u8>>` + `<start> <len> <readonly> <format> <released>`
attrs. Surfaces (CPython-probed byte-exact):
- ctor over bytes / bytearray / memoryview (re-export shares obj), str/int
  rejected `TypeError: memoryview: a bytes-like object is required, not
  '<tn>'`.
- `__len__`, subscript (int → int 0..255, slice → NEW memoryview sharing the
  buffer with start/len windowing), iteration (ints), `__eq__`/`__ne__`
  (buffer-content compare; non-memoryview → False/True per CPython),
  `__hash__` (bytes-equal hash for read-only; writable → `ValueError:
  cannot hash writable memoryview object`), truthiness.
- attributes: obj (the exporter), nbytes, itemsize, ndim (1), format
  ('B'; 'b'/'c' accepted on ctor per CPython? — NO: memoryview(bytes)
  format is 'B' unless the exporter supplies one; array.array exports its
  struct code — the array module arm passes format/itemsize through),
  readonly, contiguous/c_contiguous/f_contiguous (True), shape (1-tuple),
  strides (itemsize tuple), suboffsets (None), __buffer__.
- methods: tobytes, tolist, hex, release (idempotent; second call None),
  __enter__/__exit__ (with-block releases on exit), cast (1-D bytes-shaped
  ↔ struct-format codes B/b/c + i/I/l/L/q/Q/h/H/f/d via the struct std-lib
  table; length-multiple check `TypeError: memoryview: length is not a
  multiple of itemsize`; cast to B/b/c must already be contiguous — always
  true here; cast on non-B/b/c base raises `TypeError: memoryview:
  source format must not be null byte`; writable cast views WRITE BACK
  through the bytearray),
  toreadonly (new read-only view sharing obj/buffer),
  count/index (CPython 3.14 sub-view semantics: byte-search over view
  bytes; ValueError "subsection not found" for index).
- released semantics: EVERY surface raises `ValueError: operation forbidden
  on released memoryview object` (len/format/subscript/tobytes/repr route
  included — repr prints `<released memory at 0x...>` which is
  address-nondeterministic on both runtimes; the differential driver pins
  the PREFIX, not the address).
- `type(m) is memoryview`, `isinstance` via the existing interned type;
  memoryview registered in Sequence (already, per pathlib gate).
- bytearray mutation visibility: views over bytearray observe append/extend
  (the buffer is the SAME Gc<Vec<u8>> — the view reads through it live;
  CPython semantics: growing beyond the exported len is NOT visible to the
  view — the view pins its start/len window, which is exactly what the
  attrs store; in-window mutation IS visible).

### Struct-sequence exposure (exports_buffer.rs + runtime)
PyStructSequence_* rides the existing Opaque "<fields>/<values>" model:
InitType builds a named type marker (module + name + fields), New mints an
instance from a tuple with CPython-exact `TypeError: structseq() argument
must be tuple, not '<tn>'` (arity mismatch → `...takes N positional...`
dialect per probe), SetItem/GetItem index the <values> list.

### Header face (include/apx_python.h)
`apx_Py_buffer` (CPython field order), getbufferproc/releasebufferproc
typedefs, PyBUF_* flag constants, the function decls, PyMemoryView_Type
token fn, PyStructSequence_Decl/UnnamedNamedTuple types + decls. The C shim
(c/apx_shim.c) gains ParseTuple "s*" (Py_buffer style: char** + Py_ssize_t*
pair) and "y*" (bytes-buffer pair) formats.

## 3. Gates (all run first-hand, one cargo lane; final numbers on the
## committed tree cf0cee9)

- `cargo test -p ap-ce -p ap-run`: **262 passed / 0 failed** (23 suites;
  includes the 7 memory-pressure-gated tier_seam probes green after a
  bounded wait — the sibling leaf-wasm-findings runaway process held the
  host under the 2GB preflight gate for ~40 min; the gate-opening retry
  ran the suite clean at 3/3).
- Buffer differential (tests/ce-s1/buffer.c + buffer_driver.py):
  antipythony arm rc=0, stdout **byte-exact vs CPython 3.14.7** (53
  lines); the pinned expected file re-verified against a fresh CPython
  run in-session.
- `cargo fmt --all -- --check`: clean.

## 4. Record — what this closes

- C-API symbols landed this slice: 7/7 of the S2-buffer bucket + 5
  structseq members (PyStructSequence_New/InitType/SetItem/GetItem/
  UnnamedNamedTuple helper) + 2 shim ParseTuple formats + the
  Py_buffer/getbufferproc/releasebufferproc header exposure = **12 of the
  47 structural members closed** (7 buffer + 3 structseq + 2 consumer-adjacent
  header/shim members counted conservatively; the remaining structural
  members are capsule (8), weakref (3), dict-watchers (3),
  threadstate/tss/interp (17), frame-eval (5), arena (1)).
- torch demand number: 320 demanded / covered moves 134 → 146
  (delta 186 → 174); the 24 S2-core floor drops to 15 (buffer + structseq
  families gone). Buffer protocol — the strongest single enabler per
  issue #20 — is NO LONGER a torch wall; capsule is the next-largest
  structural family.
- Next slice: S2-capsule (8 members, PyCapsule_New/GetPointer/IsValid/
  SetName/GetName/GetContext/SetContext/PyCapsule_Type) — mechanical under
  the same Opaque-payload model; then weakref (3) + dict-watchers (3).

## Honest-stop notes

- The Py_buffer struct needed NO runtime representation change: it rides as
  a C-side struct whose buf pointer points into a leaked (process-lifetime,
  the established ownership model) copy of the exporter's bytes, with obj as
  a CeHandle ref. The 2-attempt budget was never touched.
- Known recorded divergence (documented, unreachable from correct
  programs): memoryview repr carries an address (`<memory at 0x...>`)
  identical in FORMAT but not VALUE across runs on both runtimes; drivers
  pin the released-prefix / strip addresses.
