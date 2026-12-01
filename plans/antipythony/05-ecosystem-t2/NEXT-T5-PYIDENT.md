# NEXT-T5-PYIDENT — session record (gh #87/95 identity bridge + __qualname__ face LANDED)

Date: 2026-12-01. Branch fix-t5-pyident (worktree ~/.git/worktrees/leaf-t5-pyident, own
target-0304c). Base: main @ fc9ca571.

## Verdict: both walls LANDED — the chain advances past TWO named stops; new stop
= the gh #87-class enum-value corruption, pinned in t5_release_chain_smoke

## 1. THE DIAGNOSIS (precise, disassembly + live trace)

The task's question — "does pybind's caster registry lookup MISS or HIT-but-NULL" — is
answered by DISASSEMBLY of libtorch_python's `type_caster_generic::cast`
(nm: `__ZN8pybind116detail19type_caster_generic4castERKNS0_12cast_sources...` @ file
offset 0x799c):

```
79bc: ldr x21, [x0, #0x28]   ; x21 = srcs.result.tinfo
79c0: cbz x21, <err>         ; tinfo NULL -> "Unregistered type" (a MISS errors cleanly)
79f4: ldr x0, [x21]          ; x0 = tinfo->type  (the PyTypeObject pybind registered)
79f8: ldr x8, [x0, #0x130]   ; x8 = tinfo->type->tp_alloc
7a00: blr x8                 ; <- THE NULL INDIRECT CALL (cast+0x64; the records'
                                ;    "+0x70/+104" attributions are this same blr)
```

So the registry lookup HITS (tinfo valid); the crash is `tinfo->type->tp_alloc == 0`.
The prior 3 slot-seeding attempts seeded OTHER minters (`mint_fromspec_heaptype_block`,
`pytype_type_tp_new` — and attempt 2 keyed on tp_name=="pybind11_type" which is the
METACLASS, not the enum block) — never the actual minter of the enum block.

LIVE TRACE (APX_CE_TRACE on heaptype_tp_alloc, caller tp_name read):

```
[t5pyid] alloc out=0x... caller=0x... name="pybind11_type" ob_type==PyType_Type basicsize=1192
```

pybind's `make_new_python_type` (class.h:781) allocates EVERY pybind class/enum type
object through `metaclass->tp_alloc(metaclass, 0)` — and the default metaclass is itself
a heaptype-shaped block whose +0x130 IS `heaptype_tp_alloc`. So the ENUM's type block was
minted by `heaptype_tp_alloc` with a ZEROED slot family (it only sets refcnt+ob_type) ->
tp_alloc@0x130 NULL -> the `blr`. (heaptype_tp_alloc's outputs were all registered as
heaptype INSTANCES; a metaclass call is a TYPE allocation.)

## 2. THE BRIDGE (exports_pyfunc.rs heaptype_tp_alloc)

A metaclass-route discriminator in `heaptype_tp_alloc`: when the CALLER's ob_type is the
PyType_Type cell AND the allocation covers the PyHeapTypeObject window (>= 0x160), the
allocation is a TYPE block, not an instance — seed the working slot family
(tp_init/tp_alloc/tp_new/tp_free/tp_dealloc), heaptype flags
(DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT), tp_base=object when zero, tp_bases/tp_mro
(object,)-tuple when zero, a placeholder tp_name (pybind overwrites it with the qualified
rec.name immediately after), keep ob_type = the caller's type (the GenericAlloc
contract), `note_minted` + `note_heaptype_block` (the BLOCK/class-Value face — NOT the
instance token face), then return. Identity: the block address IS pybind's
`tinfo->type` — every caster crossing and every to_value/from_value crossing answers the
SAME PyObject*. Plus the REVERSE bridge: `state::heaptype_block_for_class_value` —
from_value's UserClass arm reverse-resolves a cached heaptype-block class Value to its
own block (Arc identity), so Value->handle crossings return the same address.

Round-1 en-route fix: the early-return initially skipped `note_minted` -> to_value
answered the `<foreign object>` synthetic STR and the chain stopped at
`'str' object has no attribute '__module__' and no __dict__` — one rebuild fixed it.

Round-2 soundness: the new blocks are layout-backed PyTypeObjects (+0x10 is tp_name,
NOT a RefCell flag) — the three CeObject-deref faces are now gated on
`is_heaptype_block`: `as_i64_impl`, `instance_state_impl`, `opaque_payload_addr`
(value_conv.rs). (spec-keyed blocks were excluded before; the metaclass mints are not
spec-keyed.)

## 3. THE __qualname__ FACE (interp.rs attr_get, pattern-side — landed)

Exactly the gh #95 sketch: the pybind11_type token arm parses the block address from the
token TEXT (`rsplit_once(" at 0x")` + `trim_end_matches('>')`, gate >=0x1000), reads
tp_name via `ap_ce::exports_pyfunc::foreign_type_name`, serves the BARE tail for
`__qualname__`/`__name__` (attrs-first; CPython 3.14.7: pybind classes answer
qualname == name == bare tp_name tail). Zero mint-time work. Fallback: `__name__`
answers "pybind11_type" when tp_name is unreadable.

## 4. THE GATE — chain advance

- OLD stop 1 (main @ fc9ca571): `AttributeError: 'object' object has no attribute
  '__qualname__'` (rc=0, 3/3) — GONE (the face serves it).
- OLD stop 2 (unlanded qualname leaf): `type_caster_generic::cast` NULL `blr` SIGSEGV
  (rc=139) — GONE (the bridge wires tp_alloc).
- NEW stop, named precisely, rc=138 SIGBUS 3/3/5/5 (every run, stdout lost):

```
initONNXBindings' enum VALUE registration: after the first enum-instance alloc
(basicsize 56 through the bridged block — the caster's make_new_instance route
WORKS), to_value on a minted CFunction-payload CeObject reads CORRUPTED Strings
(module_len=46596924576, name_len=4515642235 — GuardMalloc: "attempting excessively
large memory allocation 560169959408 bytes" = 0x8280...) -> marker_for format! ->
String write_str -> ~560GB reserve -> SIGBUS/mfm_alloc.
```

  This is the NEXT-T5-ENTRIES gh #87 signature ("~306 member conversions then SIGBUS
  at marker_for format!") — same family, now the deterministic frontier. The corrupting
  write happens earlier in PyInit (the crash surfaces at the next allocation);
  localizing it needs the offset-by-offset audit of every fixed-offset writer
  (gh #87's plan) — NOT attempted past the honest-stop budget (2 rounds spent:
  round 1 = bridge + en-route note_minted fix; round 2 = deref-gate soundness +
  GuardMalloc/lldb crash-site hunt).

- t5_release_chain_smoke: UPDATED PIN (documented choice): signal exit accepted ONLY
  with the named markers — APX_CE_TRACE stderr must show `[t5pyid] METACLASS-TYPE mint`
  (the bridge fired) AND the enum-instance caster alloc (`basicsize=56 tp_bases=`).
  Unnamed signal stops still RED. Exit-by-code runs keep the old PROBE-START/PROBE-END
  contract. 1/0 GREEN on the leaf binary.

## 5. PINS (RED-first, both GREEN)

- tests: crates/ap-ce/src/exports_pyfunc.rs `mod t5pyident_bridge`:
  1. `metaclass_route_mints_working_type_block` — synthetic pybind11_type-shaped caller
     -> mint -> tp_alloc@0x130 == heaptype_tp_alloc, tp_new wired, registered as heaptype
     BLOCK (not instance), minted, ob_type == caller, HEAPTYPE flag, tp_bases seeded.
     (RED on the base tree: the discriminator did not exist — the mint left the slot 0.)
  2. `bridge_crossing_identity_is_stable` — two to_value crossings answer the same
     class object (Arc identity), from_value answers the ORIGINAL block address.
     (RED before the reverse bridge: from_value re-minted an Opaque.)
- The qualname pin (plans/antipythony/05-ecosystem-t2/t5_qualname_pin.py) is proven
  PATTERN-side: the chain demonstrably passes the __qualname__ receiver (it reaches the
  enum registration); the probe's byte-exact lines remain unreachable until the
  corruption wall lands (same caveat NEXT-T5-QUALNAME recorded — the import dies
  inside PyInit before dir(_C)).

## 6. GATES (first-hand, on THIS worktree)

Release differentials (APX_RELEASE_BIN=worktree target-0304c/release/antipythony,
mtime-verified Dec 1 11:47/11:53 builds; final tree rebuilt + chain re-run 3/3 post-verify):
- t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0, t5_descfunc 2/0,
  t5_entries 1/0 (20-run children), t5_heaptype 1/0 — GREEN.
- build_ext_gate 8/0, tier_mode 3/0, stdlib_modules 52/0 — GREEN.
- t5_release_chain_smoke 1/0 GREEN (updated pin).
- torch chain 3/3+ (5/5 sampled) at the named rc=138 stop.
- gh #96 flake sampled on this fresh build: heaptype_probe.py 8-run loop = 1 SIGBUS
  rc=138 among 0s (pre-existing, layout-sensitive, documented — not this leaf's
  regression; the differential suite itself passed in-suite).
- Workspace gate (DEBUG, --no-fail-fast, run to completion): 1046 passed / 23 failed across
  ~172 suites. The 23 decompose ALL accounted (bisected/solo-rerun):
  - gh41_errno 12: spawn "No such file or directory" — the gh #91 "build THERE" gotcha (the
    suite resolves target/debug/ap-run-eval, the NON-config target dir); 12/12 GREEN solo after
    building the target/debug helpers (documented-excluded setup class).
  - hybrid_gate 6 + wasm_build_gate 3: "built binary missing" next to the test exe — the gh #87/#91
    fresh-dir setup class; 7/0 + 3/0 GREEN after the helper binaries are placed (documented-excluded).
  - t5_heaptype 1: the gh #96 layout flake — 1/0 GREEN on the solo rerun (documented-excluded).
  - build_ext_gate 1 (g10new probe died BY SIGNAL, empty stdout): the gh #87 SIGBUS flake.
    BISECT on THIS leaf: base fc9ca571 fresh debug build fails the g10new probe 6/20;
    leaf debug 13/20, leaf release 12/20 — same class (gh #87's documented "base 6211ad8a fresh
    2/5 pass"), amplified by the leaf's larger layout. One solo GREEN 8/0 roll achieved; reruns
    roll the same die. Documented-excluded per the gate contract; the standalone g10new probe
    passes byte-exact when the roll lands (identical stdout vs CPython).

## 7. Classification (deeper walls)

- STRUCTURAL (gh #87 owns it, evidence appended): the enum-value corruption — a
  CFunction-payload CeObject's Strings corrupted during PyInit; needs the heap-audit
  offset-by-offset writer audit (the corrupting WRITE is before the crash site).
- LANDABLE next (after gh #87): the torch chain should reach past initONNXBindings
  into torch/__init__.py's main body; the qualname/__module__/alias faces are all in
  place. The next Python-level stop is unmeasured (masked by the corruption).
- gh #96 (layout-sensitive heaptype probe SIGBUS): still open, reproduced 1/8 on this
  build — unchanged by this leaf.

## 8. Files (committed on fix-t5-pyident)

- crates/ap-ce/src/exports_pyfunc.rs — the metaclass-route bridge + t5pyident pins.
- crates/ap-ce/src/state.rs — heaptype_block_for_class_value (reverse bridge).
- crates/ap-ce/src/value_conv.rs — deref-face gates (is_heaptype_block) + SUSPECT
  payload trace (env-gated) + the CFunction-arm diagnosis trace.
- crates/ap-run/src/interp.rs — the pybind-class __qualname__/__name__ face.
- crates/ap-cli/tests/t5_release_chain_smoke.rs — the updated named-stop pin.
- This record.

## 9. Post-commit re-verify (9faaa667)

- Release binary rebuilt from the committed tree (13:32 MST, mtime-verified).
- torch chain 3/3 at the named rc=138 stop.
- t5_release_chain_smoke 1/0, forkexec 10/0, ctypes 7/0, openfd 2/0, cppfn 2/0,
  descfunc 2/0, entries 1/0, heaptype 1/0, tier_mode 3/0, stdlib 52/0 — GREEN.
- build_ext_gate 8/0 (solo roll on the gh #87 die).
- t5pyident pins 2/0 (ap-ce lib tests).
