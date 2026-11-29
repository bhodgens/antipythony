# NEXT-T5-SINIT — the torch C++ static-init SEGV root cause + the R14 layout fix

Leaf: `fix-t5-sinit` (worktree `~/.git/worktrees/leaf-t5-sinit`, base main @
bc0c040). Task: investigate the R13 stop (libtorch_python
`_GLOBAL__sub_I_Size.cpp+12`, EXC_BAD_ACCESS address=0x10) — classify the
root cause and fix if it is ours.

## Verdict: root cause class (a) — OUR token-handle posture. FIXED in 2 rounds.

The R13/P2 "torch-side C++ global-init crash" classification is REVISED:
the crash was host-side all along.

## The lldb evidence chain (all first-hand, captures in
`tests/t5-probe/lldb-evidence-r14/`)

1. **Backtrace** (lldb_evidence.txt): thread #3 (a dyld initializer thread
   run from our own `ctypes_mod::dlopen_slot` → dyld4
   `runInitializersBottomUp`), frame #0 = `_GLOBAL__sub_I_Size.cpp+12`.
   Repro 3/3, rc=-11, empty output.
2. **The instruction** (lldb_disasm.txt, byte-exact disasm):
   ```
   +0:  adrp x8, 2957
   +4:  ldr  x8, [x8, #0x808]      ; x8 = GOT entry = &our `PyTuple_Type`
   +8:  ldp  x9, x10, [x8, #0x68]  ; read tp_as_sequence / tp_as_mapping
   +12: ldr  x9, [x9, #0x10]       ; SEGV: x9=NULL -> [NULL+0x10]
   +16: adrp x11, 3201             ; dst = _MergedGlobals.161+16
   +24: str  x9, [x11]             ; store into THPSizeType's method table
   ```
   `image lookup -a` proved the GOT entry resolves to
   `antipythony.__DATA.__common PyTuple_Type` (our exported symbol).
3. **The offsets**: offsetof probes on the CPython 3.14.7 arm64 headers
   (first-hand): tp_as_sequence=104 (0x68), tp_as_mapping=112 (0x70),
   sizeof(PyTypeObject)=416, sizeof(PySequenceMethods)=80 — exactly the two
   words the ctor reads. The `+0x10` fault is a `+0x10` read inside the
   suite sub-struct (copied into THPSizeType's slots).
4. **Why NULL**: the R3-era exported `PyTuple_Type` was an 8-byte
   `AtomicUsize` token cell. Reads at cell+0x68/+0x70 landed in ADJACENT
   `__DATA,__common` cells (verified under lldb: both 0x0), so the ctor's
   "suite pointers" were NULL.

## Round 1 (FAILED, honest attempt): cell HOLDS the layout pointer

Published `layout_addr(name)` (a real 416-byte block with header fields +
REAL zero-slot suites) into the existing 8-byte cell. Unit gates green,
but the chain still SEGV'd at the same instruction — because the ctor
reads THROUGH the symbol address (`ldr x8,[GOT]` = &symbol, then
`[x8+0x68]`); there is NO pointer hop. lldb-verified: `[cell+0x68]` still
0 while `[[cell]+0x68]` (the real layout's seq suite) was correct
(lldb_watch.txt).

## Round 2 (LANDED): the symbol IS the layout

`crates/ap-ce/src/exports_typelayout.rs` (new): `TypeLayoutCell` — a
416-byte `[AtomicU64; 52]` block, CPython-ABI field order. The 15
torch-demand `_Type` symbols (PyType/PyBaseObject/PyBool/PyByteArray/
PyBytes/PyComplex/PyDict/PyFloat/PyFrozenSet/PyList/PyLong/PyModule/
PySet/PyTuple/PyUnicode `_Type`) are now `#[no_mangle] static
TypeLayoutCell`s (the symbol address IS the type object). `resolve_all`
populates them in place (leaked zero-slot suite blocks, ob_refcnt
immortal, ob_type/tp_base → the PyType_Type cell, tp_name leaked C
literals, basicsize = CPython 3.14 arm64 sizeof values, tp_flags =
Py_TPFLAGS_DEFAULT, tp_vectorcall_offset = -1). The accessor face
(`apx_Py*_Type` token mints) is UNCHANGED.

## THE GATE (R14): chain PAST the static-init crash 3/3

`tests/t5-probe/torch_r14_after_typelayout_r2.json`. PRE (bc0c040): SEGV
3/3. POST: rc=0 **3/3** — torch/_C dlopen + ALL C++ static initializers
COMPLETE; the chain exits GRACEFULLY with
`ImportError: extension module 'torch._C' loaded but has no registered
PyInit surface`. That is the NEXT wall (PyInit registration for binary
extensions), a different leaf. Under lldb: no fault; process exits
status 0.

## Regression bar (first-hand)

- `cargo test -p ap-ce -p ap-run`: rc=0, 41 suites ok, **369 passed /
  0 failed** (after the helper-bins GOTCHA: `ap-run-eval` + `ap-run-probe`
  debug bins must exist in the shared target dir or the differential
  suites ENOENT-panic at common/mod.rs:200; tier_seam needed `purge` for
  its 2GB-free-pages preflight — recorded refusal, not a code failure).
- `ce_s1_alias_units` updated: PyType_Type now asserted as "populated
  layout" (was "holds token pointer").
- `exports_typelayout` unit gates: 2/2 (round-1 crash shape verbatim —
  `[symbol+0x68]`/`[symbol+0x70]` non-null, `[seq+0x10]` readable; every
  layout populated).

## Honest gaps / filed

- Only 15 of the ~28 `_Type` symbols torch undefs are layout-backed.
  The remaining (PyCFunction/PyCell/PyCode/PyFrame/PyGen/PyProperty/
  PySlice/PyCapsule/PyMethod/PyFunction/PyClassMethod/PyStaticMethod/
  PyInstanceMethod/PyMemoryView) still 8-byte token cells; a ctor that
  layout-derefs one of THOSE will fault the same way — same one-file
  fix pattern. Filed.
- The next wall: torch/_C loads and initializes but has "no registered
  PyInit surface" — our importer dlopens the .so but doesn't run/bridge
  its `PyInit__C` module-init function. Filed.

## Files (this leaf)

- `crates/ap-ce/src/exports_typelayout.rs` (new — the layout cells)
- `crates/ap-ce/src/exports_alias.rs` (alias_type_layout! band + resolve_all
  in-place populate + layout_cell_addrs)
- `crates/ap-ce/src/lib.rs` (module registration)
- `crates/ap-ce/tests/ce_s1_alias_units.rs` (alias cell gate updated)
- `tests/t5-probe/torch_r14_after_typelayout_r2.json` (the R14 capture)
- `tests/t5-probe/lldb-evidence-r14/` (5 lldb captures)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-SINIT.md` (this file)
