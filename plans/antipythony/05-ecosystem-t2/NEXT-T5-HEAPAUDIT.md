# NEXT-T5-HEAPAUDIT — the gh #87 malloc-zone "corruption" root cause + fix set

Leaf: fix-t5-heapaudit (worktree ~/.git/worktrees/leaf-t5-heapaudit, own
CARGO_TARGET_DIR target-heapaudit). Method as dispatched: libgmalloc repro
→ fix at root → RED pins → gate.

## THE ROOT CAUSE (named, not "layout-dependent corruption")

The gh #87 class was NOT latent allocator-metadata corruption. libgmalloc
(MallocGuardEdges=1 MallocScribble=1) faulted AT the corrupting site and
the call chain named every face. THREE real bugs, all landed:

1. **PyModule_GetName returned a NON-NUL-TERMINATED char\*** (exports_t5r4
   `Box::leak(n.into_boxed_str())` — exact-fit allocation, no terminator).
   pybind's `module_::def_submodule` strlen()s it; for "torch._C" (8
   bytes) strlen ran off the block — the gmalloc fault is
   `_platform_strlen <- def_submodule <- initONNXBindings`. In plain runs
   the scan read adjacent heap residue (garbage module names, the
   "amplified 2x by binary layout" flake). FIX: leak a NUL-terminated
   copy (the AsUTF8AndSize ownership shape).
2. **Same leak class in apx_errtb_obj_text** (PyErr_Format %s consumer)
   and **Py_buffer.format** (the strcmp typestring contract; both
   GetBuffer faces). Same NUL fix.
3. **The funcrec TYPE block was a 16-byte stub** — pybind's
   is_function_record_PyObject reads tp_flags@0xa8 and tp_name@0x18 off
   the ob_type; both words were OUTSIDE the 80-byte allocation (guard
   fault AT the tp_flags byte under gmalloc). FIX: mint the full
   0x4A8-block shape (immortal refcnt, ob_type=PyType_Type cell,
   tp_name=versioned qualname, tp_flags=DEFAULT|HEAPTYPE|TYPE_SUBCLASS,
   tp_base, working slot family).
4. **THE SIGBUS ROOT: tp_alloc-minted instances are foreign-shaped.**
   pybind's make_new_instance calls type->tp_alloc(type,0) and then
   WRITES ITS OWN LAYOUT into the block (the C++ enum backing value at
   +0x10..). to_value payload-borrowed those blocks as CeObjects — the
   C++ value read as a RwLock state, the garbage "payload" as a
   CFunction record, and marker_for format!'d a String whose length word
   was a POINTER (gmalloc: "excessively large allocation 0x827f423ff0";
   plain runs: the memmove SIGBUS inside write_str). FIX:
   state::heaptype_instances — heaptype_tp_alloc / heaptype_alloc_pub
   register their outputs; to_value answers an opaque-instance token for
   them. CRITICAL split: pytype_type_tp_new (the make_static_property_type
   TYPE face) must NOT register (its mints keep the class-Value face);
   and seed_heaptype_slot_family now seeds heaptype_tp_alloc/tp_new (the
   instance allocators) instead of pytype_type_tp_new — the enum
   member-instance allocations are foreign-shaped the moment pybind
   writes the backing value.

## RED-first pins

crates/ap-ce/tests/t5_heapaudit_cstr_faces.rs: 3 pins (module-name
terminator, errtb text, buffer format) calling the production faces with
a bounded canary scan. (In-process the scan can pass by heap-luck; the
gating RED evidence is the gmalloc repro itself: pre-fix SIGSEGV at
strlen / SIGTRAP huge-alloc / post-fix clean.)

## THE GATE (torch chain), first-hand on the mtime-verified worktree
RELEASE binary

- t5_enum_probe (`import torch._C`, the initONNXBindings chain):
  rc=138 SIGBUS 3/3 pre-fix → **rc=0 3/3 post-fix**.
- FULL torch chain (/tmp/t5_torch2.py `import torch`): rc=138 SIGBUS 3/3
  pre-fix → **rc=0 3/3 post-fix, PAST initONNXBindings enum
  registration, PAST the 306-member TensorProto_DataType walk**.
- NEW NAMED STOP (Python-level, NOT the gh #87 class):
  `torch/__init__.py:159 'from . import _rocm_init'` —
  `_BaseGenericAlias.__getattr__` AttributeError "'object' object has no
  attribute '__module__'" in the vendored typing face (the import walk
  reads __module__ off a typing alias; CPython answers from the origin).
  LANDABLE next leaf (one attr_get arm).
- t5_release_chain_smoke: **GREEN** (exits by code, non-silent).

## Gates (first-hand, this worktree, 2026-12-01)

- t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  t5_descfunc 2/0, t5_heaptype 1/0 — byte-exact GREEN.
- t5_entries 20-run differential 3 consecutive invocations GREEN.
- build_ext geom 8/0 (debug bins; the gate resolves the DEBUG binary —
  build debug+release in the worktree, gh #91 convention).
- tier_mode 3/0, stdlib_modules 52/0.
- heaptype.c standalone probe (the gh #87 baseline repro): DONE rc=0.
- workspace gate: see the session record tail (run in background;
  results recorded below in the commit message).
