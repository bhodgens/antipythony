# NEXT-T5-PYFUNC — gh #56: the layout-backed PyCFunctionObject band (+ the
# string_caster / module faces it uncovered); the torch chain advances PAST
# cpp_function::initialize_generic's +3488 GET_SELF/docstring stop

Leaf `fix-t5-pyfunc` (worktree `~/.git/worktrees/leaf-t5-pyfunc`, base main
@ 9f1a8630). Commits: `b2656d12` (the pyfunc/str block faces + pins),
`c45120dc` (the consumer faces + the Unicode subclass flag + guards).

## The #56 stop (reproduced 3/3 first-hand)

`/tmp/t5_torch2.py` on the release binary: rc=-11 SIGSEGV 3/3, lldb frame#0
`libtorch_python.dylib pybind11::cpp_function::initialize_generic + 3488`
EXC_BAD_ACCESS code=1 address=0x18 — `ldr x0,[x8,#0x18]; bl free`. Mapped
against pybind11 v2.13.6 pybind11.h: the "Install docstring" block
`std::free(func->m_ml->ml_doc); func->m_ml->ml_doc = strdup(signatures)`
— our R10-minted CeKind::CFunction token's m_ml word read 0 (RED pin
proves it: m_ml@0x10 == 0 pre-band). CORRECTION to the issue text: the
3.14 arm64 PyCFunctionObject offsets are m_ml@0x10 / m_self@0x18 /
m_module@0x20 (probed live via ctypes on CPython 3.14.7; the issue's
0x18/0x20 were off by one slot) — the mechanism is exactly as filed.

## Landed

1. **The PyCFunctionObject face** (`exports_pyfunc.rs
   mint_layout_pycfunc`): PyCMethod_New (== every wheel-compiled
   PyCFunction_NewEx via the 3.14 header macro) now returns a REAL
   56-byte PyCFunctionObject block populated in place (the R14 posture):
   ob_type@0x8 = &PyCFunction_Type cell, m_ml@0x10 = a runtime-owned
   PyMethodDef (strdup name, real ml_meth, the def's flags, NULL
   ml_doc — pybind's free(NULL)+strdup then owns the doc), m_self@0x18
   = the passed self (pybind's function_record capsule), m_module =
   Py_None. The CeObject payload rides after the block (same
   allocation), so the dotted dispatch is unchanged; to_value
   discriminates via the registered m_ml address (def->block registry),
   from_value restores the same block (identity economy).
2. **The PyASCIIObject face** (round 2, `mint_layout_str`): the chain
   advanced to `pybind11::detail::string_caster<std::string>::load +32`
   (`ldrb [x8,#0xab]` — PyUnicode_Check reading tp_flags off ob_type
   value 4 = the CeKind::Str discriminant dereferenced as a pointer).
   from_value(Value::Str) now mints compact-ascii PyASCIIObject blocks
   (ob_type = &PyUnicode_Type cell, length@0x10, hash=-1@0x18, state
   0x64@0x20, inline utf-8 @0x28 NUL-terminated — probed layout,
   allocation 0x28+len+1); to_value scans to the NUL. BytesMarker/
   SetMarker str tokens keep the plain face. The PyUnicode_Type cell
   now carries Py_TPFLAGS_UNICODE_SUBCLASS (1<<28; probed tp_flags
   0x10401502) so PyUnicode_Check's PyType_FastSubclass passes. The
   C-value str faces (FromString/FromStringAndSize/InternFromString/
   PyObject_Str/PyObject_Repr/Fetch-value) all mint blocks via
   from_value; PyUnicode_AsUTF8AndSize answers the inline data pointer.
3. **The PyModuleObject face** (round 2b): the chain then hit pybind's
   module_ ctor — PyModule_Check walked Py_TYPE(m_ptr) = the
   CeKind::Module discriminant 8 → IsSubtype deref'd handle 8. Module
   tokens (dlopen + api mints) now mint PyModuleObject blocks
   (ob_type = &PyModule_Type cell, md_dict@0x10 = Py_None — consumers
   only check presence); PyType_IsSubtype gains the CPython-true
   identity fast path (a==b => 1) + a sub-page-discriminant guard;
   every module-handle consumer (AddObject/AddFunctions/GetName/
   GetFilenameObject/install_class/module_ns/registry_name_of_handle)
   reads the unified `module_payload_any`.
4. **Block-blind type_name_of fixed** (en-route, gate-caught): the
   build_ext geom byte-exact differential FAILED with
   `'float' object cannot be interpreted as an integer` vs CPython
   `'str' ...` — the generic type_name_of deref'd a str block's head
   words. Block arms added in exports.rs / exports_long_gc.rs /
   exports_containers.rs.

## THE GATE

- OLD stop (gh #56 / R10): `initialize_generic +3488` SIGSEGV rc=-11
  3/3 (m_ml read off the token = 0).
- Advance: **PAST initialize_generic's GET_SELF walk AND the docstring
  install AND the string_caster AND PyModule_Check** — APX_CE_TRACE
  shows the chain running through initTorchFunctions' full def walk
  (`_rpc_init`/`_dist_autograd_init`/the torch exception NewException
  band) — the previous stop's call path (initialize_generic+3488 ←
  initTorchFunctions+2280) completes thousands of pybind defs.
- NEW FINAL STOP (2-round honest-stop): rc=138 (SIGBUS/EXC_BAD_ACCESS
  code=2) 3/3 deterministic — `initialize_generic +568` (the
  signature-generation default-arg walk: `repr(a.value).cast<string>`)
  → our PyObject_Repr → to_value → the CePayload::CFunction marker arm
  `marker_for` → format! memmove faults reading a garbage module/name
  String. Root cause NOT fully diagnosed (time-boxed): the repr'd
  default-arg handle reaches the generic CFunction arm instead of a
  block arm — either a stale plain CFunction token mint site or a
  block arm ordering issue. Classification: **landable** (populate/
  route real content — same token-face class as this band); NOT
  structural. Priced as the successor leaf.

## Gates (first-hand, post-change binary mtime-verified before every run)

- `cargo test -p ap-ce`: **125 passed / 0 failed** (19 suites), incl.
  RED->GREEN ce_t5pyfunc_units 6/6 + ce_t5pystr_units 5/5.
- `cargo test -p ap-run`: **266 passed / 0 failed** (helper bins
  pre-built DEBUG+RELEASE per the GOTCHA; the first run's 5 failures
  were the documented stale-bin class, not code).
- Prior differentials byte-exact: t5_ctypes_differential 7/0,
  tier_seam_differential 3/0 (incl. tier_mode_differential),
  build_ext_gate 5/0 (after the type_name_of fix; RED observed first).
- Torch chain: final stop rc=138 3/3 (binary mtime 19:51 MST
  2026-11-29, rebuilt post-commit).

## Files

- `crates/ap-ce/src/exports_pyfunc.rs` (NEW: the block faces + registry)
- `crates/ap-ce/src/exports_pydantic.rs` (PyCMethod_New mints the block;
  IsSubtype identity/discriminant guards; module faces)
- `crates/ap-ce/src/state.rs` (from_value Str arm)
- `crates/ap-ce/src/value_conv.rs` (block discriminators)
- `crates/ap-ce/src/exports_typelayout.rs` (UNICODE_SUBCLASS flag)
- `crates/ap-ce/src/{exports,api,exports_dlopen,exports_errtb,
  exports_t5r4,exports_containers,exports_long_gc}.rs` (consumer faces)
- `crates/ap-ce/tests/ce_t5pyfunc_units.rs` + `ce_t5pystr_units.rs` (NEW)

## Honest gaps / next leaf pricing

- The +568 repr-default-arg stop (above) — the next band, landable.
- Even past it, torch's init continues into class_ registration where
  every type in a pybind signature walks getattr __module__/__qualname__
  — the type-token getattr faces must answer CPython strings (the str
  face covers the VALUE side; the attr walk on Type tokens is the same
  class of work).
