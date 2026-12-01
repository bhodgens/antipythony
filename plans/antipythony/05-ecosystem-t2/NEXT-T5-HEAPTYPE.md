# NEXT-T5-HEAPTYPE — PyType_FromSpec mints a heaptype-shaped BLOCK with working
# allocation slots (gh #82); torch chain PAST the enum-instance caster SIGSEGV

Leaf T5-HEAPTYPE (main checkout, base main @ 6211ad8a).
Landed as commit a56470f8 on main. Post-commit rebuild (23:49 MST) re-verified:
torch chain 3/3 at the new stop, t5_heaptype 2/0, smoke 1/0, descfunc 1/0.

## (1) Reproduce

SIGSEGV (rc=139, silent) 3/3 on the mtime-verified release binary
(staging /tmp/t5_torch2.py with the Frameworks stdlib fallback; no
stdlib-named probe files left in /tmp).

## (2) Diagnose (.ips + tracer evidence; lldb avoided per skill)

- New tracer `[t5ht] pytype_tp_new mint` + `.ips` frame walk named the exact
  chain: `PyInit__C` -> `initModule` -> `torch::onnx::initONNXBindings` ->
  `type_caster_enum_type<TensorProto_DataType>::cast` ->
  `type_caster_generic::cast` -> `make_new_instance` -> `allocate_layout` ->
  `all_type_info_get_cache` -> `all_type_info_populate` — fault at
  `ldr x8,[x21,#0x8]` with x21 = `t->tp_bases` == 0 (disassembly of
  libtorch_python d6fc: `cbz x21, 0xd6fc` folds the NULL check INTO the
  faulting load).
- THE WALKED TYPE: pybind's `make_new_instance(tinfo->type)` calls
  `type->tp_alloc(type, 0)` — OUR pytype_type_tp_new face — which wired the
  allocated instance's ob_type to the PyType_Type CELL instead of the caller's
  type. `Py_TYPE(inst)` = the cell; `all_type_info(cell)` walks the cell's
  tp_bases@0x150 = ZERO (static populate never set it) => far=0x8.
- CPython ground truth (probed live 3.14.7, /tmp/t5htprobe/{ht,consts,offs,
  basemeta,tflags2}.c): FromSpec returns a REAL PyTypeObject block
  (ob_type='type', tp_name=full spec name, tp_basicsize=spec, flags=0x1200,
  tp_base=object, tp_bases=(object,), ALL of
  dealloc/init/alloc/new/free non-null); instantiation via PyObject_Call
  yields an instance of the type; offsetof: dealloc@48, flags@0xa8,
  base@0x100, init@0x128, alloc@0x130, new@0x138, free@0x140, bases@0x150,
  mro@0x158, sizeof=416.
- pybind source (torch/include/pybind11): `make_new_instance` =
  `type->tp_alloc(type, 0)` (detail/class.h:387); `make_new_python_type`
  allocates the type via `metaclass->tp_alloc` and calls PyType_Ready;
  `all_type_info_populate` walks `t->tp_bases` as a TUPLE.

## (3) Implement

1. **FromSpec mints a heaptype-shaped BLOCK** (exports_pyfunc.rs:
   `mint_fromspec_heaptype_block` — real PyTypeObject-shaped 0x4A8 block, NOT
   a CeKind::Type token): immortal-shared refcnt, ob_type=&PyType_Type,
   tp_name=leaked full spec name, tp_basicsize=clamped spec size (0..1MB),
   tp_flags=DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT, tp_base=&object,
   tp_bases/tp_mro=(object,)-tuple, and the WORKING slot family
   (alloc@0x130 + new@0x138 = the generalized allocator; init/free/dealloc =
   safe-noop; tp_init's int-0-success pun via NULL). Spec-index keyed
   identity map; registered minted + heaptype blocks.
2. **The generalized allocator** (heaptype_tp_alloc): honors the allocating
   block's tp_basicsize (clamped 8..1MB), zeroed block, refcnt=1,
   ob_type=the passed type — the rtld PyType_GenericAlloc-arm posture, full slot.
3. **ob_type CONTRACT FIX (the actual gh #82 wall)**: pytype_type_tp_new now
   wires ob_type = THE CALLER'S type (CPython GenericAlloc contract) — not
   the PyType_Type cell. THE root cause of the caster SIGSEGV.
4. **Slot+ bases seeding on every block face** (exports_typelayout::
   `seed_heaptype_slot_family` + `tuple_of_one` CPython-layout tuple): the
   PyType_Type tp_new/alloc face AND heaptype_alloc_pub seed
   init/alloc/new/free/dealloc + tp_bases/tp_mro on every allocated heaptype
   block; static populate() seeds tp_bases/tp_mro on ALL 28 layout cells.
5. **PyType_Ready bases fill** (exports.rs): the donor inheritance now
   covers dealloc@48 + tp_bases@0x150 + tp_mro@0x158 when zero, with an
   unconditional (object,)-tuple backstop for NULL bases.
6. **to_value class-identity face** (value_conv.rs): a FromSpec heaptype
   block restores the SPEC's REAL class Value (isinstance/attr protocol) and
   seeds __name__/__qualname__ from tp_name; from_value (state.rs) answers
   the SAME block for a registered class (identity economy); the
   payload-borrow gates exclude spec-keyed heaptype blocks.
7. PyType_GenericAlloc foreign arm: re-seeds heaptype-registry blocks.

## (4) THE GATE — MET

OLD stop: SIGSEGV (EXC_BAD_ACCESS 0x0/pc=0, then far=0x8 in
all_type_info_populate) under the torch enum registration. NEW stop, named
precisely, 3/3 reproducible on the mtime-verified release binary (22:12 MST
2026-11-30):

`AttributeError: 'type' object has no attribute '__entries'` (rc=0, exit by
code) — pybind's enum_base::init does `m_base.attr("__entries") = dict()`
on the FromSpec class; the class Value's attr walk misses __entries. The
type_caster_generic::cast SIGSEGV is GONE — the caster now instance-creates
through working slots and the enum registration proceeds into the enum-
entries dict face.

**SMOKE PIN: t5_release_chain_smoke GREEN** (the chain completes non-silently
— PROBE-START through PROBE-END, exit by code).

## RED-first differential pin (GREEN)

tests/ce-examples/heaptype.c + heaptype_probe.py: a C driver calls
PyType_FromSpec (tp_new + getset spec, basicsize=sizeof(HTObj)) then the
probe instantiates via the returned type + checks isinstance + the getset
attr face. Byte-exact stdout/rc vs CPython 3.14.7:
`HT HT htmod / isinstance True / v 42 / v2 -7 / DONE` / rc=0.
Gated: crates/ap-cli/tests/t5_heaptype_differential.rs (RED-first verified:
pre-fix run failed with `isinstance False`).
S0 probe convention (geom.c): tp_new validates the ctor arg and returns cls
(the bridge mints the runtime instance on the cls-echo); the getset pins the
last-parsed value.

## Gates (first-hand)

- Prior differentials byte-exact (solo, mtime-verified 22:12 release
  binary): t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  t5_descfunc 2/0, build_ext_gate 8/0, tier_mode 3/0, stdlib_modules 52/0,
  t5_heaptype 1/0 (new), t5_release_chain_smoke 1/0 (was RED at the
  SIGSEGV wall).
- Workspace gate (FRESH dir target-gate-t5ht, --no-fail-fast): 1030 passed
  / 17 failed / 21 ignored across 170 suites. ALL 17 failures are the
  fresh-dir SETUP class, bisected to a PRE-EXISTING fresh-build
  allocator-corruption flake (gh #87): the BASE commit 6211ad8a built
  fresh in the same dir SIGBUSes g10new 3/5 — the leaf tree 6/8
  (statistically identical; ownership cleared). The 17 =
  build_ext_gate 1 + hybrid_gate 4 + wasm_build_gate 2 + ic_invalidation 9
  + t5_descfunc 1 (binary-not-found setup) — all pass solo on the
  incremental release binary; hybrid/wasm/ic are missing-helper-bin setup
  panics (ap-host etc. not in the fresh dir). The remainder of the gate
  (1030 tests incl. all ap-run/ap-ce units, gc, race-stress, tier seams)
  is 0-failed first-hand.

## Honest gaps / classification of the next wall

- The new stop (`__entries` attr miss) is **LANDABLE**: enum_base::init
  needs the class-attr face to answer the pybind-managed `__entries` dict
  (m_base.attr("__entries") = dict() assignment route) — same shape as the
  landed `__module__` face (gh #75 round 2). One leaf.
- The class-repr face renders `<class 'HT'>` where CPython renders
  `<class 'htmod.HT'>` (type.__repr__ = module + qualname). Filed as part of
  the next leaf's scope (repr_text on UserClass arm); the differential probe
  pins __name__/__module__ instead. Folded into gh #84's scope.
- The probe /tmp/t5_torch2.py + /tmp/t5htdiff staging are scratch (no
  stdlib-named files left in /tmp).
