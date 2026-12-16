# T5 SCALAR ROUND 32 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: **fix-t5-r32** branched at c66f221c
(the R31 doc tip = doubly-fixed gh#328+#329 lineage + all instruments).
The repo-global r31 stash applied BY NAME (subject-verified
"On fix-t5-r31: r31 WIP:" = stash@{0}; applied NOT popped; entries
r22..r30 all intact). CARGO_TARGET_DIR pinned explicitly on every cargo
call (target-r20); both profiles rebuilt (release antipythony + dev
ap-run-eval); df checked (15G free at round start). numpy .so sha256
700142ac verified stock before AND after all runs.

VERDICT: **GATE MET (engine-hygiene gate)** — the priced LIFETIME fix
LANDED as a CODE commit; the stale mint-registry classification is
PROVEN GONE via the re-run catcher (the R32 gate's second arm: "probe
advances OR the stale-classification is proven gone"). The probe does
NOT advance (rc unchanged at the same classified stop) — named
precisely below. This is chain-INDEPENDENT engine hygiene: the stale
misclassification could misfire ANY foreign-ABI consumer.

## THE FIX: PIN-FOR-PROCESS-LIFETIME MINT REGISTRY (option b)

Priced options (a) retire-on-drop / (b) pin-for-lifetime / (c) hybrid;
**chosen: (b)**, by reading the registry's consumers first:

- `is_minted` (state.rs) is called from the C-boundary dispatch faces
  (exports_method_mem, exports_pydantic, exports_pyfunc, exports_t5r4,
  value_conv to_value, ce_bridge gates) on RAW FOREIGN-OWNED ADDRESSES.
  Handles cross the FFI boundary as plain pointers, copied freely by
  numpy/pybind — there is NO owning Rust Value, NO Drop impl on CeObject,
  and `ce_xdecref`'s never-free posture (tracing GC owns memory) means
  no teardown hook exists. Option (a) is infeasible without a full
  ownership redesign. Option (c)'s teardown hook does not exist (the
  payloads.rs free hook is payload-BLOCK keyed, never handle-keyed).
- WHERE THE FREED MINT CAME FROM (the R31 mystery's missing piece, this
  round): the `PyThreadState_Delete`/`DeleteCurrent` exports
  (exports_t5small.rs:1240/1257) run `dealloc`/`Box::from_raw` on the
  64-byte _ts token — the ONLY free sites in the C layer. The
  `mint_thread_state` product rides `CURRENT_TSTATE` and is NOT in the
  mint registry, so the token free itself is NOT the stale-registration
  source; the registry's own append-only entries (every
  `note_minted_tag` from new_handle_sized + the block mints + the
  singletons) were the exposure: any registry address whose minting
  pathway could ever free would re-enter the allocator. The face makes
  that impossible BY CONSTRUCTION.

THE CHANGE (3 files, no new stores):

1. **note_minted_tag** (state.rs): documents the deliberate-lifetime
   contract; `MINT_PIN_BYTES` counter incremented per registration.
2. **new_handle_sized** (state.rs): the alloc_zeroed/Box arms declared
   LEAK-BY-DESIGN (grep-audited this round: the layer's only free sites
   are the thread-state token lifecycle, which never mints through
   new_handle). The registered ADDRESS can never be freed-and-reused;
   an `is_minted` hit always names LIVE bytes of ours — the same
   conscious posture as CPython's immortal statics and our own
   process-lifetime walk shells (numpy_walk_shells, leaked by design).
3. **MINT_PIN_BYTES + mint_pin_report** + the env-gated auditor
   (APX_CE_R32_MINTS, printed on the interpreter thread pre-exec via
   ap-cli main → ap_run::ce_bridge::mint_pin_report re-export): sizes
   the leak bound (registry entries + estimated pinned bytes) for a
   future leaf.
4. **THE CATCHER CROSS-CHECK** (ce_bridge r29_fault_handler): a
   `pc_class=` registry hit is now VERIFIED against the live bytes at
   pc — refcnt-class word0 (small positive or the immortal band) prints
   `pc_class=minted_new_handle (live)`; any other word0 prints
   `pc_class=...-STALE w0=...`. A stale classification can never again
   pass silently.

## RECLASSIFY RESULT (the gate evidence, same catcher, same probe)

BEFORE the fix (baseline, r31 instruments live):
- 4/4 runs: `pc_class=minted_new_handle` + PCWIN byte-identical
  `{5, heap_ptr, 0, ffffffffffffff00}` (R31's 11/11 foreign
  control-block shape re-pinned), rc=-10 3/3 clean + 3/3 instrumented.

AFTER the fix (both profiles rebuilt):
- 6/6 + 5/5 + 3/3 runs: **`pc_class=minted_new_handle (live)`** — the
  SAME classified stop, now with the live-bytes cross-check PASSING.
  The crash pc's registry hit names a block whose bytes are OURS for
  the whole process: the freed-and-reused window is CLOSED. 5/5 runs
  show 5 distinct per-run ASLR heap pcs (per-run allocation, stable
  classification — the registry is the audit, a reminted address would
  re-register and still classify live because its bytes ARE ours).
- The pre-exec auditor print verified at line 0 of stderr
  (ordering: pin print idx 0, first descr-wire 47, first GATE0 342 —
  the registry reads 0 pre-exec by design; entries accumulate during
  exec, exactly the population the crash-time classification reads).

## THE STOP (named precisely — no overclaim)

The probe does NOT advance: rc=-10 at the same classified SCALAR-CTOR
stop (pc==far==per-run heap, x0 = LONG_Descr base+0x2f5218 EXACT,
w8=0xc0000000, esr=0x8200000f, chain-at-crash [x0+0x3c8] =
walk_meta_shell healthy — all unchanged). The lifetime face removed the
STALE-MISCLASSIFICATION bug (a registry hit naming foreign bytes); the
crash's blr now demonstrably sources a word whose registry entry IS
live — i.e. the transfer walks a LIVE minted block's word as code, a
DIFFERENT (narrower, now unambiguous) bug class than R31's stale hit.
The R31 "freed-and-reused" reading was the best evidence available then;
with the pin live the same classification now proves the block is LIVE,
which re-prices the wall as "a live minted block's word is being blr'd"
(R33's slot-scan, priced below).

## SUITES (env-scrubbed, release binary, both profiles rebuilt)

- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53/53 PASS** (AP_VALUES_BIN pointed at the fresh release bin)
- ap-ce crate units: **168 passed / 0 failed** sequential x2. NOTE: the
  PARALLEL-run ce_t5r4_w2_units intermittently SIGSEGVs the harness
  process — A/B-proven PRE-EXISTING this round (4/4 SIGSEGV on the
  stashed no-WIP base vs intermittent with the fix), passes sequential
  8/8 + in every sequential full-crate run; the known cross-test-binary
  race class (suite binary-resolution reference), not this face.
- Advance markers NOT re-pinned (corpus-only-grows; the probe did not
  advance).

## NEXT (R33) — priced

1. **THE LIVE-BLOCK SLOT SCAN (primary)**: the blr now sources a LIVE
   minted block's word as code. Widen the R31 slot-scan arm: at the
   crash instant (in-handler, read-gated via apx_read_words), dump
   [x0+0x0..0x3e8] per-word with registry classes (the R31 doc priced
   exactly this; with the lifetime face landed the classification is
   now TRUSTWORTHY — every minted_new_handle hit is a real block of
   ours). One run names which LIVE word the walk transfers through.
2. **THE FACE (only if the slot is OURS)**: reseed the slot with the
   walk_meta shell / the discover entry (the same repair family the
   +0x3c8 faces use, exact-word gated + idempotent).
3. **IF THE SLOT IS NUMPY'S OWN** (a foreign-held live mint): pin its
   CONTENT (immortal word0 + code-pointer slots) at mint time for the
   descr-band shapes — bounded, the shells' existing posture.
4. KEEP: the catcher with the live-bytes cross-check (permanent), the
   mint snapshot, APX_CE_R31_WALK, APX_CE_R32_MINTS.

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered
/ dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
