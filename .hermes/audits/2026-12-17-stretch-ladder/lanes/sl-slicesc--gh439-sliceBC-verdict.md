# leaf slice-B/C (gh #439 residual) verdict — N-D fills + helper tokens LANDED

Tree: `/Volumes/tmp/apwt/sl-slicesc`, branch `sl/slice-bc-439` @ 65833750.
CPython oracle: /opt/homebrew/bin/python3.14 (3.14.7 arm64). No commits made
(owner rule); all changes are working-tree on the owned files.

## What landed

### Slice B — exports_buffer.rs
1. **PyBuffer_FillContiguousStrides**: the 1-D stub replaced with the real
   CPython 3.14 loops (Objects/abstract.c:712) — 'F' forward, EVERY other
   order char (incl. bad chars, NUL) backward = C-style (probed: `Q`
   answers C strides, no error; ndims<=0 writes nothing; NULL shape/
   strides is UB on CPython — segfaulted the ctypes probe twice, so ours
   no-ops, documented as strictly-safer, unpinnable).
2. **PyBuffer_IsContiguous**: full _IsCContiguous/_IsFortranContiguous
   truth table: suboffsets vetoes all orders, len==0 trivially contiguous,
   strides==NULL (C=1; F= ndim<=1 OR "effectively 1-D" — at most one dim
   with shape>1), else the running-sd stride walk with `dim > 1` slack,
   bad char -> 0. NULL-shape-with-strides = ce posture 0 (UB on CPython,
   disclosed).
3. **fill_view strict-mask normalization** (slice-A verdict note #4):
   shape only under full PyBUF_ND, strides only under full PyBUF_STRIDES
   (the old loose `ND|STRIDES` test handed strides back for a bare ND
   demand — the bufferslot band's P3 row proved CPython's split).
4. **PyBuffer_FillInfo dialect rows** (probed on the oracle arm): NULL
   view -> BufferError "PyBuffer_FillInfo: view==NULL argument is
   obsolete" (was the GetBuffer SystemError text); flags==PyBUF_READ/
   WRITE -> SystemError "Objects/abstract.c:775: bad argument to internal
   function"; WRITABLE-on-readonly moved INSIDE the non-SIMPLE branch
   (CPython's order — PyBUF_SIMPLE+readonly now succeeds, was -1).
   bufferslot + buffer pins re-run byte-exact after all of it.
5. **N-D fill posture (recorded)**: the payload (non-slot) model STAYS
   1-D-lean with the leak-copy (`fill_view` has no dims to fill — a bytes
   window is inherently 1-D); zero-copy NOT this slice. N-D arrives
   through slot exporters that hand-fill the view — now byte-exact (the
   nd.c Q3 batch IS that path end-to-end through OUR FCS+IsContiguous).

### Slice C
1. **PyMemoryView_Check** — exported fn + header macro-style decl (the
   CPython macro is `Py_IS_TYPE(op, &PyMemoryView_Type)` — fn face per
   the source-shim model).
2. **PyMemoryView_GET_BUFFER** — projects the runtime memoryview Opaque
   attrs (`<buffer>/<start>/<len>/<readonly>/<format>/<itemsize>/
   <released>`) into a stable process-lifetime Py_buffer block (one
   canonical block per handle, refreshed per call — the macro's pointer
   stability; GB_BLOCKS rides usize entries, LazyLock, like the state.rs
   token registries).
3. **PyWeakref_GetObject** (exports_weakdict.rs) — the legacy accessor
   (weakrefobject.c:981 in the 3.14.7 sources, header-declared
   deprecated-3.13): live -> referent (borrowed; C wrapper INCREFs),
   dead -> Py_None singleton, NULL/non-weakref -> SystemError
   `Objects/weakrefobject.c:972: bad argument to internal function`
   (line probed byte-exact on the oracle arm — distinct from the 1015
   ClearWeakRefs row).
4. **UnnamedNamedTuple correction (honest)**: CPython 3.14.7 has NO
   `PyStructSequence_UnnamedNamedTuple` function — nm shows only the
   data symbol `_PyStructSequence_UnnamedField` (ctypes-probed value:
   `"unnamed field"`). The survey token name was inexact (its
   `PyMemoryView_GET_BUFFER` was also mis-cited — that lives in
   cpython/memoryobject.h, not memoryobject.h proper; verified). Landed:
   `apx_PyStructSequence_UnnamedField()` accessor +
   `#define PyStructSequence_UnnamedField (...)` in the header (the
   data-token accessor pattern every other apx data symbol uses). The
   earlier survey's "header decl exists" claim for it was FALSE at tip
   (grep: zero `Unnamed` hits in include/apx_python.h) — added now.
5. Header block also adds `PyExc_BufferError` (the Rust face already
   existed via apx_exc!; the header row was missing) and
   PyMemoryView_Check/GET_BUFFER decls.
6. Binary symbol audit (nm -gU on the release ap-cli): all four new
   faces exported (`_PyMemoryView_Check`, `_PyMemoryView_GET_BUFFER`,
   `_PyWeakref_GetObject`, `_apx_PyStructSequence_UnnamedField`).

## RED evidence (before the impl, first-hand)
- `antipythony build-ext nd.c` at tip: **14 compile errors** — exactly
  the missing tokens (PyExc_BufferError, PyMemoryView_Check,
  PyMemoryView_GET_BUFFER, PyWeakref_GetObject,
  PyStructSequence_UnnamedField). Recorded in-session.

## Gate results (all first-hand on this tree, final binary)
- NEW `tests/ce-s1/nd.c` + `nd_driver.py` differential: antipythony arm
  rc=0, stdout **byte-exact** vs `expected/nd_cpython314_stdout.txt`
  (CPython 3.14.7 capture, 2x stable both arms; 49 lines: Q1 FCS loops,
  Q2 IsContiguous 12-row truth table, Q3 N-D slot roundtrip C+F layouts
  incl. demand-BufferError dialect, Q4 payload-path honesty, Q5 FillInfo
  dialect, Q6 memoryview tokens, Q7 legacy weakref (value-level identity
  per the weakdict W1 precedent), Q8 UnnamedField).
- `cargo test -p ap-ce --release`: **185 passed / 0 failed / 2 ignored**
  (holds the 171/0 baseline + later leaves' rows).
- `cargo test -p ap-cli --release --test stdlib_modules_differential`:
  **60 passed / 0 failed**.
- buffer + bufferslot existing differentials re-run: byte-exact.
- weakdict differential: output IDENTICAL between base binary
  (sl-buftier) and this tree — its 5 divergences vs the pin are
  PRE-EXISTING at tip (not introduced; parent may want a look:
  TypeError-cannot-create row order + W4 + D2/D3 event rows).
- rustfmt: clean on both touched .rs. cargo clippy safety-comment stock:
  143 = 143 base-vs-tip (zero new).

## Honest stops / residuals
- **memoryview(slot-instance) from Python** still diverges (`TypeError:
  memoryview: a bytes-like object is required, not 'object'`) — the
  ap-run BufferExport face doesn't see spec-slot exporters (slice-A
  verdict's recorded stop; driver line Q9 kept OUT of the pin with a
  comment). Fix lives in ap-run (sibling-owned).
- Zero-copy payload views unchanged (leak-copy posture, as scoped).
- **stdlib cast text divergence (ap-run, sibling-owned, recorded)**:
  `memoryview(ba).cast('C')` raises ValueError with OUR text
  `memoryview: unknown format 'C'` vs CPython's `memoryview: destination
  format must be a native single character format prefixed with an
  optional '@'` (buffers.rs mv_cast :670). The task's "stdlib-side
  cast('C') roundtrip" is therefore pinned on the C side instead (Q3
  C/F layout batches + Q6 GET_BUFFER roundtrip — byte-exact); the Python
  mv_cast text fix belongs to an ap-run lane.
- GET_BUFFER returns a fresh-leak copy of the window per first call;
  in-place refresh keeps pointer stability but NOT live-write-through
  (same leak-copy divergence, documented in the fn doc).
- ndims>PyBUF_MAX_NDIM has no CPython check (verified: 65 writes zeros
  into adjacent stack — UB); unpinned, ours caps nothing (loop bound is
  the caller's contract, mirrored).

## Files
- M crates/ap-ce/src/exports_buffer.rs (+~340: FCS, IsContiguous + two
  leaf fns, fill_view strict masks, FillInfo dialect, Check/GET_BUFFER/
  UnnamedField, PyBUF_READ/WRITE consts)
- M crates/ap-ce/src/exports_weakdict.rs (+34: PyWeakref_GetObject)
- M include/apx_python.h (+28 marked slice-B/C block)
- NEW tests/ce-s1/nd.c, nd_driver.py, expected/nd_cpython314_stdout.txt
- apx_shim.c / slots.rs / ap-run: NOT touched (no N-D hole forced it).
