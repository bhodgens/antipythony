# NEXT-T5-CPPFN — the pybind cpp_function static-type band; torch chain PAST
# the alloc stop 3/3 to the pybind immortal-singleton (bool caster) wall
# (structural, filed gh #65)

Leaf T5-CPPFN (main checkout, base main @ 44a73e41). Commits 60845ff9 + 37b99cb1.

## The deep-dive (gh #63 question 1: WHICH static type)

NOT a PyCFunction-ish static type and NOT a PyType_Type metaclass walk:
pybind's `get_function_record_PyTypeObject()` calls
`PyType_FromSpec(function_record_PyType_Spec)` — spec name
`pybind11_builtins.pybind11_detail_function_record_v1_system_libcpp_abi1`
(traced live via APX_CE_TRACE; R10's issue #54 already fixed the FromSpec
return). Our face returned a `CeKind::Type` TOKEN (Box'd CeObject). pybind then:
`PyObject_New(function_record_PyObject, that_type)` and writes `cpp_func_rec`
(a raw C++ `function_record*`) at **+0x10 — straight through the token's
payload RefCell**. CPython's PyObject_New returns a tp_basicsize-sized zeroed
block; the token had no such layout => the write corrupted the handle =>
`PyCFunction_NewEx` downstream answered NULL => `Could not allocate function
object`. The rtld leaf's PyType_GenericAlloc arm was irrelevant to this path
(posture, never fired — pybind never calls GenericAlloc here).

## Landed (trace-driven, every offset offsetof-probed against live 3.14.7
## headers via clang one-liners: tp_init=296 tp_alloc=304 tp_new=312 tp_free=320,
## tp_flags=168 tp_base=256 tp_dict=264, ht_name=856 ht_qualname=872,
## nb_bool=72, sizeof(PyTypeObject)=416, sizeof(PyHeapTypeObject)=936)

1. FromSpec funcrec arm (exports_alias::PyType_FromSpec): the function_record
   spec mints a REAL 16-byte PyObject_HEAD block (ob_type = the PyType_Type
   layout cell, immortal-shared refcnt) via the new funrec-block face
   (exports_pyfunc::mint_funcrec_type_block); registered in the funcrec
   registry + minted set.
2. _PyObject_New/_PyObject_GC_New (exports_t5small): a funcrec TYPE block as
   the alloc type mints the 24-byte instance block (head + cpp_func_rec word
   at +0x10) that pybind writes through (mint_funcrec_instance_block).
3. PyCMethod_New (exports_pydantic): the layout-backed PyCFunctionObject mint
   RESTORED — the parked-WIP wipe (755863d0) had regressed it to the NULL
   stub; this is what initialize_generic's `PyCFunction_NewEx(rec->def,
   py_func_rec, scope_module)` lands on (m_ml/m_self reads right after).
4. gh #56 band restored: from_value Str arm -> mint_layout_str (every
   C-consumer-visible str IS a PyASCIIObject block), BuiltinFn marker ->
   pycfunc block identity (block_for_payload), PyObject_Repr -> layout str,
   AsUTF8AndSize answers the block's own NUL-terminated data@0x28 (the old
   `return h` returned the block BASE — the `\u{1}` garbage-read family).
5. PyExc_* tokens: layout CLASS blocks (mint_exc_class_block: ob_type=
   PyType_Type cell, tp_name@0x18 = leaked class name, tp_flags@0xa8 =
   DEFAULT|TYPE_SUBCLASS) — pybind's error_fetch_and_normalize
   obj_class_name walks `Py_TYPE(obj)->tp_name`; the CeKind::Str
   discriminant deref was the 0xaf SIGSEGV family. PyErr_SetString/
   exception_class_of_token read tp_name; PyErr_Fetch hands out the block.
6. PyType_Ready (exports.rs): REAL slot-inheritance — tp_init@0x128/
   tp_alloc@0x130/tp_new@0x138/tp_free@0x140 filled from tp_base (or the
   PyType_Type cell) when zero + tp_flags DEFAULT seed. pybind's
   make_object_base_type calls `metaclass->tp_alloc` — an INHERITED slot
   (pybind never sets it) the old no-op Ready left 0 => `blr x8` on NULL
   (pc=0 inside make_object_base_type).
7. PyType_Type cell (exports_typelayout::populate): tp_alloc@0x130 seeded
   ALONGSIDE tp_new — the old comment claimed +0x130 = tp_new; the probe
   proves tp_alloc is @0x130 and tp_new @0x138 on 3.14. Both slots get the
   working allocator face.
8. tp_as_number@0x60 on every layout cell -> a zeroed 36-slot
   PyNumberMethods region carved into SuiteBlock (number_full) — nb_bool
   NULL = "not implemented" (ABI-valid; pybind's bool caster takes its
   clean cast-failure path instead of derefing NULL).
9. PyObject_SetAttr: heaptype/funcrec block face — pybind setattr
   __module__ lands here straight after Ready; the old failure path threw
   error_already_set whose ctor's __notes__ HasAttr re-entered the runtime
   and the terminate cascade (what() -> gil_scoped_acquire -> get_internals
   -> make_static_property_type AGAIN) blew the 8MB stack (code=2 at the
   guard page, measured).
10. PyObject_Vectorcall: nargsf plausibility clamp (min 64) — pybind's
    vectorcall convention can pass a massive nargsf (PY_VECTORCALL_
    ARGUMENTS_OFFSET); raw from_raw_parts on it is UB.
11. PyLong_AsLong: str-BLOCK error text without derefing the block (gp18
    SIGBUS: add3(1,2,"x") passes a str handle and the error path
    type_name_of'd it as a CeObject); as_i64_impl gates ALL block faces.

## THE GATE (3/3 reproducible, debug mtime-verified 2026-11-30 11:21 MST)

- OLD stop: RuntimeError cpp_function::cpp_function(): Could not allocate
  function object (pybind initialize_generic +3972).
- NEW chain position: PAST the record PyObject New + PyCFunction_NewEx +
  PyType_Ready slot-inheritance + make_default_metaclass +
  make_object_base_type + make_static_property_type setattr — HUNDREDS of
  pybind cpp_function mints complete (the _functionalize_* family, 255+
  methods traced) — into initONNXBindings.
- CURRENT stop: pybind type_caster<bool>::load walks
  `Py_TYPE(src)->tp_as_number` (+0x60) -> nb_bool (+0x48) when the
  `src.ptr() == Py_True` fast path misses (cast.h:433; the enum_ ctor's
  `scope.attr("__dict__").contains(name)` -> `attr("__contains__")(name)
  .cast<bool>()`). Our immortal Bool face is a plain CeObject
  (ob_type = CeKind discriminant 1) — deref 1+0x60 = **0x61 SIGSEGV**.
- SECOND DEFECT (measured): `_Py_TrueStruct` (the pub_cell libtorch's
  imported Py_True resolves to) holds **base|1** — odd, non-Box — at rest
  AFTER resolve_all (0x1052a7901 / 0x10531b901 / 0x105313901 across runs;
  base zeroed, NOT the TRUE_CELL Box whose word0 is isize::MAX). Written
  once by pub_cell; corruption source UNIDENTIFIED (watchpoint hunt is the
  cheap next step).

## ROUND ACCOUNTING: 2 rounds used (1 = funcrec/FromSpec/PyCMethod_New/
## str-face restore; 2 = PyExc class blocks + PyType_Ready inheritance +
## setattr/vectorcall/PyLong error-path hardening). Honest-stop reached.

## Classification of the new stop

- `pybind immortal-singleton face` (gh #65): the True/False/None immortals
  must be real PyLongObject/PyNoneStruct-shaped BLOCKS with ob_type = a
  real PyBool_Type cell (tp_as_number->nb_bool answering truthiness,
  tp_name "bool"/"NoneType" for obj_class_name) + the _Py_TrueStruct
  clobber hunt. STRUCTURAL-adjacent (singleton contract every mint shares)
  but the mechanics are the PROVEN block-face pattern — landable in one
  focused leaf.
- FOLLOW-ON (same leaf or next): module block md_dict as a real
  PyDictObject face — the enum_ ctor's `scope.attr("__dict__").contains`
  PyDict_Contains walk lands there right after the bool fix. Same
  populate-in-place posture, LANDABLE.

## Gates (first-hand, mtime-verified binaries)

- `cargo test -p ap-ce`: **55 passed / 0 failed** (5 suites) — g9 PyExc
  identity pin updated to the block face (tp_name read; payload borrow
  would be UB on a block).
- `cargo test -p ap-run`: **265 passed / 0 failed** in-suite; tier_seam
  3 tests REFUSED by their own host memory-pressure preflight (1.7GB free
  < the 2GB gate — machine condition, NOT code; reproduced on the STASHED
  baseline too). tier_mode_differential (the same-shape gate in ap-cli)
  3/0 GREEN.
- build_ext geom **8/0 byte-exact** (was RED: the PyLong_AsLong str-block
  deref; fixed this leaf), t5_cppfn **2/0** (RED-first pins: the alloc-stop
  text must be GONE — were RED on the pre-leaf binary, GREEN after),
  t5_forkexec **10/0**, t5_ctypes **7/0**, t5_openfd **2/0**, stdlib
  **48/0**.
- torch `import torch` (t5_torch2.py): rc=0 3/3, RuntimeError alloc text
  GONE, dies SIGSEGV in the bool caster (gh #65).
- Helper bins DEBUG+RELEASE rebuilt (debug 11:21, release 11:33 MST).

## Honest gaps

- The Bool/None immortal face + TrueStruct clobber: filed gh #65 with the
  full trace.
- Module block md_dict PyDictObject face: follow-on (same posture).
- PyDict_SetItemString/foreign tp_dict interplay untested past geom.
- The funcrec instance block's cpp_func_rec word is written by pybind
  directly (never read by us) — to_value answers an opaque token; correct
  for now, revisit if the runtime ever needs the record.
- GOTCHA re-confirmed: lldb batch DOES hang on deep torch chains; use the
  CrashReports .ips files + APX_CE_TRACE + targeted `disassemble
  --start-address` windows.
