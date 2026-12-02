# NEXT-T5-GENALLOC — session record (gh #182 LANDED: foreign-static-type
# slot-seeding sweep at the PyModule_AddType Ready point; torch chain PAST
# initModule+4272/THPGenerator_initDefaultGenerator 3/3; new stop = the
# numpy-import _add_docstr TypeError + the atexit-drain dispatcher SIGSEGV
# = gh #185)

Date: 2026-12-01. Branch fix-t5-genalloc (worktree ~/.git/worktrees/leaf-t5-genalloc,
own CARGO_TARGET_DIR target-0304c via .cargo/config.toml). Base: main @ 06f9b97c.
Commits: cb7620d6 (fix) + a96846d5 (this record). gh #185 filed for the new wall;
gh #182 commented with the gate outcome.

## Final verified gate battery (first-hand, on the COMMITTED tree, release
## binary mtime 22:13): torch chain 3/3 at the gh #185 stop; t5_genalloc 1/0;
## t5_release_chain_smoke 1/0; t5_heaptype 1/0; t5_forkexec 10/0; t5_ctypes
## 7/0; t5_openfd 2/0; t5_cppfn 2/0; t5_descfunc 2/0; t5_entries 2/0;
## tier_mode 3/0; stdlib_modules 52/0; build_ext_gate 8/0; gh41_errno 12/0;
## hybrid_gate 7/0; wasm_build_gate 3/0; t5genalloc_units 1/0;
## t5poison_units 4/0.
##
## Workspace gate (DEBUG, --no-fail-fast, fresh build): ALL suites green
## except 4 that were env-dependent and verified GREEN solo after the
## documented helper-binary builds + CARGO_TARGET_DIR export (the gh #91
## setup class): hybrid_gate 6, wasm_build_gate 3, t5_entries 1
## (parallel-interleave flake), gh41_errno 12 (stale target/debug fallback
## path — needs CARGO_TARGET_DIR when run outside cargo's bin-exe env).


## Verdict: the gh #182 wall is LANDED. Rounds: 1 of 2 used.

## 1. Reproduce

SIGSEGV (rc=-11, silent stdout) 3/3 on the mtime-verified release binary
(staging /tmp/t5_torch2.py, Frameworks stdlib fallback; no stdlib-named
probe files left in /tmp). .ips frame 0 = pc=0 (KERN_INVALID_ADDRESS at 0x0):
THPGenerator_initDefaultGenerator(at::Generator const&)+40 <- initModule+4272.
Disassembly of libtorch_python 0x4d7fe8: `ldr x0,[adrp 0x11aa000,#0xb0]`
(THPGeneratorClass, __DATA __common) then `ldr x8,[x0,#0x130]; blr x8`.

## 2. Diagnose — the static-type route NAMED

- THE ROUTE is NOT FromSpec and NOT the metaclass mint: torch's static types
  are COMPILED-IN PyTypeObject blocks in libtorch_python's __DATA (the
  `_Type` D-symbols) registered through `PyModule_AddType` from initModule's
  `*_init` band (THPGenerator_init @0x4d80c0, THPStorage_init @0x527144,
  THPVariable_initModule, THPFunction_initModule, THPDevice/Dtype/Layout/
  MemoryFormat/QScheme/Event/Stream/Size/NodeBase/NodeIter/DTypeInfo inits,
  init_legacy_variable, profiler initPythonBindings — 17 AddType call sites
  INSIDE initModule, all before the initDefaultGenerator call at +4272).
- CPython CONTRACT (Modules/moduleobject.c): `PyModule_AddType` runs
  `PyType_Ready(type)` FIRST; Ready's slot inheritance fills
  tp_alloc/tp_init/tp_free/tp_dealloc from tp_base. torch RELIES on it.
- OUR face: exports_t5r4::foreign_type_ready_and_add minted tp_dict@0x108,
  defaulted tp_base@0x100/ob_type@0x8, but NEVER seeded the family =>
  +0x130 stayed 0 => blr NULL. Exactly the gh #182 signature.
- The static-image census (otool + file-offset reads of libtorch_python):
  ~15 slotted torch.* PyTypeObjects in __data (torch._C.Generator,
  StorageBase, Stream, Event, TensorBase, _FunctionBase, device, dtype,
  layout, memory_format, qscheme, finfo, iinfo, ...) — ALL with alloc/init
  zero and their own tp_new overrides; ALL ride the same AddType route.

## 3. Implement

exports_t5r4::foreign_type_ready_and_add — the Ready point — now seeds, when
the word is zero (never overwriting the image's own slots):
  tp_init@0x128 + tp_free@0x140 + tp_dealloc@48 = the safe-noop
  (heaptype_slot_noop pub-faced as exports_typelayout::static_type_noop_pub);
  tp_alloc@0x130 = heaptype_tp_alloc (the proven generic-alloc face);
  tp_bases@0x150 + tp_mro@0x158 = the (object,)-tuple face.
tp_new@0x138 is deliberately NOT seeded: CPython's Ready leaves the image's
word (the live 3.14.7 reference prints new=0 for a zero-family static after
AddType; torch's statics carry pynew overrides) — byte-exactness gate.

## 4. RED-first differential pin (GREEN)

tests/ce-examples/genalloc.c + genalloc_probe.py (both arms from one source):
a module builds a zeroed-family CPython-layout static image (tp_name pointer,
basicsize, flags; alloc/init/free/dealloc = 0 — the un-Ready'd torch._C.
Generator posture), registers it through PyModule_AddType, prints the
family readback (POST_ADDTYPE line), allocates THROUGH the +0x130 slot
(the THPGenerator_initDefaultGenerator call shape), checks ob_type ==
the type (the GenericAlloc contract).
Byte-exact stdout/rc vs CPython 3.14.7:
  GENALLOC-START / POST_ADDTYPE alloc=1 new=0 init_nonnull=1 free_nonnull=1 /
  TP_ALLOC_OK ob_type_same=1 / GENALLOC-END, rc=0.
RED verified 3/3 on main @ 06f9b97c's release binary: alloc=0 init=0 free=0,
TP_ALLOC_NULL (the pin asserts !TP_ALLOC_NULL + byte-exact triple).
Gated: crates/ap-cli/tests/t5_genalloc_differential.rs.
Unit pin: crates/ap-ce/tests/t5genalloc_units.rs — foreign_static_type_ready_
seeds_alloc_family: the AddType face on a synthetic zeroed image seeds the
family, does NOT seed tp_new, mints tp_dict, and the seeded tp_alloc answers
a block with ob_type == the type.

## 5. THE GATE — MET

OLD stop: SIGSEGV at THPGenerator_initDefaultGenerator+40 (pc=0), 3/3. GONE.
NEW stop, named precisely, 3/3 reproducible on the mtime-verified release
binary (21:12 MST 2026-12-01), rc=-11:

  Stage 1 (the Python-visible wall): torch/__init__.py:922
  __all_and_float_types -> `import numpy as np` -> numpy/_core/__init__.py:24
  `from . import multiarray` -> numpy/_core/multiarray.py:11 dlopens
  numpy/_core/_multiarray_umath.cpython-314-darwin.so. During the numpy
  import chain, torch._C._add_docstr(obj, doc) is called (torch's
  THPModule_addDocStr @0x4dc2d4 in libtorch_python) with an UNMINTED handle
  (trace: `[ap-ce] module_fn torch._C._add_docstr nargs=2` then
  `[t5repr] UNMINTED h=... -> synthetic`) => THPModule_addDocStr's type
  dispatch falls to its final PyErr_Format arm:
    TypeError: don't know how to add docstring to type '<foreign object at
    0x...>'
  (the '<foreign object>' text is OUR to_value synthetic for the unminted
  handle — the C arm received the synthetic, not the real block).
  The numpy import fails with that TypeError (NOT the clean ImportError the
  numpy-only probe produces: _PyDictProxy_Type dlopen miss — our exported
  symbol table lacks _PyDictProxy_Type), torch.__init__ aborts, TORCH-FAIL
  path pending.

  Stage 2 (the rc=-11): the interpreter atexit drain (drain_atexit ->
  call_named_kw -> ce_bridge::call_ce_module_fn) calls a ce module fn whose
  pybind cpp_function::dispatcher OOBs at `ldrh w8,[x9,#0x59]` (lldb: frame
  0 dispatcher+256, address=0x59) — the drain face calls a dead/foreign
  callable. Masks the clean TORCH-STOP exit. (lldb batch, 2026-12-01.)

## 6. GATES (first-hand, this worktree, release binary mtime-verified 21:12)

- torch chain 3/3 at the named new stop (trace tail = the _add_docstr
  TypeError + `module_fn __pycmethod__. nargs=0` drain marker each run).
- differentials (solo, release): t5_genalloc 1/0 (new), t5_heaptype 1/0,
  t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  t5_descfunc 2/0, t5_entries 2/0, t5poison_units 4/0, t5genalloc_units 1/0,
  tier_mode 3/0, stdlib_modules 52/0, build_ext_gate 8/0,
  t5_release_chain_smoke 1/0.
- HARNESS FIX en route (this leaf): crates/ap-cli/tests/common/mod.rs
  fenced_output now DRAINS stdout/stderr concurrently (drainer threads +
  join at both exits). The numpy-chain trace (~1MB stderr with
  APX_CE_TRACE=1) exceeded the OS pipe buffer and deadlocked the child
  mid-print — the fence deadline-killed a healthy run at 240s (the 02.05e
  race-harness lesson; same class as the eceb1b7 stdin-EOF fix).

## 7. Honest gaps / classification of the next wall

- Stage 1 (_add_docstr on an unminted handle) — LANDABLE: the ce bridge
  must hand THPModule_addDocStr the REAL minted block (or the docstring
  face must accept the foreign method-descriptor posture: read tp_name and
  take the PyCFunction/method_descriptor/getset_descriptor strcmp arms on
  foreign memory). Same identity-economy family as the gh #87/95 bridge.
  One leaf: trace which handle the caller passes (a getattr over our
  foreign-type tp_dict face returning an unminted raw pointer).
- The numpy dlopen wall (_PyDictProxy_Type missing from our exported
  symbol table) — LANDABLE, one layout cell + python_name entry (the
  issue #42 secondary band shape).
- Stage 2 (atexit-drain dispatcher OOB +0x59) — STRUCTURAL-leaning: the
  drain calls a foreign cpp_function through the ce bridge after the main
  module failed; needs a drain-face liveness discriminator (don't call ce
  module fns whose owning module init failed). Landable with care.
- NOT attempted (budget): advancing past the numpy import.

## 8. Files (committed on fix-t5-genalloc)

- crates/ap-ce/src/exports_t5r4.rs — the Ready-point slot-family seed.
- crates/ap-ce/src/exports_typelayout.rs — static_type_noop_pub face.
- crates/ap-cli/tests/common/mod.rs — fenced_output pipe drain.
- tests/ce-examples/genalloc.c + genalloc_probe.py — the differential pin.
- crates/ap-cli/tests/t5_genalloc_differential.rs — the gate.
- crates/ap-ce/tests/t5genalloc_units.rs — the unit pin.
- gh #182 commented with the gate outcome; the new wall filed separately.

## 9. Merged-tree re-verification (post merge e571affe = main + this branch)

Merged main @ 8f1c9c7b (sibling t5-lru + ci + scope waves; merge-tree clean,
0 conflicts) into the branch; rebuilt the release binary (mtime 22:24,
target-0304c). Re-gated first-hand on the MERGED tree:

- torch chain 3/3 at the gh #185 stop on the merged release binary
  (rc=-11 each run; the _add_docstr TypeError tail present 3/3; the OLD
  THPGenerator_initDefaultGenerator blr-NULL trace absent 3/3).
- Release differentials solo: t5_genalloc 1/0, t5_heaptype 1/0,
  t5_release_chain_smoke 1/0, t5_entries 1/0, tier_mode 3/0,
  t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  t5_descfunc 2/0, stdlib_modules 52/0, build_ext_gate 8/0,
  wasm_build_gate 3/0, hybrid_gate 7/0, t5genalloc_units 1/0,
  t5poison_units 4/0, gh41_errno 12/0 (with CARGO_TARGET_DIR exported —
  the documented env-dependent class).
