# NEXT-T5-POISON — session record (gh #100 corrupting WRITE found + fixed;
# torch chain PAST initONNXBindings enum VALUE registration 3/3; new stop =
# #182 THPGenerator_initDefaultGenerator tp_alloc NULL)

Date: 2026-12-01. Branch fix-t5-poison (worktree ~/.git/worktrees/leaf-t5-poison,
own CARGO_TARGET_DIR target-t5poison). Base: main @ 2c5286da.

## Verdict: the gh #100 corruption wall is LANDED. Rounds: 2 (budget consumed).

## 1. THE CORRUPTING WRITE (measured, not inferred)

Repro instant on the leaf release binary: `APX_CE_TRACE=1 antipythony run
/tmp/t5_torch2.py` rc=138 3/3; gmalloc faults AT the marker_for reserve.
lldb bt: marker_for <- to_value(CFunction payload, corrupted Strings) <-
seq_items <- PySequence_Tuple <- pybind tuple::tuple(object&&) <-
make_tuple <- enum_base::value <- initONNXBindings.

READ THE PYBIND HEADERS (torch 2.13 ships them): `pybind11::make_tuple`
(cast.h:1936) does

    tuple result(size);                       // OUR PyTuple_New export
    PyTuple_SET_ITEM(result.ptr(), i, ...)    // A MACRO

`PyTuple_SET_ITEM` writes items[i] at the CPython FIXED offset
(ob_item = +0x18 + 8i) DIRECTLY into the handle memory. Our old tuple face was
a plain CeObject mint (payload RwLock at +0x10.., 168 bytes): the macro write
landed INSIDE the payload region — the enum VALUE entry tuples corrupted the
CFunction payload Strings of the neighborhood -> to_value -> format! -> ~560GB
reserve (GuardMalloc: "excessively large allocation 560635789296 bytes" =
0x82... a heap pointer consumed as a length).

The gh #87/#100 "write during import, crash at the next allocation" family is
THIS: foreign fixed-offset macro writes onto CeObject mints that do not carry
the CPython layout.

Second face (same class): a type token / no-spec class token handed to pybind
as `rec.metaclass` (make_new_python_type+932: `ldr x8,[x0,#0x130]; blr x8`)
walks +0x130 off a 168B/0xc0 mint => pc=0 (initPlacementBindings).

## 2. THE FIXES (commits 1b7b95de + 8791277b)

1. PyTuple_New -> mint_layout_tuple_sized: a CPython-layout tuple BLOCK
   (ob_refcnt/ob_type=PyTuple cell/ob_size@0x10/ob_item slots@0x18..,
   CeObject payload co-allocated AFTER the slots; `is_pytuple_block`
   registry-exact). Macro SET_ITEM writes land in real slots.
   PyTuple_SetItem writes the SLOT ONLY (no payload lock — see the hang
   below); GetItem/Size/to_value read slots.
2. tuple_payload_handles(h): the unified tuple-read face for ap-run —
   runtime_pycall and tuple_arg_values payload.borrow()ed the args handle
   DIRECTLY; on a block base that locks the ob_size word AS an RwLock state
   (= 1 = permanently contended): the descfunc mint_call probe hung 240s
   (measured live: runtime_pycall -> RwLock::lock_contended). Both sites now
   route through the face.
3. Type-token mints (spec route) AND no-spec class Values (e.g. a metaclass
   object arriving through py::metaclass(handle)) mint FULL
   PyTypeObject-shaped blocks (ht_off::BLOCK_BYTES+64) with tp_name/tp_flags/
   tp_base/tp_bases/tp_mro + the working alloc/init/new/free family.
   No-spec identity: one block per class Arc address (class_token_blocks).
4. heaptype_tp_alloc: a caller whose ob_type is the PyType_Type cell (a TYPE
   allocation) gets max(total, BLOCK_BYTES+64) — pybind's tp_basicsize is
   often 0 at alloc time and it pokes +0xa8..+0x358 immediately (the
   all_type_info_populate NULL-tp_bases fault was one downstream face).
5. PyBaseObject_Type cell carries +0x130/+0x138 (the Ready donor for torch
   static types).
6. ce_objproto attr-miss: instance tokens answer __qualname__/__name__ with
   the type name (typing.py walks __qualname__ on pybind enum instances).

En-route: the SUSPECT-arm dump in value_conv (env-gated) now prints handle
words + registry membership + mint origin (note_minted_tag map) — kept, it is
the gh #87-family hunt instrument.

## 3. THE GATE — chain advance

- OLD stop: initONNXBindings enum VALUE registration rc=138 SIGBUS 5/5 —
  GONE (0 SUSPECT hits in any trace; the enum classes + ~3455 methods
  register cleanly through initPlacementBindings/_functionalization/
  _BatchNormBackend).
- NEW stop, named precisely (filed as gh #182), rc=139 3/3 deterministic:

      THPGenerator_initDefaultGenerator(at::Generator const&) + 40
        x0 = THPGeneratorClass (libtorch __DATA static, _MergedGlobals+64)
        x8 = [x0+0x130] == 0  => blr NULL => pc=0, address=0x0
      called from initModule + 4272

  A torch STATIC type whose tp_alloc is still NULL when initModule allocates
  the default generator (its PyType_Ready has not run / did not donate).
  NOT attempted past the honest-stop budget. Classification: LANDABLE (a
  donate-the-family-to-static-types face at dlopen-finish, or order the Ready
  call; everything else in initModule up to that point already works).

## 4. PINS (tests/ce pin file, RED-first)

crates/ap-ce/tests/t5poison_units.rs 4/0:
- pytuple_new_mints_cpython_layout_block (ob_type/ob_size + the
  SET_ITEM-macro write at +0x18/+0x20 visible via PyTuple_GetItem/Size);
- pytuple_block_to_value_reads_slots;
- type_token_block_spans_the_cpython_slot_window (+0x130 tp_alloc non-null,
  +0x150 bases, HEAPTYPE flag);
- no_spec_class_block_is_full_type_object (+0x130 wired + Arc identity).
Gating RED evidence: the plain-run repro itself (rc=138 3/3 on main @2c5286da).

## 5. GATES (first-hand, this worktree, release binary mtime-verified
Dec 1 20:33)

- differentials (solo runs): t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0,
  t5_cppfn 2/0, t5_descfunc 2/0 (the deadlock regression, fixed), t5_heaptype
  1/0, t5_entries 1/0, tier_mode 3/0, stdlib_modules 52/0, build_ext_gate 8/0,
  hybrid_gate 7/0 (after the documented helper-binary build), wasm_build_gate
  3/0, t5_release_chain_smoke 1/0, t5poison_units 4/0.
- torch chain 3/3 at the named new stop (trace tail = meth 3735
  _select_batch_norm_backend each run; lldb names THPGenerator+40).
- workspace cargo test --workspace --no-fail-fast (fresh DEBUG target dir):
  1080 passed / 10 failed, ALL accounted: hybrid_gate 6 + wasm_build_gate 3 =
  the gh #91 helper-binary setup class (GREEN solo after building ap-host/
  ap-aot-crt/ap-aot-crt-hybrid debug helpers); t5_entries 1 = parallel
  interleave stdout-order flake (GREEN 3x solo); t5_descfunc 1 = the
  pre-fix deadlock (the regression this leaf then fixed; GREEN solo).

## 6. GOTCHas for the next leaf

- The tuple BLOCK face changes PyTuple_New SEMANTICS slightly: ob_size is the
  DECLARED n (slots uninitialized/padded-none) at mint time; foreign SET_ITEM
  macros fill them. Any direct payload.borrow() on a TUPLE handle anywhere in
  ap-run must go through tuple_payload_handles — grep before adding new ones.
- PyTuple_SetItem on the block face is SLOT-ONLY by design (the payload Vec is
  the mint snapshot; a borrow_mut inside a foreign C call deadlocks).
- The commit-msg hook requires the [unsafe-ok: ...] tag ON ONE LINE (grep is
  line-based; a multi-line tag fails the gate).

## 7. Files (committed on fix-t5-poison)

- crates/ap-ce/src/exports_pyfunc.rs — tuple block face + type-token/no-spec
  full blocks + tuple_payload_handles + diagnostic mint-origin tags.
- crates/ap-ce/src/exports.rs — PyTuple_New/Size/SetItem/GetItem block faces,
  type_name_of gate, PySequence unchanged.
- crates/ap-ce/src/state.rs — Type-token mint routed to mint_type_token_block,
  no-spec class arm routed to mint_type_token_block_no_spec, refcnt faces gate
  is_pytuple_block.
- crates/ap-ce/src/value_conv.rs — to_value tuple-block arm + deref gates +
  SUSPECT dump (words/registries/mint origin).
- crates/ap-ce/src/exports_typelayout.rs — PyBaseObject_Type donor slots.
- crates/ap-run/src/ce_bridge.rs — tuple_payload_handles routing (2 sites).
- crates/ap-run/src/ce_objproto.rs — instance __qualname__/__name__ face.
- crates/ap-ce/tests/t5poison_units.rs — the 4 pins.
- gh #182 filed (the new stop); gh #100 commented with the gate outcome.
