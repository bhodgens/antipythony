# NEXT-T5-ENTRIES — the __entries__ class-attr face (gh #84) + the round-3 token-face flake fix

Leaf: finish-the-hung-entries-leaf (re-dispatch; inherited the hung child's
uncommitted WIP on fix-t5-entries, reviewed line-by-line, gated, landed).

## What landed

1. **The __entries__ class-attr face (the hung child's WIP, reviewed + kept
   with fixes)**: FromSpec/PyType_Type.tp_new-minted class Values now route
   C-face setattr through the runtime class-attr protocol (exports_objproto
   PyObject_SetAttr heaptype arm rewritten), identity-stable per-block class
   Values (state::block_class_values + value_conv cache arms), class-attr
   writes on payload-less class Values synthesize an object-derived TypeObject
   payload (ap-run classes.rs attr_set), and the type-miss AttributeError
   dialect reports the registered dotted spec name (classes.rs type_miss_name +
   ce_objproto UserClass arm; CPython 3.14.7 probed: C-created types print the
   FULL dotted tp_name).
2. **gh #84 round-3 (THIS session, the flake killer)**: the differential pin
   (RUNS=20) failed intermittently mid-suite (runs 0-9 green, 10+ red):
   from_value's Type-token fallback (the path build-ext extensions actually
   take — apx_python.h maps PyType_FromSpec to apx_PyType_FromSpec, so
   spec_heaptype_map stays EMPTY and heaptype_block_for_spec always misses)
   intermittently answered to_value through the FOREIGN-type arm, minting a
   '<???>' throwaway clone; the C-face __entries__/member writes landed on the
   clone, the Python face read the real class Value. FIX (value_conv foreign
   arm + value_map::take_or_get_type_payload): before any foreign-type
   synthesis, a MINTED CeObject whose ob_type word is the PyType_Type cell
   resolves payload-exact — CePayload::Type{spec_index} => class_value_for_spec.
   Identity no longer depends on the type_tokens side registry.
   Verified: t5_entries_differential GREEN 3 consecutive suite invocations
   (60/20-run children, byte-exact vs CPython 3.14.7) — previously RED at
   runs 0-3 in 5 consecutive invocations.

## RED-first pin

tests/ce-examples/entries.c + entries_probe.py +
crates/ap-cli/tests/t5_entries_differential.rs: a C driver does the pybind
enum_base::init shape against a FromSpec type (attr("__entries") = dict(),
member attr write, dict read-back + len, __members__ miss dialect), then the
probe re-reads from Python (EO.__entries / EO.RED / EO.extra set-get).
Byte-exact stdout/stderr/rc vs CPython 3.14.7, 20 runs per invocation.
Pre-fix verified RED: `PY __entries FAIL 'type' object has no attribute
'__entries__'` + `GET __members__ FAILED: type object '<???>'`.

## The gate (torch chain): advanced PAST '__entries__', new wall named

- OLD stop (gh #84): `TORCH-FAIL AttributeError 'type' object has no
  attribute '__entries'` rc=0 — GONE on the leaf binary.
- NEW stop, 3/3 reproducible on the mtime-verified RELEASE binary
  (03:38 MST 2026-12-01): rc=138 SIGBUS inside
  `torch::onnx::initONNXBindings` -> `pybind11::enum_base::value()` ->
  `make_tuple` -> `PySequence_Tuple` -> our `seq_items`/`to_value`/
  `marker_for` format! memmove — KERN_PROTECTION inside mfm_alloc /
  String write_str = malloc-zone metadata corruption by an EARLIER ce-path
  write. lldb bt + .ips captured. The chain now survives enum_base::init
  (the __entries__ dict + member attrs land), the TensorProto_DataType
  enum class population runs ~306 pyfunc member conversions, and dies at
  the first big String format after the corruption. This is the gh #87
  class (fresh-layout ce dlopen corruption), AMPLIFIED: the same probes
  that flake ~30-50% on the base binary die ~80-100% on the enlarged leaf
  binary — same mfm_alloc signature.
- The chain advance is proven by APX_CE_TRACE: base stops at the
  AttributeError before any enum member conversion; leaf reaches ~306
  `to_value pyfunc_block` member conversions + a second `pytype_tp_new`
  mint before the SIGBUS.

## Gates (first-hand)

- t5_entries_differential 3x (1/0 each, 20 runs inside) — GREEN byte-exact.
- t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  t5_descfunc 2/0, t5_heaptype 1/0 — GREEN byte-exact on the leaf binary.
- build_ext_gate 8/0 (solo; 1 flake in one concurrent invocation — gh #87
  class, passes solo), tier_mode 3/0, stdlib_modules 52/0 (1 transient in
  one concurrent invocation, 52/0 on the two reruns).
- t5_release_chain_smoke: RED — expected: the chain now runs PAST the old
  named stop and dies at the NEW wall above. The smoke's contract
  (completes non-silently) is violated by the SIGBUS; this is the honest
  RED-first marker for the next leaf.
- Workspace gate (incremental dir, --no-fail-fast, 2026-12-01 03:5x MST):
  completes with EXACTLY 4 target failures, all accounted:
  (1) build_ext_gate — gh #87 corruption flake under the concurrent lane
      (8/0 solo twice this session);
  (2) hybrid_gate + (3) wasm_build_gate — the documented fresh-dir/
      helper-bin setup class (gh #87/#91), absent-helper-bin panics;
  (4) t5_release_chain_smoke — RED at the NEW named wall (the chain now
      advances past '__entries__' and dies at the gh #87-class SIGBUS
      during enum member registration). The remainder of the workspace
      (all ap-run/ap-ce/ap-obj/ap-gc suites, race-stress, tier seams,
      doc-tests) green first-hand.

## Classification of the next wall

- **STRUCTURAL (filed, gh #87 owns it)**: the malloc-zone corruption on the
  ce dlopen path. It fires on the BASE binary (4-7/20 on heaptype.c probes
  measured twice this session) and near-deterministically on the enlarged
  leaf binary; the torch chain and g10new/heaptype standalone probes die at
  mfm_alloc KERN_PROTECTION inside new_handle/from_value — i.e. the corrupting
  WRITE happens during import (PyInit-era fixed-offset block writes) and the
  crash surfaces at the next malloc. The hunt needs heap-poisoning
  (libgmalloc reproduces instantly: SIGSEGV in from_value String write under
  GuardMalloc) + an offset-by-offset audit of every fixed-offset writer
  (mint_funcrec_type_block 16-byte blocks vs 0x10+ writers, seed_heaptype_
  slot_family 0x128-0x158 writers on block_size+64 pads, tuple_of_one 48-byte
  blocks, PYHEAPTYPE_ALLOC_BYTES=0x4A8 vs the real PyHeapTypeObject=936).
- **LANDABLE next**: once gh #87 lands, the torch chain should reach the
  enum registration COMPLETION (the entries face + token identity are in
  place); the next named Python-level stop after that is unmeasured (the
  corruption currently masks everything past ~306 member conversions).

## Honest gaps

- The WIP's ce_bridge PyDict_Type cell-ctor arm + APX_CE_TRACE backtrace
  diagnostics were kept (reaching the dict() ctor face is measured on the
  torch chain path); rustfmt-cleaned.
- Diagnostic [t5dbg] patches added during the flake hunt were REVERTED
  before landing; only the payload-exact fix remains.
- The workspace gate fresh-dir protocol stays blocked by gh #87/#91
  (documented-excluded; the named differentials were run explicitly).

## Post-commit re-verify (main @ c0ed7462, CARGO_TARGET_DIR pinned)

NOTE the harness gotcha this session hit: `cargo test` without
CARGO_TARGET_DIR exported resolves suites' antipythony() to
`target/release/antipythony` (the config.toml target-dir redirect does
NOT set the env var) — a STALE binary that answered the OLD face. With
the env pinned to target-0304c (fresh 04:28 build):

- t5_entries_differential 1/0 GREEN (x2), t5_heaptype 1/0 GREEN
- t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0,
  t5_descfunc 2/0 — GREEN
- tier_mode 3/0, stdlib 52/0, build_ext_gate 8/0 (solo; 1 concurrent-
  lane flake, gh #87 class) — GREEN
- t5_release_chain_smoke RED at the new wall (see the gate section)

Issues: gh #84 commented (landing evidence), gh #87 commented
(amplification + suspect-write-site audit list), gh #93 FILED
(build-ext FromSpec extensions never get the block face — the header
macro maps PyType_FromSpec to the flat shim, so the token fallback is
the only identity; durable fix shape inside).
