# unsafe soundness audit — ap-gc (sheet: /tmp/unsafe_audit/percrate/ap-gc.txt, 12 sites)

Repo: /Users/caimlas/git/antipythony. READ-ONLY audit. Sheet kind key: [block] = `unsafe { }` block, [ufn] = `unsafe fn`.

## Open-item checks requested by the task

- **M12/C9 `GilSendPub`**: `grep -rn GilSendPub crates/` (and `unsafe impl` in ap-gc) = **zero hits**. `crates/ap-gc` has NO `unsafe impl Send+Sync` at all. The retired load-bearer is actually gone from the tree (consistent with 02.09a P3/P4). No UNSOUND from this item.
- **gcsupport.rs:74 AtomicU64 comment** (ap-run/src/gcsupport.rs:70-77, checked because the task names it): comment "was `static mut u64` — a true data race once finalizer minting goes concurrent. AtomicU64 fetch_add is the whole fix" is **accurate**: `FINALIZER_SEQ` is `AtomicU64`, minted via `fetch_add(1, Relaxed)+1` (gcsupport.rs:76). Multiple worker threads mint finalizers under no-GIL (02.09b), so the old `static mut` read/would be a true data race; Relaxed is adequate (seq index only, no sync edge owed — the index is just a token, not a publish). Comment verified, no finding.

---

### crates/ap-gc/src/gcmod.rs:1152 [block]

claim: `// SAFETY` (gcmod.rs:1144-1151): slot_addr = frame_fp + slot.fp_offset is an interior stack address named by the safepoint map compiled for this JIT frame; `mapped_frames_from` resolved it against a live captured fp chain so the frame is on-stack and live for the whole walk; slots hold 16-byte Values whose first word is the heap payload pointer, so reading one usize cannot fault or misinterpret memory.

check:
- Walker entry: `walker_fp = crate::rootscan::capture_point()` (gcmod.rs:1135) — thread-local `CAPTURE_POINT` (rootscan.rs:155-169), written ONLY by the ap-run JIT seam at `jit_call_body` (ap-run/src/jit_hook.rs:1300, sets; :1364, clears on the single exit path) and `aot_runtime.rs:148-153` (sets; clears immediately after the call). Same-thread read: the captured fp's frame (the `jit_call_body` host frame whose local `ctx` holds the slot array) is live until the clear, so the chain start and every frame above it on the thread's own stack are mapped. Liveness of the chain itself: SOUND.
- BUT the premise "the safepoint map compiled for this JIT frame … resolved it against a live captured fp chain" is only vacuously true today: `register_compiled_safepoints` registers keys as `PENDING_MAP_BASE + ret_off` (crates/ap-codegen-native/src/clif.rs:1532, PENDING_MAP_BASE = 0x0001_0000_0000, clif.rs:1539) and the comment (clif.rs:1526-1531) promises the placeholder is "replaced by the real base at finalize" — **no such re-key code exists anywhere in the tree** (grep for re-key/PENDING_MAP_BASE hits only the registration site). Real walk return addresses therefore never match the registry keys; `map_for_return_address` misses, frames count as UNMAPPED (rootscan.rs:322-326), and the deref at gcmod.rs:1152 is never executed on the live path (today the declared set is also empty — clif.rs:280-293 — so the registry is empty too).
- Alignment claim (16-byte Value slots ⇒ aligned usize read): holds IF a map ever resolves (Cranelift UserStackMap spill slots are 16-aligned; offset math sp_off−frame_to_fp_offset preserves alignment, clif.rs:1508-1521).

verdict: NEEDS-PROOF (dormant on the live path; the claim's load-bearing parts are unproven or false-in-pending). Proof owed: (1) the PENDING_MAP_BASE→real-blob-base re-key at finalize (clif.rs:1539) — without it this read can never fire, and the 02.05c pointer-typed-CLIF enablement ships with a permanently-broken precise-root feed; (2) frame-pointer retention: rootscan.rs:237-240 asserts "every frame on the chain … was built with frame-pointer retention (Cranelift `preserve_frame_pointers`)", but cranelift-jit `cranelift_native::builder()` at clif.rs:188-190 sets no such flag and no `preserve_frame_pointers` setting exists in the codebase — unproven for x86_64 Linux (aarch64 ABI maintains x29 unconditionally; primary target is aarch64).

fix: (1) implement the two-phase key re-key at `finalize_definitions` (cranelift-jit exposes the allocation base; re-register with `base + ret_off` and remove the placeholder entry) or delete the "replaced at finalize" comment and re-key inline post-finalize; keep `PENDING_MAP_BASE` entries inert until re-keyed. (2) Pin frame-pointer retention in the cranelift flags builder (`set("preserve_frame_pointers", "true")` per-function setting) or document+test it; re-audit this site when 02.05c turns the declared set non-empty.

---

### crates/ap-gc/src/gcmod.rs:1185 [block]

claim: `// SAFETY` (gcmod.rs:1177-1184): verbatim duplicate of the 1152 comment — interior stack address named by the safepoint map; live captured fp chain; 16-byte slot first-word read.

check:
- This is the 02.09b P6 **census fan-out** (gcmod.rs:1161-1193): `crate::active_capture_points()` (census.rs:107-113) snapshots every registered mutator's `capture_slot: Arc<AtomicUsize>` under the MUTATORS mutex, each slot written with `Release` by the OWNING thread at its JIT re-entry seam (gcsupport.rs:1794/1967 `set_capture_mirror`, jit_hook.rs:1303-1307/1368-1372) and re-loaded `Acquire` at snapshot time. Ordering discipline (own-thread Release store / collector Acquire load of the same slot) is correct.
- Foreign-thread hazard: the walk at gcmod.rs:1173 dereferences `frame_fp`/`frame_fp+8` and slot addresses on ANOTHER thread's stack. A mutator blocked at the COLLECT rendezvous is quiescent (gcmod.rs:1265-1275 doc), but the census also walks slots of threads that are NOT blocked at the rendezvous (gcmod.rs:1161-1166 comment says "walk EVERY live mutator"). No synchronization with the owning thread protects its stack slots: the owner may be mid-helper with a rebinding in flight, or its captured frame may have exited between the slot load and the walk (exit stores slot=0 BEFORE the frame dies, but the collector already loaded the stale non-zero value). That is a stack use-after-free window — bounded (reads 16-byte stack slots of a live, still-mapped thread stack; stack regions are never unmapped while the thread lives), but not proven safe.
- Same dormancy as 1152: map keys are the unre-keyed PENDING placeholders, so `mapped_frames_from(census_fp)` returns an empty vec today and the deref is not executed.

verdict: NEEDS-PROOF. Proof owed: (1) no-use-after-free of a foreign thread's stack slots under a concurrent mutator — either quiesce all census'd mutators for the walk (rendezvous-only census) or add per-slot validation; (2) the PENDING_MAP_BASE re-key (same root cause as gcmod.rs:1152 — fix both together); (3) fp-retention for non-capturing threads' chains.

fix: gate the census walk to mutators that are registered AT the collect rendezvous (blocked => stable frames), or add a per-thread "quiesced-for-gc" flag the walk skips if unset; re-key pending maps at finalize; keep the Relaxed→Acquire pairing as-is (it is correct).

---

### crates/ap-gc/src/rootscan.rs:184 [ufn]

claim: `# Safety` (rootscan.rs:175-182): `fp` must be the caller's own frame-pointer base read via inline asm at the JIT entry seam; the frame must stay live until `clear_capture_point` on the same thread; a stale capture makes the collector read dangling stack memory — the seam MUST clear on every exit path.

check:
- The body (`CAPTURE_POINT.with(|c| c.set(fp))`, :185-186) is a plain thread-local store — the function itself is trivially safe; the unsafeness is pure caller-contract.
- Real callers: jit_hook.rs:1300 `set_capture_point(caller_frame_pointer())` with clear at :1364 on the single return path of `jit_call_body` (no early return between set and clear — verified :1300-1364); aot_runtime.rs:151/153 set-then-clear immediately around the AOT call. Both satisfy "clear on every exit path" and "same thread". The `allow(dead_code) // consumed by the ap-run jit_hook seam` tag matches.
- Residual gap inherited from `caller_frame_pointer`: the "caller's own frame-pointer base" only exists if the caller frame is FP-anchored (see rootscan.rs:203/210 site).

verdict: SOUND (caller-contract discipline verified at both call sites; same-thread + clear-on-exit holds). The frame-pointer-anchoring assumption is carried by the :203/:210 sites and by gcmod.rs:1152, not by this store.

---

### crates/ap-gc/src/rootscan.rs:203 [block]

claim: `// SAFETY: reads the frame-pointer register; pure, no memory access.` (aarch64 arm, `mov {}, fp` with `options(nomem, nostack)`).

check: `mov {out}, fp` copies x29 into a general register — a pure register read, no memory operand; `nomem`/`nostack`/no-inputs are exactly right; on aarch64 x29 is reserved from the general allocator (ABI frame pointer), so the read is well-defined regardless of allocator use. On aarch64 the ABI mandates the FP chain for non-leaf functions (rustc emits the prologue), so the value read is the genuine frame base.

verdict: SOUND (aarch64 — primary target).

---

### crates/ap-gc/src/rootscan.rs:210 [block]

claim: `// SAFETY: reads the base-pointer register; pure, no memory access.` (x86_64 arm, `mov {}, rbp`).

check: Same shape: pure register read, correct clobbers. BUT rbp on x86_64 is NOT ABI-maintained: rustc only keeps the frame chain when `-Cforce-frame-pointers` is set; without it, `rbp` may hold garbage for leaf frames and the compiler may repurpose it. `caller_frame_pointer()` therefore returns an undefined value on x86_64 builds that don't force FP — which silently poisons `set_capture_point` (walk starts at garbage; the monotonic+depth guards bound the damage to "walk nothing / bounded bogus walk", and the empty-maps dormancy makes it a no-op today, but the contract at rootscan.rs:246-247 "walk bottoms out at a legal root" is broken). No `preserve_frame_pointers`/`-Cforce-frame-pointers` setting exists in the codebase (greps in ap-codegen-native + .cargo/config.toml: empty).

verdict: NEEDS-PROOF (x86_64 only). Proof owed: the caller's own frame is FP-anchored — either build with `-Cforce-frame-pointers` (document it as a build invariant for x86_64) or replace the register read with a compiler-emitted frame-base (e.g. capture via `#[frame_pointer]`-guaranteed prologue / a compiler intrinsic) so the value is defined even when FP is absent. aarch64 (primary target) needs nothing.

fix: add an x86_64 build invariant (`-Cforce-frame-pointers=always` or `windt`) pinned in docs/test-interpreter-lock-policy-adjacent build docs, or make the x86_64 arm return 0 (walk-never-starts, floor holds) until the invariant lands.

---

### crates/ap-gc/src/rootscan.rs:258 [ufn]

claim: `# Safety` (rootscan.rs:249-257): `first_fp` must be a valid frame-pointer base for a LIVE frame on the calling thread's stack; every dereference walks the chain per the contract (FP-retention, [fp]=caller fp, [fp+8]=return address); monotonic + depth guards make a corrupted link a bounded stop; "callers inside the collector use the captured-at-safepoint fp handed up by the codegen trampoline, never a synthesized value."

check:
- Walk code (:258-285): reads `*fp` and `*(fp+8)` per iteration; stops on `fp==0`, `saved_fp==0 || saved_fp < fp || saved_fp == prev_fp` (:277), and depth 16384 (:262, :291). Guards bound every deref to one of: (a) a live same-thread stack frame, or (b) one bounded step into an adjacent-live or unmapped region (stacks are never unmapped while the thread lives; the owning thread's own stack is always readable by itself — for the foreign-thread census case the hazard is flagged at gcmod.rs:1185, not here).
- The monotonic guard (`saved_fp >= fp`) is only guaranteed on the main/stack region; macOS trampoline frames and same-address re-entry violate it — the stop is fail-toward-floor (documented, :273-276), so it is a false-MISS (benign: the subtract-refs floor covers missed roots, rootscan.rs:338-352).
- The unproven premise "every frame on the chain … built with frame-pointer retention" (rootscan.rs:238-240): no `preserve_frame_pointers` flag anywhere in cranelift builder code (clif.rs:188-190), no rustc `-Cforce-frame-pointers` invariant. On aarch64 the JIT region is FP-anchored by ABI; x86_64 Linux is unproven.
- "captured-at-safepoint fp … never a synthesized value": true for production callers (jit_hook/aot_runtime); the test callers synthesize values into owned buffers — legal because the tests own those buffers (verified per-site below).

verdict: NEEDS-PROOF. Proof owed: frame-pointer retention across the whole walked chain (JIT frames AND the host frames between the capture point and the root) — pin `preserve_frame_pointers` in the cranelift flags (or the equivalent for AoT objects) and an x86_64 `-Cforce-frame-pointers` build invariant; the aarch64 case can be closed by an ABI argument.

fix: set the cranelift per-function `preserve_frame_pointers` true in `settings::builder()` at clif.rs:188 (and the object-emitter twin), document the host-side FP invariant, and re-run this audit when 02.05c populates the maps (until then the walk is inert — maps never resolve, see gcmod.rs:1152).

---

### crates/ap-gc/src/rootscan.rs:319 [block]

claim: `// SAFETY: 'first_fp' is captured from a live frame per the raw walk contract above; the guards bound every iteration.`

check: `mapped_frames_from` (:316-330) is a safe fn that calls the unsafe `fp_chain_walk` once with the caller-supplied fp; all map resolution uses the `RwLock<Option<HashMap>>` read path (rootscan.rs:146-149). It delegates the entire contract to `fp_chain_walk` — no additional memory access of its own. Production callers: gcmod.rs:1137 (own-thread capture) and gcmod.rs:1173 (census, foreign-thread — hazard carried there). No independent hazard in this block.

verdict: SOUND as written (pure delegation; the owed proof is the fp_chain_walk chain-retention proof, recorded at rootscan.rs:258). No fix needed here.

---

### crates/ap-gc/src/rootscan.rs:497 [block]  (test: walker_stops_at_null_link)

claim: `// SAFETY` (rootscan.rs:493-496): `base` is a live local `[0usize; 4]` buffer owned for the whole walk; two writes build one synthetic frame trailer; the null saved-fp terminates the chain on the first frame, so the walker dereferences only this buffer.

check: `buf` (32 bytes) is scoped past the whole unsafe block; writes at `base+0` and `base+8` are in-bounds; `fp_chain_walk(base)` reads `*base` (=0, terminator) and `*(base+8)` (=0x5aa3) — both in-bounds — and stops immediately (saved_fp==0, rootscan.rs:277). No other memory touched.

verdict: SOUND.

---

### crates/ap-gc/src/rootscan.rs:518 [block]  (test: walker_stops_at_non_monotonic_link)

claim: `// SAFETY` (rootscan.rs:514-517): `base` addresses a live local buffer owned for the whole walk; the written link is deliberately below the current fp, so the monotonic guard stops before dereferencing it — only this buffer is read.

check: In-bounds writes (`base+0`, `base+8`); `fp_chain_walk(base)` reads both words, reports one frame, and stops at `saved_fp(bogus) < fp(base)` (:277) BEFORE following the bogus pointer. The guard does exactly what the comment claims; `bogus` is never dereferenced.

verdict: SOUND.

---

### crates/ap-gc/src/rootscan.rs:539 [block]  (test: walker_depth_guard_bounds_runaway_chains)

claim: `// SAFETY` (rootscan.rs:536-538): every fp the chain links to (`base + i*16, i < n`) is inside this live n*2-usize heap buffer the test owns for the walk's duration; the terminating link is null.

check: `buf = vec![0usize; 128]` (n=64 ⇒ 64*2 words, 512 bytes) lives until end of block; the loop writes `base + i*16 + 0/8` for i<64 ⇒ max address `base + 1008`, in-bounds (buffer is 512 bytes = `base+0..base+512`; last write at i=63: base+1008 — **in-bounds?** 1008 < 1024? n*2 usize words = 128 words = 1024 bytes; i*16 with i=63 → 1008, +8 → 1016 < 1024 ✓). Chain is strictly ascending (monotonic guard passes at every step, :277), terminates at null at i=63; walk yields 64 frames (< FP_CHAIN_MAX_DEPTH 16384, no depth-trip). `walked_frame_count()` counter read is atomic Relaxed (rootscan.rs:283). All reads stay inside `buf`.

verdict: SOUND.

---

### crates/ap-gc/src/rootscan.rs:570 [block]  (test: mapped_frames_joins_walk_and_maps, mapped arm)

claim: `// SAFETY` (rootscan.rs:567-569): `base` addresses a live local buffer owned for the whole walk; the written trailer builds one frame with a null caller link, so only this buffer is dereferenced.

check: `REG_LOCK` held for the whole body (:561) so the global `SAFEPOINT_MAPS` registry is stable for the test; `register_safepoint(ra, ...)` with synthetic ra=0x5aa6 (never dereferenced — pure HashMap key, rootscan.rs:101-121); local `buf` trailer identical to the :497 shape; `mapped_frames_from(base)` reads in-bounds and resolves the registered map. Second arm at :584 uses a fresh `buf2`, same shape, unmapped return address ⇒ counted not dereferenced. No hazard.

verdict: SOUND.

---

### crates/ap-gc/src/rootscan.rs:584 [block]  (test: mapped_frames_joins_walk_and_maps, unmapped arm)

claim: `// SAFETY` (rootscan.rs:581-583): same shape as the block above — a live local buffer holds one synthetic frame (null caller link), so the walk stays inside this test's memory.

check: In-bounds writes to `buf2`; return address `0x0c0f_ffee` (synthetic, :586) is unmapped ⇒ `mapped2` empty, `unmapped_frame_count()` bumped (rootscan.rs:322-326). Only `buf2` memory touched.

verdict: SOUND.

---

## Summary

Counts (12 sites = gcmod.rs:1152, gcmod.rs:1185, rootscan.rs:184, 203, 210, 258, 319, 497, 518, 539, 570, 584):
- **SOUND = 8** — rootscan.rs:184 (ufn), 203 (aarch64 asm), 319, 497, 518, 539, 570, 584.
- **NEEDS-PROOF = 4** — gcmod.rs:1152, gcmod.rs:1185, rootscan.rs:210, rootscan.rs:258.
- **UNSOUND = 0**.
- Open-item disposition: `GilSendPub` `unsafe impl Send+Sync` **confirmed absent** from the tree (grep empty; no `unsafe impl` in ap-gc) — retired item closed, no UNSOUND. gcsupport.rs:74 `AtomicU64` "true data race" comment **accurate** (FINALIZER_SEQ is AtomicU64, fetch_add at :76; the race was real post-no-GIL).

NEEDS-PROOF obligations owed (4 proofs):
1. **PENDING_MAP_BASE re-key** (clif.rs:1532/1539) — the two-phase "replaced by the real base at finalize" re-key is promised in comments but **does not exist**: safepoint maps register only under the 0x0001_0000_0000 placeholder, so real walk return addresses never resolve; the precise-root feed (gcmod.rs:1152/1185 reads) is permanently dormant until it lands. Root cause shared by both gcmod sites. Owed by 02.05c when the declared GC-value set turns non-empty — until then the dormancy is load-bearing and the audit cannot close the reads as SOUND.
2. **Foreign-thread stack read UAF window** (gcmod.rs:1185 / census) — the P6 census walks other mutators' captured fp chains with no quiesce of the owning thread; the owning thread may be mid-rebinding or its frame may exit after the slot load (slot=0 is stored before frame death, but the collector already holds the stale value). Bounded, stack never unmapped while thread lives, but unproven. Owed proof: rendezvous-only census or a per-thread quiesced flag.
3. **x86_64 frame-pointer anchoring** (rootscan.rs:210 + the whole :258 chain contract) — no `preserve_frame_pointers` cranelift flag and no `-Cforce-frame-pointers` build invariant exist; `mov {}, rbp` reads an undefined register on x86_64 Linux without the invariant. aarch64 (primary target) closes by ABI argument. Owed: pin the invariant or make the x86_64 arm return 0 (floor holds).
4. **JIT-region fp-retention** (rootscan.rs:258 contract) — the walk assumes every JIT frame on the chain has the [fp]/[fp+8] trailer; unproven for the cranelift-emitted region under default flags (same flag as #3). Owed: set the flag in `settings::builder()` at clif.rs:188 + object-emitter twin, document, re-audit at 02.05c.

Placeholder-comment list (comments that document a mechanism that is not (fully) implemented — flagged in this crate family, not counted as sites):
- clif.rs:1526-1531 + :1539 — "replaced by the real base at finalize" re-key **not implemented** (PENDING_MAP_BASE placeholder keys are never re-keyed; maps stay inert). Placeholder-of-a-deferral.
- rootscan.rs:237-240 — "compiled with frame-pointer retention (Cranelift `preserve_frame_pointers` semantics + our prologue discipline)" — the flag is asserted, never set (ties to proof #3/#4).
- rootscan.rs:354-358 — `ConservativeFloorGuard` "no runtime state today … the MMTk swap (stage 2) has the seam where a per-thread floor LEVEL … would land" — acknowledged stage-2 placeholder, benign (policy pinned, struct inert).
- No `// SAFETY: PLACEHOLDER`-style marker comments exist anywhere in the 12 sites (all carry real invariant text or the noted test-local claims).
