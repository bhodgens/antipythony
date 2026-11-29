# Unsafe-audit verdicts: ap-codegen-native (67 sites)

## Shared preconditions verified for this crate

- **Code-ptr lifetime.** `JitFunc`/`Tier1Func`/`OsrEntryFunc`/`FastPathHandle`
  each own a `cranelift_jit::JITModule`. cranelift-jit 0.134.4's
  `SystemMemoryProvider` leaks mapped code on drop *by design*
  (`cranelift-jit/src/memory/system.rs:148 "leak memory to guarantee validity of
  function pointers"` — verified in vendored source), so a `*const u8` entry handed to
  another thread stays valid for the process lifetime. The `# Safety: code blob is
  alive` claims rest on this + the tierup driver's pin-until-retire
  (`tierup.rs:677-681`).
- **Slot sizing.** Every helper indexes `ctx.slots[idx]`/`ctx.args[k]` with a u32 the
  emitter baked in. `ExecCtx` is sized by the caller: JIT path
  `jit_hook.rs:1524-1537` computes `num_slots = func.num_locals + (max TempId + 1)` —
  the exact bound of `temp_slot(t)=num_locals+t` (clif.rs:927) and
  `local_slot(l)=l` — so every emitted slot/temp index is `< num_slots`. AOT path
  `aot_runtime.rs:132` sizes from the manifest `num_slots` baked by `link.rs`. The
  helpers are `#[export_name]` extern "C" fn, not raw decls; their raw-safety claim
  is only that the slot indices are in bounds, which follows from the sizing above.
- **Helper ABI table** (clif.rs:605-633) pins the exact param-arity of every
  `apjit_h_*` the emitter calls; the 49 externC-decl sites below match it.
- **IC cells.** `FeedbackCell` is `#[repr(C)]`, frozen at 32 bytes with a compile-time
  assert (`feedback.rs:122`). JIT install `jit_hook.rs:1287-1288` points `ic_base` at
  the `JitFunc`-owned `feedback_cells` Vec + `ic_len = len` (cell count). AOT install
  `aot_runtime.rs:142-143` points at link.rs's `slot_count*IC_CELL_PITCH`-byte blob.

---

## clif.rs (10 sites: 5 externC-decl + 3 ufn + 2 transmute)

### crates/ap-codegen-native/src/clif.rs:88 [externC-decl]
claim: `JitFunc.code_ptr` documented as `extern "C" fn(*mut ExecCtx)->i32` pointer into JIT memory.
check: `JitFunc { code_ptr: *const u8, _blob: JITModule }` (clif.rs:88-106); code_ptr
from `module.get_finalized_function()`; blob owned + leak-on-drop (precondition).
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:114 [ufn]
claim: `# Safety` — code blob alive as long as `self`; `ctx` exclusively borrowed for call.
check: `call()` forwards to `call_status()`; `self` owns `_blob` (leak-on-drop);
`ctx: &mut ExecCtx` gives exclusivity. Contract holds at every caller
(jit_hook `call_body`, tests). No aliasing of ctx.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:154 [ufn]
claim: `# Safety` — same contract as `JitFunc::call`.
check: `call_status` transmutes `code_ptr` to the ABI fn and calls it; blob owned; ctx
exclusive; status decoded against `CallOutcome`.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:155 [externC-decl]
claim: (same `# Safety` as :154 — "same contract as JitFunc::call").
check: `let f: extern "C" fn(*mut ExecCtx)->i32 = std::mem::transmute(self.code_ptr);`
code_ptr is a *const u8 into a valid finalized JIT entry.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:155 [transmute]
claim: transmute code_ptr→fn.
check: `*const u8`→`extern "C" fn(*mut ExecCtx)->i32`. Same-sized (one pointer word);
target is a live JIT entry of exactly this ABI. No validity issue.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:1655 [externC-decl]
claim: `Tier1Func.fast_ptr` documented `extern "C" fn(*mut ExecCtx)->i32` fast-path entry.
check: Tier1Func owns `_blob` (JITModule, leak-on-drop); fast_ptr from
`get_finalized_function`. 02.05e: fast blob OWNED here (no longer ad-hoc leaked) —
`_blob` present (clif.rs:1664-1667).
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:1683 [ufn]
claim: `# Safety` — code blobs alive, ctx exclusive; guard-failure re-runs twin from top
(zero observable progress before first guard).
check: `call()` transmutates `fast_ptr`; on status 2 runs `self.twin.call(ctx)` (a full
baseline, owning its own blob). Fast blob owned by self. ctx exclusive throughout.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:1684 [externC-decl]
claim: (same `# Safety` as :1683).
check: `transmute(self.fast_ptr)` → call. Live JIT entry; blob owned.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:1684 [transmute]
claim: fast_ptr→fn transmute.
check: `*const u8`→`extern "C" fn(*mut ExecCtx)->i32`. Same size, valid entry.
verdict: SOUND

### crates/ap-codegen-native/src/clif.rs:2071 [externC-decl]
claim: `OsrEntryFunc.ptr` documented `extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer)->i32`.
check: OsrEntryFunc owns `_blob` (JITModule, leak-on-drop); ptr from
`compile_osr_entry`'s `get_finalized_function`; OSR entry declares
(ctx:ptr, buf:ptr)->i32 (clif.rs:2121-2132).
verdict: SOUND

## runtime.rs (46 sites: 40 externC-decl + 5 blocks + 1 transmute)

### crates/ap-codegen-native/src/runtime.rs:11 [externC-decl]
claim: module doc — "ABI: the JIT'd function is `extern "C" fn(*mut ExecCtx) -> i32`".
check: pure doc line stating the ABI every compiled fn follows. Matches the decls below.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:84 [transmute]
claim: (doc, no `// SAFETY:` block) — `host_data` is a host-owned pointer the helpers
"transmute back"; the runtime itself never derefs it.
check: `host_data: *mut u8` field (runtime.rs:85). It is a *data* pointer, not a fn
transmute; ap-run (jit_hook) transmutes it back to `HostState` and keeps it alive for
the call. No deref in this crate. Safe as a field; the use-site safety is ap-run's
(out of this crate's scope).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:134 [block]  (ic_cell)
claim: `// SAFETY:` ic_base points at ic_len FeedbackCells installed by the caller
(jit_hook parks JitFunc cells; aot_runtime points at the AOT IC data, allocated
`slot_count * IC_CELL_PITCH` bytes, 8-byte aligned); `slot < ic_len` keeps add() in
bounds; valid for the ctx borrow's lifetime.
check: add() is `*mut FeedbackCell` pointer arithmetic = `slot*32` bytes.
- **JIT path (SOUND):** ic_len = `feedback_cells.len()` (jit_hook.rs:1288) = cell count;
  the bound `slot < ic_len` is exact; slot*32 < cell_count*32 = blob size. In bounds.
- **AOT path (latent lax bound):** aot_runtime.rs:143 sets `ic_len = aot.ic_len` =
  manifest word 7 = **byte** count = `slot_count*32` (link.rs:244). The bound becomes
  `slot_id < slot_count*32` — a *laxer* superset that still admits every valid
  slot_id (< slot_count). add() is still `slot*32` bytes into a `slot_count*32`-byte
  blob = in-bounds. Currently harmless: the emitter only produces slot_ids < slot_count
  and AOT tier-0-native code does not record ICs. But the check does NOT guard the AOT
  buffer exactly: an out-of-range slot_id in [slot_count, slot_count*32) would pass the
  check and read OOB.
verdict: NEEDS-PROOF
fix: Make `ic_len` carry the cell **count** on the AOT path too (manifest word 7 →
store slot_count; keep a separate byte field if needed), so the single `slot < ic_len`
bound is exact on both paths. Until then, record that the AOT bound is a valid-but-lax
superset that relies on the emitter never emitting slot_id >= slot_count.

### crates/ap-codegen-native/src/runtime.rs:235 [externC-decl]  (h_binop)
claim: BinOp through ap_obj::ops (no new semantics); `slot` keys the feedback cell.
check: reads `ctx.slots[a/b]`, writes `ctx.slots[dst]` — in-bounds by slot-sizing.
`ic_record_tag(ctx, slot,...)` bounds-checks via ic_cell. `decode_binop`'s `unreachable!`
guarded by the ABI table (clif.rs:605).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:257 [externC-decl]  (h_unaryop)
claim: UnaryOp via ap-obj surface.
check: `ctx.slots[a]`/`ctx.slots[dst]` in-bounds; UOP decode `unreachable!` guarded by
encoder constants (ABI table). neg/invert may park exc.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:311 [externC-decl]  (h_compare)
claim: Compare via ap-obj / host seam.
check: `ctx.slots[a/b]` in-bounds; ordering ops routed through COMPARE_FULL_FN host
seam (fail-closed park on None); `static_compare` `unreachable!` only for non-ordering
op, which the encoder never emits for this helper.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:448 [externC-decl]  (h_truthy)
claim: "Truthiness test (S-01-27 falsy set) — result is a boxed bool."
check: `ctx.slots[a].is_truthy()`, writes `ctx.slots[dst]=Bool(t)`. In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:456 [externC-decl]  (h_load_local)
claim: "Load a local slot into another slot (NULL-if-unbound modeled as None)."
check: `ctx.slots[src]`→`ctx.slots[dst]`; in-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:464 [externC-decl]  (h_store_local)
claim: "Store a value into a local slot."
check: `ctx.slots[src]`→`ctx.slots[dst]`; in-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:473 [externC-decl]  (h_load_global)
claim: "Global load through the host seam (NameError on unbound — S-02-1). 02.05b:
`slot` keys the GlobalIC."
check: delegates to `ctx.host.load_global(ctx, slot, name_idx, dst)`; the host owns
slot writes. No direct slot index here.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:488 [externC-decl]  (h_load_attr)
claim: "Attribute load through the host seam (S-03-9). 02.05b: `slot` keys the AttrIC."
check: delegates to `ctx.host.load_attr(ctx, slot, obj, name_idx, dst)`.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:503 [externC-decl]  (h_store_attr)
claim: "Attribute store through the host seam (S-03-10)."
check: `ctx.host.store_attr(ctx, obj, name_idx, v)`; host-owned.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:515 [externC-decl]  (h_call)
claim: "Call through the host seam; args staged in ctx.args."
check: `ctx.host.call(ctx, slot, callee, arg_start, argc, dst)`; the staged-args slice
is bounds-checked by the host. No raw index here.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:533 [externC-decl]  (h_print)
claim: "print() fast path: str() the value and append to ctx.out."
check: `ap_obj::ops::to_str(ctx.slots[v])` in-bounds; appends to a Vec.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:547 [externC-decl]  (h_push_exc)
claim: "PushExcInfo: open a protected region."
check: `ctx.exc_stack.push(region)`; plain Vec.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:555 [externC-decl]  (h_pop_exc)
claim: "PopExcInfo: close a protected region (VERIFIER RULE companion — the cfg
verifier guarantees every exit edge emits this call)."
check: pops exc_stack; on region mismatch fails closed (clears stack + parks a
SystemError, runtime.rs:555-574). Region balance enforced by the cfg verifier
(verify_pop_exc_coverage). No raw memory.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:581 [externC-decl]  (h_match_exc)
claim: "MatchExc: bind the in-flight exception for the region's handler chain;
baseline accepts bare-except shapes only."
check: checks `match_region==region` (else park); writes `ctx.slots[dst]=None`.
In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:598 [externC-decl]  (h_reraise)
claim: "Reraise: propagate the in-flight exception outward."
check: parks into pending_exc / returns 1; no raw index.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:613 [externC-decl]  (h_const_none)
claim: Const materialization.
check: `ctx.slots[dst]=None`. In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:619 [externC-decl]  (h_const_bool)
claim: const bool materialization.
check: `ctx.slots[dst]=Bool(v!=0)`. In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:625 [externC-decl]  (h_const_int)
claim: const int materialization.
check: `ctx.slots[dst]=Int(from_i64(v))`. In-bounds; from_i64 boxes when out-of-SMI.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:631 [externC-decl]  (h_const_float)
claim: const float materialization.
check: `ctx.slots[dst]=Float(f64::from_bits(bits))`. In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:640 [externC-decl]  (h_const_str decl)
claim: "`ptr` points at a static byte payload in the JIT data section (alive for the
module's lifetime — the JitFunc owns the blob)."
check: `h_const_str(ctx,dst,ptr,len)` decl; body at :646 builds the slice (see :646).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:646 [block]  (h_const_str slice)
claim: `// SAFETY:` ptr/len are the JIT-emitted const-str operand pair; ptr targets a
static byte payload in the JIT data section owned by the JitFunc; len is the
emitter-recorded byte length of that same constant; [ptr,ptr+len) valid/initialized/never
mutated.
check: `from_raw_parts(ptr as *const u8, len as usize)` (runtime.rs:646). The emitter
reserves a static data region holding the exact string bytes and passes (ptr,len)
together. len == payload length by construction. Consistent.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:685 [externC-decl]  (h_slot_smi_v)
claim: "Guard-load: read ctx slot `idx`; Value::Int(Smi(v))→v, any other boxed shape
→ the sentinel."
check: `ctx.slots[idx]` in-bounds; pattern match on Value. No alloc.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:697 [externC-decl]  (h_mul_smi)
claim: "Typed multiply with exact-overflow detection (the one typed op whose i64
result can leave i64); None → the sentinel."
check: `a.checked_mul(b)` → Some(v)/None→sentinel. No ctx; pure i64.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:708 [externC-decl]  (h_store_smi)
claim: "Typed store (write-through): box the i64 into a ctx slot; smi-domain invariant
→ no allocation."
check: `ctx.slots[slot]=Int(from_i64(v))`. In-bounds; from_i64 boxes out-of-range
(a correct BigInt, not a bug).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:715 [externC-decl]  (h_return_smi)
claim: "Typed return: park the boxed result and complete."
check: `ctx.ret=Int(from_i64(v))`. No slot index.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:726 [externC-decl]  (h_twin_start)
claim: "Cold-twin entry selector; baseline clears the field after each call."
check: returns `ctx.twin_start as i32`. Field access.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:733 [externC-decl]  (h_set_twin_start)
claim: "Park the twin start block (fast-path region-exit seam)."
check: `ctx.twin_start = block.max(0) as u32`. Field write; no raw memory.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:746 [externC-decl]  (h_deopt_note)
claim: "Side-exit note; per-function thrash backoff keyed by fn_key."
check: routes to `crate::deopt::word_for(fn_key)` → `DEOPT_TABLE`
(`OnceLock<Mutex<HashMap<u64,&'static AtomicU64>>>`, deopt.rs:143-144) — the 02.05e
union fix: process-global, not thread_local, so the compiler thread's store is visible
to the mutator. No raw memory.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:814 [externC-decl]  (h_osr_poll)
claim: OSR back-edge poll — returns a compiled entry ptr or 0.
check: consults the OSR registry keyed by (fn_key, header); returns a live entry ptr or
0. Registry is process-global; no raw deref here.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:840 [externC-decl]  (h_osr_load)
claim: `# Safety` — `buf` must point at a populated OsrTransferBuffer with at least
`idx + 1` populated slots (shared-table contract); idx < live_count <= OSR_MAX_LIVE;
pointer live for the whole OSR call (tier-0 frame parked).
check: decl body casts `buf as *const OsrTransferBuffer` and indexes `(*b).slots[idx]`
(see :863). The idx bound is guaranteed by the *emitter* (the OSR load idx are baked
from the same OsrPlan as the tier-0 poll). The load side adds **no** release-mode
`idx < OSR_MAX_LIVE` check (the fill side :904 does `debug_assert!`), so a buggy/
corrupted idx here is an OOB `(*b).slots[idx]` read (16-byte Value past the 16-element
array) = UB.
verdict: NEEDS-PROOF
fix: Add a release-mode bounds guard to h_osr_load symmetric to h_osr_fill's
`debug_assert!(idx>=0 && idx<OSR_MAX_LIVE)` (fail-closed park instead of OOB read), or
re-assert the bound in release so the shared-table contract is machine-checked, not
merely documented.

### crates/ap-codegen-native/src/runtime.rs:854 [block]  (h_osr_load deref)
claim: `// SAFETY:` the shared-table contract above (idx in bounds; buffer live).
check: `let b = buf as *const OsrTransferBuffer; let v = unsafe { &(*b).slots[idx as
usize] }`. OsrTransferBuffer is `#[repr(C)]` header(u32,u32)+[Value;16] (osr.rs:41-49),
asserted 8+16*16=264 bytes (osr.rs:51-54). Emitter zeroed all 16 slots
(clif.rs:1344-1348) then filled the first live_count, so `slots[idx]` for
idx<live_count<=16 is valid. `Value` is 16 bytes; the explicit stack slot is allocated
at `max(word_bytes,1<<align_shift)=8` bytes (cranelift machinst/abi.rs:1247) and
`align_of::<OsrTransferBuffer>`=8 (two u32 + [Value;16]; Value align 8) — the repr(C)
cast is sound. The hazard is only the *unbounded* idx (see :840 NEEDS-PROOF).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:863 [block]  (osr_buffer_header)
claim: `// SAFETY:` repr(C) header, pointer from a populated buffer (call sites).
check: `let b = buf as *const OsrTransferBuffer; unsafe { ((*b).loop_header,
(*b).live_count) }` reads the two u32 header fields (bytes 0..4/4..8), well inside a
populated buffer. Same repr(C)+alignment reasoning as :854. Public fn (not extern),
called only with a populated OsrTransferBuffer ptr.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:900 [externC-decl]  (h_osr_fill)
claim: `// SAFETY:` idx < OSR_MAX_LIVE (enforced by the eligibility gate that compiled
this poll — an out-of-range idx is an emitter bug and panics loudly).
check: `let b = buf as *mut OsrTransferBuffer;` + `debug_assert!(idx>=0 &&
idx<OSR_MAX_LIVE)` (:904); writes `(*b).slots[idx]=ctx.slots[src].clone()` (:915).
`src` is a slot id (in-bounds by sizing); `idx` bounds-checked in debug, trusted in
release by the eligibility gate (OSR_MAX_LIVE=16). buf is the caller's live explicit
stack slot (parked for the entry call).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:915 [block]  (h_osr_fill write)
claim: `// SAFETY:` buf is a live Explicit stack slot of the caller's frame
(OSR-by-call discipline parks that frame for the whole entry call); idx in range per
the gate; buffer not concurrently written.
check: `unsafe { (*b).slots[idx as usize] = v }` — a 16-byte Value write into a
repr(C) [Value;16] array. Alignment 8 = align_of(Value). Single-writer (tier-0 frame
parked; only this fill stream writes the buffer before the entry call). In bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1020 [externC-decl]  (h_set_subscript)
claim: "`obj[key] = v` — boxed protocol store (dict.build loop shape)."
check: reads `ctx.slots[obj/idx/v]` (in-bounds); routes through SUBSCRIPT_SET_FN host
seam; on host error, leak-interns the class name and parks a PyException; None seam →
SystemError park. No raw memory.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1064 [externC-decl]  (h_subscript)
claim: boxed subscript get.
check: reads `ctx.slots[obj/idx]`, writes `ctx.slots[dst]` (in-bounds); routes through
SUBSCRIPT_GET_FN host seam; None seam → SystemError park naming the type.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1179 [externC-decl]  (h_iter_new)
claim: "`iter(obj)` — boxed protocol build (for-loop entry, S-02-17)."
check: host seam; writes `ctx.slots[dst]` (in-bounds); fail-closed on uninstalled fn.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1204 [externC-decl]  (h_iter_next)
claim: "`next(it)` — one protocol step; VALUE into dst, exhausted flag into st."
check: `ctx.slots[dst]`/`ctx.slots[st]` in-bounds; StopIteration modeled as the st
bool, never entering the exception machinery (CPython FOR_ITER shape).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1232 [externC-decl]  (h_stage_arg)
claim: "Stage one call argument into ctx.args[k] (clif.rs Call lowering)."
check: `if ctx.args.len()<=k { resize(k+1,None) }; ctx.args[k]=ctx.slots[src].clone()`.
The resize makes args[k] in-bounds; slots[src] in-bounds by sizing.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1243 [externC-decl]  (h_truthy_bit)
claim: "Branch-side truthiness: unboxed 0/1 for CLIF brif (no allocation)."
check: `ctx.slots[a].is_truthy() as i32`. In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1249 [externC-decl]  (h_return)
claim: "Return terminator: park the value and complete."
check: `ctx.ret = ctx.slots[v].clone()`. In-bounds.
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1258 [externC-decl]  (h_raise)
claim: "Raise terminator: park the exception object and take the raise edge."
check: `ctx.ret = ctx.slots[v].clone(); 1`. In-bounds. The instance parks in ret (a
free-temp-shaped slot the raise edge never reads as a return value) for the host to
convert (documented at runtime.rs:1265-1272).
verdict: SOUND

### crates/ap-codegen-native/src/runtime.rs:1273 [externC-decl]  (h_suspend)
claim: "Generator suspend: record state, park the yielded value."
check: writes ctx slots for state/value (in-bounds by sizing); suspends the generator
frame through the host. No raw memory.
verdict: SOUND

## tierup.rs (8 sites)

### crates/ap-codegen-native/src/tierup.rs:139 [externC-decl]
claim: `FastPathHandle.ptr` documented `extern "C" fn(*mut ExecCtx)->i32` fast-path entry.
check: FastPathHandle is `#[derive(Debug,Clone,Copy)]` plain data; ptr is the compiler
thread's live finalized entry; blob pinned (pin-until-retire) + leak-on-drop.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:171 [externC-decl]
claim: `OsrEntryHandle` documented `extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer)->i32`.
check: plain-data handle; blob pinned on the compiler thread.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:194 [ufn]
claim: `# Safety` — ptr a live finalized OSR entry (an OsrEntryHandle the driver
handed out); buf a populated OsrTransferBuffer live for the whole call (tier-0 frame
parking discipline — osr.rs).
check: `call_osr_status` transmutes `ptr` to the 2-arg fn and calls it with `buf`. ptr
is a pinned+leaked JIT entry; buf a tier-0 stack slot parked for the call; ctx
exclusive. Sound given the caller upholds the parking discipline.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:199 [externC-decl]
claim: (same `# Safety` as :194).
check: the transmute target fn decl `extern "C" fn(*mut ExecCtx,*const OsrTransferBuffer)->i32`.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:202 [transmute]
claim: ptr→fn transmute.
check: `*const u8`→2-arg OSR fn. Same size; valid pinned entry.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:219 [ufn]
claim: `# Safety` — fast_ptr a live finalized fast-path entry (a FastPathHandle the
driver handed out) and ctx exclusively borrowed for the call — same contract as
Tier1Func::call.
check: `call_fast` transmutates fast_ptr→fn, calls, on status 2 runs the JitEntry's
baseline twin (deterministic cfg lowering keeps slot layout identical). Leak-on-drop
keeps fast_ptr valid.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:224 [externC-decl]
claim: (same `# Safety` as :219).
check: the transmute target.
verdict: SOUND

### crates/ap-codegen-native/src/tierup.rs:224 [transmute]
claim: fast_ptr→fn transmute.
check: `*const u8`→`extern "C" fn(*mut ExecCtx)->i32`. Valid pinned entry.
verdict: SOUND

## tests (3 sites: 2 blocks + 1 transmute)

### crates/ap-codegen-native/tests/osr_entry_tests.rs:131 [block]
claim: `// SAFETY:` code blob alive (baseline outlives the call); ctx exclusive.
check: `unsafe { baseline.call(&mut ctx_ref) }`; `baseline` is a JitFunc owning its
blob (leak-on-drop); `ctx_ref` exclusive, sized `num_slots_of` = num_locals+max_temp+1.
verdict: SOUND

### crates/ap-codegen-native/tests/osr_entry_tests.rs:182 [block]
claim: `// SAFETY:` entry.ptr a live finalized OSR entry handed out by the driver; buf
populated+live for the whole call — the documented precondition of call_osr_status.
check: `unsafe { call_osr_status(entry.ptr, &mut ctx, &buf) }`; buf populated on the
stack and live for the call; entry.ptr pinned.
verdict: SOUND

### crates/ap-codegen-native/tests/tierup_tests.rs:401 [transmute]
claim: (no `// SAFETY:` on the site; comment explains the pointer-stability assertion)
— asserts that drop(t1) leaks the fast blob, so the transmute-and-call contract's
pointers stay readable.
check: `ptrs.push(t1.fast_ptr as usize); drop(t1);` then re-reads the leaked pointers
(the provider leaks mapped code on drop). Same code_ptr→fn contract. Relies on the
leak-on-drop provider (verified in cranelift-jit source).
verdict: SOUND

---

## Summary

Counts (67 sites):
- **SOUND: 65**
- **NEEDS-PROOF: 2**
- **UNSOUND: 0**

### NEEDS-PROOF sites
1. **runtime.rs:134 (ic_cell, block).** JIT path SOUND (ic_len = cell count, exact
   bound, add() in 32-byte cell units → in-bounds). AOT path sets `ic_len` to a
   **byte** count (`slot_count*32`, link.rs:244), so the `slot < ic_len` guard is a
   lax superset that still admits every valid slot but would *not* catch a
   hypothetical out-of-range slot_id in [slot_count, slot_count*32). Proof owed:
   unify the AOT install to carry the cell *count* so both paths use the exact bound.
   Latent, not currently triggered (emitter bounds slot_ids; AOT tier-0-native code
   does not record ICs).
2. **runtime.rs:840 (h_osr_load, externC-decl).** The load side trusts the shared
   OsrPlan for `idx < live_count <= OSR_MAX_LIVE` but adds no release-mode bound
   check, whereas the fill side (h_osr_fill :904) at least `debug_assert!`s.
   Failing scenario: a buggy/corrupted idx reaching h_osr_load does an OOB
   `(*b).slots[idx]` read (a 16-byte Value past the 16-element array) = UB. Proof
   owed / fix: harden h_osr_load with the same `idx < OSR_MAX_LIVE` guard (fail-closed
   park) the fill side has.

### Placeholder / low-substance `// SAFETY:` comments (notes, not defects)
- **runtime.rs:84** (host_data field) — doc prose "helpers transmute it back", no
  `// SAFETY:` block; raw-pointer safety is ap-run's (out of this crate's scope).
- **tierup_tests.rs:401** — comment-only (no `// SAFETY:`); asserts pointer-stability
  across drop, relying on the leak-on-drop provider.

### transmute accounting
Real `std::mem::transmute` call sites in this crate: 4 (clif.rs:155 code_ptr,
clif.rs:1684 fast_ptr, tierup.rs:202 ptr, tierup.rs:224 fast_ptr) — all valid
code-object→fn-pointer transmutes over a pinned/leaked JIT entry of the exact declared
ABI; all SOUND. The 6th "transmute mention" (runtime.rs:84) is a doc comment, not a
call. The `h_osr_load`/`h_osr_fill`/`osr_buffer_header`
`*const u8 → *const OsrTransferBuffer` casts are repr(C) shape-matches, SOUND given
the 8-byte stack-slot alignment == align_of(Value).

All 49 externC-decl helper decls, 7 blocks, 5 ufn, and 4 transmute calls verified
against slot-sizing (`jit_hook.rs:1537 num_slots = num_locals + (max TempId + 1)`),
the cranelift-jit leak-on-drop provider, `FeedbackCell` (repr(C), 32-byte assert),
`OsrTransferBuffer` (repr(C), 264-byte assert, 8-byte alignment), and the
`DEOPT_TABLE` `OnceLock<Mutex>` 02.05e process-global fix.
