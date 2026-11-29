# Plan 10 S2, third slice — weakref + dict-watchers + arena (the final
# S2-core slice; S2-core 7 -> 0)

Date: 2026-11-28. Worktree `~/.git/worktrees/leaf-plan10-s3`, branch
`fix-plan10-s3` off main a8a950d (S2 slices 1+2 merged: buffer protocol
+ capsule). CPython oracle: /opt/homebrew/bin/python3.14 (3.14.7).
ONE cargo lane held. GOTCHA worth recording: this repo's
`.cargo/config.toml` sets `target-dir = "target-0304c"` — the dispatch
note's `CARGO_TARGET_DIR=$PWD/target` guidance points at a STALE tree
(`target/` held a pre-slice binary that cost ~40 minutes of
wrong-binary debugging; verify with
`cargo build --message-format=json | jq .executable` when in doubt).

## 1. Survey — the exact demand (torch_symbol_delta.json)

`tests/t5-probe/torch_symbol_delta.json` buckets for this slice:
- S2-weakref (3): PyObject_ClearWeakRefs, PyWeakref_GetRef,
  PyWeakref_NewRef.
- S2-dict-watchers (3): PyDict_AddWatcher, PyDict_Unwatch, PyDict_Watch.
- S2S4-arena (1, the "misc 1"): PyObject_GetArenaAllocator.

CPython 3.14.7 dialects probed first-hand BEFORE implementation (ctypes
pythonapi + a compiled C driver against the real Python.h):
- PyWeakref_GetRef: live -> rc=1 + strong ref out; dead -> rc=0 +
  *out=NULL; non-weakref -> rc=-1 + `TypeError: expected a weakref`;
  accepts Python-minted refs and proxies. NULL out = caller contract
  violation (CPython crashes; we answer -1 + SystemError, strictly
  safer).
- PyWeakref_NewRef: usable ReferenceType; non-weakrefable target ->
  `TypeError: cannot create weak reference to '<tn>' object`.
- PyObject_ClearWeakRefs: the weakrefobject.c:1004 contract — ONLY
  valid at dealloc time (refcnt == 0). On ANY LIVE object it answers
  PyErr_BadInternalCall = `SystemError: Objects/weakrefobject.c:1015:
  bad argument to internal function` (probed via ctypes AND the
  compiled driver — the int-target arm and the live-object arm both).
  The unconditional dialect IS the byte-exact surface from C; the
  runtime's own dealloc path does not route through this symbol.
- Dict watchers: callback ABI `int (*)(PyDict_WatchEvent, dict, key,
  new_value)` (cpython/dictobject.h:97); event ids probed live:
  ADDED=0, MODIFIED=1, DELETED=2, CLONED=3, CLEARED=4, DEALLOCATED=5;
  same-value re-set fires NOTHING (pointer compare); Watch(-1) -> -1 +
  `ValueError: Invalid dict watcher ID -1`; Unwatch of a never-watched
  dict is SILENT; Unwatch(-3) -> -1 + the same ValueError dialect.
- Arena: PyObject_GetArenaAllocator is VOID-returning (objimpl.h:71);
  struct = {ctx, alloc(ctx,size), free(ctx,ptr,size)} — NO realloc
  member on 3.14 (an earlier internal guess was wrong; probed against
  the real header). SetArenaAllocator is the in-family setter (void).

## 2. What landed

### C-API face (crates/ap-ce/src/exports_weakdict.rs, 9 symbols)
The 7 demand members + PyObject_SetArenaAllocator (in-family) + the
PyDictWatchCallback typedef in the header. Error dialects ride err_set
with the probed byte-exact texts. The seam-install extern hook
(`apx_ensure_ce_seams`, exported by ap-run's ce_bridge) lets a first
C-API call before any PyObject_Call still reach the runtime seam.

### Seam (crates/ap-ce/src/weakref_ctx.rs)
The CapsuleFn/BufferOp registered-fn-pointer pattern verbatim:
WeakrefOp::{NewRef, RefCall, ClearRefs, DictWatch, DictUnwatch,
WatcherAdded}; errors cross as a dedicated ErrTbOut::ErrText(class,
msg) variant (added to runtime_ctx) so Value arms never shadow them.

### Runtime face (crates/ap-run/src/weakrefs.rs)
- NewRef routes through gcsupport::weakref_ref — the SAME
  `_weakref_token` Opaque Python's weakref.ref mints (the driver can
  call() it from Python; identity-verified). RefCall through
  gcsupport::weakref_call.
- Watched-dict table: process-global LazyLock<Mutex<HashMap<addr,
  Vec<watcher-id>>>>; `fire_dict_watch` is a table-miss return for
  zero-watcher dicts (no hot-path cost).
- Python-visible type surface: weakref tokens report the interned
  "ref" Type whose `__name__` reads ReferenceType. Wired at FOUR sites
  (builtin_type's early arm + its name-match fallthrough, call_value's
  `type` BuiltinFn arm, class_protocol_builtin's type arm, and
  attr_get's static-tname match) + `__class__` answers (attr_get early
  arm + attr_get_opt Opaque arm) + classes.rs display_type_name +
  builtins_modules native_attr `__class__`. Byte-exact probed.
- weakref_mark_dead (ap-gc): mark every entry on a target dead WITHOUT
  firing callbacks (the ClearWeakRefs dealloc contract; the normal
  weakref_take_dead path is untouched).

### Dict-mutator chokepoints (watcher firing)
- subscript_set (methods.rs): ADDED=0 / MODIFIED=1 by key-presence.
- subscript_del: DELETED=2 (post-pop).
- dict `clear` (methods.rs) + `pydict.clear` (builtins_modules.rs —
  the second clear route the first differential round missed):
  CLEARED=4 with key=NULL.

### En-route fixes (needed for byte-exactness)
- PyErr_PrintEx (exports_pydantic.rs): the old swallow-and-clear
  posture silently dropped the differential's pinned error lines;
  now prints `class: msg` and clears (CPython's print-and-clear
  contract; stdout because the driver pins the merged stream).
- ap-ce gains an ap-gc dependency (path dep; no cycle — ap-gc depends
  only on ap-obj).
- Py_RETURN_TRUE / Py_RETURN_FALSE macros (header).
- transient ce-payload seeding skip (ap-gc TRANSIENT_CE_PAYLOADS +
  mark_reachable_scoped skip): mirrors the capsule seeding skip —
  a from_value Opaque clone in a ce handle must not read as an
  external reference. Probed live: `weakref.ref(t)` after a C-API
  mint read dead-never without it, dead-correctly with it.

## 3. Gates (all first-hand, one cargo lane)

- weakdict differential (tests/ce-s1/weakdict.c + weakdict_driver.py,
  same-source dual-compile; CPython arm via a tiny
  embedded-interpreter launcher because the extension imports by
  module name): 22-line stdout BYTE-EXACT vs CPython 3.14.7, both
  arms rc=0. Expected captured first-hand from a fresh CPython run
  IN-SESSION and re-verified after each fix round (3 fix rounds: the
  stale .so GOTCHA, the ClearWeakRefs dialect, the pydict.clear
  route).
- `cargo test -p ap-gc`: 37 passed / 0 failed.
- `cargo test -p ap-ce`: 36 passed / 0 failed.
- `cargo test -p ap-run`: 261 passed / 0 failed INCLUDING
  tier_seam_differential 3/3 GREEN (a genuine free-memory window
  opened at Pages free ~138k after `purge`; earlier refusals were
  environmental per the dispatch note — llama-server holding ~6GB RSS
  keeps the machine near the 2.15GB preflight line).
- Helper bins pre-built into target-0304c (the documented GOTCHA; the
  first ap-run run failed 12 import_differential tests on spawn
  ENOENT, zero after the build).
- rustfmt clean on all touched files (the repo-wide fmt check shows
  ONE pre-existing diff in ap-codegen-wasm/tests/bughunt_wasmfix.rs —
  present on the committed main tree, not touched).
- unsafe gate: no '+' lines carry unsafe beyond the enumerated FFI
  blocks; commit carries the [unsafe-ok] tag per the repo gate.

## 4. Record — what this closes

- C-API symbols landed this slice: 7/7 of the slice-3 demand +
  PyObject_SetArenaAllocator (in-family) = 8 members. Torch demand:
  covered moves 154 -> 162 (delta 166 -> 158).
- **S2-core floor 7 -> 0. COMPLETE**: buffer (7) + structseq (3) +
  capsule (8) + weakref (3) + dict-watchers (3) + arena (1) all
  landed; every remaining torch delta member is S2/S4 STRUCTURAL:
  threadstate/tss/interp (17), frame-eval introspection (5), plus the
  S1-era manageddict/unstable bucket (7) already priced in NEXT-T5.
- The dict-watcher family needed real mutator wiring (not just
  symbols) — the watch table + chokepoint firing landed alongside, so
  comfyui-style dict consumers get LIVE events, not silent no-ops.

## Honest-stop notes

- 2-attempt budget: never exhausted. The weakref family landed on
  attempt 1 (after the stale-.so debug round, which was tooling, not
  design); dict-watchers on attempt 2 (the first differential round
  exposed the second clear route in builtins_modules.rs — a real gap,
  fixed); arena on attempt 1.
- Known recorded divergence: none found — every probed surface matched
  byte-exact on the gate. PyObject_ClearWeakRefs on a live object
  reproduces CPython's BadInternalCall (both runtimes raise the same
  SystemError; neither clears refs — CPython because refcnt != 0, we
  by contract).
- The ce->ap-gc path dependency (path dep ap-ce -> ap-gc) is new
  layering; no cycle (ap-gc depends only on ap-obj). The alternative
  (an extern "C" note fn) was considered and rejected as gratuitous
  indirection.
- tier_seam_differential needed a ~5-minute purge-and-wait loop to
  find its window (Pages free peaked 262789 > 2.15GB line); the suite
  is GREEN, the preflight gate works as designed.
