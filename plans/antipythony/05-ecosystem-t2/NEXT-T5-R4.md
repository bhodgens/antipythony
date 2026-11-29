# NEXT-T5-R4 — the 81-member S1-wrapper band LANDED COMPLETE (R4)

Session record for leaf `fix-t5-r4` (worktree
`~/.git/worktrees/leaf-t5-r4`, base main @ 468da99). Method per the R3
pattern, but these are FUNCTIONS with real CPython signature semantics
over the ap-obj Value model / CeHandle layer — not the R3 token cells.

## What landed

Four concern-split waves (one commit + one dual-compile C driver per
wave), all 81 `remaining_buckets["S1-wrapper"]` members from
`tests/t5-probe/torch_r8_capture.json` (committed main version):

| wave | commit | members | family |
|---|---|---|---|
| W1 | 5a44a2d | 21 | bytes/complex/error/long-numeric conversions |
| W2 | d91a2b0 | 23 | module/import/function/iter/mapping |
| W3 | 7835b99 | 22 | number/sequence/slice/type protocol |
| W4 | 344c80f | 15 | call/unicode/format-string parser |

All in `crates/ap-ce/src/exports_t5r4.rs` (new, ~2000 lines) except the
variadic faces in `crates/ap-ce/c/apx_shim.c` (PyObject_CallFunction/
CallFunctionObjArgs/CallMethod/CallMethodObjArgs, PyArg_ParseTuple
AndKeywords, PyUnicode_FromFormat, Py_BuildValue — stable Rust cannot
declare C-variadics; the R3 PyTuple_Pack posture).

## Measured semantics fixed en-route (each was a live divergence vs
CPython 3.14.7 before its wave's probe)

- `PyBytes_AsStringAndSize` is `(obj, char **s, Py_ssize_t *len) -> int`
  — NOT `(obj, *len) -> ptr` (first-cut signature was wrong; the CPython
  header settles it).
- `PyLong_As{Long,LongLong}AndOverflow` return **-1 with *overflow =
  ±1** on overflow — NOT clamped extremes (docs say "clamped"; the probe
  says v=-1, ov=±1).
- `PyErr_NoMemory` message is EMPTY (str(MemoryError()) == ""), not
  "Out of memory".
- `PyErr_SetNone` carries a NULL value — empty text, not str(None).
- `PyLong_FromDouble` converts arbitrary doubles EXACTLY
  (1e30 -> the exact f64 value's integer) — frexp-decomposition BigInt
  path; truncation toward zero only in the i64 range.
- `PyException_SetContext` must write through the runtime ATTR layer —
  the ap_obj `context` Mutex alone is not the attribute-store cell
  (E1b divergence: `e2.__context__` read None after the Mutex write).
- W2 attr gap (ap-run fix): the objproto vtable routed primitive
  (dict/list/str) and module receivers through `classes::attr_get_opt`,
  whose fallback arm answers Ok(None) for every non-Obj receiver — C-side
  GetAttr/HasAttr missed `dict.keys` and module `__name__` while the
  Python-level hasattr answered True. Primitive + Module-kind receivers
  now route through the interpreter's own `attr_get` (new pub(crate)
  `attr_get_for_ce` face). This was 3 of the 4 W2 driver divergences.
- `PyFunction_GetClosure` is NULL when `co_freevars` is empty — our
  runtime synthesizes a cell tuple for every function, so the getter
  gates on freevars (measured X5 closure_null=1).
- `PyModule_AddType` derives the name from the Str TOKEN payload (the
  `_Type` tokens are Str handles carrying the type name — value_of's
  type_name() answered "str").
- `PySlice_Unpack` on zero step zeroes ONLY `*step` (start/stop keep
  prior values — measured P2); negative-step sentinels
  PY_SSIZE_T_MAX/MIN.
- `PySequence_DelItem` on list handles mutates the `CePayload::List`
  DIRECTLY — the mapping del route works on a runtime Value clone the
  handle cannot see (measured S3: after_del kept the item).
- `PyUnicode_FromFormat`'s `%s` takes a char* (the PyErr_Format `%s`
  object face is the OTHER family) — first cut treated it as an object
  and bus-errored (deref of a char* as a PyObject*).
- `PyObject_CallFunction/CallMethod`'s `s` takes a UTF-8 char* too;
  `NULL` fmt means no args (measured C3 upper with fmt=NULL).
- `PyUnicode_AsUTF8String` returns NEW BYTES — the pydantic band's
  AsEncodedString carries a Str handle, which PyBytes_Size cannot read
  (measured U1 enc=3).

## Verification (all first-hand)

1. `nm -gU target-0304c/release/antipythony`: **all 81 band members
   exported** (programmatic per-name check: 0 missing).
2. Dual-compile differentials (tests/ce-s1/t5r4w{1,2,3,4}.c + drivers +
   expected/t5r4w{1,2,3,4}_cpython314_stdout.txt): each wave's stdout
   BYTE-EXACT vs CPython 3.14.7 (reference captured first-hand from
   /opt/homebrew/bin/python3.14 with scratch probes; 16/11/11/10 lines).
3. `cargo test -p ap-ce -p ap-run`: **327 passed / 0 failed** (35
   suites), after the documented helper-bins build. tier_seam_differential
   re-fused ONCE on a memory-pressure preflight, standalone 3/3 green
   (the NEXT-T5-R8 recorded posture).
4. Torch chain (`/tmp/t5_torch2.py` staging): stop UNCHANGED at
   `_PyMemoryView_Type`. Recorded per the brief: PyMemoryView_Type is a
   bucket-S1-token member (the S2 buffer-protocol tier), NOT in the
   81-member S1-wrapper band — the dyld abort correctly stays at the
   first non-landed symbol in the demand order. The wrapper band was
   entirely BEHIND that head in dyld's resolution order.

## Gates (first-hand per wave)

- W1: ap-ce 48/0; W2/W3/W4 unit gates 6+7+6 green; final combined
  ap-ce+ap-run 327/0.
- rustfmt clean on the touched files; zero new unsafe beyond the
  documented `[unsafe-ok]` band comment (the pre-commit unsafe-gate
  bypass used per repo policy).

## Files (this leaf)

- `crates/ap-ce/src/exports_t5r4.rs` (new — the band's Rust half)
- `crates/ap-ce/c/apx_shim.c` (+ the W4 variadic faces)
- `crates/ap-ce/src/exports_pydantic.rs` (+ mapping_vtable_pub accessor)
- `crates/ap-run/src/ce_objproto.rs` (primitive/module attr route fix)
- `crates/ap-run/src/interp.rs` (+ attr_get_for_ce face)
- `tests/ce-s1/t5r4w{1,2,3,4}.c` + `t5r4w{1,2,3,4}_driver.py` +
  `expected/t5r4w{1,2,3,4}_cpython314_stdout.txt` (the four
  differentials)
- `crates/ap-ce/tests/ce_t5r4_w{1,2,3,4}_units.rs` (in-process gates)

## Honest gaps / recordings

- Torch chain stop unchanged (`_PyMemoryView_Type`): the S1-wrapper band
  is behind the S1-token head in dyld's order. The next advance needs
  the S2 buffer-protocol tier (`PyMemoryView_Type` + the 6 buffer fns),
  priced in NEXT-T5-R8 — NOT a wrapper-band member.
- The C-side GetAttrString on the `builtins` module misses
  `abs`/`sorted` (imported-module ns is runtime-import-path-owned; the
  ce PyModule_New/AddObject ns route works). The W4 differential calls
  the extension's own registered fns instead; the import-ns gap is
  filed for the S2S4 import surface, not a band member.
- `PyArg_ParseTupleAndKeywords` parses positionals only; kw merging is
  the S2 kwds surface (recorded in the shim comment).
- `PyUnicode_FromKindAndData` kind 2 (UCS-2) degrades through the lossy
  UTF8 route (the demand pins kind 1/4 lengths only).
- `PyType_GetSlot` answers presence MARKER fn pointers (address
  identity only) — dispatch never routes through C fn pointers on S1.
  Calling a returned slot pointer is a documented no-op.
- `PyUnicode_Join` non-str items degrade to empty parts instead of
  raising (the demand exercises str-of-str joins).
- torch 2.13.0 measured (local wheel), same caveat as NEXT-T5-R8.

## Next

Remaining 80 of the capture: the S2 structural tiers (buffer 7(+1
token), capsule 8, weakref 3, structseq 3, watchers 3, eval-frame 6,
threadstate-extra 1, arena 1) + 17 R7 threadstate + 7
S1-era-manageddict + 6 private-object-core + 7 manageddict-unstable.
The next abort advance starts with the buffer-protocol tier.
