# NEXT-T5-MINT — issue #42: the THPDtype_init class-mint wall past (R15)

Leaf: `fix-t5-mint` (worktree `~/.git/worktrees/leaf-t5-mint`, base main @
a64e995f). Task: torch's THPDtype_init passes a still-NULL class-object
global to `PyDict_SetItemString(state_dict, key, NULL)` (rc=139 3/3, the
R14/NEXT-T5-PYINIT stop). Find which mint left it NULL, make it a REAL
object, advance the chain.

## ROOT CAUSE (lldb, first-hand)

torch's `THPDtype_init(module)` is 4 calls:
1. `PyModule_AddType(module, &THPDtypeType)` — THPDtypeType is a FOREIGN
   CPython-layout STATIC PyTypeObject in libtorch `__DATA` (file 0x112FD98).
2. `PyUnicode_FromString("torch")`
3. `PyDict_SetItemString(THPDtypeType->tp_dict, "__module__", "torch")` —
   the `ldr x0,[x8,#0xea0]` in the old stop IS the +0x108 word = **tp_dict**
   (probed live on CPython 3.14.7 arm64: a heap type's +0x108 word IS its
   `__dict__`; +0x100 = tp_base).
4. `PyType_Modified(&THPDtypeType)`.

CPython's `PyModule_AddType` runs `PyType_Ready(type)` FIRST — which mints
tp_dict. OUR PyModule_AddType routed foreign pointers into `value_of` (a
CeObject deref on foreign memory) and never touched tp_dict → torch read
NULL → our PyDict_SetItemString SEGV'd.

SECOND finding under it: torch's static type objects are UNREADY in the
image (ob_type NULL/0, ob_refcnt a packed blob) — `apx_foreign_cpython_object`
(classified ob_type <= 0x11 as OUR handle) missed them. New C probe
`apx_foreign_cpython_type`: foreign TYPE iff object-probe fires OR the
tp_name word (+0x18, set statically) is a plausible C string.

## LANDED

1. `exports_t5r4.rs` `PyModule_AddType`: foreign face
   `foreign_type_ready_and_add` — PyType_Ready semantics in place on the
   image: tp_dict NULL → mint a real dict handle + write the word;
   tp_base NULL → our PyBaseObject_Type layout cell; ob_type NULL → our
   PyType_Type cell; registry `foreign_type_dicts()` (addr → dict handle);
   install under the tp_name last component. RED-first pin
   `addtype_foreign_static_populates_tp_dict` (hand-rolled foreign image;
   asserts tp_dict word non-NULL, SetItemString on it returns 0, tp_base
   defaulted, module ns carries "dtype").
2. `exports_alias.rs` `cell_address(name)` + `exports_typelayout.rs`
   `name_index_pub` — the layout-cell lookup face for the tp_base/ob_type
   defaults.
3. `apx_shim.c` `apx_foreign_cpython_type` (the type-shaped probe above).
4. `exports_pydantic.rs` `PyType_IsSubtype`: non-class / foreign-`a`
   answers 0 instead of -1 (pybind11's initialize_generic overload walk
   treats -1 as truthy and then walks ob_type/tp_name raw → SEGV at
   `is_function_record_PyObject+16`).
5. `state.rs` `new_handle`/`immortal`: 64 zero tail bytes (foreign
   speculative reads past our 3-word CeObject see 0, not RefCell internals).
6. `exports_t5small.rs` `mint_thread_state`: 64-byte CPython-layout `_ts`
   image with the per-state dict at +0x10 (pybind reads `tstate->dict`
   raw; the old 8-byte Box left it to heap junk) + matching
   PyThreadState_Delete dealloc layout.

## THE CHAIN (each step lldb-evidenced)

- OLD stop: `PyDict_SetItemString+480 <= THPDtype_init+64 <= initModule+480`, 3/3.
- CLEARED: THPDtype_init completes (tp_dict mint + `__module__` install +
  PyType_Modified); every torch `*_init` behind it (THPStorage, THPSize,
  THPLayout, THPMemoryFormat, THPStream, THPEvent, THPDevice, THPQScheme,
  NodeBase/NodeIter, THPDTypeInfo, THPGenerator, THPException, ...) up to
  THPVariable_initModule.
- CLEARED en route: pybind11 `is_function_record_PyObject` SEGV (the
  PyType_IsSubtype -1 fix).
- NEW stop (3/3 rc=139): `initModule+560 → THPVariable_initModule+952 →
  torch::autograd::initTorchFunctions+2280 → pybind11
  cpp_function::initialize_generic+1332 → is_function_record_PyObject+16
  → get_local_internals+108 → get_python_state_dict+120 →
  pybind11::raise_from+112 SEGV` — `raise_from(new_exc=NULL)`: the error
  path fires because `PyInterpreterState_GetDict`-chained success reads
  `*GOT[_PyExc_SystemError]` = an UNBOUND dyld chained-fixup node
  (0x020576d801057460) instead of our cell address — torch's `_PyExc_*`
  GOT slots never bound to the main-executable data symbols (file bytes 0,
  dyld_info -exports DOES list ours; the binding shape needs its own leaf).
  Honest-stop: 2 attempts spent on this stop (IsSubtype fix + tstate-dict
  fix — both advanced the chain), the GOT-binding wall filed as the next
  leaf.

## GATES (first-hand)

- `cargo test -p ap-ce`: 106 passed / 0 failed (incl. the RED→GREEN pin).
- `cargo test -p ap-run`: 261 passed / 0 failed across 22 suites — EXCEPT
  `tier_seam_differential`: 3 tests REFUSED at the memory-pressure preflight
  (machine under critical memory pressure from co-tenant sessions; 0 tests
  executed; retried 3× including after the co-tenant probe exited — same
  documented refusal class as R14, not a code failure; re-verify in a
  quiet window).
- geom source-shim regression: byte-identical vs CPython 3.14.7 (fresh
  diff of tests/ce-examples/cpy.out vs a fresh ap-run-eval run).
- Torch chain: rc=139 3/3 at the new named stop (final release binary,
  mtime verified post-commit).
