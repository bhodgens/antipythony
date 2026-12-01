# NEXT-T5-QUALNAME — session record (gh #95 qualname leaf)

Date: 2026-12-01. Branch fix-t5-qualname (worktree ~/.git/worktrees/leaf-t5-qualname,
own target-0304c). Base: main @ 22860374.

## Verdict: HONEST-STOP after round 1 — face PROVEN but UNLANDED

The pybind-class `__qualname__` face is implementable exactly as gh #95 sketched
(pattern-side in interp::attr_get, raw handle address recovered from the token
TEXT, tp_name read via ap_ce::exports_pyfunc::foreign_type_name). It ADVANCES the
chain past the AttributeError — but the new stop is a SIGSEGV (stdout-lost,
rc=139), which turns t5_release_chain_smoke RED (it pins exit-by-code + PROBE-END).
The face therefore CANNOT ship until the deeper wall lands. The tree is left at
baseline behavior; zero production code changed this leaf.

## 1. Round-1 evidence (all on the worktree release binary, mtime-verified)

- Repro 3/3 at baseline: AttributeError: 'object' object has no attribute
  '__qualname__' (rc=0, clean named stop; /tmp/t5_torch2.py).
- Face implemented (address parse from "<apx.instance of pybind11_type at 0x…>"
  — note the trailing '>' needs trim_end_matches — then
  foreign_type_name(addr) reading tp_name@0x18): tp_name read =
  Some("torch._C._onnx.TensorProtoDataType") => served bare name "TensorProtoDataType"
  (byte-matches CPython's pybind-class __qualname__ contract, probed on
  torch._C pybind classes: __qualname__ == __name__ == bare tp_name tail,
  __module__ == "torch" after torch's rewrite).
- THE GATE RESULT: chain runs PAST the __qualname__ AttributeError 3/3 (rc=139)
  into initONNXBindings' enum member registration. NEW STOP (named, symbolicated
  via a temp APX_SEGV_BT=ucontext handler): NULL indirect call at
  pybind11::detail::type_caster_generic::cast+0x70 in libtorch_python
  (pcimg confirmed by dladdr), thread #3, during enum VALUE casting — the
  gh #87/#95 PyInit identity wall family. lldb corroborated: EXC_BAD_ACCESS
  code=1 address=0x0, frame#0 pc=0x0.

## 2. Fix attempts for the deeper wall (all 3/3 SIGSEGV, same site)

1. FromSpec minter slot seeding: seed tp_repr/tp_hash/tp_call/tp_str/
   tp_richcompare/tp_iter/tp_iternext/tp_descr_get/tp_descr_set/tp_finalize
   with heaptype_tp_noop in mint_fromspec_heaptype_block.
2. Class-shape seeding via metaclass discriminator: in heaptype_tp_alloc, when
   the caller type's tp_name == "pybind11_type", seed flags
   DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT + tp_base=&PyBaseObject_Type +
   the fn-slot family.
3. All-heaptype-alloc seeding (every tp_alloc block gets fn slots).
All three: identical 3/3 SIGSEGV at cast+0x70. The NULL fn pointer is NOT one of
the seeded slots — pybind's caster registry itself holds a NULL/deregistered
entry for the enum type (identity mismatch between the PyObject* pybind
registered and the block our C faces hand back), i.e. the "identity-preserving
handle<->Value cache" the modattr leaf classified STRUCTURAL.

## 3. Why mint-time enrichment stays forbidden (re-confirmed)

gh #95's attempt-2 SIGSEGV is EXPLAINED by this session: parking attrs (or any
face) lets the chain advance past __qualname__ into the enum-value caster, which
then crashes at cast+0x70 — the attempt-2 crash was this SAME deeper wall, not a
mint-path corruption. The mint path itself was never touched this session.

## 4. SIDE FINDING (gh #96, pre-existing): layout-sensitive SIGBUS flake
   in the FromSpec heaptype probe

A comment-only diff inside interp::attr_get (15 added lines) flips
tests/ce-examples heaptype_probe.py between clean runs and rc=138 SIGBUS on
FRESH release builds: pristine 22860374 16/16 pass across two rebuilds; the
comment tree 5 pass/3 fail (and one build 5/5 fail in-suite, deterministic
per-suite). Same-line-count comment edit passes. The crash is in the
__ap_ce__.0#__new__ marker dispatch (last trace line: "marker ENTER
__ap_ce__.0#__new__"), silent stdout loss, SIGBUS 10. Almost certainly latent UB
in the ce bridge whose manifestation depends on codegen layout — the gh #87
family's underlying face. Gates that appear green on the trunk binaries can go
RED on any fresh rebuild for layout reasons; repro (gh #96) =
  antipythony run tests/ce-examples/heaptype_probe.py  (cwd with libhtmod.so)
in a loop on a fresh release build.

## 5. Gates on THIS tree (all timeout-prefixed; source = pristine 22860374)

- cargo test --workspace (DEBUG): 250 passed / 0 failed after building the
  hybrid prerequisites (cargo build -p ap-cli -p ap-host -p ap-aot-crt
  -p ap-aot-crt-hybrid — SETUP-CLASS, documented gh #87/#91 exclusion; the 6
  hybrid_gate failures in the first pass were "built binary missing", all 7
  green standalone afterwards).
- Release differentials (target-0304c, APX_RELEASE_BIN set, target/release
  populated by copy per the modattr convention): t5_forkexec 10/0,
  t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0, t5_descfunc 2/0, t5_entries 1/0,
  t5_heaptype 1/0 (flake-prone per §4 — rerun on failure), tier_mode 3/0,
  stdlib_modules 52/0, t5_release_chain_smoke 1/0 GREEN, build_ext_gate 8/0.
- torch chain 3/3 at the named stop (baseline behavior maintained).
- t5_modattr_pin byte-exact vs CPython 3.14.7 (diff empty).

## 6. Classification (for the follow-up leaf)

- STRUCTURAL (gh #95 stays OPEN, now with the precise crash site): the
  type_caster_generic::cast+0x70 NULL call. Fix = identity-preserving
  PyObject*-face so pybind's registered_types_py lookup resolves the caster
  registered for the SAME block it later sees. Candidate shape: serve
  from_value/to_value identity for heaptype-instance CLASS blocks through a
  block-address -> PyObject* identity table maintained OUTSIDE the mint path
  (the block address is already in the token text — proven readable
  pattern-side this session), so pybind's PyType_Check/registry walks see the
  exact pointer it registered. This is the same cache shape the modattr leaf
  priced.
- LANDABLE after the structural fix: the __qualname__/bare-__name__ face itself
  (this session's implementation is proven: correct bare name served, chain
  advances, zero mint-time work; the code sketch + pitfalls — the '>' trim, the
  >=0x1000 gate — are in this record).

## 7. Files (committed)

- plans/antipythony/05-ecosystem-t2/t5_qualname_pin.py — the CPython-side
  contract probe (pybind-class __qualname__/__name__/__module__/repr shapes;
  byte-exact comparison is REACHABLE only after the caster wall — on the
  current runtime the full torch._C import dies at the deeper wall, rc=139,
  before the pin lines print).
- This record.
