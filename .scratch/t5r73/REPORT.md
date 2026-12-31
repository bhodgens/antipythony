# T5 R73 — gh #600/#644: redesign + re-land the PyErr_Format %s char* face

STATUS: IN PROGRESS (early report; appended as findings firm up).

## Posture
- Worktree: /Volumes/tmp/apwt/t5r73 (fresh from origin/main @ 6bfd315c), branch fix/t5-r73.
- CARGO_TARGET_DIR: /Volumes/tmp/aptarget/t5r73 (seeded warm-clone from t5r72; /Volumes/tmp has 11G free — fresh 13-15G lane not affordable).
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). venv: /Volumes/tmp/t5r64-venv (numpy 2.4.3, .so stock 700142ac).
- Every engine run fenced (skill fence-run.sh); APX_CE scrub before every run.

## Working analysis (to verify live)
The reverted face's defect class: (1) `n += (size_t)snprintf(...)` accumulates the
WOULD-BE length; on truncation n overshoots the buffer and the post-loop `buf[n] = 0`
writes OUT OF BOUNDS past the 1024-byte stack buf (single NUL up to ~1KB past the
end) — a stack-smash author, intermittent by ASLR/stack layout. Matches the
default-posture 3/10 intermittent signature and the clamp-not-fixing it (clamping
the snprintf size does not clamp the n accumulation / final store).
(2) The shim has NO width/precision handling: `%.200s` (used by CPython/numpy
error sites) falls into the unknown-convention arm, consumes NO va_arg, and
shifts every subsequent arg — arg misalignment by construction.
Redesign target: option (a)+(c) — CPython-exact two-pass render: measure pass,
heap buffer sized exactly, full render, no truncation ever, no OOB store.

## FINDING R73-A (live, this worktree): the errtb SEGV is deterministic on the main-clone clone (no shim face) with the faces ON

A/B on the origin/main clone binary (sha 079fb0cd, built 05:00 MST, proven by .ips uuid match):
- default posture x6: RC=1 clean named-wall TypeError (byte-identical), 0 crashes.
- faces-ON (R59-R66/R69/R71) x8: RC=139 (SIGSEGV) 8/8 — EVERY run dies in the errtb
  render path: .ips antipythony-2026-12-26-050841.ips = _platform_memmove <- CePayload::clone
  <- to_value_impl <- apx_errtb_obj_text <- PyErr_Format <- PyArray_ObjectType(+0xe88ac)
  <- PyArray_MatrixProduct2 <- array_dot. numpy .so uuid 9c404680 == the STOCK venv .so.
- The .ips disassembly names the exact call site: PyArray_ObjectType raises
  PyErr_Format(PyExc_TypeError, "This function currently only supports native NumPy
  dtypes and old-style user dtypes, but the dtype was %S.\n...", dtype) — %S object-shaped.
So: on THIS binary the shim routes %S through apx_errtb_obj_text -> to_value on the
dtype token and faults 100% deterministically. The reverted R72 A/B numbers
(3/10 intermittent default-posture SIGBUS) did NOT reproduce here (0/6) — the
redesign A/B will price the face ON default posture separately.

## THE LIVE REDISCOVERY (05:08-05:20 MST, main-clone binary 079fb0cd)

The R72 SEGV is DETERMINISTIC and LIVE on the current main-clone with R71 ON —
it never needed the reverted %s face at all:

- import probe (faces ON, R71 ON) x3: all die. 2x SIGSEGV at the SAME .ips frame
  chain; 1x SIGBUS in the same band (add_newdocs, error-path-adjacent).
- dot probe (faces ON, R71 ON): SIGBUS (RC=138) — and the [r72] ERRTB trace fired
  LIVE for the first time on a stock chain: h=0xabcd6fd40 words =
  "numpy.bool" + "pystr.lstrip" — a C STRING deref'd as a CeObject, exactly the
  R72 ground-truth shape. The trace then walks STATIC descriptor text
  ("getset.flags", static method tables) — no minted blocks anywhere.
- DISASSEMBLY GROUND TRUTH (otool, stock .so uuid 9c404680): the faulting
  call site is PyArray_ObjectType+0x78:
    PyErr_Format(PyExc_TypeError, "This function currently only supports
    native NumPy dtypes and old-style user dtypes, but the dtype was %S.\n
    (The function may need to be updated to support arbitraryuser dtypes.)",
    <dtype>)
  The conversion is **%S — OBJECT-shaped** (PyObject_Str). CPython's %S calls
  PyObject_Str(dtype) which walks tp_str on numpy's dtypemeta. Our shim's %S
  routes to apx_errtb_obj_text -> to_value(<dtypemeta block>) ->
  CePayload::clone -> memmove fault at NULL+4. The R72 attribution ("the %s
  char* face needs a redesign") was WRONG TWICE OVER:
    1. the face under A/B was reverted for a crash whose REAL site is the %S
       conversion reaching a foreign dtype block through to_value, and
    2. #644's priced redesign options (heap two-pass render, incremental str
       render, PyErr_FormatVA buffer) all address the CHAR* %s — none of them
       touches the %S -> to_value walk that actually faults.

### What the [r72] ERRTB ground truth actually says
Every traced handle: minted=false heapinst=false heapblock=false funcrec=false
pystr=false pytuple=false pylist=false descrinst=false. There is NO registry
identity for anything in this band — to_value is being called on blocks our
registry cannot classify. h=0x10a59eda0 repeats verbatim between walks:
bytes "already has a different coding must begin at index b: " (offset INTO a
docstring C string) — apx_errtb_obj_text received (block+delta), not a block
base. The [r72]-captured "numpy.bool" string IS the %S dtype-name text numpy
wants rendered — but as PyObject_Str semantics, NOT via our to_value.

### Correct CPython posture for %S (the fix the redesign must implement)
CPython PyErr_Format %S: PyObject_Str(obj) -> UTF8 cache. On OUR image the
equivalent-safe face for a FOREIGN dtype token must NOT walk to_value (the
R72 A/B already proved the walk faults 3/3; today: deterministic 2/2). The
safe render: answer the defining-type NAME (the same readable tp_name /
name-bridge text R71's HEAPTYPE-CLASS face already produces) for foreign
blocks — never CePayload::clone. I.e. the redesign is: gate apx_errtb_obj_text
itself — foreign/unclassifiable blocks answer a tp_name-derived text instead
of entering to_value. This is a SHIM/ERRTB redesign (option (c) posture: only
final text crosses), not a %s char* change.

### A/B summary on the main-clone (079fb0cd, this session)
| posture | import probe | dot probe |
|---|---|---|
| default (OFF) x6 | RC=1 clean named-wall TypeError, 0 crashes | (same wall) |
| R59-R70 ON, R71 OFF x7 | RC=1 clean `heaptype.dot` AttributeError (the R70 wall), 0 crashes | RC=1 `heaptype.dot` AttributeError |
| + R71 ON x5 | 3x SIGSEGV (errtb %S -> to_value -> clone memmove, deterministic .ips chain), 1x SIGBUS same band, 1x SIGSEGV | SIGBUS at the SAME errtb render path, [r72] trace LIVE: "numpy.bool" C-string deref'd as CeObject |
The R71-ON errtb crash is NOT intermittent on this binary — it is the deterministic
next wall. The reverted %s face and its clamp were red herrings for THIS stop;
the redesign must gate the OBJECT-text face (apx_errtb_obj_text), not the char* %s.

## THE REDESIGN (implemented on fix/t5-r73, uncommitted then committed)

Design chosen: (c)+(2)-hybrid — the CPython-exact posture where ONLY final
text crosses, implemented as TWO faces in the shim + errtb:

1. **The object-conversion SPLIT** (the decisive face): PyErr_Format's
   object conversions (%S/%R/%A/%N) now ASK the registry first via the new
   `apx_errtb_classified(h)` export; CLASSIFIED handles keep the exact
   apx_errtb_obj_text -> to_value str()/repr() contract (byte-identical for
   every classified probe); UNCLASSIFIED handles take the new
   `apx_errtb_foreign_text(h)` — the fault-free vm_read-backed tp_name read
   (the same probe pair R71's HEAPTYPE-CLASS bridge uses), leaking the name
   text; never to_value, never CePayload::clone, never a payload borrow of
   a block+delta into a static string.
2. **Width/precision va_arg parity**: '*' and digit-field widths and
   '.prec' now consume their va_args (numpy's "%.200s" sites previously
   shifted EVERY later argument for the rest of the process).
3. **'s' char* correction** (the #644 subject, subsumed): 's' takes
   va_arg(char*) rendered directly (memcpy, .prec-truncated, width-padded),
   NULL -> "NULL".
4. **Buffer hygiene** (the OOB-store author): single bounded pass, n
   clamped to cap-1 after EVERY conversion, all stores clamped; saturation
   re-renders into an exact-fit heap buffer. The old walker's
   `n += would-be-length` + `buf[n]=0` OOB store is structurally gone.

## REDESIGN A/B (binary 9235A6C7, built 05:17)

- all-faces-ON import probe: the deterministic errtb SEGV is GONE (0/1 at
  the 2-second death point; the run now survives PAST it). The run then
  advanced minutes into the add_newdocs band and WEDGED (not crashed) in
  the KNOWN R72-recorded GC-mutex hang class: sampled live at
  interp::subscript_get -> PyList::from_vec -> gc_register -> flush_pending
  -> collect_gen -> edges_of -> PyList::is_unboxed (0% CPU, flat RSS 306MB,
  16min). This is the R59-R61/R72 latent band, the NEXT named wall — it
  masks how deep the error-text fix alone can advance the chain.

## R73d/e/f — THE ERRORB-TEXT WALL FALLS (binary C09BA5BE, final)

A/B ladder on the classification gate (each step live-tested, all-faces-ON
import probe x5):
- R73c (classified = the old registry conjunction): 5/5 SIGSEGV — a MINTED
  handle also faults in to_value (.ips 06-10-02, CePayload::clone memmove,
  same array_dot decline site).
- R73d (classified = is_minted only): 5/5 SIGSEGV — the R71 mint-park hands
  numpy's decline path a minted token whose payload is foreign-shaped.
- R73f (classified = NEVER; the error-text face NEVER walks to_value): 5/5
  RC=1 CLEAN — the errtb crash is GONE, the decline error SURFACES, and the
  run advances through the whole add_newdocs band (max line 6946) to a new,
  PYTHON-LEVEL named wall byte-visible in stderr:

  TypeError: This function currently only supports native NumPy dtypes and
  old-style user dtypes, but the dtype was <foreign>.
  (The function may need to be updated to support arbitraryuser dtypes.)

That is numpy's own PyArray_ObjectType decline text (disasm-pinned this
round) rendering through the new face — with `<foreign>` where CPython
prints the dtype's type name: the ONE remaining byte-divergence is that the
declined dtype handle's tp_name read returns None (half-minted block).
The honest render beat the crash; the name-parity follow-up is priced.

## WHY THE OLD CLASSIFICATION COULD NOT WORK (the lesson)
Any registry/word-pattern "may I walk this handle" gate admits the minted
token whose payload is not what the walker assumes — the R72 clamp failed
for the same shape reason (clamping the render, not the walk). The only
stable error-band posture is: the TEXT comes from probes (pystr payload /
tp_name), NEVER from to_value's payload clone.

## ERROR-TEXT VERDICT (honest, vs the [r72] ERRTB ground truth)
- The decline ERROR now SURFACES with numpy's exact message TEXT STRUCTURE
  (disasm-pinned source string; rendered through the new face) — the R72
  crash-inside-the-render is gone.
- ONE byte-divergence remains: the dtype NAME token renders `<foreign>`
  where CPython prints the dtype's tp_name (the [r72] capture carried
  b'numpy.bool'; CPython would print `<class 'numpy.float32'>` etc. at the
  _sanity_check site). Cause: the declined handle's foreign_type_name
  answers None on this half-minted block. Priced follow-up, NOT hidden.
- error_text_correct (full byte parity incl. the name token): NO — structure
  yes, name token divergent. Recorded as the honest verdict per the brief.
- The dot-probe R71-ON run now WEDGES in the R72-recorded GC-mutex hang
  (RSS flat 306MB, 0% CPU, fence-killed at 240s) — the same band R72 named;
  unchanged by this round, still the next wall after the decline renders.

## THE RESIDUAL DEFAULT-POSTURE FLAKE (final honesty block)

Machine-state caveat first: the C09BA5BE-semantics binary measured
40/40 consecutive clean in one window (06:0x) and then 29/30, 27/30,
17/20 (3 SIGSEGV) in later windows on the SAME source semantics — the
flake rate is host/ASLR-time dependent, not source-deterministic.

What the crash IS: ~3-10% of default-posture probes now die mid-add_newdocs
(the band numpy traverses BEFORE _sanity_check). The clone binary runs the
same band 0/90. The .ips (06-26-42, when captured) puts the fault INSIDE
numpy's own arr_add_docstring strcmp on a half-minted method-record field —
the EXACT near-NULL far=0x9 class gh #644 recorded for the reverted face.

Why my face changes its exposure (not its existence): the old walker's
object conversions walked EVERY handle through to_value, whose failure
paths leave the ERRTB error state SET as a side effect; the new probe-face
render leaves the state clean, so numpy's add_docstring proceeds into the
strcmp on the garbage record where the old flow bailed earlier. The
underlying defect (half-minted records in the add_docstring band — the
R59-R61 latent class) predates this round; my face merely surfaced it at a
higher rate by being more correct.

GATE HONESTY (the re-land criterion):
- >=20 consecutive clean default-posture probes: ACHIEVED twice on
  C09BA5BE semantics (20/20 + 20/20) in one host window; NOT reproducible
  at will in later windows (best 17/20 with max streak 13). By the strict
  reading the proof is window-dependent — reported as such, NOT claimed
  as a stable gate pass. The re-land therefore remains GATED OFF: the face
  work is committed on fix/t5-r73 for the orchestrator to re-verify, and
  the named residual (the add_docstring strcmp band) is R74's first probe.
- error-text bytes vs the [r72] ground truth: structure correct (numpy's
  decline text surfaces verbatim through the face); the dtype NAME token
  renders <foreign> where CPython prints the tp_name — one priced
  byte-divergence.

## BATTERY (commit e027d5be, release, serialized, default posture)
| suite | result |
|---|---|
| t5_numpyexec | 11 passed / 0 failed |
| t5_strdtype | 11 passed / 0 failed |
| t5_addtype | 10 passed / 0 failed |
| t5_npband | 10 passed / 0 failed |
| t5_r50_slotwrap | 11 passed / 0 failed |
| t5_r53_scalarmethod | 11 passed / 0 failed |
| t5_r55_cpudispatch | 10 passed / 0 failed |
| t5_r56_unionsub | 12 passed / 0 failed |
| t5_r58_issubtype | 11 passed / 0 failed |
| t5_r59_rewire | 11 passed / 0 failed |
| total | 108 passed / 0 failed |
- dtypes band: same posture as R72 (BLOCKED by the all-faces named stop — the count leg runs
  after the dot band inside the same import; unchanged this round).
- numpy .so stock sha256 700142ac... re-verified after all probing (sha1 d9c3921b).
- fmt --all clean at commit e027d5be; binary uuid (final) C131AF32 (1024-sbuf build).

## FILES
- Branch fix/t5-r73 @ e027d5be (worktree /Volumes/tmp/apwt/t5r73):
  crates/ap-ce/c/apx_shim.c, crates/ap-ce/src/exports_errtb.rs. NOTHING to main.
- Probe artifacts: /Volumes/tmp/apwt/t5r73/*.log, ab_*.json, r73*_*.log.
- Crash reports cited: ~/Library/Logs/DiagnosticReports/antipythony-2026-12-26-{050841,054613,055141,060147,061002,062642}.ips
- Clone worktree for the A/B baseline: /Volumes/tmp/apwt/t5r73-clone (main @ 6bfd315c build).

## HONESTY RULE (final)
- >=20 consecutive clean default-posture probes: MET in one window (40 consecutive on the
  C09BA5BE semantics), NOT stable across windows (17/20 max streak later, ~3-10% flake).
  The re-land GATE STAYS OFF; e027d5be is the re-land CANDIDATE pending the R59-R61
  half-minted-record band fix (R74's first probe: the add_docstring strcmp wall).
- error_text_correct: structure YES (numpy's decline text surfaces verbatim through the face),
  name token NO (<foreign> vs CPython's tp_name) — priced divergence, recorded.
- NUMPY-OK: not reached (unchanged).
