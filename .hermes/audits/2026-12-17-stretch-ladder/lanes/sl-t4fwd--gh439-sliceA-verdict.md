# leaf slice-A (gh #439 residual) verdict — bf slot plumbing LANDED

Tree: `/Volumes/tmp/apwt/sl-buftier`, branch `sl/buffer-slice-a`, rebased
onto `stretch-ladder-202612` @ d2ae3f78 first (uncommitted work, per
dispatch). CPython oracle: /opt/homebrew/bin/python3.14 (3.14.7 arm64).

## What landed

1. **Slot ids probed, not guessed** (`cpython/typeslots.h` 3.14.7:
   `Py_bf_getbuffer=1`, `Py_bf_releasebuffer=2`; offsetof probe
   `.scratch/offprobe.c`: `tp_as_buffer@0xa0`,
   `PyBufferProcs{bf_getbuffer@0,bf_releasebuffer@8}`,
   `sizeof(PyBufferProcs)=0x10`).
2. **Spec-walker carries the pair**: `apx_shim.c` switch gains the two
   cases; `apx_type_register` signature +2 `void*`. Header gains
   `Py_bf_getbuffer/Py_bf_releasebuffer` defines
   (`// --- leaf slice-A ---` section, ids match CPython typeslots.h).
3. **Registry + block seeding**: `SpecRecord.bf_getbuffer/bf_releasebuffer`
   (+ `set_bf_slots`/`bf_slots_for_spec` in slots.rs);
   `seed_fromspec_buffer` leaks a 2-word PyBufferProcs suite into the
   minted FromSpec heaptype BLOCK's `tp_as_buffer@0xa0` word
   (exports.rs apx_type_register, right after the getattro seed — the
   foreign-C block walk now sees the extension's own exporters).
4. **PyObject_GetBuffer routes SLOT exporters first**
   (exports_buffer.rs): `bf_spec_index` resolves handle→spec via the
   heaptype-block registry, the heaptype-INSTANCE ob_type word, the
   minted Instance/CeInstance payloads, and the faithful-Opaque class
   TypeRef name (mirror of from_value's name contract) — with the full
   layout-block registry exclusion list FIRST (gh #105 posture; the
   pre-guard version segfaulted buffer_driver's C10 str probe, found +
   fixed via the .ips). Payload model stays the fallback.
   `PyBuffer_Release` dispatches the registered bf_releasebuffer
   (CPython order: slot → obj-clear → decref; buf/len KEEP their values
   — probed, the pre-fix zeroing was a divergence).
   `PyObject_CheckBuffer` answers 1 for slot exporters.
5. **PyBuffer_FillInfo rewritten to the PROBED CPython field dialect**
   (`.scratch/fillprobe2.c` vs 3.14.7): format `B` only when
   PyBUF_FORMAT; shape = `&view->len`, only when the FULL strict
   `(flags & PyBUF_ND) == PyBUF_ND` mask test; strides = `&view->itemsize`,
   strict STRIDES test; `Py_INCREF(view->obj)` (pairs with Release's
   xdecref); error-text dialect (`PyObject_GetBuffer: NULL view`).
   The old version leaked boxed arrays, always set format, and used
   loose mask tests — all three diverged from CPython for the
   slot-exporter path (never hit before, since nothing called FillInfo).
6. **RED-first differential pin**: `tests/ce-s1/bufferslot.c` +
   `bufferslot_driver.py` (module-static exporter via FillInfo; probes
   return tuples, driver prints — one deterministic write order on both
   arms; C never printfs). Expected pinned:
   `tests/ce-s1/expected/bufferslot_cpython314_stdout.txt`
   (md5 of capture; CPython arm 2× stable, antipythony arm 2× stable).

## Gate results (all first-hand on this tree)

- `cargo test -p ap-ce --release`: **171 passed / 0 failed / 2 ignored**
  (baseline 171/0 held).
- bufferslot differential: antipythony arm rc=0 **byte-exact** vs the
  CPython 3.14.7 pin (`diff` clean, 18 lines, both arms run 2× identical).
- EXISTING buffer differential (tests/ce-s1/buffer.c +
  buffer_driver.py) re-run post-change: **byte-exact** vs
  expected/buffer_cpython314_stdout.txt (the FillInfo/Release dialect
  rewrite is regression-clean).
- `cargo test -p ap-cli --release --test stdlib_modules_differential`:
  **60 passed / 0 failed**.
- `rustfmt --check` on every touched .rs: clean. (Repo-wide `cargo fmt
  --check` shows a PRE-EXISTING diff in crates/ap-run/src/interp.rs —
  not my file, untouched.)
- `scripts/unsafe_report.sh --diff`: +8 unsafe, all FFI-boundary in the
  declared scope (transmute puns x2 w/ SAFETY, proc-type decls, the slot
  call sites, ob_type word read) — disclosed, zero new unsafe outside
  the slice's own seams.

## Honest stops / residuals

- **N-D/strides/suboffsets = slice B** (unchanged posture; slot
  exporters fill the view themselves, so an exporter that wants N-D
  already can — the ce-side fill helpers stay 1-D).
- **Zero-copy**: the payload (non-slot) path keeps its Box::leak COPY
  model (§1d divergence unchanged); the SLOT path IS zero-copy — the
  extension's proc owns the view fill (pinned by P4 write-through).
- **Memoryview-over-slot-object** (`PyMemoryView_FromObject` of a
  bufferslot instance): routes via to_value → payload model, so a
  spec-slot instance seen through the Opaque value face does NOT export
  through memoryview yet — same face limitation the survey recorded;
  the C-side GetBuffer band (the actual #439 hole) is closed. Not on
  numpy's/torch's first-demand path (they call PyObject_GetBuffer
  directly — now slot-routed).
- g10_tp_new antipythony-arm pin (`B identity: False | type: object`)
  reproduces IDENTICALLY on the base binary (verified against a
  pre-change build in sl-buftier-base target) — a PRE-EXISTING
  antipythony-vs-expected divergence in that expected file (it pins the
  CPYTHON arm text but the antipythony arm diverges at tip; NOT
  introduced by this leaf; recommend the parent check whether that
  gate is even run in CI).

## Discovered issues

1. (fixed in-slice) `PyBuffer_FillInfo` pre-dialect: boxed-array leaks,
   unconditional format, loose ND mask — each byte-divergent from 3.14.7.
2. (fixed in-slice) `PyBuffer_Release` zeroed buf/len; CPython clears
   only obj — observable via the pinned D-probe.
3. (pre-existing, above) g10_tp_new antipythony expected divergence.
4. Slice-B demand note: `(flags & PyBUF_ND) == PyBUF_ND` strict-mask
   semantics now apply only to FillInfo; `fill_view` (payload path)
   still uses loose tests — normalize there when slice B touches it.
