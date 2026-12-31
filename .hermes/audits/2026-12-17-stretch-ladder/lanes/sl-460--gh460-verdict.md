# leaf sl-460 (gh #460) verdict — Python-side memoryview() over spec-slot exporters

Tree: `/Volumes/tmp/apwt/sl-460`, branch `sl/sl-460` @ 60d37cd4.
CPython oracle: /opt/homebrew/bin/python3.14 (3.14.7 arm64).
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-460.

## RED repro (pre-fix, first-hand on tip build)
`.scratch/sl460/red.py` (two arms: nd_cpy.so under 3.14 vs nd.so under
the tip release binary): CPython arm wraps the NdBuf slot exporter
fully (ndim 2, format 'i', shape (2,4), strides (16,4)); the
antipythony arm raised `TypeError: memoryview: a bytes-like object is
required, not 'object'` on EVERY Python memoryview() row. Confirmed.

## What landed (all additive; no ce_bridge.rs change needed — the BufferOp
seam already reaches buffers.rs and the new route lives on the ap-ce side)

1. **ap-ce `exports_buffer.rs::slot_export_of_value(v) -> Result<Option<
   (bytes, readonly, format, itemsize, ndim, shape, strides, nbytes,
   suboffsets)>, (class, msg)>`** (NEW pub fn, ~120 lines): resolves the
   handle through `state::from_value` (the faithful-Opaque route;
   bf_spec_index's guard list + S0 name contract carry over verbatim)
   and calls the exported `PyObject_GetBuffer` with PyBUF_FULL_RO
   (INDIRECT|FORMAT — CPython memoryobject.c's ctor demand mask). The
   buffer SNAPSHOT spans the stride reach (max(view.len, Σ(shape-1)*
   |stride| + itemsize)) so strided gathers stay in-bounds; the view is
   released through `PyBuffer_Release` so the extension's own
   bf_releasebuffer runs in CPython order. The exporter's error crosses
   verbatim via err_take. 5 SAFETY blocks, all FFI-boundary (slice-A
   pattern extended).
2. **ap-run `buffers.rs`: the memoryview Opaque model gained the N-D
   face** (`<ndim>/<shape>/<strides>/<nbytes>/<suboffsets>` attrs;
   MvState mirrors them). `memoryview_ctor` routes through
   slot_export_of_value BEFORE the payload `exporter_of` fallback:
   format/readonly/ndim/shape/strides/nbytes match CPython (len(view) =
   shape[0], CPython's pinned sharp edge — nbytes stays the EXPORTER's
   view.len, NOT len*itemsize); the re-export branch carries the face;
   non-slot exporters keep the byte-identical payload path.
   `memoryview_attr`: ndim/shape/strides/nbytes/c_contiguous/
   f_contiguous/contiguous now answer the stride truth table (payload
   views collapse to the old constants).
   `view_bytes`: N-D gathers via the strides in C-index order truncated
   to nbytes (the pinned F-order truncation: tobytes of the F view
   answers 8 bytes, NOT the 32-byte span). `mv_getitem`: ND int index =
   NotImplementedError "multi-dimensional sub-views are not implemented";
   full tuple = stride-face element read; IndexError "index out of
   bounds on dimension N" (1-based, pinned); wrong-arity tuple =
   "cannot index 2-dimension view with 3-element tuple"; axis-0 slice
   windows shape[0]. `mv_cast`: ND gates = CPython texts ("casts are
   restricted to C-contiguous views" / "cannot cast between two
   non-byte formats"); C-contig cast('B') flattens the gathered bytes.
   `count` (sub-views text) / `index` (lookup text) ND arms.
   `toreadonly` carries the face. ND `__setitem__` writes through the
   snapshot buffer (replace-write-back).
3. **Fast-path parity** (found via the differential, each byte-divergent
   on the new face):
   - `interp.rs iterable_of`: ND memoryview iteration raises the
     NotImplementedError (was: yielded row bytes).
   - `builtins.rs bytes(memoryview)`: new arm via view_bytes (was: the
     iterable arm truncated at shape[0] bytes -> 2, oracle 8).
   - `ap-obj hash.rs py_hash memoryview arm`: ndim>1 / non-'B','b','c'
     format raises "memoryview: hashing is restricted to formats 'B',
     'b' or 'c'" (was: hashed content; oracle raises even for the
     f-contig read-only view).
   - `methods.rs memoryview __setitem__`: ND routes to the method
     dispatch (was: unconditional BufferError v0 reject).
4. **Collision check**: builtins_modules.rs NOT touched (pydict-clear
   site is sl-regr's); ap-ce exports_pydantic.rs/state.rs NOT touched;
   exports_buffer.rs change is one NEW pub fn appended (additive);
   ce_bridge.rs NOT touched (the BufferOp install point already exists;
   the new resolver is called directly from buffers.rs — ap-run already
   links ap-ce publicly).

## Pin
`tests/ce-s1/gh460_driver.py` (30 rows: ctor attrs face, obj identity,
tobytes/tolist/hex/bytes, subscript arms incl. every CPython error text,
iter/count/index ND texts, writable+readonly hash texts, cast both
gates, re-export, release semantics, the TypeError dialect for int/str,
and the F-order leg via nd_set_order) +
`tests/ce-s1/expected/gh460_cpython314_stdout.txt` (36 lines, md5
7e57009fbf45fed788bf66f74e748f96 — CPython arm 2× stable, antipythony
arm 2× stable, both arms byte-exact vs the pin).
Gate: `crates/ap-cli/tests/gh460_memoryview_slot_differential.rs`
(build-ext arm + live CPython 3.14 arm + recorded pin, mphase-style
skip guards).

## Gate results (first-hand on this tree, final binary)
- `cargo test -p ap-ce --release`: **185 passed / 0 failed / 2 ignored**
  (baseline 185 held).
- `cargo test -p ap-run --lib --release`: 37/0.
- `cargo test -p ap-run --release --test method_surface_differential`: 42/0.
- `cargo test -p ap-cli --release --test stdlib_modules_differential`: 60/0.
- `cargo test -p ap-cli --release --test gh460_memoryview_slot_differential`:
  9/0 x4 consecutive runs (the chain's FIRST leg reported 8/1 once —
  unreproducible across 4 later runs; treat as the concurrent-relink
  window, re-watch in CI).
- Extra regression legs: gh249_bytes_subclass 20/0, classes 37/0.
- C-side pins re-run post-change, byte-exact: buffer pin,
  bufferslot pin, nd pin.
- Payload-face sanity probe (bytes/bytearray/cast/re-export/slice/hash):
  every row byte-matches the CPython 3.14 arm except two PRE-EXISTING
  tip divergences (1-D bytearray __setitem__ v0 reject, cast('i') tolist
  element width) — both texts unchanged by this leaf (verified same
  BufferError(v0) at tip).
- rustfmt --check: exports_buffer.rs / buffers.rs / hash.rs / driver
  gate clean; my hunks in builtins/interp/methods clean (those files
  carry pre-existing repo fmt drift the leaf did not touch).
- clippy `unsafe block missing SAFETY` stock: ap-ce 143 unchanged (the
  two new read_unaligned blocks split per-site), ap-run 144 = tip.
- `scripts/unsafe_report.sh --diff`: +9 occurrences, ALL the new
  slot_export_of_value FFI boundary (proc call, CStr/ptr reads, the
  fn signature, the buffers.rs call site) — disclosed, slice-A pattern.

## Honest residuals
- Snapshot copy (no zero-copy live aliasing through the Python face; the
  C-side write-through stays pinned in nd.c P4 — a Python-side write
  through memoryview updates the VIEW's snapshot, not the exporter. The
  runtime Opaque model has no back-pointer; documented v0.)
- `PyMemoryView_FromObject` (the C entry) still routes through the
  payload `buffer_export` fallback, NOT slot_export_of_value — a C ext
  calling PyMemoryView_FromObject(slotInstance) still diverges (same
  face limitation the slice-A verdict recorded; the #460 hole was the
  PYTHON ctor, now closed).
- ND slices other than axis-0, suboffset (INDIRECT real) views, and
  multi-dim tolist for >2 dims beyond the recursive path are untested
  faces (the nd.c exporter fills none; a future numpy-wrap leaf needs
  them).
