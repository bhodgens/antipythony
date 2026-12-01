# NEXT-T5-OPAQUENAME — the foreign-type __name__ face; torch chain PAST the
# '__name__' AttributeError; the sibling-wave workspace gate is RED (re-verified)

Leaf T5-OPAQUENAME (main checkout, base main @ 75e33802). Two parts.

## PART 1 — the parent-delegated workspace re-verify (READ-ONLY; no code changes)

`cargo test --workspace` on main@75e33802 (the 69-commit sibling bughunt-opens
wave's own gate claim was unverified), fresh CARGO_TARGET_DIR=target-t5verify,
CARGO_BUILD_JOBS=4, ONE lane, protocol-correct helper pre-build (ap-cli,
ap-host, ap-aot-crt, ap-aot-crt-hybrid debug + ap-cli release first).

**VERDICT: RED.** 164 suites: 1004 passed / 11 failed / 18 ignored; 5 failing
targets (log /tmp/t5_verify_ws_full.log, EXIT:101):

1. `-p ap-run --lib` — `surr_codec` x7 (utf8_strict_surrogate_run,
   utf8_strict_surrogate_single, ascii_latin1_messages, utf16_decode_pairs_and_lone,
   utf16_encode_strict_and_pass, utf8_decode_strict_and_handlers,
   utf32_surrogate_range_message). ROOT CAUSE (bisected): 005d9990 (issue #60)
   moved UnicodeError e.args to the structured 5-tuple
   (encoding, object, start, end, reason) — surr_codec's `fmsg()` test helper
   still reads `e.args.first()` and now gets the ENCODING string ("utf-8")
   instead of the message. TEST-SIDE staleness, not an engine regression
   (the structured face is the CPython-exact behavior #60 wanted).
2. `-p ap-cli --test stdlib_modules_differential` —
   `timeit_core_surfaces_differential`: `NameError: name '_stmt' is not defined`
   inside vendored timeit.py Timer.timeit. Minimal repro: `timeit.Timer(lambda: 1).timeit(1)`.
   ROOT CAUSE: `exec(code, global_ns, local_ns)` with a def whose DEFAULT ARG
   references a local_ns name (`def inner(_it, _timer, _stmt=_stmt)`) — CPython's
   LOAD_NAME resolves default-arg names through the exec LOCALS; our exec
   evaluates defaults in globals only. Single-dict exec works; 3-arg exec with
   separate locals does not. RUNTIME BUG (exec scope semantics), not vendored-file.
3. `-p ap-run --test fix_pass_differential` — `classx5_hashlib_hasher_methods`:
   `AttributeError: 'object' object has no attribute 'update'` on a hashlib hasher.
   ROOT CAUSE (git -S bisect): the c30e6264 hasher model (bound_hasher_marker /
   call_hashlib_hasher, landed in fa6093c7's line) was DROPPED by merge 8f1e5de4
   ("builtins_modules.rs indent-only" resolution) — the openfd leaf (8c977c5c)
   descended from the 755863d0 parked-WIP wipe line (0 hasher hits) and the merge
   took that side; main's side had 20. Same silent-deletion class as gh #64
   (755863d0 park deleted committed work; the later restore missed builtins_modules
   for THIS hunk). The s049 corpus pin + t11 binary-mode faces fail the same way.
4. `-p ap-run --test rootscan_gc_shim` — `deep_recursion_alloc_bound`: EMPTY
   stdout vs CPython `deep 800\ndone`; the probe dies rc=-6
   ("thread has overflowed its stack"). REGRESSION by the 14:47-15:36 merge line
   (3b995349/cb1d84f3): the STALE 14:08 trunk debug binary PASSES the same probe;
   the fresh t5verify build FAILS. r(800) with per-frame list + periodic gc.collect
   overflows the interpreter/fiber stack in the fresh tree.
5. `-p ap-cli --test wasm_build_gate` —
   `build_wasm_verb_classes_case_matches_cpython_pins`: wasm bytes no longer match
   the emitter pin. NOTE: re-running the suite SOLO passes (1/0) — the failure
   reproduces only under the concurrent workspace lane (env/load-sensitive or a
   build-order dependency), so classify SETUP-sensitive, but it DID fail in the
   fresh workspace run.

Also re-verified green in the same fresh lane: t5_forkexec 10/0, t5_ctypes 7/0,
t5_openfd 2/0, t5_cppfn 2/0, build_ext_gate 8/0, tier_mode 3/0,
t5_release_chain_smoke 1/0, ast_getattr fence 7/0, gc_differential 2/0, gh41 12/0.

**Consequence for the leaf gate:** the "workspace green" precondition is NOT met.
The Part-2 work proceeded anyway (its own differentials are green and the change
is additive at the foreign-type layer); the RED set is unchanged by this leaf
(first-hand: surr 7, fix_pass classx5_hashlib, timeit_core_surfaces all fail
identically before/after; wasm pin unaffected solo). The bughunt-wave owner
should fix 1-4 before the next chain leaf claims a workspace gate.

## PART 2 — the foreign-type __name__ face (commits 9b41a28c + f52a0ace)

### (1) Reproduce

`AttributeError: 'object' object has no attribute '__name__'` 3/3 on the
12:49 release binary (staging /tmp/t5_torch2.py with the Frameworks stdlib
fallback; no stdlib-named probe files left in /tmp).

### (2) Diagnose (APX_CE_TRACE + new tracers; lldb batch hangs as documented)

Tracers added (env-gated, existing pattern): `[t5on] ATTR-MISS` (bytecode attr
raise site), `[t5on] C-FACE-ATTR-MISS` (objproto vtable miss), `[t5on]
CLASSES-ATTR-MISS` (classes attr_get_protocol miss), `[t5on] NOT-CALLABLE`
(non-callable callee). THE ANSWER: the failing read is a C-face
PyObject_GetAttr on the FromSpec-minted UserClass
`torch._C._onnx.TensorProtoDataType` (`__name__`) followed by the instancemethod
Descriptors pybind minted for its method records — the type token carried no
tp_name-backed __name__ face and the runtime walk had no Descriptor
__name__ arm. tp_name ABI ground truth: +0x18 in the 3.14 arm64 PyTypeObject
(offset-probed; CPython FromSpec type "apx.PinnedForeign" answers
__name__ == bare last-dot component, probed live via ctypes PyDLL
/tmp/t5_on_pin/ref.py).

### (3) Implement (the block-face/foreign-type layer)

- exports_typelayout::populate: heaptype cells now seed
  PY_TPFLAGS_DEFAULT|MANAGED_DICT (1<<4; object.__flags__ 0x1502 probed live).
- state::from_value Type-token mint: seeds the CeObject +0x18 word with a leaked
  `<spec.name>` C string + DEFAULT|MANAGED_DICT flags — the token's C-walk face
  answers tp_name like a foreign PyTypeObject (one face for token mints AND real
  foreign PyTypeObjects; mirrors CPython exposing tp_name as __name__).
- value_conv Type arm: the class Value carries __name__/__qualname__ (bare
  last-dot form — CPython FromSpec semantics).
- interp.rs attr walk: Descriptor arm answers __name__/__qualname__ via
  __func__.__name__ (CPython method-object delegation).

### (4) THE GATE

**MET (round 1 of 2):** the torch chain advances PAST the `__name__`
AttributeError 3/3 on the mtime-verified release binary (17:46, 30,396,032
bytes). **NEW STOP, named precisely:**
`TypeError: 'str' object is not callable` — same from-import path
(torch/__init__.py:159 `from . import _rocm_init`, through the typing
_BaseGenericAlias frames), one wall deeper. The round-2 hypothesis (not fixed —
honest-stop): the Descriptor `__func__` for pybind's method records is a plain
Str marker (marker_for), so once `__name__` answers, pybind proceeds into code
that CALLS the marker-shaped `__func__`/method object → 'str' object is not
callable. That is the CE method-dispatch face (markers must mint callable
BoundMethod/CFunction shapes for pybind's method objects), NOT a __name__ gap.
Reproducible 3/3 debug AND release.

### (5) Wall classification (landable vs structural)

- LANDABLE next leaf: the str-not-callable stop — likely inside
  make_descr_value/value_map marker shape (the func the Descriptor carries must
  be a callable Value; CPython instancemethod IS callable). Small, precedented
  (the pyfunc block-face pattern).
- STRUCTURAL: full pybind enum_ semantics (the repeated TensorProtoDataType
  `__module__`/`__name__` C-face misses fall back to tp_name today — CPython
  parity wants them answered from the class payload; the full-dotted TypeRef
  naming needs the bare/dotted split audited end-to-end).
- STRUCTURAL (pre-existing, out of this leaf): torch._C standalone import
  SIGSEGV (rc=-11) — separate wall, reproducible without the __name__ path.

### Gates re-run first-hand AFTER the change (t5verify dir)

t5_forkexec 10/0, t5_ctypes 7/0, t5_openfd 2/0, t5_cppfn 2/0, build_ext 8/0,
tier_mode 3/0, t5_release_chain_smoke 1/0 (APX_RELEASE_BIN pointed at the fresh
17:46 release binary), ap-ce 18 suites 0 failed. Pre-existing RED set identical
before/after (surr 7, classx5_hashlib 1, timeit_core_surfaces 1; wasm pin fails
only under the concurrent lane).

## RED-first differential pin (staged, NOT committed — needs the C-face shim route)

/tmp/t5_on_pin/{driver.c, ref.py, run_pin.py}: CPython 3.14.7 reference
(ctypes PyDLL FromSpec mint + tp_name word + the two __name__ faces — runs
green: TPNAME apx.PinnedForeign / GETNAME+GETATTR PinnedForeign) vs an apx
dylib driven through PyInit in the runtime process. NOT YET GREEN: the dylib's
PyInit_t5_on_driver route needs the header-macro contract pinned (the FromSpec
walker's `long` slot-table ABI) — staged for the follow-on leaf rather than
half-landed. The torch-chain 3/3 gate is the leaf's primary evidence.

## Honest gaps

- Workspace gate RED (Part 1) — the leaf's workspace-green precondition was not
  met; this record files the five-wall triage for the wave owner instead.
- Round 2 not consumed on the str-not-callable wall (classified landable,
  filed); the __name__ AttributeError wall itself is CLOSED 3/3.
- The RED-first C-driver pin is staged but not green (driver route above).
- FUZZ_SEEDS.txt + plans/hot-path-parity/NEXT-NURSERY-DESIGN.md are
  sibling-session edits left untouched.
