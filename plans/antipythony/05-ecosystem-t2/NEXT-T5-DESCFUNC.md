# NEXT-T5-DESCFUNC — the descriptor CALLABLE-func face (gh #75); torch chain
# PAST the 'str' object is not callable TypeError AND the __module__
# AttributeError; new stop = the pybind enum-instance caster SIGSEGV (gh #82)

Leaf T5-DESCFUNC (main checkout, base main @ 5e5af56f + sibling restore
d8cf0e5b in-tree; 2 rounds used, honest-stop per the leaf contract).
Landed as commit aee02252 on main.

## (1) Reproduce

`TypeError: 'str' object is not callable` 3/3 on the release binary
(staging /tmp/t5_torch2.py with the Frameworks stdlib fallback; no
stdlib-named probe files left in /tmp).

## (2) Diagnose (tracers + full backtraces; lldb avoided per skill)

- New tracer `[t5on] NOT-CALLABLE-OUTER` (interp.rs call_value's non-Obj
  callee arm — the INNER arm's NOT-CALLABLE never fired) named the callee:
  `type=str repr='<foreign object at 0x10340da00>'`.
- `[t5repr] UNMINTED-BT` (value_conv unminted gate, Rust backtrace through
  dlopen frames) + `[t5df] PYCALL-UNMINTED` (ce_bridge runtime_pycall, FULL
  unfiltered backtrace) named the caller:
  `_PyObject_Vectorcall ← pybind11::unpacking_collector<rvp>::call ←
  pybind11::detail::enum_base::init ← pybind11::enum_<TensorProto_DataType>
  ctor ← torch::onnx::initONNXBindings ← initModule ← PyInit`.
- THE CALLABLE: `property(cpp_function(...))` in enum_base::init — pybind
  CALLS THE EXPORTED PyProperty_Type LAYOUT CELL as a constructor
  (`nm -gU target/release/antipythony` → `_PyProperty_Type` at
  0x102535b08 = the failing handle's address class). The cell is not a
  minted handle → to_value synthesized the `<foreign object>` Str → the
  runtime called a Str → the gh #75 TypeError.
- The gh #75 hypothesis (Descriptor.func = Str marker) was CONFIRMED as a
  real face gap but was NOT the direct torch stop: the im descriptors DID
  carry callable `__pycmethod__.<name>` markers (traced
  `to_value pyfunc_block payload=Some(("__pycmethod__", "name", 294))`).

## (3) Implement (2 rounds)

### Round 1 — the callable faces

1. **instancemethod BLOCK face** (exports_pyfunc.rs):
   `mint_instancemethod_block` — a real 24-byte PyInstanceMethodObject
   (refcnt@0x0=1, ob_type@0x8=&PyInstanceMethod_Type cell, func@0x10=the
   wrapped pycfunc block), registry + note_minted;
   `is_instancemethod_block` / `instancemethod_func`. PyInstanceMethod_New
   (exports_method_mem.rs) routes pyfunc-block callables to the block face
   (the legacy Descriptor-token face stays for non-block callables — the
   methodmem differential route). CPython layout ground truth:
   cpython/classobject.h `{ PyObject_HEAD; PyObject *func; }` (24 bytes).
2. **GET_FUNCTION face**: `apx_PyInstanceMethod_Function` (header + Rust) —
   the +0x10 word pybind's overload-chain sibling walk loads raw. Block →
   the wrapped pycfunc; legacy token → the Descriptor func slot.
3. **to_value arm** (value_conv.rs): instancemethod block → the wrapped
   fn's marker (callable).
4. **type_name_owned**: instancemethod block → "instancemethod"
   (the methodmem differential pin).
5. **the PyProperty_Type CELL ctor** (ce_bridge.rs runtime_pycall, BEFORE
   the to_value conversion): `name_for_cell(callable)` — PyProperty_Type →
   `make_property_ctor_value` (the runtime Descriptor, make_property
   contract: fget=self_value, fset=func, fdel=dunders["fdel"],
   doc=__doc__); the pybind `pybind11_static_property` heaptype block gets
   the same ctor; other layout cells → CPython's "cannot create 'X'
   instances" TypeError.
6. **METH_FASTCALL dispatch** (ffi_types.rs `FastcallRaw` + ce_bridge
   call_ce_module_fn): flags&0x80 defs (the pybind dispatcher ABI) call
   through `(self, args*, nargs, kwnames)` — the old tuple-form call handed
   the dispatcher a tuple handle as its args VECTOR (the differential
   TypeError `addtwo() takes exactly one argument`).

### Round 2 — the FromSpec class identity face

7. **interp.rs attr_get UserInstance|UserClass arm** (the arm ends
   Ok(None) BEFORE the generic `__name__`/`__qualname__`/`__module__`
   match — that match is unreachable for UserClasses; the C face missed
   9x before the 10th uncaught one): FromSpec classes answer
   `__module__` (userclass_module or the dotted prefix / "builtins"),
   `__qualname__`/`__name__` (bare last-dot component). Ground truth:
   pybind11.h:169-178 `th.attr("__module__")` / `scope.attr("__module__")`
   are UNCAUGHT during cpp_function signature generation
   (`AttributeError: 'type' object has no attribute '__module__'` was the
   round-1 exit stop).

## (4) THE GATE

**MET.** Round 1 exit: `AttributeError: 'type' object has no attribute
'__module__'` (str-not-callable GONE 3/3). Round 2 exit: the chain advances
past that AttributeError 3/3 into a SIGNAL death:

**NEW STOP, named precisely (3/3 reproducible, mtime-verified release
binary 2026-11-30 20:23 MST):** `SIGSEGV` (EXC_BAD_ACCESS at 0x0, pc=0 =
call through a NULL slot) during `torch::onnx::initONNXBindings` →
`pybind11::enum_<onnx_torch::TensorProto_DataType>` ctor →
`enum_base::init` → `unpacking_collector::call` →
`pybind11::detail::type_caster_generic::cast` (+104) under
`type_caster_enum_type<TensorProto_DataType>::cast` — the FIRST
`enum_.value("FLOAT", ...)` casting a C++ enum value to a Python instance.
(.ips: antipythony-2026-11-30-205249.ips.)

Mechanics: the generic caster resolves `tinfo->type` (the PyType_FromSpec
return) and instance-creates through the type's C slot words; our FromSpec
face returns a CeKind::Type TOKEN (CeObject + 64-byte zero tail) — the
PyTypeObject-offset slot reads land in the zero tail → NULL → pc=0.
**Filed gh #82** (LANDABLE: the proven block-face pattern — FromSpec must
mint a heaptype-shaped BLOCK with tp_alloc@0x130/tp_new@0x138 seeded and a
block→spec_index identity map; alloc_ce_instance exists for the instance
side).

**SMOKE PIN NOTE:** t5_release_chain_smoke is RED at this wall (the chain
dies by SIGSEGV mid-import; the pin asserts exit-by-code). It was GREEN at
the 'str'-not-callable stop because that stop raised a catchable Python
exception. The pin now documents the gh #82 wall — its RED is this leaf's
honest handoff, exactly the cppfn-leaf pattern (that leaf landed the pin
RED-first for ITS wall, gh #65).

## RED-first differential pin (GREEN)

tests/ce-examples/descfunc.c + descfunc_probe.py: a C driver mints the
pybind shape (PyCMethod_New(def, capsule, NULL, NULL) → PyInstanceMethod_New
wrap) then CALLS through both faces + the GET_FUNCTION route + the
exception hop. Byte-identical stdout/rc vs CPython 3.14.7:
`(42, 43, 'instancemethod', 44)` / `caught: boom from C` / `DONE` / rc=0.
Gated: crates/ap-cli/tests/t5_descfunc_differential.rs (2/0, includes a
3x torch-chain pin asserting the str-not-callable stop stays gone).
En-route C-driver notes: PyInstanceMethod_Function returns a BORROWED func
on CPython (no DECREF); the m_self capsule must be leaked (a DECREF makes
CPython 3.14 die at shutdown GC); the CPython-arm cc needs
`-undefined dynamic_lookup` (the gate's cpy arm gets it implicitly via
--ldflags --embed).

## Gates (first-hand, fresh $PWD/target dir)

- t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  build_ext_gate 8/0, tier_mode 3/0, stdlib_modules_differential 52/0
  (grew with sibling work; 0 failed), t5_descfunc 2/0 (new pin).
- Helper bins: DEBUG+RELEASE built (the suites' interpreter spawns) —
  target-gate fresh-dir build for the workspace gate (in flight at
  record-writing time; the sibling 7:12PM target-wsfix lane held the
  machine's heavy-test slot through 8:44PM).
- Diagnostics are env-gated (APX_CE_TRACE / APX_ASSERTDBG) — the
  no-env byte-exactness discipline holds.

## Honest gaps

- Round budget: 2/2 consumed. The gh #82 wall (FromSpec heaptype BLOCK +
  enum-instance casting) is the filed remainder — LANDABLE, one leaf.
- Workspace gate (fresh-dir target-gate, this leaf's own lane): 156
  suites, **1045 passed / 1 failed / 21 ignored** — the 1 failure is
  t5_release_chain_smoke at the gh #82 wall (see SMOKE PIN NOTE). Every
  other suite 0 failed. The sibling 7:12PM target-wsfix lane's mid-run
  failures (hybrid 6 + a3_utime) were repaired by the sibling's own
  wsfix-restore wave (d8cf0e5b, in-tree before this leaf's commit) and
  did not reproduce in this lane.
- FUZZ_SEEDS.txt (+55 lines) and .hermes/audits/2026-11-30-workspace-red-fixes.md
  are sibling-session edits left untouched.
- The probe /tmp/t5_torch2.py, /tmp/t5df_repro.py and /tmp/apdf scratch
  are staging artifacts (no stdlib-named files left in /tmp).
