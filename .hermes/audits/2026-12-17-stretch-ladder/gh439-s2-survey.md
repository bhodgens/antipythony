# gh #439 design survey — Plan 10 band S2 (buffer-protocol tier) on current source

Date: 2026-12-17. Tree: worktree `/Volumes/tmp/apwt/stretch-ladder`, branch
`stretch-ladder-202612` @ origin/main `ce85c1ef`. READ-ONLY survey; no cargo
builds run. All file:line anchors first-hand from this tree.

## 0. Headline finding — the S2-CORE tier is ALLANDED on trunk

The gh #439 issue text ("47 S2-class symbols remain") was harvested at S1
time. Three merged leaves closed it: `NEXT-S2-BUFFER.md` (buffer 7 +
structseq 3, commits ab38c8c/2df4d3a/cf0cee9), `NEXT-S2-CAPSULE.md`
(capsule 8 + SetName/CheckExact/Type-token), `NEXT-S2-SLICE3.md` (weakref 3
+ dict-watchers 3 + arena 1). The issue's own revisit condition applies and
is now satisfied: **re-verified against this tree programmatically** — all 48
names of the S2-core + S2S4-structural superset resolve as `#[no_mangle]`
exports in `crates/ap-ce/src/*.rs` (519 exported Py*/_Py* fns swept).
`tests/t5-probe/torch_symbol_delta_20261129.json` (post-S2 re-derivation,
supersedes torch_symbol_delta.json): covered 134→159/320, and NO S2-core
bucket remains in the delta — what is left is S1-wrapper 85, S1-token 47,
S1-era-manageddict/unstable 7, S2S4-threadstate/tss/interp 17,
S2S4-frame/code/eval 5. The torch chain progressed past all of it:
`torch_r13_after_pydealloc_p2.json` (dlopen of torch/_C SUCCEEDS, 345 names
bind incl. `_Py_Dealloc`) and `torch_r14_after_typelayout_r2.json`
(static-init SEGV was OUR token-handle posture; fixed; new stop =
**"extension module torch._C loaded but has no registered PyInit surface"**
— an ImportError, not a symbol wall). Band S2 as scoped by #439 is closed;
the live T5 wall is PyInit registration for dlopen'd binary extensions.

## 1. Existing-vs-missing table (buffer path, current source)

### 1a. C-API face — crates/ap-ce (ALL EXIST)

| member | file:line | status |
|---|---|---|
| Py_buffer struct (`ApxPyBuffer`, CPython field order) | crates/ap-ce/src/exports_buffer.rs:57 | EXIST |
| PyObject_GetBuffer | exports_buffer.rs:258 | EXIST (1-D only, see gaps) |
| PyBuffer_Release | exports_buffer.rs:357 | EXIST |
| PyObject_CheckBuffer | exports_buffer.rs:378 | EXIST |
| PyBuffer_FillInfo | exports_buffer.rs:433 | EXIST |
| PyBuffer_FillContiguousStrides | exports_buffer.rs:484 | EXIST but 1-D stub (`_ndims` ignored, strides[0]=itemsize only) |
| PyMemoryView_GetContiguous | exports_buffer.rs:509 | EXIST |
| PyMemoryView_FromObject / FromMemory / FromBuffer | exports_buffer.rs:587 / :640 / :672 | EXIST |
| PyBuffer_IsContiguous | exports_buffer.rs:720 | EXIST (1-D semantics) |
| PyStructSequence_New / SetItem / GetItem / InitType / NewType | exports_buffer.rs:752 / :811 / :854 / :873 / :914 | EXIST |
| ApxPyStructSequenceDesc | exports_buffer.rs:48 | EXIST |
| PyCapsule_New / IsValid / GetPointer / GetName | exports_capsule.rs:319 / :365 / :405 / :445 | EXIST |
| PyCapsule_Import | exports_capsule.rs:555 | EXIST but special-cased (`datetime.datetime_CAPI` mint, :471–:487); general capsule NAMESPACES = recorded S3 member |
| PyCapsule_GetContext / SetContext / Get/SetDestructor / SetName / CheckExact | exports_capsule.rs:675 / :694 / :714 / :733 / :754 / :786 | EXIST |
| PyWeakref_NewRef / GetRef / PyObject_ClearWeakRefs | exports_weakdict.rs:88 / :128 / :170 | EXIST (ClearWeakRefs = dealloc-contract posture, BadInternalCall on live objects) |
| PyDict_AddWatcher / Watch / Unwatch | exports_weakdict.rs:273 / :303 / :336 | EXIST, with LIVE mutator firing (subscript_set/del, dict clear both routes — NEXT-S2-SLICE3 §Dict-mutator chokepoints) |
| PyObject_Get/SetArenaAllocator | exports_weakdict.rs:405 / :445 | EXIST (3.14 struct {ctx,alloc,free}, probed — no realloc member) |

Seam plumbing (registered-fn-pointer pattern, all installed by ap-run):
`BufferOp` enum crates/ap-ce/src/runtime_ctx.rs:253 + install_buffer :286;
capsule_ctx.rs:47; weakref_ctx.rs:43; installs at
crates/ap-run/src/ce_bridge.rs:2514, :2519, :2523 (+ `apx_ensure_ce_seams`
pre-call hook, NEXT-S2-SLICE3).

Header face (include/apx_python.h): `apx_Py_buffer` :840, `#define Py_buffer`
:841, `getbufferproc` :843 / `releasebufferproc` :844 typedefs, PyBUF_* flag
family :851–864, fn decls :869–879, `PyCode_Addr2Line` proto :431,
structseq/UnnamedNamedTuple decls + 117 total S2-family hits.

### 1b. Runtime face — crates/ap-run + stdlib-level memoryview (ALL EXIST —
note: gh #249's bytes-subclass ctor + memoryview de-alias and the real
stdlib memoryview are LANDED; this is distinct from the C-API seam above)

| surface | anchor |
|---|---|
| memoryview Opaque model (`<buffer> Gc<Vec<u8>>` + `<start>/<len>/<readonly>/<format>/<released>` attrs) | crates/ap-run/src/buffers.rs:45 `make_memoryview_obj` (module doc 1–28 lists the full CPython-probed surface: ctor/len/subscript/slice-window/iter/eq/hash/tobytes/cast/write-back/toreadonly/count/index/released semantics) |
| structseq mint + set/get over Opaque `<fields>/<values>` | buffers.rs:782 `make_structseq_obj`, :807 `structseq_set_item` |
| ce-side export model (bytes / bytearray `<data>` / memoryview window) | ap-ce/src/runtime_ctx.rs:310 `buffer_export_of`; ce mirror buffer_export at exports_buffer.rs:102 |
| capsule runtime face (Opaque "PyCapsule", dtor-at-dealloc via gc seeding skip) | crates/ap-run/src/capsules.rs (299 lines; gc bridge ap-gc/weakbridge.rs capsule_has_dtor/capsule_fire_dtor) |
| weakref runtime face (routes to the same `_weakref_token` Opaque Python's weakref.ref mints; watched-dict table; fire_dict_watch) | crates/ap-run/src/weakrefs.rs (203 lines) |
| bytearray buffer state (A-4 Opaque, no Value-arm) | builtins_modules.rs:10414 (`bytearray_mutate_pub` :10420, `bytearray_state` :10428) |

### 1c. ap-obj value model — where the buffer seam sits today

- `Value::Bytes(Gc<Vec<u8>>)` — crates/ap-obj/src/value.rs:165. That is the
  ONLY bytes-like Value arm; bytes is 16-byte inline-Gc-handle (size-pinned
  by `value_size_is_16_bytes_doc_pinned`, value.rs ~:150 doc). There is NO
  bytearray/memoryview arm by design (the "A-4 no-Value-arm" posture —
  all 171 Bytes match sites compile untouched, buffers.rs:5 doc).
- The buffer seam is therefore NOT in ap-obj: it is the attr-protocol
  Opaque model in ap-run + the `BufferOp` registered-fn seam (1a). A
  first-class ap-obj buffer layout (PyProtocol-like variant or a
  `Buffer` trait keyed on ObjKind) would only be needed if N-D / zero-copy
  exporters arrive — see slices.

### 1d. MISSING (honest gaps on current source)

| gap | evidence |
|---|---|
| **bf_getbuffer/bf_releasebuffer TYPE SLOTS do not exist anywhere.** `grep PyBufferProbes\|tp_as_buffer\|Py_bf_getbuffer` over crates/ include/ → zero hits. The shim spec-walker handles only Py_tp_new/init/dealloc/methods/getset/doc/getattr — crates/ap-ce/c/apx_shim.c:338–344. A PyType_FromSpec type that declares Py_bf_getbuffer (numpy 2.x registers bf_getbuffer on nditer/dtype-adjacent types; pybind buffer_protocol does the same) silently gets a NULL-slot exporter. |
| **N-D exports.** fill_view always writes `ndim=1`, suboffsets NULL, 1-element shape/strides (exports_buffer.rs:207–216); FillContiguousStrides is the 1-D stub (:484). All GetBuffer demand today is served 1-D-contiguous (NEXT-S2-BUFFER §2: "everything here is 1-D contiguous"). |
| **Zero-copy**: Py_buffer.buf points into a `Box::leak`'d COPY of the window (exports_buffer.rs:186–192). In-window Python-side mutation is NOT visible through a C-held view; each GetBuffer leaks. |
| Token/helper family absent: `PyMemoryView_Check`, `PyMemoryView_GET_BUFFER`, legacy `PyWeakref_GetObject`, `PyStructSequence_UnnamedNamedTuple` fn export (header decl exists; no export hit in sweep). |
| **Type watchers** (`PyType_AddWatcher/Watch/ClearWatchers`): zero hits in ap-ce + header — NOT in torch's 320-demand list, so this is demand-free today. |
| PyCapsule buffer export / general capsule namespaces — explicitly recorded as the S3 member (NEXT-S2-CAPSULE §memoryview-over-capsule; NEXT-S2-BUFFER §4 "capsule IMPORT namespaces = numpy tier"). |
| PyCapsule_Import general form — only the datetime_CAPI mint path is real (exports_capsule.rs:471–487). |

### 1e. Which of the 47 torch actually imports first — and the ROUNDS ordering

From the r8→r14 probe sequence (tests/t5-probe/), torch binds its undefined
symbols at ONE dlopen of `torch/_C.cpython-314-darwin.so` (dyld lazy binding
means import-order is load-time, not call-time). The S2-class names in the
first-binding set (torch_r8_capi_undef.txt: _PyObject_GetBuffer,
_PyBuffer_Release, _PyMemoryView_From{Buffer,Memory,Object},
_PyMemoryView_Type, capsules, weakrefs) were all in the R8 delta; R10/R11
(`torch_r10_remaining_after_mddict.json`, `torch_r11_remaining_after_efh.json`)
showed the S2 buckets already emptied — the LAST symbol-classified wall was
`_Py_Dealloc` (R12), cleared by DESIGN-PyDealloc (plans/antipythony/
05-ecosystem-t2/ — note: the "NEXT-PYDEALLOC*" doc the dispatch mentioned
lives in 05-ecosystem-t2, not 10-c-extensions-stretch). R13/R14 then
disproved the "torch-side crash" theory: the remaining 47-S2 story is DONE;
both 24 S2-core and the 17+5 S2S4 threadstate/frame members export today.

## 2. Natural implementation slices (ordered)

Given S2-core is closed, the remaining work that gh #439's buffer tier would
legitimately absorb, in dependency order:

1. **Slice A — bf_getbuffer/releasebuffer slot plumbing** (the one structural
   hole in the buffer tier itself): teach the shim spec-walker
   (apx_shim.c:338 region) to carry Py_bf_getbuffer/Py_bf_releasebuffer slot
   ids, seed a real tp_as_buffer suite in the TypeLayoutCell at the probed
   3.14 arm64 offsets (exports_typelayout.rs already carves dedicated slot
   regions, :345), and route PyObject_GetBuffer through the exporter slot
   when the target is a spec-registered type (buffer_export,
   exports_buffer.rs:102, currently only knows BytesMarker/Opaque payloads).
   Without this, any extension-defined buffer exporter (pybind
   `buffer_protocol`, numpy-adjacent) answers "a bytes-like object is
   required". Mechanical under the existing seams; differential gate extends
   tests/ce-s1/buffer.c.
2. **Slice B — N-D + format-true exports**: real shape/strides/suboffsets
   fill (multi-allocations ride the leak model), FillContiguousStrides
   honoring ndims/'C'/'F', IsContiguous for ndim>1, format strings beyond the
   struct elementary table (dtype-style "T" records can stay honest-stop).
   Sized by whatever wheel actually requests N-D (numpy's own exports are
   already in-wheel C, not ce-slot — Slice A is the enabler).
3. **Slice C — token/helper tier**: PyMemoryView_Check / PyWeakref_GetObject
   / UnnamedNamedTuple export — cheap header/macro + thin fn rows, closes the
   last buffer-family consumers pybind-style code touches.
4. **Slice D (not #439 — flag for parent)**: the real next wall is
   **PyInit registration for dlopen'd binary extensions** (torch_r14) and the
   numpy Py_mod_exec -1 stop (NEXT-T5-NUMPY189.md) — neither is a buffer
   symbol; recommend re-scoping/closing #439 as LANDED with a pointer to
   slices A–C as follow-up polish and opening a PyInit-surface issue instead.

## 3. Does numpy's import chain need buffer ops BEFORE torch does?

Short answer: it did need the same symbols earlier in the ladder, but the
order question is now moot — both chains bind buffer/capsule symbols at
their own dlopen, and every one exists on trunk. Numpy is imported by
torch's `__init__` before torch/_C loads, and `numpy/_core/_multiarray_umath`
demands 16 of the S2-class symbols at load time (measured from
docs/ce-scan-symbols-full.json, numpy-2.5.5-cp314 arm64 wheel:
PyObject_GetBuffer/PyBuffer_Release/PyObject_CheckBuffer/
PyMemoryView_FromObject, all 7 capsule object-tier names,
PyObject_ClearWeakRefs, PyEval_GetBuiltins, PyThreadState_{Get,GetFrame,
GetUnchecked}) — all 16 export today, and the gh #189 band closed numpy's
whole 63+8 dlopen census (NEXT-T5-NUMPY189.md: "import numpy no longer fails
with ANY symbol not found"; new stop = Py_mod_exec -1). So numpy never
blocks torch on buffer SYMBOLS; what numpy would block on is buffer
SEMANTICS — if numpy's runtime path exports/imports nditer-style types via
PyType_FromSpec slots or consumes C-held views with live mutation, Slice A
and the leak-copy posture (§1d) are the first real divergences, and they
surface in numpy's chain before torch's (torch's tensor buffer consumers
mostly call THROUGH numpy's own C code, which never leaves the wheel). The
correct sequencing for the parent lane: fix the PyInit wall first (it gates
both), then Slice A, then re-run both differential chains.

## 4. Provenance notes

- Buckets/counts: `tests/t5-probe/torch_symbol_delta.json` (S1-era: 47 S2
  structural = buffer 7 + capsule 8 + weakref 3 + structseq 3 + dict-watchers
  3 + arena 1 + frame-code 5 + threadstate 17) and the superseding
  `torch_symbol_delta_20261129.json` (post-S2: zero S2 buckets left).
- Sweep method: `grep -rn no_mangle crates/ap-ce/src/*.rs -A6` name
  extraction (519 exports) ∩ the 48-name S2/S4 superset = 0 missing;
  helper left at `.scratch/s2_survey_helper.py`.
- No repo files modified; only `.scratch/gh439-s2-survey.md` +
  `.scratch/s2_survey_helper.py` written.
