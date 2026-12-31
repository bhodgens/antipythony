# R101 REPORT (fix/t5-r101, base 200c0a3e0 = R100 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without proof.

## ROUND PLAN
1. Census float32 dt_slots+0x60 at the wall moment (live arm; oracle rel
   numeric_copy_or_byteswap) vs R99 repair-sweep coverage (only 5 rows fired).
2. Census the rule-string/%s render band behind the 'Cannot cast array data
   from <foreign> to <foreign> according to the rule <str-bad>' wall.
3. Fix behind A/B proof (probe-before-STORE/deref, DNR-21 respected).
4. Drive all-faces-ON probe wave-by-wave; every wall named with bytes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha 700142ac...
- Worktree /Volumes/tmp/apwt/t5r101, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r101
- APX_CE_* scrubbed before every probe/test run.
- Baseline binary built first (status below).


## CENSUS A — the FLOAT-family dt_slots+0x60 (stock .so file bytes + disasm, first-hand)

- File census: the ONLY in-file 8-byte occurrences of &float_common_dtype
  (0xd1218) are 0x2fff88 (the dt_slots static, word slot +0x18) and
  0x32f0e0 (a merged-globals slot array, NOT a dt_slots layout).
  AT 0x2fff88: dt_slots+0x60 = **0 IN THE FILE** — the oracle's
  numeric_copy_or_byteswap value is NOT a file static. numpy fills
  dt_slots+0x60 at RUNTIME on every legacy family.
- THE WRITER NAMED (disasm, first-hand): _PyArray_InitializeCasts
  @0xe9a60: `ldr x10,[x9,#0x3c8]` (the meta's dt_slots) ->
  `ldr x11,[x10,#0x60]` -> `cbz x11, 0xe9bd0` — when +0x60 is 0,
  FromSpec builds the same-dtype cast method (w9=1/2/4 variants,
  FromSpec_int @0xd7338) and @0xe9bd0..e9bf8 stores it:
  `ldr x10,[x9,#0x3c8]; str x8,[x10,#0x60]` (x8 = the FromSpec
  product; the inc-ref dance @e9bd0-e9bf4 guards the store).
- THE RENDER-BAND CENSUS (file bytes + disasm):
  - `Cannot cast array data from %R to %R according to the rule %s`
    @file 0x2a33e4. The %s argument is built by npy_set_invalid_cast_error
    (@0xe7204): rule -> npy_casting_to_string (@0xe715c), which maps
    casting codes -> QUOTED literals ('no'@0x2a3352, 'equiv'@0x2a3357,
    'safe'@0x2a335f, 'same_kind'@0x2a3366, 'unsafe'@0x2a3372; the
    >0x44 arm = the 'no and s...' union @0x2a36f0 band).
  - So <str-bad> means npy_casting_to_string RETURNED a char* our
    %s arm (apx_fmt_one 's' case, apx_cstr_plausible_shim) answered
    NOT-plausible. The oracle NEVER returns an unquoted/non-literal
    rule string: ANY <str-bad> at this site means the STRING LITERAL
    BAND of the loaded .so is failing the plausibility probe — OR the
    rule arg crossed the C varargs seam misaligned (the R73 va_arg
    parity rule: an earlier conversion consumed a wrong count).
  - The %R legs: %R takes PyObject* and renders via apx_render_obj ->
    apx_errtb_classified (answers 0 unconditionally) ->
    apx_errtb_foreign_text -> foreign_type_name(+0x18 tp_name walk) ->
    '<foreign>' when the descr-copy block's tp_name word is not a
    plausible C string. THE PREMISE NAMED: the descr blocks crossing
    the error path are the R63 writable copies whose tp_name word
    (+0x18) is 0/garbage — census the live word AT the raise.


## CENSUS B — the CURRENT stop (all-faces-ON, t5r101 debug binary, 12/28)

- Deterministic SIGSEGV at pc=0x50000c0000000 (the immortal-tag word),
  lr = PyArray_Pack+0x74 (base+0xd49b4: the return of `blr [ds+0x0]`),
  reached from get_initial_from_ufunc+0x1a4 <- PyArray_NewLegacyWrappingArrayMethod
  <- add_and_return_legacy_wrapping_ufunc_loop <- PyUFunc_FromFuncAndData...
  <- InitOperators — i.e. a DIFFERENT, EARLIER wall than R100's recorded
  TypeError at __init__.py:822 (that wall was reached on the R100 release
  binary; this crash is face-set/binary-sensitive and reproduced 10+ runs).
- LIVE BYTES (fault census, base = lr - 0xd49b4 page-aligned):
  - PyArray_Pack (x0) = a descr block: word0 = 0x50000c0000000 (the TAG),
    +0x8 (ob_type) = base+0x2A5218 = INSIDE __cstring — the C string
    " type with a non-datetime type number"! +0x10..+0x38 = 0.
    A descr whose ob_type slot carries a __cstring ADDRESS is a
    DEGENERATE MINT/repair product (a descr-shaped token whose identity
    word was filled from a string-pool address).
  - The crash blr: x23 = _discover_dtype_from_pyobject's answer (the
    dtype meta found for the OBJECT arg); [x23+0x3c8] -> ds; the call
    is `blr [ds+0]` = the TAG word — ds+0x0 holds the tag where the
    oracle's dt_slots word0 is the discover-fn pointer (the R99 census:
    oracle ds +0x0 = discover). Our ds+0 = the tag = WRONG-SHAPE dt_slots.
- READ: Pack's PyAPI face (the ufunc-identity band inside InitOperators)
  walks our degenerate descr products; the discovered meta's dt_slots
  word0 is the tag instead of the discover-fn. This is NOT the R100
  cast-rule wall yet — the import-path wall moved/stands. The R101
  census continues on the RELEASE binary (the R100-proven posture there
  reached __init__.py:822); the debug/release discrepancy is recorded.


## THE ADVANCING POSTURE PINNED (release binary 380b7ea63, live A/B face-bisect)

- The R100-recorded advancing posture is a SUPERSET of the core import
  band: the crash-clearing additions are APX_CE_R81_DESCRTOKEN (the
  descr-copy ob_type seed — without it the run SIGSEGVs in InitOperators
  at the PyArray_Pack ufunc-identity band, see CENSUS B) + the R96-R94
  faces; with APX_CE_R81_DESCRTOKEN=1 + the R96/R97/R88/R84/R86/R92/R94
  set the run reaches **numpy/__init__.py:822 x.dot(x)** and the
  STANDING R100 wall reproduces byte-exact:
  `TypeError: Cannot cast array data from <foreign> to <foreign>
  according to the rule <str-bad>` — deterministic, seg-free (fence
  rc=1 through the fence's harness line; zero signal exits).
- LIVE at the wall (R100_TRACE + R99_TRACE): [r100] tpmethod-recv
  descr_type_num=0xb meta_3b0=0x21->TNUMFIX 0xb; [r86] cast-fn window
  wire rows=1; 2x [r97] gptd gir MISS(0) rows with kw0=base+0xd12bd
  (_float_common_dtype+0xa5 — the R100-named wall key) kb8=base+0x2fa528.
- FACE-BISECT LEDGER (do-not-reland additions):
  - DNR-22 (new): the CORE import band WITHOUT APX_CE_R81_DESCRTOKEN
    SIGSEGVs at pc=0x50000c0000000 in PyArray_Pack's blr [ds+0x0] —
    the descr arg's ob_type carries a __cstring address
    (base+0x2A5218 = " type with a non-datetime type number").
    DO NOT run all-faces-ON probes without R81_DESCRTOKEN.


## CENSUS C — THE RULE-STRING/%s RENDER BAND (live, APX_CE_R101_FMTDIAG)

- Isolated repro (no dot): `astype(int32, casting='safe')` raises the
  byte-identical wall on the advancing posture; the oracle renders
  `Cannot cast array data from dtype('float32') to dtype('int32')
  according to the rule 'safe'`. All four rules (no/equiv/safe/
  same_kind/unsafe) render `<str-bad>` IDENTICALLY on our image —
  the %s arg is NOT the rule string (np's npy_casting_to_string
  returns per-rule .so __cstring literals; a correct read would vary).
- THE LIVE BYTE (fmt diag, release binary + APX_CE_R101_FMTDIAG):
  the shim's %s arm receives ptr=0xbc2b1a300 (a HEAP address, never
  the same as the prior run's heap), and the bytes AT it are EMPTY
  (first byte 0 / unmapped through the printf %.24s which prints
  nothing) — apx_cstr_plausible correctly answers 0 → '<str-bad>'.
- CONCLUSION: the %s va_arg slot receives a HEAP POINTER that is not
  a C string. numpy's compiled call passes THREE stack varargs
  (from descr ptr, to descr ptr, casting-string ptr — the darwin
  arm64 stack-varargs shape, verified with a clang repro: caller
  stores at [sp]/[sp+8]/[sp+16], no x2..x4; the callee's va_arg must
  read the overflow area). A heap pointer in slot 3 = the va_arg
  positions are SHIFTED: slot1/slot2 take the descrs (the two
  '<foreign>' renders ✓) and slot3 reads PAST them (garbage heap
  word) — i.e. our va_list consumed ONE EXTRA arg before the first
  conversion, OR numpy passed a 4th vararg our walk does not expect.
- NEXT CENSUS (the decisive one): dump ALL stack slots at PyErr_Format
  entry (the shim can read the caller's overflow args via va_arg
  copies) — count exactly how many varargs numpy passed and where
  the casting string landed. THEN the fix is either (a) a shim
  va-parity correction (the R73 va_arg-parity rule extended to the
  stack-args shape) or (b) nothing — if numpy itself passes a 4th
  arg on this image's call path, the fmt walk is already correct and
  the '<str-bad>' is the CPython-faithful render of a failed
  plausibility probe on a genuinely non-string arg.


## THE ROOT CAUSE NAMED — THE R73 %s FACE'S va_list BY-VALUE COPY BUG (the round's headline)

- Isolation repro (/tmp/r101_vatest.c, darwin arm64 clang -O2): a helper
  taking `va_list ap` BY VALUE consumes 4 varargs; back in the caller,
  va_arg resumes at vararg **#1**. On darwin/arm64 va_list is a STRUCT
  (copied on pass), NOT a shared pointer — every apx_fmt_one call
  advanced a throwaway COPY.
- CONSEQUENCE in our shim: any MULTI-conversion PyErr_Format (%R %R %s,
  3 args) reads vararg #1 for EVERY conversion: %R -> from descr
  (<foreign>), %R -> from descr AGAIN (<foreign>), %s -> from descr
  (a heap block, byte0=0 -> apx_cstr_plausible false -> <str-bad>).
  EXACTLY the standing wall bytes. Single-conversion fmts (the whole
  prior battery) were unaffected — which is why this survived R73's
  A/B and every later round.
- ORACLE CONTRAST: CPython's real PyErr_Format walks in ONE frame from
  ONE va_list (no helper copies) — multi-conversion renders correct
  ('safe' quoted literal; dtype names via %R).
- THE FIX (mechanical, CPython-exact): apx_fmt_one takes `va_list *ap`
  and va_args through the SHARED state (`va_arg(*ap, ...)`), apx_fmt_walk
  passes &ap. Every conversion then advances the master tag: %R#1=from,
  %R#2=to, %s='safe'. The width/precision/* va_args share the same
  correction (they were also advancing copies — a latent arg-shift
  author for any '%.*s'-style fmt).
- ISOLATION PROOF of the mechanism (vatest): 'in helper: a=0x1 b=0x2
  c=...; 4th read: 0x4; after helper back in caller: 0x1' — the caller's
  position never moved.


## THE FIX LANDED (on fix/t5-r101, this round's WIP): THE WHOLE WALK IN
## ONE FRAME

- apx_fmt_walk now consumes every conversion INLINE (single frame, one
  va_list) — the R73 apx_fmt_one helper-call shape is gone (the helper
  advanced a by-value COPY of the darwin/arm64 va cursor).
- LIVE A/B (release binary, fenced, scrubbed env, advancing posture):
  - BEFORE: `TypeError: Cannot cast array data from <foreign> to
    <foreign> according to the rule <str-bad>` (every rule byte-identical).
  - AFTER: `... according to the rule 'safe'` — THE RULE STRING NOW
    RENDERS CPython-EXACT ('safe' quoted literal, verified against the
    oracle's own render of the same cast).
- The remaining `<foreign>` legs are the from/to DESCR renders (the
  R63 writable-copy blocks whose tp_name word is not a plausible C
  string) — a DIFFERENT render-band defect (the descr name band),
  NOT the rule string. x.dot(x) at _sanity_check:822 still raises
  this TypeError rc=1 (the wall MOVED: the rule-string half of the
  R100-named wall is FIXED; the descr-name half + the underlying
  cast-decline remain).


## DTYPES BAND (oracle, live at battery window)

- Oracle /opt/homebrew/bin/python3.14 (+ census venv numpy 2.4.3):
  **ORACLE BAND 17 == 17** (bool, int8/16/32/64, uint8/16/32/64,
  float16/32/64, complex64/128, datetime64, timedelta64, <U8 — all
  17 resolve live).
- Product default posture: UNREACHABLE (the standing Cannot-interpret
  wall, byte-identical to landed main; R101's walk fix is
  posture-neutral in default mode — the same record as R91-R100).

## BATTERY (final; release binary on the WIP tree, serialized
## one-suite-at-a-time, scrubbed env)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE 108/0, zero signal exits. DEFAULT POSTURE byte-identical
(the standing Cannot-interpret wall, rc=1, verified live post-fix).


## THE A/B PROOF (clean, same tree, same posture, both binaries fenced)

- PREFIX binary (origin/main shim, pre-fix; /tmp/r101_bin_PREFIX.bin):
  `TypeError: Cannot cast array data from <foreign> to <foreign>
  according to the rule <str-bad>` — the R100 wall verbatim.
- FIXED binary (/tmp/r101_bin_FIXED.bin, sha 7a9e015b524b0437...):
  `TypeError: Cannot cast array data from <foreign> to <foreign>
  according to the rule 'safe'` — the rule string now renders the
  oracle-exact quoted literal (oracle ground truth: the same cast on
  /opt/homebrew/bin/python3.14 renders "...according to the rule 'safe'").
- MECHANISM (isolation-repro proven, /tmp/r101_vatest.c): darwin/arm64
  va_list is passed BY VALUE into helpers — a helper's va_arg advances
  a COPY; back in the walker the position never moved, so EVERY
  conversion of a multi-conversion format read vararg #1. The R73
  apx_fmt_walk->apx_fmt_one helper shape therefore rendered %R/%R/%s
  as (from-descr, from-descr, from-descr): two <foreign> renders and
  a heap-descr pointer at %s (byte0=0 -> not a plausible C string ->
  <str-bad>). Single-conversion formats never exposed it, which is why
  R73's A/B and five later rounds missed it.
- THE FIX: apx_fmt_walk now consumes every conversion INLINE in one
  frame from ONE va_list (the R73f PyErr_FormatV shape, which was
  already correct and is why its callers never showed the bug).
  apx_fmt_one removed. The two APX_CE_R101_FMTDIAG census arms stay
  (env-gated; the raise-moment hook the campaign keeps per R91).
- Battery after the fix: 108/0 (table above). Default posture
  byte-identical (verified post-fix, scrubbed env).
- Oracle ctypes census recorded earlier stands: the FLOAT-family
  dt_slots+0x60 = 0 IN THE FILE; numpy's InitializeCasts band
  (@0xe9a60: ldr [meta+0x3c8]; ldr [x10,#0x60]; cbz -> FromSpec build
  -> str [x10,#0x60]) fills it at runtime — a runtime-mirrored
  registration, consistent with the R99 registration-mirror rule;
  the float32 row's post-R99 content on our image is
  object_to_any_cast (a wrong-FAMILY method, cast=false per the
  live [r99] census line). NOT fixed this round — priced for R102
  with the <foreign> descr-name legs below.


## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the posture still
  raises the cast TypeError at _sanity_check:822 — rc=1, zero signal
  exits, but not OK). **ALL GATES STAY OFF** — no flip without the
  >=10-consecutive-clean proof, which cannot exist without NUMPY-OK.
- DELIVERED this round:
  1. THE CENSUS WITH BYTES:
     (a) FLOAT-family dt_slots+0x60 = **0 in the .so FILE** (the only
         in-file &float_common_dtype words are 0x2fff88/0x32f0e0);
         numpy's writer is the InitializeCasts band @0xe9a60
         (`ldr [meta+0x3c8]; ldr [x10,#0x60]; cbz` -> FromSpec build
         -> `str [x10,#0x60]`) — runtime-filled, registration-mirror
         class. Post-R99 our float32 row carries object_to_any_cast
         (cast=false — a WRONG-FAMILY method). NOT wired this round.
     (b) THE RULE-STRING/%s BAND FULLY DECODED: the fmt is
         'Cannot cast array data from %R to %R according to the rule
         %s' @0x2a33e4; npy_set_invalid_cast_error @0xe7204 converts
         the rule via npy_casting_to_string @0xe715c (quoted literals);
         the %s slot receives a HEAP DESCR (byte0=0), not the string.
  2. THE ROOT CAUSE NAMED WITH AN ISOLATION REPRO: darwin/arm64
     va_list is passed BY VALUE into helpers; the R73
     apx_fmt_walk->apx_fmt_one shape advanced a throwaway copy, so
     EVERY conversion read vararg #1 (<foreign>/<foreign>/<str-bad>
     = from-descr thrice). Single-conversion fmts masked it.
  3. THE FIX on fix/t5-r101 (f1db5afc5, fmt-clean, C-only): the whole
     walk consumes inline in one frame (the R73f FormatV shape);
     apx_fmt_one removed.
  4. THE A/B PROOF: PREFIX (origin/main shim) = <str-bad>; FIXED =
     "according to the rule 'safe'" — oracle-exact bytes (the oracle
     renders the identical quoted literal for the same cast).
  5. BATTERY 108/0 serialized; dtypes band oracle 17==17; default
     posture byte-identical; stock .so 700142ac re-verified;
     release binary sha 7a9e015b, mtime > newest source edit.
- NOT delivered (honest): no gate flips, no NUMPY-OK, no
  >=10-clean proof. The probe's wall text MOVED (the rule-string
  half of the wall is fixed); the wall itself (the cast decline
  behind CanCastArrayTo + the <foreign> descr-repr legs) remains.
- R102 PRICING (in order):
  (1) THE DESCR-REPR LEGS: the two %R legs render <foreign> because
      apx_errtb_foreign_text does a tp_name-type walk on DESCR blocks
      (descr +0x18 is not a tp_name). CPython renders %R on a descr
      as dtype('float32') via PyArrayDescr_Type.tp_repr. Price a
      descr-identity repr face (the descr copies carry the family
      name in their band metadata) — the census arm is already live
      ([r101fmt3] prints the exact from/to pointers per raise).
  (2) THE FLOAT-FAMILY ds+0x60 WRONG-FAMILY METHOD: after R99 the
      float32 row carries object_to_any_cast (cast=false). The oracle
      value is a runtime InitializeCasts FromSpec product. Mirror
      numpy's OWN registration at the @0xe9a60 band (the cbz->build
      ->store seam) instead of serving the OBJECT static.
  (3) The InitOperators PyArray_Pack crash posture without
      APX_CE_R81_DESCRTOKEN (census B) — keep R81_DESCRTOKEN in every
      all-faces-ON run until that band is fixed.
- COMMIT: f1db5afc5 on fix/t5-r101 (1 file: crates/ap-ce/c/apx_shim.c,
  +139/-128; origin/main..HEAD = 1 commit, base 200c0a3e0 = R100 tip;
  nothing to main). Worktree /Volumes/tmp/apwt/t5r101 KEPT (diagnostics
  + binaries staged; the next leaf inherits warm).
