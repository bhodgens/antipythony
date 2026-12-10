|# NEXT-T5-SCALAR round 12 — THE __COMMON CACHE IS GROUND-TRUTHED AND THE
|# IDENTITY-STABLE ANCHOR IS IMPLEMENTED, but the GATE IS NOT MET: the
|# probe still rc=139 3/3 (PyArray_Pack+116 blr through LONG_Descr's
|# unwired +0x3c8 tail), and the LONG_Descr tail wire at the deferred
|# phase BUS-ERRORS 3/3 (rc=138). Per discipline: stashed, no commit.
|# Baseline re-verified green after the stash.
|
|Date: 2026-12-07. Branch fix-t5-r12 @ 20f69d52 (worktree
|~/.git/worktrees/fix-t5-r12, CARGO_TARGET_DIR target-r12). Working tree
|CLEAN at close; ALL r12 work (plus the re-landed R11+R9 faces) in
|stash@{0} ("r12: __common cache watchpoint ground truth + identity-
|stable dict anchor …").
|
|## GROUND TRUTH (all first-hand this session)
|
|1. THE CACHE WORD IS THE ZERO-FILL `__common` SECTION. so+0x32c9c8 sits
|  inside `__common` (0x32c598..0x32D938, otool -l) — no file backing;
|  dyld zero-fills it at map time. On our image it holds NON-NULL junk
|  (instruction-byte words like 0xf900110c9b0d398c) by the FIRST
|  `_PyArray_MapPyTypeToDType` call (lldb watchpoint on the load-slid
|  address; old value 0 → new value junk inside the first call).
|2. THE WRITER MECHANISM IS NOT YET PINNED to an instruction. The
|  __PyArray_MapPyTypeToDType disassembly (so+0xd44e0) shows the only
|  legit writer: lazy `PyDict_New` (stub 0x28716c) at d45e4 → `str
|  x0,[x21,#0x9c8]` at d45e8, gated on `cbz x0(cache)` — and the gate
|  never opens on our image because the word is already junk. The junk
|  itself arrives between dyld map and the first registration (suspect:
|  a stray store from the exec prologue / an early numpy walk through a
|  mis-relocated word; NOT chased to the exact store within budget).
|3. REAL-CPYTHON SHAPE (ctypes + PyDict_Next under python3.14 + numpy
|  2.4.3): the cache IS a plain PyDict_New() heap dict, 33 entries, key =
|  the registered PyTypeObject, value = the DType (numpy scalars keyed by
|  their statics at base+0x2f8xxx/0x2f9xxx, builtins int/float/complex/
|  str/bytes/bool keyed by the live CPython types; values the _PyLong/
|  _PyFloat/… DType statics at base+0x2ff1c0 band or heap 0x7faf… blocks).
|  Created lazily at the FIRST MapPyTypeToDType, lives for the process.
|4. THE CONSEQUENCE CHAIN on our image (all live-verified): junk cache ⇒
|  MapPyTypeToDType's lazy-dict path never runs ⇒ PyDict_Contains /
|  PyDict_GetItemRef route through OUR exports with a junk receiver ⇒
|  bad_internal SystemError -1 ⇒ `_PyArray_DiscoverDTypeFromScalarType`
|  `csel x8, xzr, x8, lt` keeps an uninitialized stack word ⇒ discover
|  answers garbage / the RAW static descr ⇒ PyArray_Pack blr's the
|  unwired tail (pc=0xc0000000, address 0x50000c0000000, x0 = LONG_Descr).
|5. THE R9 SIGNED-BLOCK FACE IS GATED by the same wall: with the mint
|  live (SCALAR-CTOR signed-block n=0 type=base+0x2f9828 fires), the
|  crash moves INTO the discover/Pack walk through the stale cache —
|  exactly R9's "do not re-land without the registry fix" prediction.
|6. lldb PYTHON SCRIPTING IS UNUSABLE on this host (Xcode's lldb module
|  is cpython-3.9-only; no python3.9 installed) — every script-mode
|  attempt this session and prior died. WORKING pattern: lldb batch CLI
|  with `-s` command files + breakpoint regex (`breakpoint set -r
|  MapPyTypeToDType` resolves AFTER launch — "pending" is fine),
|  breakpoint command add heredocs, watchpoint on `($pc - 0xa1b18)`
|  (cache word, slide-independent), `register read` AFTER `run` in the
|  same -s file. All addresses must be derived from $pc per run (ASLR).
|
|## WHAT WAS IMPLEMENTED (stash@{0})
|
|- `anchor_numpy_common_cache_from_singleton(singleton, trace)` (state.rs):
|  when the Int64 meta's singleton is the LONG_Descr static (base+0x2f5218),
|  write a leaked identity-stable PyDictObject BLOCK (the R10
|  mint_layout_dict face) INTO base+0x32c9c8. Verified live: the anchor
|  fires ("__common cache already a dict block" on the second call) —
|  the cache word then holds OUR dict block, identity-stable for the
|  process. An EMPTY dict is CPython-faithful for a miss: GetItemRef
|  returns 0 cleanly and discover falls back to known-scalar checks.
|- Same anchor at the ce_bridge signed-block SKIP arm (lookup-miss face).
|- The R11 bulk-wire lookup (`dtypemeta_class_block("numpy.dtypes.Int64DType")`)
|  returns None at wire time even though the same lookup succeeds seconds
|  later at the signed-block arm — UNRESOLVED (registry key timing; the
|  suffix-match "Int64DType" vs "int64" both-ways fails is the suspect).
|  The guaranteed-reached anchor point is the signed-block arm.
|
|## GATE (release target-r12, mtime-verified fresh builds)
|
|- Cache anchor alone: probe rc=139 3/3 — the crash REMAINS at
|  PyArray_Pack+116 with x23 = LONG_Descr and its +0x3c8 tail still
|  unwired (the discover now falls back past the cache but STILL answers
|  the raw static). No advance past the classified stop.
|- Cache anchor + LONG_Descr tail wire ([static+0x3a8]=self,
|  [static+0x3c8]=meta dt_slots, [static+0x8]=meta): BUS ERROR rc=138
|  3/3 — the R11 eager-wiring hazard CONFIRMED at the deferred phase for
|  the LONG static: post-identity exec (InitOperators' remaining ufunc
|  registrations) still reads the static descr band the stores overwrite.
|  REVERTED to anchor-only per gate discipline (ruling comment in code).
|- R11+R9 re-landed + r12 faces: rc=139 3/3. GATE NOT MET. Stashed.
|- Baseline post-stash: probe rc=0 3/3 (the classified ImportError
|  wrapper over OverflowError). Suites at clean HEAD: strdtype 11/0,
|  addtype 10/0, numpyexec 11/0, numpy189 10/0, detach 11/0 (one extra
|  test vs the R11 doc's 10 — extra, all green), values tierup green.
|  PRE-EXISTING FAILURE NOTED at clean HEAD: ap-run
|  `issue176_wrapped_values_never_yielded` FAILED twice (reproducible,
|  common/mod.rs:485) — NOT caused by r12 (fails with the stash applied
|  out and the binary rebuilt from 20f69d52); needs its own triage.
|
|## NEXT stop (classified — THE final wall is now TWO-faced)
|
|(a) THE STATIC-DESCR TAIL PHASE: the tail wire is NECESSARY (Pack walks
|    LONG_Descr's +0x3c8) but BOTH phases tried fail — eager (R11: Bus
|    error in set_typeinfo) and deferred-at-identity-pack (R12: Bus error
|    in the post-identity exec band). The wire must land AFTER the last
|    .so-internal reader of the static descr band — i.e. after
|    `_multiarray_umath_exec` fully completes (the dlopen_and_run_pyinit
|    post-exec seam — R11's env-gated dump already proves that seam
|    works; the R11 stash's exports_dlopen.rs +21 is the scaffold). The
|    deferred-to-post-exec wire is THE priced face.
|(b) THE CACHE-WORD JUNK WRITER: even with the dict anchored, the junk
|    writer is still at large (it wrote BEFORE our anchor; our store
|    wins by ordering today, but any pre-anchor reader sees junk).
|    Watchpoint the word at exec entry (bp at `_multiarray_umath_exec`,
|    wp on the slid cache word) and name the writer.
|(c) The R11 wire lookup miss (Int64 key absent at wire time) — likely
|    fixes itself once (a) moves the wire post-exec (all registrations
|    complete by then).
|Expected walls after: ndarray-machinery / SetItemObject (R4 forecast,
|unchanged). exports_containers.rs untouched throughout r12.
|
|## Files (stash@{0})
|
|- crates/ap-ce/src/state.rs (anchor_numpy_common_cache_from_singleton,
|  anchor_numpy_common_cache, the wire-fn R12 face + gate ruling comment)
|- crates/ap-run/src/ce_bridge.rs (the signed-block anchor call + the
|  SKIP-arm raw-static anchor call)
|- crates/ap-ce/src/exports_t5small.rs, exports_dlopen.rs (R11/R9
|  re-landed faces, unchanged from the R11 stash content)
|- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R12.md (this file)
