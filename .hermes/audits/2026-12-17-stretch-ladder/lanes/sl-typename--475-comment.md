# gh #475 — pydantic_diff: ce-face type-name 'object' rows + M11/U5/X-rows — FIXED

## RED capture (pre-fix, tip 05f9b0d7)
Leg run via `APX_INCLUDE=$PWD/include scripts/ce-s1-battery.sh <debug-bin>`;
full diverging-row set vs `expected/pydantic_diff_cpython314_stdout.txt`
(live twin re-compiled + re-run this session: byte-exact vs the pin, pin
confirmed NOT stale):

M11 `{}` vs pin `<null>`; C3 `1` vs `0`; U7 `'café'` vs `b'caf\xc3\xa9'`;
I1 `0` vs `1`; I3 `1` vs `-1`; E1 `1` vs `0`; E4 `1` vs `0`;
T1-0/2..14 all `object` (the issue title rows; T1-1 object coincides);
T9/T10 `'object'`; T12 `0 0` vs `1 0`; T14 `0` vs `1`;
X3 `1` vs `0`; X5 `1` vs `0`; X7 `0 1` vs `1 1`; X8 `<null>` vs `[('k', 1)]`;
X9 `0` vs `1`.

## Root causes + fixes (all engine faces, dual-arm A/B'd vs the live twin)
1. **T1-*/T9/T10 (the 'object' cluster)** — the 15 builtin `_Type` accessor
   tokens mint as Str handles whose payload IS the type name, but
   `PyType_GetName` only proved `CePayload::Type` (spec handles); tokens hit
   the `"object"` fallback. Fix: a token-NAME registry in
   `crates/ap-ce/src/state.rs` (`type_token_names` /
   `note_type_token_name` / `type_token_name`, appended at ~:2555 —
   deliberately SEPARATE from `type_tokens` so no is_type_token arm flips)
   + registration in the `apx_type!` mint macro + a token arm in
   `PyType_GetName` (exports_pydantic.rs). Same W4 token type_name family as
   the #462 weakdict fix; capsule P8 (gh #465) is a different face
   (PyCapsule_GetName) — untouched here, capsule leg stays its own row.
2. **T12** — `PyCallable_Check` scored the Str-shaped token non-callable;
   token-registry arm answers 1 (CPython: every type is callable).
3. **T14** — `PyType_GenericAlloc(<token>, 0)` declined the Str-payload
   token (spec/heaptype/foreign arms all miss); new token arm mints the
   CPython-shape zeroed block (refcnt 1, ob_type = the token,
   `genericalloc_token` + heaptype-instance notes).
4. **M11** — `PyObject_GenericGetDict` on a plain dict returned the dict;
   CPython raises AttributeError (dicts have no `__dict__` slot) => NULL.
   The t5mddict consumers pass UserClass instances (the `_` arm is
   unchanged) — leg verified still byte-exact.
5. **C3** — `PyComplex_RealAsDouble` error arm returned 0.0; CPython 3.14.7
   returns **-1.0** WITH the indicator set (probed live).
6. **U7** — `PyUnicode_AsEncodedString('utf-8')` re-minted a Str; the codec
   answers BYTES (repr `b'caf\ \xc3\xa9'`). U2/E-side consumers re-checked:
   no in-repo C source keys on the Str shape (t5r4's U1 note refers to
   AsUTF8String, a separate face).
7. **I1** — `PyImport_Import` takes `const char*` in this header but the
   pin's C-side caller passes a str PyObject* (CPython signature; the
   driver source is arm-neutral). Dual-shape: minted-handle + Value::Str
   answers the object path, everything else keeps the legacy C-string path
   (alias38.c's char* call byte-exact — leg PASSes).
8. **I3** — `PyInterpreterState_GetID()` answered pinned 1; the twin compiles
   `GetID(Get())` with `Get()=NULL` => CPython answers **-1 + error**. Face
   now mirrors that (the zero-arg spelling can never name a state; the
   honest answer is the error, which the pin records).
9. **E1/E2** — `PyException_GetCause` pinned Py_None; CPython answers NULL
   when `__cause__` was never set through the C surface (probed live:
   cause=0x0 err=0). New SetCause/GetCause side-table (handle addr -> Value)
   stores/answers faithfully; E2 (set-then-get != NULL) still green.
10. **E4** — `PyException_SetTraceback` accept-and-forget (0); live twin
    answers rc=-1 + indicator for the NULL-tb arm (probed: `settb rc=-1
    err=1`).
11. **X3/X5/X7** — the `apx_iter_next` alias in `include/apx_python.h`
    mapped the band's has-flag onto rc with the polarity INVERTED vs
    CPython 3.14 (`PyIter_NextItem` returns 1 on item, 0 on exhaustion —
    probed live: r=1,1,0). Alias now mirrors the oracle contract; only the
    pydantic_diff family uses `apx_iter_next` (grep-pinned).
12. **X8** — `PyMapping_Items` probed the dict for an `items` ATTRIBUTE
    through the mapping seam (a dict Value exposes none) => TypeError =>
    `<null>`. Direct Dict arm builds the list-of-tuples (CPython insertion
    order). This is also the t5r4w2 PyMapping_Keys HANG-family seam — the
    direct arm bypasses the seam probe for real dicts (t5r4w2 stays
    expected-red on its own repro; this face fix does not claim it).
13. **X9** — `PyCMethod_New` failed loud on NULL ml_meth (S1 posture);
    CPython 3.14 BUILDS the method object with a NULL slot (faults at call
    time). `mint_layout_pycfunc` now takes `Option<PyCFunctionRaw>` (the
    ABI field is an Option already in RawMethodDef); NULL-meth rows skip
    the dotted-dispatch registry row (the empty-name precedent) so nothing
    can route a null fn through find_method. descfunc.c +
    ce_t5pyfunc_units gates pass (def keeps Some(meth) shape).

## The U5 row (recorded, NOT engine-fixable)
`U5 '{7}'` is the repr of CPython's `PyUnicode_New(3, 0x7f)` reading the
**freed-heap garbage** left by the driver's own just-freed `{7}` set — the
twin re-runs 3/3 reproduce it byte-exactly only because the same free-list
slot gets reused; it is allocator-state dependence, not a value contract.
antipythony honestly answers `'\x00\x00\x00'` (zero-filled, length 3 —
CPython's own documented "contents are undefined" for PyUnicode_New). Per
the battery's tier-1 posture (antipythony-era pin preferred, divergences
RECORDED), the leg now has
`tests/ce-s1/expected/pydantic_diff_antipythony_stdout.txt` recording
exactly this one remaining row; the other 105 lines byte-match the CPython
oracle. NEXT-PYDIFF finding 3 was already classified a
"fill-bytes"/allocation-posture divergence, not a member defect.

## Known-red table
`pydantic_diff` row REMOVED from `scripts/ce-s1-battery.sh
known_red_reason` — the leg joins the blocking set (battery now enforces
24 legs).

## Gates (post-fix, all re-run against the final debug binary)
- battery FULL sweep (APX_INCLUDE pointed at this worktree's include/):
  **25 passed / 0 failed / 8 expected-red** (baseline at tip: 23/1/10 —
  the lone baseline "failure" was a weakdict under-load flake, green
  standalone 8/8 and green in both final sweeps).
- pydantic_diff: PASS byte-exact vs the new antipythony pin; the ONLY
  diverging row vs the CPython oracle is U5 (recorded, see above).
- g6_dynexc: PASS (both pins), ceexc dual-arm pin: byte-exact (gh #455
  posture held). weakdict: byte-exact 8/8 + full-sweep (gh #462
  type_name family held; token registry is additive).
- g10_tp_new / g11_nullargs / alias38 / t5frame / t5r4w1: PASS.
- cargo: ap-ce **185 passed / 0 failed** (25 suites, baseline held),
  ap-run lib 37/0, ap-cli build_ext_gate 17/0 (incl. the weakdict
  dual-compile CI gate). cargo fmt --check clean.

## Collision-zone disclosure (state.rs, for sl-dictface)
My only state.rs hunks: the new token-name registry appended AFTER
`is_type_token` at ~:2551-2590 (pure addition; the 3443-era name/
exception-class arms in the to_value UserClass block were NOT touched —
g6's fix already landed there via gh #455 FACE 2). No edits near ~:2911
(is_exception_class) or the err_* faces.

## Files changed (this lane; NO commits per contract)
- crates/ap-ce/src/state.rs (+36: type_token_names registry)
- crates/ap-ce/src/exports_pydantic.rs (token arms in PyType_GetName /
  PyCallable_Check / PyType_GenericAlloc; GenericGetDict M11;
  RealAsDouble C3; AsEncodedString U7; Import dual-shape I1;
  GetID I3; Get/SetCause E1/E2; SetTraceback E4; Mapping_Items X8;
  CMethod_New X9; apx_type! registration)
- crates/ap-ce/src/exports_pyfunc.rs (mint_layout_pycfunc Option meth)
- include/apx_python.h (apx_iter_next rc polarity -> CPython oracle)
- tests/ce-s1/expected/pydantic_diff_antipythony_stdout.txt (NEW pin,
  106 lines; 105 byte-identical to the oracle, U5 recorded)
- scripts/ce-s1-battery.sh (g6_dynexc + pydantic_diff rows REMOVED from
  known_red_reason -> both legs block CI now)
