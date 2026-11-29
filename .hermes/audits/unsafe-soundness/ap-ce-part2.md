# ap-ce chunk 2 of 3 — unsafe soundness audit (156 sites)

Scope: `crates/ap-ce/src/{exports_errtb, exports_long_gc, exports_method_mem, exports_objproto, exports_pydantic}.rs`.
READ-ONLY audit. No cargo run; verified against the ap-run installer side (ce_bridge.rs) and the 02.09/02.10 no-GIL + parallel-scheduler architecture.

## Governing finding (affects many sites)

The dominant claim in this chunk — `the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim)` — is **asserted, not enforced**.

Evidence: (1) `ap-obj/markers.rs:39` says the RefCell/Mutex interiors are 'sound under the no-GIL worker-serialization protocol (02.09a P4/P5 staged markers)' — a claim with no named enforcement mechanism. (2) 02.09b P7 deleted the GIL (`threading.rs:58` 'THE GIL IS GONE'; the GIL-era lock-serialization comments are marked retired). (3) 02.10 2b/2c replaced the per-Thread OS spawn with a **parallel** M:N scheduler: `threading.rs:906 thread_start -> scheduler::submit_task`; pool P = `APX_GOMAXPROCS | available_parallelism` (scheduler.rs:445-455); `run_slice` is a bare `fiber.resume` with no global exec lock (scheduler.rs:635); and the T121 fix removed the three process-global per-statement Mutexes that formerly serialized all workers (interp.rs:1087-1117). So two Python threads CAN run CE-dispatch code (and thus `&*handle` + `payload.borrow()`) concurrently on two OS worker threads.

The RefCell borrow is sound ONLY IF overlapping borrows on the SAME handle cannot occur. I found `payload.borrow_mut()` DOES exist in ap-ce (`exports.rs:314/359/387/428/653`, `exports_containers.rs:130/945/1023/1051/1087`, `exports_pydantic.rs:973`), so a concurrent read (`.borrow()`) vs write (`.borrow_mut()`) on a shared handle would abort. That property is not proven anywhere -> every direct payload-deref site in this chunk is NEEDS-PROOF. The pointer-validity half of each claim IS demonstrable (handles are `Box::into_raw`, never freed, `state.rs:156`/`148`).

## Sites

### crates/ap-ce/src/exports_errtb.rs:515 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*v_h` deref + `payload.borrow()` in PyErr_NormalizeException body; pointer validity demonstrable (handles Box::into_raw, never freed, state.rs:156/148) but RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:545 [externC-decl]
claim: NONE (no // SAFETY comment at the site)
check: `let o = &*v;` + `o.payload.borrow()` in PyErr_SetObject body (line 553-554) — a raw deref + RefCell borrow with NO // SAFETY comment at the site (undocumented claim); soundness rests on the unproven worker-serialization protocol (see global finding).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:573 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyErr_GetRaisedException: no raw deref; delegates to errtb_take + state::from_value + runtime_ctx::make_exception_instance (all safe).
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:594 [externC-decl]
claim: NONE (no // SAFETY comment at the site)
check: `let o = &*v;` + `o.payload.borrow()` in PyErr_SetRaisedException body (line 600-601) — raw deref + RefCell borrow with NO // SAFETY comment (undocumented claim); soundness rests on the unproven worker-serialization protocol.
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:623 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyErr_NewException decl: forwards to new_exception_impl (C-string contract documented at its own site); no direct raw deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:634 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyErr_NewExceptionWithDoc decl: forwards to new_exception_impl; doc null-handled.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:645 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: new_exception_impl: `CStr::from_ptr(name/doc)` reads caller-supplied NUL-terminated C strings per the documented PyErr_NewException contract (name null-checked; doc null-handled); newexc fn-pointer ABI matched.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:673 [block]
claim: SAFETY: name is NULL (handled) or a caller-supplied NUL-terminated C string per the
check: newexc `(f)(n.as_ptr(),b.as_ptr(),d.as_ptr())`: f is ap-run's installed runtime_new_exception (ce_bridge.rs:720, installed at ce_bridge.rs:91 via OnceLock first-wins); signature matches NewExcFn; CStrings valid. ABI verified.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:741 [externC-decl]
claim: SAFETY: f is the newexc fn ap-run installed (NewExcFn ABI); the three
check: PyFrame_GetCode: delegates to frame_index_of + frame_rows + code_handle_for (the frame_index_of borrow is its own audited site 1083); no direct deref in this body.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:754 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrame_GetBack: delegates to frame_index_of + frame_handle_for; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:767 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrame_GetLocals: delegates to frame_dict_attr (opaque_object -> runtime_ctx::frame_attr); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:772 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrame_GetGlobals: delegates to frame_dict_attr; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:777 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrame_GetBuiltins: delegates to frame_dict_attr; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:801 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrame_GetGenerator: returns null (documented S1 no-op).
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:808 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrame_GetLasti: returns -1 (statement granularity documented).
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:814 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:822 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:839 [externC-decl]
claim: SAFETY: h is non-null (checked above) and a live minted ce handle // borrow is short (worker-serialization protocol, the markers.rs claim).
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:861 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:885 [externC-decl]
claim: SAFETY: h is non-null (checked above) and a live minted ce handle // borrow is short (worker-serialization protocol, the markers.rs claim).
check: PyFrame_GetVarString decl: mints a Str handle, forwards to PyFrame_GetVar; the unsafe block at 894 is a forward to the audited fn.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:894 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: `unsafe { PyFrame_GetVar(frame, name_h) }`: forwarding a safe call to the audited C-ABI helper; name_h freshly minted; caller frame handle valid per PyFrame_GetVar's contract.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:901 [externC-decl]
claim: SAFETY: forwarding to PyFrame_GetVar; name_h is a freshly minted Str
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:909 [block]
claim: SAFETY: forwarding to PyFrame_GetVar; name_h is a freshly minted Str
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:932 [externC-decl]
claim: SAFETY: h is non-null (checked above) and a live minted ce handle // borrow is short (worker-serialization protocol, the markers.rs claim).
check: PyCode_GetCode: delegates to code_attr_handle (its deref is own site 953/961); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:937 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyCode_GetVarnames: delegates to code_attr_handle; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:942 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyCode_GetCellvars: delegates to code_attr_handle; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:947 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyCode_GetFreevars: delegates to code_attr_handle; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:953 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:961 [block]
claim: SAFETY: callers pass co as a live minted ce handle (or null, handled below); the inner // derefs keep to that contract and short payload borrows (worker-serialization protocol).
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:984 [externC-decl]
claim: SAFETY: callers pass co as a live minted ce handle (or null, handled below); the inner // derefs keep to that contract and short payload borrows (worker-serialization protocol). SAFETY: h is non-null (checked above) and a live minted ce handle // borrow is short (worker-serialization protocol, the markers.rs claim).
check: PyCode_NewEmpty: null-checks filename/funcname; delegates to runtime_ctx::make_code_value; no raw deref.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:1016 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyBytes_Size: delegates to value_conv::to_value (the to_value_impl borrow is value_conv's own site); null-gated; C-ABI contract documented.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:1039 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_BytesData: `Box::leak(snapshot.into_boxed_slice())` — process-lifetime stable pointer into a leaked Vec (documented S0 str-pointer posture); the read is safe (from_value), only the leak is intentional.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:1059 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyUnicode_GetLength: delegates to value_conv::to_value; null-gated; C-ABI contract documented.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:1083 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` (frame_index_of / PyFrame_Get* / PyGen_GetCode / code_attr_handle) — pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_errtb.rs:1101 [externC-decl]
claim: SAFETY: callers pass frame as a live minted ce handle (or null, handled below); the // payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
check: apx_errtb_obj_text: `Box::leak` for the text view (process-lifetime stable pointer, documented); delegates to value_conv::to_value + ap_obj::ops::{repr,to_str}.
verdict: SOUND

### crates/ap-ce/src/exports_errtb.rs:1131 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_errtb_frame_rows_len: delegates to frame_rows (frame-query OnceLock seam); no raw deref here.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:79 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` in int_parts; pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_long_gc.rs:110 [block]
claim: SAFETY: caller precondition — h is a live minted ce handle (the C callers
check: `let tn = unsafe { type_name_of(h) }` in expect_int — forwarding to the audited helper type_name_of (its deref is own site 125); h null-checked above; no direct deref in this block.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:125 [ufn]
claim: SAFETY: h is non-null (checked above); type_name_of is our own helper
check: direct `&*h` deref + `o.payload.borrow()` in type_name_of; pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_long_gc.rs:173 [externC-decl]
claim: SAFETY: callers pass h as a live minted ce handle (Box::into_raw'd, never freed) or // null (handled below); the payload RefCell borrow is short (worker-serialization
check: PyLong_GetNativeLayout: returns `&PYLONG_LAYOUT` (shared reference to a `pub static`, Copy-by-value layout); not even an `unsafe fn`. No raw deref.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:189 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyLong_Export decl: delegates to int_parts/expect_int/signed_value; no direct raw deref in this body.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:257 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyLong_FreeExport: documented no-op (digits are process-lifetime snapshots; reserved always 0).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:312 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyLong_AsNativeBytes: n clamped (n<0 -> SystemError); buffer writes via safe `slice::from_raw_parts` bounded by n; delegates to int_parts/compact_path; caller contract (buffer writable for n bytes) documented.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:478 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: compact_path: safe slice writes over the caller buffer (compact arm n<=8); no raw unsafety.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:540 [externC-decl]
claim: SAFETY: buffer is caller-supplied per the AsNativeBytes contract: writable for at
check: PyLong_FromNativeBytes: delegates to from_byte_array; null-gated; C-ABI contract documented.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:559 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyLong_FromUnsignedNativeBytes: delegates to from_byte_array; null-gated; C-ABI contract documented.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:579 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: from_byte_array: reads exactly n bytes via `slice::from_raw_parts` (null/n==0 -> returns int 0); caller contract (n = real buffer size) documented; safe.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:656 [externC-decl]
claim: SAFETY: buffer is caller-supplied per the _PyLong_FromByteArray contract: readable for
check: PyLongWriter_Create: hands out `g[idx-1].digits.as_mut_ptr()` across the WRITERS lock — the inner Vec<u32> heap buffer is exact-capacity and never resized after Create; the outer Vec reallocation moves WriterState structs but NOT the digit heap buffers, so the caller's raw pointer stays valid for Create..Finish (documented at 678-682). CPython contract honored (fill digits then Finish).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:690 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyLongWriter_Finish: `mem::replace` under the WRITERS lock reads st.digits before the slot is replaced; caller's raw writes completed by Finish time; safe.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:725 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyLongWriter_Discard: slot replace under the WRITERS lock; safe.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:762 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: TraverseProc: C traverseproc type alias (no unsafe op).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:765 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: TraverseVisit: type alias (no unsafe op).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:782 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: gc_visit_fn: `closure as *mut VisitCtx` is the on-stack ctx from gc_traverse_collect (valid for the synchronous C traverse call); resolves the handle via ce_handle_gc_addr (its own site 798); honors the C traverseproc ABI.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:798 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` in ce_handle_gc_addr (called by the GC traverse visit fn); pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_long_gc.rs:862 [block]
claim: SAFETY: callers pass h as a live minted ce handle (Box::into_raw'd, never freed); the // payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
check: gc_traverse_collect: `unsafe { traverse(self, gc_visit_fn, &mut ctx as *mut VisitCtx as *mut c_void) }` — synchronous C-ABI call; ctx is stack-valid for the call's duration; rc checked. Relies on the registered C fn honoring the traverseproc ABI (its own contract).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:890 [externC-decl]
claim: SAFETY: traverse is the TraverseProc registered for this payload
check: PyObject_GC_New: mints an Opaque handle via new_handle; safe.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:904 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GC_Track: documented no-op (handles are process-lifetime; always trackable).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:908 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GC_UnTrack: documented no-op.
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:913 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GC_Del: documented no-op (tracing GC owns memory; matches S0 DECREF posture).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:918 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_GC_TraverseRegister: delegates to safe gc_traverse_register (Mutex-locked).
verdict: SOUND

### crates/ap-ce/src/exports_long_gc.rs:927 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_GC_TraverseUnregister: delegates to safe gc_traverse_unregister (Mutex-locked).
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:57 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyMethod_New: to_value/new_handle + METHOD_PARTS (Mutex) identity cache; the original-arg handles are stored as usize and 'never dereferenced through this table, only compared' (documented at 292-295); no direct raw deref in the body.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:86 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyMethod_Type: type_token mints a handle; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:92 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyFunction_Type: type_token; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:105 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` in type_name_owned; pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_method_mem.rs:125 [externC-decl]
claim: SAFETY: callers pass h as a live minted ce handle (Box::into_raw'd, never freed); the // payload/descr_kind borrows are short (worker-serialization protocol, markers.rs claim).
check: apx_TypeNameOf: calls the audited helper type_name_owned (its deref is own site 105) + OnceLock<CString> name table; no direct deref in this body.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:141 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: the `let owned = unsafe { type_name_owned(h) }` block in apx_TypeNameOf — forwarding to the audited helper; h null-checked above.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:158 [externC-decl]
claim: SAFETY: h is non-null (o checked above); type_name_owned is our own
check: apx_PyFunction_Type_name: OnceLock<CString>; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:165 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyMethod_Type_name: OnceLock<CString>; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:172 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyClassMethod_Type_name: OnceLock<CString>; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:179 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyStaticMethod_Type_name: OnceLock<CString>; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:186 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyInstanceMethod_Type_name: OnceLock<CString>; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:194 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyClassMethod_New: delegates to make_descr_value (safe: PyObject::new + Mutex writes + new_handle).
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:204 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyStaticMethod_New: delegates to make_descr_value.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:214 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyStaticMethod_Type: type_token; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:220 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyClassMethod_Type: type_token; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:226 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyInstanceMethod_New: delegates to make_descr_value.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:236 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyInstanceMethod_Type: type_token; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:243 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyMethod_Function: delegates to method_part(m,true) (its deref is own site 255); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:249 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyMethod_Self: delegates to method_part(m,false).
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:255 [ufn]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` in method_part; pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_method_mem.rs:328 [externC-decl]
claim: The site's own comment (line 359-360): 'SAFETY: the state lives in the process-global registry (never removed), so the condvar pointer stays valid; re-lock for wait' — the 're-lock for wait' half is FALSE: re-locking a guard already held on the same thread deadlocks.
check: PyMutex_Lock body (line 328): the outer registry guard `g = PYMUTEX.lock()` (line 345) is held for the whole `while st.locked.swap(...)` wait loop; inside that loop lines 351 and 361 call `PYMUTEX.lock()` AGAIN on the SAME thread while `g` is still alive -> same-thread re-lock of a non-reentrant std::sync::Mutex = self-deadlock. `unwrap_or_else(|p| p.into_inner())` cannot rescue it (the lock is contended, not poisoned).
verdict: UNSOUND
fix: Failing scenario (liveness, documented behavior unreachable): two threads call PyMutex_Lock on the same `m`; the contending thread sees st.locked already true, enters the loop, and deadlocks on the second `PYMUTEX.lock()` — it can never acquire, violating the documented 'blocks until the lock is held' semantics. Fix: drop the outer `g` before the parking loop (re-lock fresh each iteration for the cv pointer) so the condvar wait is not under the already-held registry guard.

### crates/ap-ce/src/exports_method_mem.rs:363 [block]
claim: SAFETY: cv points at the registry entry's Condvar; entries are never [removed]... (pointer-validity half true; the re-lock half is false -> deadlock under contention).
check: the `let cv = unsafe { &*cv }; let _ = cv.wait_timeout(g2, 1ms)` wait (line 363-364): the `*const Condvar` pointer validity is true (registry entries are never removed), BUT `wait_timeout(g2, ...)` is called with `g2` re-locking PYMUTEX while the outer `g` (line 345) is still held -> self-deadlock (same root cause as site 328). The 're-lock for wait' rationale in the SAFETY comment is unsound.
verdict: UNSOUND
fix: Fix: restructure so the registry guard `g` is dropped before the parking loop; the condvar must be waited on without re-acquiring a guard the thread already holds.

### crates/ap-ce/src/exports_method_mem.rs:371 [externC-decl]
claim: SAFETY: the state lives in the process-global registry (never SAFETY: cv points at the registry entry's Condvar; entries are never
check: PyMutex_Unlock: `g.as_mut()` + st.cv.notify_one() under the registry guard; no raw deref; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:388 [externC-decl]
claim: SAFETY: cv points at the registry entry's Condvar; entries are never
check: PyMutex_IsLocked: delegates to mutex_state (safe Mutex read of the locked flag).
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:405 [static_mut]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: `pub static mut Py_Version: c_ulong` — exported as a CPython-spelled C DATA symbol for the header macro. NO Rust code takes `&`/`&mut` to it (apx_Py_Version returns the literal 0x030E_07F0, line 410); in-crate access is zero, so no in-crate UB. Footnote: `static mut` is an edition footgun — a future Rust reference would be UB; replace with AtomicU64/const if the symbol is ever read in Rust.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:410 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_Py_Version: returns the literal constant; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:418 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: Py_GetVersion: OnceLock<CString> build-note; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:432 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyUnstable_InterpreterState_GetID: marker returning 1; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:440 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyUnstable_Type_AssignVersionTag: marker returning 1; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:450 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` in PyUnstable_Long_IsCompact; pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_method_mem.rs:472 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: direct `&*h` deref + `o.payload.borrow()` in PyUnstable_Long_CompactValue; pointer validity demonstrable; RefCell-borrow soundness under parallel workers rests on the unproven the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
verdict: NEEDS-PROOF
fix: Owed proof (not found in code): guarantee that no two OS worker threads perform overlapping borrows on the SAME CeObject.payload RefCell (read-vs-write or write-vs-write). Post-02.09b (GIL deleted, threading.rs:58) + 02.10 parallel M:N scheduler (threading.rs:906 -> scheduler::submit_task; P = APX_GOMAXPROCS|available_parallelism, scheduler.rs:445-455; run_slice = bare fiber.resume, scheduler.rs:635; the T121 fix removed the per-statement global Mutexes, interp.rs:1087-1117), two Python threads CAN run CE dispatch concurrently. The claim is asserted by ap-obj/markers.rs:39 ('worker-serialization protocol keeps the RefCell interiors from concurrent borrows') with NO enforcement lock named, and payload.borrow_mut() DOES exist in ap-ce (exports.rs:314/359/387/428/653, exports_containers.rs:130/945/1023/1051/1087, exports_pydantic.rs:973). A concurrent read (borrow) vs write (borrow_mut) on a shared handle -> RefCell panic => abort across the extern "C" boundary. Fix: prove per-handle payload access is serialized (a real lock or worker confinement), or make the payload interior Sync-safe (Mutex<Option<CePayload>>) per 02.09b decision 2.

### crates/ap-ce/src/exports_method_mem.rs:494 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyUnstable_Object_ClearWeakRefsNoCallbacks: documented no-op marker; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:503 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyMem_Malloc: libc::malloc(size.max(1)); the .max(1) pins the non-zero precondition (avoids zero-size UB); documented C-allocator front.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:507 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: the `unsafe { libc::malloc(size.max(1)) }` block; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:512 [externC-decl]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: PyMem_Calloc: libc::calloc(nelem.max(1), elsize.max(1)); both .max(1); safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:516 [block]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: the calloc block; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:521 [externC-decl]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: PyMem_Realloc: libc::realloc(ptr, new_size.max(1)); realloc(NULL)=malloc per C; .max(1); safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:525 [block]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: the realloc block; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:530 [externC-decl]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: PyMem_Free: libc::free with null-check; free(NULL) no-op; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:534 [block]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: the `unsafe { if !ptr.is_null() { libc::free(ptr) } }` block; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:543 [externC-decl]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero
check: PyMem_RawMalloc: forwards to PyMem_Malloc; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:548 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyMem_RawCalloc: forwards to PyMem_Calloc; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:553 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyMem_RawRealloc: forwards to PyMem_Realloc; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:558 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyMem_RawFree: forwards to PyMem_Free; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:582 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyGILState_Ensure: thread_local Cell<u32> depth counter; no raw unsafety (GIL gone post-02.09b; bookkeeping only, documented).
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:590 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyGILState_Release: `pub unsafe extern "C" fn` signature but body is a safe thread_local Cell decrement (saturating_sub); no raw op.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:605 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyGILState_Check: thread_local Cell<bool> read; safe.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:617 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyEval_SaveThread: `Box::into_raw(Box::new(0u64))` as a non-NULL tstate token; CPython Save/Restore pairing contract (token handed to RestoreThread exactly once); non-nullness is the observable contract.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:624 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyEval_RestoreThread: `Box::from_raw(tstate)` reclaims the exact pointer SaveThread returned; null skipped above; under a C caller passing a foreign pointer it is the caller's contract, same as CPython.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:630 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: `drop(unsafe { Box::from_raw(b) })`: one-shot reclamation of the SaveThread token; matches the documented contract.
verdict: SOUND

### crates/ap-ce/src/exports_method_mem.rs:636 [externC-decl]
claim: SAFETY: tstate is the token PyEval_SaveThread returned (a
check: PyEval_ThreadsInitialized: returns 1; safe.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:3 [externC-decl]
claim: SAFETY: tstate is the token PyEval_SaveThread returned (a
check: Sheet line 3 lands on module-doc (`//! Leaf 1005b...`); no unsafe operation at this line (the sheet 'before' window is a scanner cross-file artifact showing method_mem content). Marked SOUND as no-unsafe; see placeholder list below.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:258 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GetAttr: delegates to get_attr_impl (safe): null-checks, name-must-be-string gate, `vt()` vtable fn-ptr attr_get, err_set on error. No direct raw deref in the body (the handle->Value conversion is value_conv::to_value, audited in its own chunk).
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:265 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GetOptionalAttr: delegates to get_attr_impl(quiet=true); out-param 1/0/-1 contract; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:285 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GetAttrString: mints a Str handle from the C name, forwards to get_attr_impl; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:300 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GetOptionalAttrString: mints a Str handle, forwards to PyObject_GetOptionalAttr; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:347 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_SetAttr: null/object/name gates; `vt()` attr_set/attr_del (NULL value = delete per documented CPython contract); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:381 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_SetAttrString: mints a Str handle, forwards to PyObject_SetAttr; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:400 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_DelAttr: null/object/name gates; `vt()` attr_del; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:427 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_DelAttrString: mints a Str handle, forwards to PyObject_DelAttr; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:446 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_Length: `vt()` len_of; null-gated; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:473 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_LengthHint: `vt()` length_hint with the documented CPython abstract.c protocol; null-gated; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:543 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_RichCompare: `vt()` rich_compare (op range-checked PY_LT..=PY_GE); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:551 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_RichCompareBool: identity shortcut (std::ptr::eq) then rich_compare(bool_form); converts via value_conv::as_i64 (audited in its own chunk); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:571 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_IsTrue: `vt()` truth_of; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:596 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_Not: wraps PyObject_IsTrue; safe.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:613 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GetIter: `vt()` get_iter; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:641 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_IterNext: `vt()` iter_next; the StopIteration->NULL+cleared-error C contract is handled explicitly (err_clear on exhaustion/mid-StopIteration); no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:690 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_Hash: `vt()` hash_of; the -1=>-2 C-contract sentinel is mapped here; null-gated; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:723 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_Dir: `vt()` dir_of; null-gated; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:765 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_PyIter_Check: matches! over value_of(o)->Value::Obj kind; no direct deref here.
verdict: SOUND

### crates/ap-ce/src/exports_objproto.rs:782 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_DisplayTypeName: stores a CString into a process-global `Mutex<Vec<CString>>` (append-only, never truncated/removed) and returns `.as_ptr()` into it — the pointer is stable for process lifetime (documented S0 UTF8-view posture; unbounded growth is an intentional process-lifetime leak).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:93 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_exc! macro definition's `pub extern "C" fn` template line — the generated exception-token accessors are SAFE fns (no `unsafe`) that mint a Str class-name handle via new_handle; no unsafe op.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:113 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: apx_type! macro definition's `pub extern "C" fn` template line — the generated type-token accessors are SAFE fns that mint a Str handle; no unsafe op.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:142 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyBytes_FromStringAndSize: `slice::from_raw_parts(s, n.max(0))`; n is the caller-provided real length (CPython contract: s owns n bytes); n.max(0) clamps negative n to empty; OOB only if the C caller lies about n — documented caller contract, same as CPython.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:153 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyByteArray_Size: returns 0 (documented S1 stub: pydantic bytearray use is error-message-only; identity preserved).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:162 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyByteArray_AsString: returns `b"\0"` (documented identity-only S1 posture).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:168 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyComplex_FromDoubles: mints an opaque complex Obj (repr-pinned name); safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:179 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyComplex_RealAsDouble: parses the opaque complex name back to a float; no raw deref; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:196 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyComplex_ImagAsDouble: parses the opaque complex name back to a float; no raw deref; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:211 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PySet_New: builds a PySet directly from the runtime Value (Set/List/Tuple arms; container-only; documented); safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:244 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyFrozenSet_New: builds a Frozen PySet; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:275 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PySet_Add: `s.add(k)` with error->err_set; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:291 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PySet_Contains: `s.contains(k)` with error->err_set; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:318 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GetItem: `mv()` clones the installed MappingVTable (Mutex) then calls the runtime `get_item` fn-ptr; no direct raw deref; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:339 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_SetItem: `mv()` + `set_item`; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:359 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_DelItem: `mv()` + `del_item`; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:376 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_Size: forwards to the audited objproto PyObject_Length; no new raw op.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:380 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: `unsafe { crate::exports_objproto::PyObject_Length(o) }` — a safe call to the audited helper wrapped in an unsafe block only for the C-ABI forward; no new raw op.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:386 [externC-decl]
claim: SAFETY: forwarding to PyObject_Length with the same handle; o is the
check: PyObject_GenericGetDict: value_of + new_ref; returns an empty-dict posture for non-Dict (documented S1); no direct raw deref here.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:405 [externC-decl]
claim: SAFETY: forwarding to PyObject_Length with the same handle; o is the
check: PyObject_GenericSetDict: documented no-op accept-and-store; safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:415 [externC-decl]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: PyObject_GenericSetAttr: forwards to the audited objproto PyObject_SetAttr; no new raw op.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:421 [block]
claim: NONE (no // SAFETY comment / no worker-serialization citation at the site)
check: `unsafe { PyObject_SetAttr(o,name,v) }` — safe call to the audited helper; no new raw op.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:430 [externC-decl]
claim: SAFETY: forwarding to PyObject_SetAttr with the same (o, name, v)
check: PyObject_IsInstance: `mv()` + `is_instance` (OpRes int answer); safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:451 [externC-decl]
claim: SAFETY: forwarding to PyObject_SetAttr with the same (o, name, v)
check: PyObject_IsSubclass: `mv()` + `is_subclass` (OpRes int answer); safe.
verdict: SOUND

## Summary

Total sites: 156

- **SOUND**: 135
- **NEEDS-PROOF**: 19
- **UNSOUND**: 2

### By file
- exports_errtb.rs: 36 (SOUND=24, NEEDS-PROOF=12, UNSOUND=0)
- exports_long_gc.rs: 25 (SOUND=22, NEEDS-PROOF=3, UNSOUND=0)
- exports_method_mem.rs: 51 (SOUND=45, NEEDS-PROOF=4, UNSOUND=2)
- exports_objproto.rs: 21 (SOUND=21, NEEDS-PROOF=0, UNSOUND=0)
- exports_pydantic.rs: 23 (SOUND=23, NEEDS-PROOF=0, UNSOUND=0)

### Placeholder / NONE-claim sites (no `// SAFETY:` or worker-serialization citation at the site)
- crates/ap-ce/src/exports_errtb.rs:515 [block]
- crates/ap-ce/src/exports_errtb.rs:573 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:594 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:623 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:634 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:645 [ufn]
- crates/ap-ce/src/exports_errtb.rs:754 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:767 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:772 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:777 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:801 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:808 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:814 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:822 [block]
- crates/ap-ce/src/exports_errtb.rs:861 [block]
- crates/ap-ce/src/exports_errtb.rs:894 [block]
- crates/ap-ce/src/exports_errtb.rs:937 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:942 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:947 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:953 [ufn]
- crates/ap-ce/src/exports_errtb.rs:1016 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:1039 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:1059 [externC-decl]
- crates/ap-ce/src/exports_errtb.rs:1083 [ufn]
- crates/ap-ce/src/exports_errtb.rs:1131 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:79 [block]
- crates/ap-ce/src/exports_long_gc.rs:189 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:257 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:312 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:478 [ufn]
- crates/ap-ce/src/exports_long_gc.rs:559 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:579 [ufn]
- crates/ap-ce/src/exports_long_gc.rs:690 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:725 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:762 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:765 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:782 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:798 [ufn]
- crates/ap-ce/src/exports_long_gc.rs:904 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:908 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:913 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:918 [externC-decl]
- crates/ap-ce/src/exports_long_gc.rs:927 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:57 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:86 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:92 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:105 [ufn]
- crates/ap-ce/src/exports_method_mem.rs:141 [block]
- crates/ap-ce/src/exports_method_mem.rs:165 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:172 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:179 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:186 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:194 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:204 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:214 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:220 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:226 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:236 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:243 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:249 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:255 [ufn]
- crates/ap-ce/src/exports_method_mem.rs:363 [block]
- crates/ap-ce/src/exports_method_mem.rs:405 [static_mut]
- crates/ap-ce/src/exports_method_mem.rs:410 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:418 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:432 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:440 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:450 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:472 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:494 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:503 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:507 [block]
- crates/ap-ce/src/exports_method_mem.rs:548 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:553 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:558 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:582 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:590 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:605 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:617 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:624 [externC-decl]
- crates/ap-ce/src/exports_method_mem.rs:630 [block]
- crates/ap-ce/src/exports_objproto.rs:258 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:265 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:285 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:300 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:347 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:381 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:400 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:427 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:446 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:473 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:543 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:551 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:571 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:596 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:613 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:641 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:690 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:723 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:765 [externC-decl]
- crates/ap-ce/src/exports_objproto.rs:782 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:93 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:113 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:142 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:153 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:162 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:168 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:179 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:196 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:211 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:244 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:275 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:291 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:318 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:339 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:359 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:376 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:380 [block]
- crates/ap-ce/src/exports_pydantic.rs:415 [externC-decl]
- crates/ap-ce/src/exports_pydantic.rs:421 [block]

Note: `externC-decl` / `ufn` entries marked NONE-claim are either (a) pure signature-only `pub unsafe extern "C" fn` whose unsafety is the documented C-ABI caller contract (handle-may-be-null / a live minted handle) and whose body delegates to an audited helper — verdict SOUND; or (b) doc-line / macro-template scanner artifacts (objproto:3, pydantic:93/113) with no actual unsafe operation. Sites whose body DOES contain a direct `&*h` + `payload.borrow()` but carries NONE-claim (errtb:545, errtb:594) are a documentation gap — the deref+borrow is real but undocumented -> NEEDS-PROOF. The two PyMutex_Lock sites (method_mem:328/363) are the only UNSOUND (liveness) findings in this chunk.
