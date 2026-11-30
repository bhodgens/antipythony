# NEXT-T5-REPRDEF — gh #56 successor: the +568 repr(default-arg) SIGBUS family;
# the torch import chain now COMPLETES (rc=0 3/3) past initialize_generic, the
# pybind internals init, and the full initONNXBindings def walk

Leaf `fix-t5-reprdef` (worktree `~/.git/worktrees/leaf-t5-reprdef`, base main
@ 52a62d8b). Commits: `0dc2937d` (the faces + registries),
`16e1685b` (the pins).

## The prior-leaf stop, root-caused (instrumented + crash-report decoded)

The NEXT-T5-PYFUNC diagnosis ("a stale plain CFunction token mint site or a
block arm ordering issue") was WRONG in mechanism, right in class. Method
(lldb batch hangs on this chain — APX_CE_TRACE stderr prints + macOS
CrashReports `.ips` files, both first-hand):

1. **The +568 SIGBUS is not our token at all.** Instrumented to_value showed
   the repr'd objects arriving through `PyObject_Repr` are REAL FOREIGN
   objects: (a) live CPython-layout PyTypeObjects (ob_type = our PyType_Type
   layout cell, ob_refcnt = the 3.12+ immortal-shared `0x5000_0c0000000`
   encoding — word-identical to CPython 3.14.7 probed via ctypes), (b)
   unminted heap pointers. The plain-token path borrowed their +0x10/+0x18
   as a RefCell flag + CFunction payload → marker_for formatted garbage
   Strings (empty len=0 Strings whose ptr words were foreign fields). There
   are ZERO stale mint sites — the only CePayload::CFunction constructor is
   mint_layout_pycfunc, fully populated; the gap was the CONSUMER (to_value
   assuming every pointer is our CeObject).
2. **Deeper stop (round 2, the .ips decode):** past the repr walk, pybind's
   internals init — `make_static_property_type` (+64), under
   `initialize_generic` — loads `[PyType_Type + 0x130]` (the 3.14 arm64
   tp_new slot, live-probed non-null on CPython 3.14.7) and `blr x8` on our
   ZERO cell → SIGSEGV at pc=0 (crash report
   antipythony-*.ips: frame0 `0x0`, frame1 `make_static_property_type +64`,
   under `generate_function_signature` → `initialize_generic +992` ←
   `torch::onnx::initONNXBindings` ← `initModule +596` ← our dlopen exec).

## Landed

1. **The minted-handle registry** (`state.rs`): `note_minted`/`is_minted`
   over every mint route — new_handle (both alloc paths), immortal, and the
   pyfunc/str/module block faces (BOTH the block address and the
   co-allocated CeObject — the pyfunc round-trip unit caught the block
   address missing, RED→GREEN en route).
2. **The membership gate** (`value_conv.rs` to_value): an unminted pointer
   answers the synthetic `<foreign object at 0x…>` Str token — never a
   payload borrow. This kills the whole garbage-class family at the root.
3. **The foreign-PyTypeObject face**: ob_type == the PyType_Type cell → a
   UserClass Value from tp_name (plausibility-gated, bounded 1K C-string
   scan); repr renders `<class 'name'>` CPython-exact.
4. **The heaptype-block face**: blocks from the new allocator restore a
   setattr-able UserClass (pybind internals step 2 does
   `PyObject_SetAttrString(type, "__module__", …)` on the allocated type).
5. **The PyType_Type tp_new slot** (`exports_typelayout.rs`): +0x130 now
   carries a real allocator — 0x4A8-byte zeroed PyHeapTypeObject-sized
   block, immortal-shared refcnt (pybind's 32-bit immortality check skips
   its INCREF/DECREF pokes), ob_type = the metatype cell, tp_name leaked
   static, tp_basicsize = full block, HEAPTYPE tp_flags seed (pybind
   rewrites the slots right after the alloc; `PyType_Ready` (our no-op
   returning 0) and `PyObject_SetAttrString` complete the internals init).

## THE GATE

- OLD stop: `initialize_generic +568` SIGBUS rc=138 3/3 (reproduced
  first-hand on a mtime-verified binary at session start).
- Advance: **the torch import chain COMPLETES — rc=0 3/3** on the final
  release binary (mtime 21:01 MST 2026-11-29). Past +3488, past +568, past
  make_static_property_type, past initONNXBindings' full def walk, past
  initModule; `import torch` finishes and the probe prints
  `TORCH-FAIL TypeError open() argument must be str, not int` — a
  PYTHON-LEVEL stop (our `open()` builtin rejecting an int argument in
  torch's import chain), NOT a crash. Rounds used: 2 (round 1 = the
  to_value faces; round 2 = the tp_new slot) — the honest-stop ceiling.

## Gates (first-hand, mtime-verified binary before every run)

- `cargo test -p ap-ce`: 95 passed / 0 failed (13 suites) incl. the new
  ce_t5reprdef_units 4/4 (RED-first: the slot pin REDed pre-fix as the
  crash itself; the membership pin REDed as the synthetic class).
- `cargo test -p ap-run`: 266 passed / 0 failed (25 suites; helper bins
  DEBUG+RELEASE pre-built per the GOTCHA — the first run's 12 failures
  were the documented stale-bin class, not code).
- Prior differentials byte-exact: t5_ctypes 7/0, build_ext geom 5/0,
  tier_seam 3/0.

## Classification of the new stop + remainder

- `TypeError open() argument must be str, not int` — **landable** (builtin
  open surface work, no crash, no C-ABI machinery).
- Filed as issues (see the gh links in the leaf comments): open()-with-int
  TypeError; the heaptype blocks are allocation-only (PyType_Ready no-op) —
  real heap-type machinery (tp_dict, MRO, getset dispatch on
  pybind11_static_property) is the next structural band if any consumer
  invokes static_property descriptors.

## Honest gaps

- The membership registry is a Mutex<HashSet> insert per mint — measured
  only by the suites passing, not perf-benched; if the CE-boundary hot path
  regresses, shard or switch to an address-range map.
- UNMINTED synthetics answer `<foreign object at 0x…>` — plausible for
  pybind's signature cast, not byte-exact vs CPython's repr of those
  objects (they'd be torch types/classes with real reprs). CPython-exact
  foreign reprs = follow-up band.
- lldb batch mode hangs on this chain (re-confirmed); diagnosis must use
  APX_CE_TRACE + stderr prints + CrashReports .ips (the .ips route is NEW
  this leaf and is the fastest decoder — frame + offset + image).
