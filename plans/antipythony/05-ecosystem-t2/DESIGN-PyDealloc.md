# DESIGN-PyDealloc — a real dealloc path for the CeHandle refcount-emulation model

Leaf: T5 small-items 2, PART A. Answers the NEXT-T5-SMALL "DESIGN
REQUIRED" record for `_Py_Dealloc` (crates/ap-ce/src/exports_t5small.rs,
the S2-private-object-core section) against the actual handle layer
(crates/ap-ce/src/state.rs) and the GC registries (crates/ap-gc/src/
gcmod.rs). Verdict up front, then the design, then the phased sketch.

## 0. Verdict

**A real dealloc path is compatible with the tracing-GC model — but only
if "free" is split in two.** What torch needs from `_Py_Dealloc` is NOT
"give the memory back"; it is (a) run the destructor chain exactly once
and (b) make the pointer unusable so any later use is detectably wrong.
Both are deliverable at the handle layer without touching the GC's
ownership of runtime memory. What is NOT deliverable today is making the
handle count the runtime's ownership count — and the design below does
not try; it makes the handle count the *C-layer lease count*, which is
the only thing INCREF/DECREF semantics actually pin down.

So: the never-free memory model survives; the never-*finalize* handle
model does not. The chain-blocking conclusion from NEXT-T5-SMALL ("both
corruptions, real-free or no-op") is resolved by a third option neither
branch considered: **tombstone + detach, never free.**

## 1. Current model, restated precisely (what the design must respect)

- `CeObject { ob_refcnt: isize, ob_type, payload: RefCell<Option<CePayload>> }`
  (state.rs). `ob_refcnt` is an EMULATION: `ce_newref` bumps it,
  `ce_xdecref` decrements it but clamps at >0 and NEVER acts on 0.
- Handles are `Box::into_raw` and intentionally leaked (never freed).
- The runtime `Value` graph holds its own strong edges (`Gc<T>` clones
  inside payloads); the GC registry (gcmod.rs, fed by `gc_register` at
  Value mint) owns reclamation. `ob_refcnt == 0` today means NOTHING at
  the runtime layer.
- Immortal singletons carry `ob_refcnt == isize::MAX` (INCREF/DECREF
  never reach 0 — the CPython immortal contract).
- The weakref tier already introduced a *lifetime-coupling seam*:
  `transient_ce_note(handle_addr, target_addr)` +
  `TRANSIENT_CE_PAYLOADS` (gcmod.rs ~2007) — the collector treats
  transiently-fronted payloads as non-root edges. This is precedent:
  the runtime ALREADY listens to handle-layer facts; a dealloc entry
  point joins an existing family, it does not invent one.
- Weakref callbacks and finalizers already fire at GC sweep
  (sweep_weakrefs, finalized_addrs C-21 "never fire again") — driven by
  the COLLECTOR, not by any refcount.

## 2. The contract mismatch, stated exactly

torch's INCREF/DECREF expectation (Python C-API contract):
1. `Py_INCREF(o)` is proof-of-life: afterwards `o` cannot die.
2. `Py_DECREF(o)` hitting 0 synchronously runs `tp_dealloc`, which
   (a) runs `__del__`/weakref callbacks/GC-untrack, (b) frees memory,
   (c) makes `o` dangling.
3. After `_Py_Dealloc(o)`, the runtime has forgotten `o` exists.

Our model violates ONLY clause (2b/3): the destructor-chain-run and the
tombstone are both implementable; the memory release is the part the
tracing GC owns. And torch does not verify (2b) — it cannot observe
"memory freed" through the C API. It DOES rely on (2a, one-shot) and
(3, no-resurrection): THPVariable's teardown assumes that after its
PyObject refcount hits 0, no Python-visible object backs the pointer
again, and that its C++ side (at::Tensor release, storage free) ran.

## 3. The design: lease-count + tombstone + destructor chain

### 3.1 Per-handle lifetime record (the lease)

Add a second lifetime axis per handle. Layout stays `#[repr(C)]` with
`ob_refcnt` first; the record hangs off a side table, not the struct
(handles are address-keyed everywhere already — TRANSIENT_CE_PAYLOADS,
the payload-key pins):

```rust
// ap-ce, per-handle (address-keyed, process-global Mutex table)
pub struct HandleLife {
    pub dead: bool,            // tombstone bit (every accessor checks)
    pub dtor: Option<DtorFn>,  // registered tp_dealloc-equivalent
    pub fired: bool,           // C-21 discipline: destructor ran once
}
```

- `new_handle` inserts the row (dead=false, fired=false, dtor=None).
- Immortal-minted handles (isize::MAX) get NO row — DECREF on an
  immortal can never reach 0 and the accessor short-circuits first.
  This preserves the `_Py_NoneStruct` forwarding contract exactly.
- Row is removed ONLY by process teardown (never-free identity holds
  for the table; rows are small, and the count is bounded by live C
  handles, same bound class as the existing registries).

### 3.2 The decrement entry point: `apx_ce_decref_live`

Today `ce_xdecref` clamps and does nothing at the floor. The design
gives the ZERO crossing one owner:

```rust
pub fn ce_xdecref(h) {                    // changed: zero crossing acts
    if immortal(h) { return; }
    if *refcnt(h) > 0 { dec(h); }
    if *refcnt(h) == 0 { ce_dealloc(h); } // the _Py_Dealloc body
}

pub fn ce_dealloc(h) {                    // = _Py_Dealloc(o)
    let Some(life) = life_of(h) else { tombstone_immortal_violation(h); return; };
    if life.fired { return; }             // C-21: once only
    // 1. tombstone FIRST (re-entrancy: __del__ can touch the object;
    //    CPython allows it, and every accessor must reject it already)
    life.dead = true;
    // 2. drop the payload Option -> releases Gc<T> strong clones, which
    //    is the runtime-side ownership hand-back (see 3.3)
    (*h).payload.borrow_mut().take();
    // 3. run the registered destructor chain:
    //    a. capsule destructor seam (capsule_ctx) if payload was capsule
    //    b. runtime __del__ + weakref callbacks: dispatched through the
    //       EXISTING seam pattern (a DeallocOp{target} over the
    //       WeakrefFn/CapsuleFn-style OnceLock entry) so ap-run can run
    //       finalizer/weakref-callback user code on the interpreter
    //       thread with the same contention discipline as gc sweep
    //    c. life.fired = true
    // 4. The Box is NOT freed (never-free). dead=true is the contract.
}
```

Accessor tombstone checks: `payload_of`, `to_value`, `value_of_ce`,
`opaque_object_impl`, `refcnt` — every deref of a handle passes through
a helper in state.rs already (issue #27 forced this shape), so a single
`assert_alive(h)` (returning null / raising SystemError "dealloc'd
object") covers the surface. A use-after-dealloc becomes a LOUD
SystemError instead of silent corruption — strictly better than CPython,
where it is UB.

### 3.3 The GC-registry interplay: handle death ≠ runtime death

The critical honesty point: after `_Py_Dealloc(o)`, the RUNTIME may
still hold the Value (a module global, a container, the registry).
That is CORRECT under the lease model — CPython's clause (3) is about
the C handle, not about whether equivalent state exists elsewhere. What
must actually happen:

- Opaque payloads hold `Gc<T>` clones = strong runtime edges. Taking
  the payload (`payload.take()` in ce_dealloc) drops the clone, so a
  handle being the LAST owner genuinely unregisters the object at the
  next collect. This is the existing `note_transient_payload`
  machinery inverted: instead of approximating "the borrow is weak",
  the deallocation is the precise, synchronous statement "this edge is
  gone". The TRANSIENT_CE_PAYLOADS skip-safe approximation stays for
  borrowed handles; leased handles stop needing it.
- Weakrefs TO the runtime Value stay collector-driven (unchanged): a
  weakref to the runtime object remains alive if the runtime still owns
  it, even though the C handle died. Divergence from CPython (where
  dealloc implies weakref death) — recorded, and only observable if C
  code deallocs a handle while Python still holds the object, which the
  lease model declares MEANINGFUL (C said "I'm done"; Python said "I'm
  not").
- Tombstoned handle rows keep the address so a re-mint can never alias
  a dead handle: `new_handle` must never recycle a tombstoned address.
  Since we never free the Box, addresses are unique by construction —
  the tombstone table is the only place "dead at this address" lives.

### 3.4 The cross-layer lifetime contract (torch specifically)

torch THPVariable wraps an at::Tensor and a PyObject side. The contract
this design gives torch:

1. **INCREF = lease extension.** `ce_newref` continues to bump; a live
   lease makes `ce_dealloc` unreachable. Unchanged behavior.
2. **DECREF-to-zero = synchronous, one-shot teardown.** The THPVariable
   dtor runs inside `ce_dealloc` step 3 (its own code) — tensor storage
   release happens exactly when CPython would do it. This is what torch
   actually needs (memory-allocator determinism for its caching
   allocator; closures over tensors firing once).
3. **Post-dealloc = loud rejection.** Any later use is a SystemError,
   not resurrection, not UB.
4. **The runtime keeps what Python keeps.** A tensor still referenced
   from Python code stays alive at the Value layer regardless of C-side
   refcounts. torch's Python-visible semantics (a tensor held in a list
   survives the C++ handle dying) are PRESERVED — this direction is
   broken in CPython-with-refcount-aliasing bugs and works here.

The one genuine semantic gap: CPython's tp_dealloc typically IS the
runtime's object death; ours is the C lease death. Extension code that
(incorrectly, per the API contract) relies on "no Python references
exist after dealloc" observes divergence. torch does not do this — its
runtime-side ownership is bookkept through THPVariable/the interpreter,
exactly the split the lease model encodes.

### 3.5 What breaks if the runtime never actually frees (the honest cost)

- Memory: tombstoned CeObjects leak by design (never-free). Bounded by
  C-handle churn: each torch tensor creation/destruction leaks one
  ~48-byte box + a HandleLife row (~64B). At torch-training churn
  (10^5–10^6 tensors/min) this is ~10–60 MB/min LEAKED versus CPython.
  That is a real cost, quantified: it makes the never-free dealloc path
  a VIABLE BRIDGE (torch import, inference probes, small training
  runs) but not the steady state. The steady state is phase 3 below.
- Semantics: none observed by correct extension code (see 3.4).
- C-21-style safety: the `fired` bit makes double-dealloc (a torch bug
  class) a no-op instead of double-firing destructors.

## 4. Phased sketch

**Phase 1 — refcount-tracked handles for a narrow class (bounded first
step; LANDED by this leaf):**
Lease tracking + tombstone + destructor chain implemented as an
OPT-IN route: `state::new_leased_handle(kind, payload, dtor)` +
`state::ce_dealloc` + the zero-crossing in `state::ce_xdecref` (only
leased handles act at 0; plain mints and immortals keep the historical
never-acts behavior, so no landed band changes semantics). Unit gates:
`crates/ap-ce/tests/ce_pydealloc_units.rs` (6 gates: zero-crossing
fires-once-and-tombstones, plain handles inert, immortal
short-circuit, dtor-free tombstone, payload take, per-handle lease
independence). NOT yet adopted by any export: capsules are the first
candidate, but their destructors ALREADY fire at GC sweep through
gcsupport's bridge_del (FINALIZED_ADDRS-guarded) — wiring the lease for
capsules needs a single coordinated `fired` bit across both firing
paths (a real phase-1.5 step, recorded; forcing it now risks
double-fire). No symbol exported; the chain stays honestly parked at
`_Py_Dealloc`.

**Phase 2 — export `_Py_Dealloc`** once phase 1 gates are green:
the symbol is a thin `#[no_mangle]` over `ce_dealloc`. Chain advance:
torch's THPVariable teardown paths (tensor `__del__`, Storage dtor,
weakref-heavy modules) become reachable; the abort moves to the next
unexported symbol in the load order.

**Phase 3 — the steady state (filed, NOT this campaign):** real
memory release for tombstoned handles via a quarantine list the major
GC drains (free the Box + remove the HandleLife row when no registry
edge remains). This is where "what breaks if we never free" ends: the
quarantine converts the 10–60 MB/min bridge leak into collector-paced
reclamation. Requires the GC to know the C side freed the LAST strong
payload edge — which phase 1's `payload.take()` already reports.

**Phase 4 — tp_dealloc slot chain for FromSpec types (filed):** slots
registered through `PyType_FromSpec` get a dealloc slot dispatched in
ce_dealloc step 3b. Needed for real PyTypeObject-shaped extensions;
torch needs only phase 2.

## 5. torch consumers that exercise each phase

| phase | torch consumer | what it proves |
|---|---|---|
| 1 | (no torch; unit gates) | the zero-crossing machinery is sound in isolation |
| 2 | `import torch` load order past `_Py_Dealloc`; then any `torch.nn.Module` construct/destruct cycle | THPVariable teardown runs; caching-allocator churn begins |
| 2 | `torch.Tensor` python-object lifetimes under GC pressure | lease death vs Value death diverge benignly |
| 3 | sustained training-loop probe (tensor churn ×10^6) | the bridge leak plateaus under quarantine drain |
| 4 | custom C-extension autograd functions (pybind11 types) | tp_dealloc slot chain |

## 6. Compatibility with locked decisions

- "Tracing GC owns memory" — preserved verbatim: ce_dealloc never frees
  the Box; only the payload Gc-clone drop changes GC-visible edges,
  through the existing registries.
- Immortal singletons — untouched (no HandleLife row, isize::MAX
  short-circuit before any zero test).
- Worker serialization / no-GIL — HandleLife rows live behind the same
  Mutex discipline as slot_registry(); the zero-crossing runs on the
  thread doing the DECREF (the interpreter thread under the C-API
  contract); destructor user code re-enters through the seam pattern
  the weakref tier already uses, which handles re-entrancy the same way
  sweep does (defer + swap).
- C-21 (finalizers fire once) — inherited as the `fired` bit.
- Byte-exactness gate — phases are gated by unit differentials against
  CPython 3.14 destructor-order semantics (capsule dtor at DECREF-zero,
  weakref callback at DECREF-zero), the dual-compile t5 pattern.

## 7. Why the honest-stop alternative was rejected

Redirecting the chain to the non-gating bulk (S1-wrapper/token + S2
tiers) would leave `_Py_Dealloc` as a PERMANENT wall: unlike the other
130 remaining symbols, no alias or token can stand in for it — every
path past it in torch's load order runs object teardown. The lease +
tombstone design shows the wall is passable without abandoning the GC
model, so the redirect is unnecessary; the design instead makes the
S1/S2 bulk work COMPOUND (each export advances the chain only until the
next real-semantics symbol, of which _Py_Dealloc is the first).

## 8. Recommendation for this leaf

Implement phase 1 (the bounded first step: HandleLife table +
zero-crossing in ce_xdecref + tombstone checks + unit gates, capsules
as the first destructor-backed kind). Do NOT export `_Py_Dealloc` this
leaf — that is phase 2 and needs its own gate cycle (nm check, dual-
compile dealloc-order differential vs CPython). The chain stays parked
at `_Py_Dealloc` (honest, recorded), with the design showing exactly
what phase 2 needs.

## 9. What this leaf actually landed (status)

- DESIGN doc: this file.
- Phase 1 code: `state.rs` lease table (`HandleLife`, `new_leased_handle`,
  `ce_dealloc`, `handle_is_dead`) + the `ce_xdecref` zero-crossing
  (opt-in only). Unit gates: `ce_pydealloc_units.rs` 6/6 GREEN.
- Phase-1.5 coordination requirement recorded (§4): capsule dtor firing
  currently lives at GC sweep (gcsupport bridge_del); the lease path
  needs the shared fired bit before capsule adoption.
- PART B finding: against the CURRENT main binary the entire torch
  345-name C-API demand is covered except `_Py_Dealloc` itself — the
  R11 remaining-130 capture was stale (T-only nm dialect); 129 of those
  130 are already exported. Nothing further was landable; chain stop
  `__Py_Dealloc` re-measured 3/3 deterministic.
  Machine-readable: `tests/t5-probe/torch_r12_remaining_after_small2.json`.
