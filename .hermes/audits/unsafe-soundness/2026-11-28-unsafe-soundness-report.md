# Full unsafe-Rust soundness audit — 2026-11-28

Answers the question "did we already do a full code audit of unsafe Rust?" with NO
(at that point only the count ratchet + the documentation lint existed, not a
per-site soundness pass). This campaign IS that pass.

## Scope and method

- 757 distinct unsafe sites across all 16 crates (230 `unsafe {` blocks,
  387 `unsafe fn`/`extern "C"` decl lines, 39 standalone `unsafe impl/trait`
  lines, 22 transmute mentions, 3 `static mut`), extracted to per-site
  sheets in `.hermes/audits/unsafe-soundness/percrate-sheets/` with each
  site's SAFETY comment and body.
- 12 parallel read-only reviewer subagents (one per crate / per chunk of
  ap-ce, plus a dedicated 39-site impl/trait reviewer for the standalone
  `unsafe impl`/`unsafe trait` lines the first extractor dropped), each
  re-reading source at every site. Verdict files: one `### path:line
  [kind]` section per site in this directory (`ap-*.md`, `xtask.md`,
  `ap-impl-trait.md`).
- The orchestrator re-verified every UNSOUND and a sample of the
  NEEDS-PROOF claims against source (below). Subagent line numbers for the
  two `select` findings were off by ~200 lines; the bugs themselves are
  confirmed at the true locations.

## Headline verdicts

| verdict | count |
|---|---|
| SOUND | 688 |
| NEEDS-PROOF | 92 |
| UNSOUND | 7 |

(757 block/fn/extern sites from the first 11 reviewers + 39
impl/trait-only sites from the dedicated 12th reviewer = 796 total
judged; the 757 count above already excluded the impl lines. Final:
664+24 SOUND, 80+12 NEEDS-PROOF, 7+0 UNSOUND.)

## The 7 UNSOUND sites (all re-verified against source by the orchestrator)

1. **builtins_modules.rs:13931/13956 `select` read_set negative-fd stack
   corruption** — `to_fdlist` rejects only `fd >= 1024`, never `fd < 0`.
   `select.select([-64], [], [], 0)` makes `fd/64` a negative word index in
   glibc's `FD_SET` → up to 16×8 bytes written BELOW the stack-allocated
   `fd_set`. The SAFETY comment "validated ints, checked < 1024" is false.
   **Exploitable memory-safety bug, top finding of the audit.**
2. **builtins_modules.rs:13992 `select` write_set / retain arm** — same
   root cause on the `FD_ISSET` retain loop (OOB read). One `to_fdlist`
   fix (reject `fd < 0`, CPython parity ValueError) covers both.
3. **exports.rs:143 `PyFloat_AsDouble` null-deref** — `(&*h).payload
   .borrow()` with no null check on `o`. CPython accepts NULL (returns NaN);
   here it is UB.
4. **exports.rs:205 `PyUnicode_AsUTF8AndSize` null-deref** — same shape.
5. **exports.rs:188 `PyUnicode_FromStringAndSize` negative-n wrap** —
   `n as usize` on a negative `n` wraps to a giant len → OOB heap read.
   CPython guards this.
6. **exports_method_mem.rs:345/361 `PyMutex_Lock` self-deadlock** — the
   outer `PYMUTEX` guard `g` (line 345) is held across the whole parking
   loop; lines 351 and 361 re-lock the same non-reentrant
   `std::sync::Mutex` on the same thread → self-deadlock under
   contention. The SAFETY comment "re-lock for wait" is the false half.
7. **aot_runtime.rs:151 capture-point unwind leak** —
   `set_capture_point` / `code()` / `clear_capture_point` are linear; a
   panic in a host callback unwinds past the clear, and the next GC
   fp-chain walk reads a dead frame. Class also at jit_hook.rs:1300/1342/
   1349 (those graded NEEDS-PROOF).

## The 92 NEEDS-PROOF obligations (grouped; full detail in the verdict files)

- **Worker-serialization invariant (the big one):** ~19 ap-ce
  payload-`RefCell`-deref sites + the 39 standalone Send/Sync marker
  impls (ap-obj markers.rs 14, ap-run threading.rs 4 + 8 others,
  ap-codegen-native tierup.rs 3) all rest on the 02.09a P4/P5
  "interior mutation only inside the serialized worker/COLLECT window"
  claim. Post-02.09b (GIL deleted) that invariant is **asserted, not
  machine-enforced** — the proof owed is that no two OS workers ever
  borrow the same instance concurrently. The 12 NEEDS-PROOF markers are
  6 weak types, each carrying `Send`+`Sync`:
  1. **PyList** (ap-obj/markers.rs:52,54; value.rs:453) — the weak one:
     `allocated: Cell<usize>` is mutated OUTSIDE the `items` Mutex in
     `reserve_for` (value.rs:704-710) and `clear` (:832); two workers
     `append`/`clear` concurrently race a non-Sync `Cell`.
  2. **EntryArc** (ap-run/threading.rs:188,190) —
     `Arc<RefCell<ThreadEntry>>`; `try_borrow` fallbacks avoid a panic
     but do not make the shared RefCell machine-Sync.
  3. **CellSlotHandle** (ap-run/cell_slot.rs:29,31) —
     `Arc<RefCell<Option<Value>>>` closure cells; the `frame.rs` borrow
     sites hold no visible table lock.
  4. **Interpreter** (ap-run/frame.rs:729,732) — `frame_stack:
     Mutex<Vec<Arc<Cell<...>>>` and `active_gen_sink: Mutex<Option<
     Arc<RefCell<...>>>` keep Cell/RefCell interiors reachable
     cross-thread; the wrapping Mutex does not Sync the contents.
  5. **SharedDoc / WeakDoc** (ap-run/lxml.rs:157,159,1570,1572) —
     `Arc<RefCell<LxDoc>>`; `doc.borrow_mut()` mutation sites are NOT
     under the DOCS Mutex.
- **ap-gc:** PENDING_MAP_BASE re-key (clif.rs:1532/1539) promised in
  comments but never implemented — the precise-root feed at
  gcmod.rs:1152/1185 is permanently dormant (dormancy is what keeps it
  from firing on broken keys); x86_64 rbp anchoring (rootscan.rs:210)
  has no `-Cforce-frame-pointers`; JIT fp-retention (rootscan.rs:258)
  asserts `preserve_frame_pointers` is set but the flag is never set in
  the cranelift builder (clif.rs:188).
- **ap-codegen-native:** AOT `ic_len` carries a byte count, not a cell
  count (runtime.rs:134 / aot_runtime.rs:143) — the guard is a lax
  superset; `h_osr_load` (runtime.rs:840) has no release-mode bounds
  check the fill side does.
- **ap-aot-crt:** the plain CRT's `register_manifest` cast
  (lib.rs:221) requires 8-byte alignment of `ap_aot_manifest` that
  cranelift-object's align-1 data symbols do not guarantee; the sibling
  hybrid crate measured the failure and switched to word-by-word
  `read_unaligned` — the plain crate never inherited the fix.
- **ap-ce pydantic band:** 5 `from_raw_parts`/`CStr::from_ptr` call
  sites with no SAFETY comment stating the buffer contract; `state.rs`
  `ob_refcnt` is a non-atomic isize read/written across workers
  (formally a data race even though decorative).

## What is NOT in this audit (honest gaps)

- `tests/` blocks (108) were surfaced in the ratchet column but the
  per-site sheets only covered the 4 test blocks that live in
  `tests/common/mod.rs` + the 14 ap-cli/ap-conform/xtask/obj harness
  blocks; the remaining ~90 test-only blocks (mostly the ce_s1 test
  FFI calls, ~66 of them flagged boilerplate in ap-ce-part3) were
  reviewed by the ap-ce reviewer only where they appeared in sheets.
- The 3 `static mut` sites (2 in ap-ce exports_method_mem.rs
  `Py_Version`, 1 comment) are DOCUMENT-KEEP by FFI constraint; no fix
  owed.
- No cargo gate was run on any of this (machine policy: one cargo lane,
  sibling-owned); verification is source-reading only.

## Committed alongside this report

- `3b4c37b` — H4 ratchet gap closed: `unsafe impl/trait` now counted in
  `scripts/unsafe_report.sh` (new column, 42 sites) and its `--clippy`
  mode's grep fixed (it had been matching clippy's text "without a
  safety comment" when clippy prints "MISSING a safety comment", so the
  clippy ratchet had been passing vacuously at count 0).

## Recommended disposition of the 7 UNSOUND

Ranked by exploitability:
1. select negative-fd (stack write) — file as a product-safety fix wave.
2. PyMutex_Lock self-deadlock (liveness) — file as a C-API fix.
3. The 3 exports.rs null/negative guards — one small fix wave.
4. aot_runtime capture-point unwind — scope-guard; fold into the 02.05g
   follow-up.
