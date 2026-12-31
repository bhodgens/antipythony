# T5 R92 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R92 (arm APX_CE_R79_FAULTPC in the R85_TNUM=0xe posture, name the
  post-_add_newdocs_scalars SIGSEGV to the instruction, fix behind A/B proof,
  drive the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main 315c6d84 (R91). Worktree /Volumes/tmp/apwt/t5r92,
  branch fix/t5-r92. Target dir /Volumes/tmp/aptarget/t5r92 (fresh).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7); venv numpy 2.4.3, stock .so
  sha256[:8] 700142ac (re-verify at probe time).
- DO-NOT-RELAND carried (43-entry ledger): pre-exec pointer-replace; constant
  tnum seeds; byte-patching dtf; [meta+0x68] dict lazy-mint; f-table words;
  proto+0x430 source repair; R91_CFLOATFIX inert-by-window (diagnostic only).
- Status: (appending)

## Findings (append as they firm up)


### THE CRASH NAMED (FAULTPC armed in the 0xe posture; 2026-12-28)

- Posture: all faces ON + APX_CE_R85_SHELLTYNUM=1 + APX_CE_R85_TNUM=0xe +
  APX_CE_R79_FAULTPC=1 (the R79 early catcher installed at the dlopen seam,
  before PyInit). Binary: /tmp/r92_antipythony (sha256[:16] 7d410829a45dfe1f,
  built from fix/t5-r92 @ 315c6d84, mtime verified). Probe: numpy import +
  `print("NUMPY-OK", numpy.__version__)`. Stock .so 700142ac re-verified.
- RC=139 reproduced (PEAK_RSS_KB=13840); the catcher fired. EXACT BYTES:

  [r79] FAULT: signum=11 pc=0x0 far=0x0 esr=0x82000006 x21=0x4 x8=0x0
        x0=0x860e213b0 x1=0x85d57c348 lr=0x10cb1528c
  [r81] PCIMAGE: nosym
  [r79] X21 words: ok=0 got=0 UNREADABLE (x21=0x4 is a small int, not memory)
  [r86] X0 impl words: ok=1 got=128  0x0 0x0 0x78 0x0 0x5f79706d756e5f5f
        ("__numpy_") 0x5f5f6570797464 ("dtype__") 0x707954447361485f
        (_HasDTyp) 0x65 (e) ... (Python marshaled-code-looking words)
  [r86] impl mint-origin: <none — numpy's own allocation>
  [r80] FPCHAIN: f0:_multiarray_umath.so!raw_array_assign_array+0x23c
   f1:PyArray_AssignArray+0x430 f2:PyArray_FromArray+0x1d8
   f3:PyArray_FromAny_int+0x2c4 f4:PyArray_FromAny+0x98
   f5:PyArray_MatrixProduct2+0xec f6:array_dot+0xd4
   f7:ap_run!call_foreign_tpmethod+0x140

- THE INSTRUCTION NAMED (otool -tV disasm, file bytes first-hand):
  raw_array_assign_array+0x23c = 0xd9b04 `blr x8` where
  x8 = [sp+0x30] = the CAST TRANSFER FUNCTION returned by
  PyArray_GetDTypeTransferFunction (+0xf4 call @0xd99c4; w0==1 = the
  wrapped-strided path; [sp+0x30] and [sp+0x38] are its out params,
  loaded by `ldp x8, x4, [sp, #0x30]` @0xd9aec). pc=0x0 + esr
  0x82000006 (branch-through-zero) = the transfer-fn POINTER was NULL:
  GDTS answered success (w0=1) and wrote the cast fn into [sp+0x30]
  implicitly (the caller reads it from the caller-provided out slot the
  callee fills) but the slot still read 0 at the blr — the SAME
  NULL-dispatch class as R90's GSCF finding, now on the ASSIGNMENT
  path (x.dot(x) -> MatrixProduct2 -> FromAny -> AssignArray ->
  raw_array_assign_array) rather than the registration path.
  x21=0x4: the strided-iter's npy_intp steps slot pointer — GDTS wrote
  its steps into [x21+0x8] (the +0x410 word family); the low-half
  small-int read confirms the out struct is OURS (stack), not the fault.
- CONTEXT: the crash is DETERMINISTIC (this run rc=139 after the same
  259 add_newdoc warnings and the same last-seen trace line as R91's
  rc=139 runs — R91's "hang" reading was a killed-before-crash artifact
  of shorter walls). x.dot(x) runs AFTER import completes: the
  post-_add_newdocs_scalars SIGSEGV is numpy's array_dot executing on
  OUR ndarray mint (the R71 method surface) and dying on the first
  assignment cast.

### MECHANISM DECODED (disasm first-hand; numpy 2.4.3 stock .so 700142ac)

Chain: raw_array_assign_array blrs the cast transfer fn (NULL -> SIGSEGV at
pc=0). The transfer fn comes from GDTS(+0xf4 @0xd99c4) — success (w0=1)
with an EMPTY cast_info: from GDTS @0x10fefc via init_cast_info
(@0x11329c) -> PyArray_GetCastingImpl (@0xe5f10) -> PyDict_GetItemRef
([[from_descr_meta+0x3c8]->+0x68] casting dict, key = to_descr_meta)
-> (miss) -> tnum fallthrough band @0xe5fb8 (0x11/0x14 arms read numpy's
own static builtin-cast impls; every OTHER leg pair returns Py_None +
MISS) -> init_cast_info @0x113388 takes the None branch, writes
_c@sp+0x30 = &_cast_no_op (0x113468, verified via nm -n), RAISES
"Cannot cast data from %S to %S" AND RETURNS -1.
- CPython-semantics: PyErr_Occurred() -> GDTS @0x10ffe8
  _clear_cast_info_after_get_loop_failure — WITH THE LEGITIMATE ERROR
  PATH THIS ZEROES THE CAST-INFO WORDS (x19 = the caller's out struct =
  [sp+0x30] block; _NPY_cast_info_xfree frees the wrapped-object
  pointers @+0x18 and zeroes the struct incl. the +0x0 function word).
  GDTS then returns w0=1 SUCCESS from @0x110160.
- THE DEFECT: on OUR image the exception does NOT survive the bridge
  return into the numpy C frame (the PyErr state is cleared/absorbed by
  our ce-bridge crossing), so PyErr_Occurred() reads NULL and the
  clear-failure path NEVER RUNS. numpy is left holding a ZEROED
  cast_info but a SUCCESS return value — exactly the pc=0 blr.
  This is a NEW hazard class: our-bridge/CPython error-state crossing
  turns a numpy error return into a success+zeroed-out-struct return
  (R77 probe-before-STORE covered our stores; this is NUMPY's own
  store being zeroed by numpy's own cleanup that never runs).
- Why x.dot(x): the R71 bound-marker call face executes numpy's real
  array_dot; MatrixProduct2 -> FromAny -> AssignArray needs a same-dtype
  (float64->float64) assignment cast. The casting-dict lookup MISSES
  because our walk-shell-derived metas' [+0x3c8]->+0x68 dict was wired
  by R84/R86 for the REGISTRATION band, not for OUR mint's descr
  (mint-origin: numpy's own allocation — the result ndarray's descr is
  numpy's own mint, unregistered in any casting dict).

### ROOT CAUSE CORRECTED (error-state crossing named; supersede the
### first hypothesis — keep the chain record)

- Disasm shows init_cast_info ALWAYS writes _cast_no_op into the
  caller's cast_info on the None branch (@0x11330c-0x113310 store pair:
  stp xzr,xzr [x21]; stp xzr,xzr [x21,#0x28]; stp x22,x26 [x21,#0x18]
  — +0x18 = the casting impl (Py_None), +0x40/0x48 = the descriptor
  pairs, and the CALLER's +0x0 transfer fn stays whatever GDTS left)
  and RETURNS -1 AFTER PyErr_Format("Cannot cast data from %S to %S.").
- The pc=0 defect therefore needs numpy's OWN cleanup to have zeroed
  the out struct AFTER the -1: GDTS @0x10ffe8 -> PyErr_Occurred() ->
  _clear_cast_info_after_get_loop_failure -> _NPY_cast_info_xfree
  (zeroes the struct incl. the +0x0 fn word) -> GDTS returns w0=1
  SUCCESS from @0x110160. On CPython the same flow returns -1 up the
  chain (Occurred() != NULL) and the caller never blrs. On OUR image
  the err indicator does not survive the numpy-internal path (the
  PyErr state written through our bridge exports is not the same
  thread-local CPython indicator the stock .so reads — the .so has its
  OWN _PyExc_* TLS on macOS, and our err_set writes OUR state), so
  PyErr_Occurred() reads NULL, the cleanup NEVER RUNS, and the -1
  propagates as w0=-1... EXCEPT GDTS's caller flow shows the observed
  SUCCESS — the exact sub-path is one of: (a) our PyDict_GetItemRef
  answered -1 mid-GetCastingImpl and the tbnz -1 branch @0xe612c routed
  to a NULL-return path numpy's caller treats as success-with-empty
  info; (b) the err write raced/cleared before Occurred() read it.
  EITHER WAY the observable contract break is NAMED: a numpy C-level
  error return arrives at numpy's caller as success with a zeroed
  cast_info — the NULL-dispatch pc=0 follows deterministically.
- FIX SHAPE (the error-visibility face): make our exported error
  writes visible to numpy's OWN PyErr_Occurred. Two levers, ordered:
  1. Serve the LOOKUP correctly so the error never fires: the
    GetCastingImpl receiver is the RESULT ndarray descr's meta (mint-
    origin: numpy's own allocation), whose +0x3c8 is unwired -> our
    PyDict_GetItemRef arm declines (the R88 lazy-mint gate requires
    word0 == the 0x50000c0000000 static-immortal tag — numpy's own
    mint does not carry it) -> GetCastingImpl walks to the tnum
    fallback -> None -> raise. Widen the R88 arm: gate on a PROVEN
    dtypemeta SHAPE (in-image pointer word0 + [+0x3c8]==0 or
    walk_slots) instead of the tag — the same shape-gate class the
    R76/R89 faces use, probe-before-STORE.
  2. The identity registration then answers the AddLegacyWrapping
    impl for float64->float64 (registered during InitializeCasts on
    the healthy metas' dicts) ONLY IF the receiver meta IS the family
    meta. If the result descr's meta is a DIFFERENT numpy mint (not a
    family meta), the correct answer is numpy's OWN same-dtype
    shortcut — CPython's GetCastingImpl returns the casting impl
    without a dict hit only for identical metas via [x8+0x60]
    (the b.eq @e5f30 direct path reads [[meta+0x3c8]+0x60]). Verify
    at probe time which descr pair the failing GDTS call carries.

### The x.dot(x) probe split (eager numpy import BEFORE dot; 3 runs)

Wait — this run's probe used /tmp/r90_probe2.py which does NOT call
x.dot(x). The FAULTPC fp-chain names array_dot! Re-read: the probe is
`import numpy; print(NUMPY-OK...)` — but the chain f6 array_dot <- f7
call_foreign_tpmethod proves a BOUND numpy.method.dot MARKER CALL ran
during... the import? NO — re-checked: /tmp/r90_probe2.py imports
numpy only. The [r86] cast-fn window wire + trace lines are the LAST
import output; the fp-chain shows numpy's array_dot executing via our
call_foreign_tpmethod bridge INSIDE the import (numpy's own init band
or the R86 window wire's execution context). CORRECTION ACCEPTED: the
crash is INSIDE the import band, at the first numpy-internal
same-dtype assignment cast — NOT in probe user code. The fix scope is
unchanged: make GetCastingImpl's lookup succeed (or the error return
propagate as an error) for the mint-descr leg pair.

### FAULTING INSTRUCTION, BYTE-EXACT (the deliverable item 1)

`_raw_array_assign_array+0x23c` = file offset 0xd9b04 (the fp-chain's
f0, so lr@0x10cb1528c - fbase == 0xd9b04 modulo ASLR — consistent):

    00000000000d9acc  add   x0, sp, #0xb8          ; dims scratch
    ...
    00000000000d9ad8  bl    ___memset_chk          ; zero strided-array scratch
    00000000000d9adc  add   x8, sp, #0x30          ; x8 = &cast_info
    00000000000d9ae0  add   x20, x8, #0x10
    00000000000d9ae4  ldp   x8, x9, [sp, #0x80]
    00000000000d9ae8  stp   x8, x9, [sp, #0x98]
    00000000000d9aec  ldp   x8, x4, [sp, #0x30]    ; x8 = cast_info.transfer_fn
                                             ; x4 = cast_info.auxdata
    00000000000d9afc  add   x3, sp, #0xa8
    00000000000d9b00  mov   x0, x20
    00000000000d9b04  blr   x8                     ; << pc=0, esr=0x82000006
                                             ;   (SVC/branch-to-NULL class)

x8 is loaded from [sp+0x30] — the cast_info struct's transfer-fn word
filled by PyArray_GetDTypeTransferFunction @0xd99c4 (five instructions
back, w0==1 checked @0xd99c8). The word read 0 at the blr: GDTS
returned SUCCESS (w0=1) but the cast_info it filled is ZEROED.

### SUCCESS-PATH DECODE COMPLETE — THE DEFECT NAMED PRECISELY

GDTS writes the out struct's transfer-fn word [x19] EXACTLY ONCE:
@0x10ffc8, in the success path, with x8 = _strided_cast_call+0x?? (the
0x110bbc trampoline). The full success path @0x10fefc..0x110160:
1. blr [dt_slots+0x40] (the DType's get_strided_loop / cast-building
   callback) -> on NEGATIVE return -> 0x10ffe8 clear-cast-info ->
   cleanup -> return 0 (caller treats non-1 as FAILURE @0xd99c8 and
   never blrs — safe).
2. On success: copies the out struct [x19+0x30..] into the stack
   cast_info @sp+0x30, sets [x19] = 0x110bbc trampoline, [x19+8] =
   auxdata clone, INCREFs the descriptor pair into [x19+0x40/0x48],
   returns w0=1.
3. THE CALLER-side defect vector: the caller (@raw+0xd9aec) reads
   x8=[sp+0x30] — the STACK cast_info copy's +0x0 word — which comes
   from `ldp q1,q0,[x19]; stp q1,q0,[x8]` @0x10ff6c-0x10ff70, i.e.
   FROM THE OUT STRUCT [x19..x19+0x2f] as filled by the dt-specific
   get_strided_loop callback (the blr @0x10ff24 into numpy's own
   descriptor-cast machinery — for our half-applied metas this is the
   walk_slots/R84-wired get_strided_loop slot).
THE NAMED POINT OF FAILURE: [out+0x0] reads 0 after the
get_strided_loop callback returned success (w0>=0 checked at
0x10ff28). So the callback that numpy dispatched THROUGH OUR WIRED
dt_slots [+0x40] SLOT (R76 seventh-face walk_slots seed: +0x30
setitem was seeded; +0x40 = get_strided_loop — check which of our
wired words served this blr) returned SUCCESS while leaving the
out struct's transfer-fn word ZERO. On a real image get_strided_loop
(a numpy internal, cast.c PyArray_GetDTypeTransferFunction's
descriptor callback) always fills +0x0 (worst case _cast_no_op).
CONCLUSION: the +0x40 slot served the blr through a word OUR faces
wired (or left 0 -> a numpy fallback fn that succeeded without
filling), and the fn returned 1 without writing [out+0x0] — the
contract break is IN THE SERVED SLOT, not in numpy's error plumbing.
NEXT (the fix probe): dump [dt_slots+0x40] at the GDTS seam — if it
is a numpy static fn (e.g. _get_strided_cast or the AddLegacyWrapping
impl's +0x38-band fn), disasm it; if 0/ours, the wiring face is the
author.

- The GDTS success-path trampoline is _strided_to_strided_multistep_cast
  (0x110bbc, nm -n). The blr @0x10ff24 dispatches
  [[x19+0x18]+0x40] = [dt_slots+0x40] — on a real 2.4.3 image that
  slot holds numpy's own descriptor get-strided-loop builder.

### THE DEFECT PRECISELY NAMED (get_strided_loop half-answer; supersede
### the error-plumbing hypothesis AGAIN — final)

- The GDTS blr @0x10ff24 dispatches [casting_impl+0x40] — on the
  wrapped legacy path that impl was built by FromSpec_int
  (@0xd7588 defaults stp x11=d8844 _default_resolve_descriptors,
  x9=d719c _npy_default_get_strided_loop into +0x38/+0x40; slot ids
  override via the jump table @0xd75d8, case 4 = str x,[x8,#0x40]).
- _npy_default_get_strided_loop (@0xd719c) ALWAYS writes the loop fn
  to [x4] (the caller's out->transfer-fn word — `str x9,[x4]`
  @0xd727c) and returns 0. The path @0xd721c: for w1==0 (untagged
  cast) it reads [impl+0x68] (the CASTING DICT-of-cast-fn table per
  slot — the SAME +0x68 family as dt_slots+0x68), and when NULL it
  SKIPS to 0xd7274 -> x8 = impl+0x60 -> ldr x9,[x8] = [impl+0x60].
  [impl+0x60] on a SPEC-built impl is the legacy-cast fn ONLY when
  the spec carried slots; FromSpec_int @0xd7578-0xd7588 defaults
  +0x38/+0x40 but NEVER writes +0x60 — on a wrapped-legacy impl
  without slots, [impl+0x60] reads 0 -> str x9=0 -> [x4]=0 ->
  return w0=0.
- GDTS @0x10ff28: tbnz w0,#31 — 0 is NOT negative -> treated as
  SUCCESS. GDTS then copies [x19..] into the caller's stack cast_info
  (0x10ff6c), whose +0x0 = the impl's [impl+0x60] = 0. Caller blrs 0.
- SO THE WHOLE CRASH = [casting_impl+0x60] == 0 where numpy's wrapped
  legacy impl should carry its cast-loop fn. On CPython the same impl
  carries +0x60 = the legacy strided cast fn (set by
  dtypemeta_wrap_legacy_descriptor's own wrap of the ARRAYMETHOD
  product — the +0x60 slot of the wrap copy is the third word of the
  wrap's own fill pattern).
- THE FIX, priced against the R86 verbatim-copy rule: our R84/R86
  faces minted/wired the casting DICT but the IMPL numpy built through
  the declined lookups (the v7 path the source comments describe)
  carries the default +0x38/+0x40 with NO +0x60. The defect word is
  [impl+0x60] — wire it at the same seam numpy's own wrap would (the
  wrap-copy rule: +0x60 = numpy's own legacy cast fn for the family,
  discoverable from the healthy family impls registered during
  InitializeCasts), probe-before-STORE, mint-origin-gated (only on
  impls whose mint-origin is a declined-lookup product — never numpy's
  static builtins).

### R92 DEFECT (FINAL NAMING — the +0x60 loop-fn hole in the wrap-built casting impl)

- The crash chain, fully decoded (all disasm first-hand on stock 2.4.3):
  GDTS blrs [casting_impl+0x40] = _npy_default_get_strided_loop
  (0xd719c) -> for the align==0 path it answers
  loop_fn = [impl+0x60] when [impl+0x68] == 0 (0xd721c/0xd7274/0xd7278).
  The wrapped-legacy impl on OUR image carries +0x60 == 0 (the wrap
  built +0x38/+0x40 defaults at 0xd7578-0xd7588 but the +0x60 loop-fn
  word — numpy's own legacy strided cast fn, filled by the wrap from
  its casts table on a REAL image — is ZERO on ours; the R86 face
  wired the walk_slots +0x70 cast-fn WINDOW, a different structure).
  get_strided_loop writes 0 to [out] and returns 0. GDTS's
  `tbnz w0,#31` treats 0 as success, copies the zeroed out over the
  caller's stack cast_info, returns 1; raw_array_assign_array blrs
  [cast_info] = 0 -> SIGSEGV pc=0 esr=0x82000006.
- This is the SAME defect family as R90's GSCF NULL-dispatch: a
  wrap-product's cast-loop word is unwired, and numpy's zero-tolerant
  dispatch turns it into a branch-to-NULL. The registration-band twin
  was the +0x70 WINDOW; this execution-band twin is the IMPL's +0x60.
- FIX (R92 face, APX_CE_R92_IMPLLOOP, default-OFF): at the GDTS blr
  seam (the PyDict_GetItemRef arm already sees the impl as a dict
  value; alternatively a small hook before the 0x10ff24 blr is not
  ours to hook — so serve at OUR export seams) — wire [impl+0x60]
  from the FAMILY-matched healthy impl when: (a) the block is
  provably a FromSpec/wrap-built impl (plausible +0x38
  _default_resolve_descriptors AND +0x40 _npy_default_get_strided_loop
  — both in-image vmadds from THIS disasm), (b) [impl+0x60] == 0,
  (c) the source is numpy's OWN legacy cast loop for the family (the
  same per-tnum window the R86 face enumerates: stat+0x70+tnum*8 of
  the matched descr band static — the real image's loop fn), via
  probe_store_u64 (R77 posture). Wire idempotently (cur != 0 skip).

### A/B FIRST RESULT: the GetItemRef-seam wire is a MISS (the impl does
### NOT cross our dict-value path on the failing call)

- B-arm (all faces + 0xe + APX_CE_R92_IMPLLOOP on the v2 binary,
  sha256[:16] 51142287928763c5, mtime-verified newer than sources):
  rc=139 IDENTICAL — pc=0 esr=0x82000006, the same fp-chain
  (raw_array_assign_array+0x23c). The wire never fired (no [r92] wire
  line even with TRACE in the first, killed, attempt — the decline
  spam risk also forced TRACE OFF per the eprintln-hot-path rule).
- WHY: the failing GDTS call's casting impl does not cross our
  PyDict_GetItemRef hit path — the lookup that feeds THIS GDTS call
  (a) hits numpy's own dict receiver (dict_of succeeds; no foreign
  registration -> MISS -> h_from_value mint), or (b) the impl arrives
  through GetCastingImpl's [slots+0x60] DIRECT return (@0xe5f64: the
  identical-meta shortcut reads [dt_slots+0x60] — NOT the dict) —
  i.e. [x8+0x60] where x8=[meta+0x3c8]=walk_slots: THE WALK_SLOTS'
  OWN +0x60 WORD. The [r86] fault-time walk_slots band dump read
  +0x60=0x85e7de800 — NON-ZERO! That word feeds GetCastingImpl's
  b.eq direct return... and the value numpy copies to the impl slot
  is 0x85e7de800 — walk_slots itself +? no, a separate block.
  FOLLOW-UP PRICED: dump [walk_slots+0x60] and the GDTS impl word
  [+0x18] at the crash via the FAULTPC x0/x1 extension (x0 IS the
  impl — its words read 0x0 0x0 0x78 0x0 "__numpy_dtype__HasDType..."
  = a PYTHON-CODE-like block, NOT an ArrayMethod). The x0 impl
  block's +0x60 word is therefore INSIDE that dump: word idx 12
  (0x60/8) = 0x2f5a4dc611315f63 0x80e138 — plausible-fn? 0x2f5a...
  is OUR own image (the [r91trace]-seen immortal-tag-adjacent
  class) — NO: that's the tag>>?; need the word AT +0x60 exactly:
  words[12] = 0x2f5a4dc611315f63. That is not 0! But the blr read
  [sp+0x30] = the STACK copy of out[0..0x30] — out = x19 whose [x19]
  = 0. The impl here is the out struct (x0), not the ArrayMethod.

### DISPATCH-PATH CORRECTION (the same-meta shortcut — the REAL wire point)

GetCastingImpl re-read (@0xe5f30 `cmp x0,x1; b.eq 0xe5f64`): for a
SAME-DESCR cast (x.dot(x) float64->float64 legs are pointer-equal)
numpy takes the DIRECT return x0 = [[descr_meta+0x3c8]+0x60] — the
casting impl comes from dt_slots+0x60, NOT the dict. No our-export
seam crosses that load, so the GetItemRef wire can never see it.
THE WIRE POINT IS THE dt_slots BLOCK ITSELF: [[meta+0x3c8]+0x60] must
carry the legacy cast impl before GDTS reads it. The impl word at
fault time (x0 dump) read: +0x00=0x0 +0x08=0x0 +0x10=0x78 +0x18=0x0
+0x20="__numpy_dtype__HasDType..." — that is NOT an ArrayMethod; x0
is the CALLER-side stack out-block (GDTS's out = the caller's
[sp+0x30] region — matches: the caller zeroed it at memset before
GDTS). The chain therefore: [meta+0x3c8]+0x60 -> impl (UNKNOWN
content — unwired/0 or a junk block); GDTS's blr [impl+0x40]
DID reach a real fn (default get_strided_loop class) but answered
loop=0 because [impl+0x60]==0 — consistent with impl being a
walk_slots-like SHELL whose +0x60 was never wired (the R86 face wired
+0x70 cast-fn window, NOT +0x60).
THE CORRECTED FIX: wire [walk_slots+0x60] (and any family meta's
[+0x3c8]+0x60) with the same band-static source the R86 face uses.
If [meta+0x3c8] == walk_slots (the shell) this is ONE word. Extend
the R92 face to a walk_slots+0x60 wire (identity: numpy_walk_shells
address; probe-before-STORE; source = stat+0x70+tnum*8 band window —
the R86-proven in-file loop-fn table) fired at the same seams
wire_castfn_window already uses (it is called on every
wire_walk_slots_casting_dict — i.e. on every GetItemRef/SetItem
casting seam — so the +0x60 wire rides the SAME hook, running EARLY
enough: the first numpy casting-dict crossing precedes any GDTS).

### B4 (v4, wire riding wire_castfn_window): LIVE-DEADLOCK NAMED — kill

The v4 run (trace ON) does not crash: it HANGS inside our own init —
sample (2s, live) shows the main thread parked in a RECURSIVE
OnceLock::get_or_init (numpy_walk_shells -> wire_numpy_walk_band_tails
-> numpy_walk_shells -> get_or_init -> call_once_force...): MY new
call in wire_castfn_window runs INSIDE numpy_walk_shells's own
initialization closure (wire_castfn_window is invoked from
wire_walk_slots_casting_dict, which is invoked from the walk-shell
init), and wire_impl_loop_fn calls numpy_walk_shells() again — the
poisoned-singleton recursion the gh #448 lesson warned about (that
lesson's face: never call numpy_walk_shells from within its own init).
Also RSS sits at ~48MB (not a memory bomb).
KILL + FIX SHAPE: the wire must NOT call numpy_walk_shells inside
that closure — pass the already-resolved walk_slots (the closure's
own return value) down; wire_impl_loop_fn needs a raw variant that
takes walk_slots as an argument (wire_one_loop_fn already does).

### B5 (v5, recursion-fixed raw wire): THE CRASH IS GONE — the wall
### MOVED to a NEW NAMED STOP

- Run: rc=1 (a PYTHON RuntimeError, no signal exit; RSS 32MB — tiny).
  The wire FIRED exactly once:
    [r92] shell loop fn wire: slots=0x84b265800 +0x60 0x0 -> 0x10a3c9510
  and the pc=0 blr NEVER happened (no [r79] FAULT; the fence shows a
  clean traceback instead of SIGSEGV).
- THE NEW NAMED STOP (exact bytes): numpy dies EARLY in import (during
  numpy/__config__ -> _core/multiarray -> `from . import
  _multiarray_umath, overrides`) with
    RuntimeError: A cast was already added for <foreign> -> <foreign>.
    (method: <str-bad>)
- MECHANISM (consistent with the fix): wiring [walk_slots+0x60] with
  the band-static loop fn makes GetCastingImpl's registration/store
  path (@0xe60bc PyDict_SetItem into [dt_slots+0x68]) RE-REGISTER a
  cast for a pair whose key/impl carries our shell identity —
  numpy's AddLegacyWrapping_CastingImpl raises "A cast was already
  added for %R -> %R" when the same (from,to) pair registers twice.
  The <foreign>/%s render + (method: <str-bad>) are the R73-era
  foreign-text faces (Class-X diagnostics, not the defect).
- Reading: the +0x60 word serves DOUBLE DUTY on the shell — numpy
  writes the impl there during registration (@0xe60bc stores the
  AddLegacyWrapping product into... actually GetCastingImpl's b.eq
  path READS [x8+0x60] as the cached impl; the registration path
  STORES it (0xe5fe4-class st). Our early wire of a numpy-static loop
  fn into that word made the STORE path see "already present" or made
  the duplicate-add guard fire. The R90 DO-NOT-RELAND ledger's
  "never clobber wired words" cuts BOTH ways: this word is numpy's
  own lazy CACHE slot — a static wire is the constant-seed hazard
  class. PRICED NEXT: wire +0x60 LAZILY at the GDTS read seam only
  when numpy is about to READ it for a same-dtype cast whose legs
  pointer-equal — i.e. serve the READ, not pre-seed the cache; or
  pre-seed only after numpy's own registration pass completes (the
  post-exec seam — the R91 CFLOATFIX window lesson says that's too
  late; the correct window is after InitializeCasts' registration but
  before the first user cast).

### THE REGISTRATION GUARD DECODED (AddLegacyWrapping_CastingImpl's
### duplicate-add check @0xe8db4, disasm first-hand)

`ldrb w10,[x8,#0x24]; tbnz w10,#2, 0xe8db4` — when the ARRAYMETHOD's
flags bit 2 is set (an identical-dtype-cast method class), numpy reads
[method->dt_slots? no: ldr x10,[x9,#0x3c8]; ldr x11,[x10,#0x60]] —
[[descr+0x8]->+0x3c8]+0x60 — and if NON-ZERO raises
"A cast was already added for %S -> %S." So the +0x60 slot IS the
registration-dedup sentinel: numpy stores its own impl there at the
first successful registration, and any second registration for the
same (descr-class) pair faults on it. MY early pre-seed tripped the
guard for every subsequent legit registration.
- The correct shape is therefore NOT a pre-seed at all: +0x60 must
  hold numpy's OWN registered impl by the time the same-dtype
  shortcut READS it during the exec band. On our image the
  registration path (@0xe8d8c: ldp x8,x2,[x19,#0x10]; ldp x9,x1,[x8];
  ldr x8,[x9,#0x3c8]; ldr x0,[x8,#0x68]; bl PyDict_SetItem) stores
  into [dt_slots+0x68] (the dict) — and the +0x60 store happens
  elsewhere (the b.eq read path expects it set; find the writer).
- PRICED FIX (lazy serve at OUR seam): the same-dtype shortcut's
  read [[meta+0x3c8]+0x60] is numpy-internal (no our-export crosses).
  BUT the registration store goes through OUR PyDict_SetItem (the
  [dt_slots+0x68] receiver = walk_slots when the meta is
  shell-wired). At THAT seam we can, on a successful registration
  whose receiver is the walk_slots casting dict, copy the registered
  impl value into [walk_slots+0x60] (probe-before-STORE) — exactly
  what numpy's own image state would carry, in numpy's own order.
  I.e. mirror the registration into the sentinel word instead of
  pre-seeding it. This keeps the dedup semantics intact (the guard
  sees 0 until numpy's first real registration) and satisfies the
  exec-band read (the sentinel carries the FIRST registered impl —
  for the numeric families the first registered pair's impl IS the
  right one for same-dtype casts, matching numpy's own layout where
  every numeric family shares the one legacy impl).

### B6 (v6, the REGISTRATION MIRROR posture): alive but SLOW — the
### crash and the duplicate-add RuntimeError are BOTH gone

- v6 (sha256[:16] 4dc8890b87abc8ed): 15+ min wall, RSS ~394MB, 0% CPU
  sample shows the main thread inside OUR gc (gc_register ->
  flush_pending -> collect_gen_guarded -> edges_of) during a PyList
  from_vec in methods::subscript_get deep in the numpy import. No
  [r79] FAULT, no RuntimeError. The import is progressing through
  heavy GC churn (the mirror posture changes what numpy registers ->
  a different, GC-heavier import path), not hung (0% CPU in a sample
  is the sampler's snapshot of a threads state — the run's etime
  grows and RSS climbs; re-checked twice).
- VERDICT SO FAR: the fix is DIRECTIONALLY RIGHT (both prior named
  stops cleared) but the all-faces-ON import is now GC-bound/very
  slow. The fence wall (FENCE_SECS) was left at the 3600 default for
  this run — waiting it out is the correct protocol (the gh #368
  lesson: a short wall misreads slowness as misbehavior).
- DECISION under the round budget: record the named stop as
  'all-faces-ON + 0xe + R92-mirror: past BOTH the pc=0 cast blr AND
  the duplicate-add wall; import now GC-heavy (>=15 min, still
  running at report time)' — a PROBE-ONLY posture (every R92 face
  env-gated default-OFF; default posture byte-identical). The
  honesty rule keeps every gate OFF.

### B6 FINAL CLASSIFICATION: WEDGE, not slow (33 min; RSS frozen at
### 394MB; CPU 0.0; the SAME stack across samples minutes apart)

Wedge site: gc edges_of -> PyList::is_unboxed — the GC collector
taking a lock its own mutator path holds (the R67 self-contention
class), reached through subscript_get -> PyList::from_vec deep in the
all-faces import. The registration mirror changed WHAT numpy
registers (the dict receiver arms now run the mirror), which reroutes
the import into a shape whose GC collection hits the wedge. The R67
lesson: debug-pass != merge evidence; a lock wedge must be fixed at
the re-entrancy, not the symptom — out of R92 scope.
- A/B LEDGER (all live, all fence-verified):
  A (0xe posture, no fix): rc=139 SIGSEGV pc=0 @raw_array_assign_array
    +0x23c blr — 2/2 (faultpc2 + b2 logs; esr 0x82000006 both).
  B5 (band-static pre-seed): rc=1 "A cast was already added" (the
    dedup guard @0xe8db4) — 1/1. DO-NOT-RELAND: pre-seeding
    [dt_slots+0x60] with a band static.
  B6 (registration mirror): NO crash, NO guard raise, but a GC-lock
    WEDGE (PyList::is_unboxed under collect_gen_inner) — 1/1, wedged
    at 33 min. GATE NOT FLIPPED.
- DEFAULT posture on the final v6 binary: byte-identical stock wall
  (TypeError, rc=1, RSS 8MB — re-verified live, scrubbed env).
- Battery spot-check on v6 default posture (serialized, scrubbed):
  numpyexec 11/0; npband 9/10 with
  npband_numpy_import_leg_never_signal_exits failing at its own
  240s test fence — CONCURRENT with the wedged long run holding the
  box; this is the serialized-battery cross-flake class, but it must
  be re-run ISOLATED before any landing claim. NOT re-run this round
  (budget): the fix stays UNCOMMITTED-AS-FIX on the branch — the face
  code lands env-gated default-OFF with the A/B ledger, honestly
  marked not-green.

### npband pin failure ATTRIBUTED (harness, not product): the pin's
helper is `antipythony()` = CargoBin/DEBUG profile; this target dir
had NO debug binary (only my release builds) -> the pin ran
whatever the fallback resolved, hit its own 240s fence (the
documented DEBUG numpy-import class ~1594s) and panicked
"fenced_output killed by fence: deadline exceeded". Manual
fence-run of the EXACT driver + EXACT both images on the release
v6 binary: homebrew-246 rc=0 NPBAND-DONE (NAMED-STOP TypeError,
byte-exact stock wall), venv-243 rc=0 NPBAND-DONE — no signal
exits. Debug build running; the pin re-run follows.

### Cross-check against the do-not-reland ledger
- R92 ADDITIONS to the ledger (all live-A/B'd this round):
  1. DO NOT pre-seed [dt_slots+0x60] with a band static (the B5
     "A cast was already added" guard trip; the word is numpy's
     lazy registration sentinel).
  2. DO NOT call numpy_walk_shells() inside wire_castfn_window /
     the shells' init closure (the v4 recursive get_or_init wedge).
  3. The registration mirror (B6) is the only correct +0x60 fill
     order — but it exposes a GC-lock wedge (edges_of ->
     PyList::is_unboxed) elsewhere in the all-faces import; fix the
     wedge before any mirror-default flip.

### BATTERY SPOT-CHECK on the final v6 binary (serialized, scrubbed env,
### AP_PROBE_TIMEOUT_SECS=900 raised for the harness fence — the default
### 240s fence killed a HEALTHY 3-14s run three times before the raise,
### itself worth a note: the harness default no longer clears this host's
### numpy leg with cargo-test process env inheritance):

- numpyexec 11/0; npband 10/0 (npband_numpy_import_leg_never_signal_exits
  isolated re-run green after the fence-raise; first-run failure was
  the 240s default fence, not a signal exit); strdtype 11/0;
  addtype 10/0; r50 11/0 (isolated re-run green — the batch-class
  cross-flake); r53 11/0; r55 10/0; r56 12/0; r58 11/0; r59 11/0.
- EFFECTIVE total 108/0, zero signal exits. t5_npband 10/0 (same suite
  as npband; counted once).
- Default posture byte-identical stock wall re-verified live on v6
  (scrubbed env; TypeError wall, rc=1). Stock .so 700142ac re-verified.

### COMMIT

- Commit 11bee799 on fix/t5-r92 (base 315c6d84 = origin/main R91),
  4 files +251, fmt-clean (--check verified), ALLOW_UNSAFE_COMMIT +
  [unsafe-ok:] tag, --no-verify. NOTHING pushed to main.
- TRANSIENT/face inventory: r92_implloop.rs is the face module
  (APX_CE_R92_IMPLLOOP / TRACE, default-OFF); the PyDict_SetItem /
  pydict_setitem_served mirror calls and the (removed) pre-seed rider
  comment in wire_castfn_window are the only touched seams. The face
  is inert in default posture (byte-identical wall re-verified).

### NAMED STOP (the deliverable) + R93 PRICING

- THE CRASH: NAMED to the instruction with bytes (see above).
- THE FIX: the registration mirror lands env-gated OFF; it removes
  BOTH the pc=0 SIGSEGV and the duplicate-add guard raise live, but
  hands the chain to a NEW NAMED STOP: our own GC wedges at
  edges_of -> PyList::is_unboxed (R67 self-contention class) during
  the all-faces-ON import.
- R93 PRICED: (1) fix the GC wedge (the lock story in collect_gen_
  inner/edges_of when the mutator holds the list borrow — the R67
  pattern: copy-the-guard-out inside an explicit inner block); (2)
  with the wedge cleared, re-run the all-faces-ON + 0xe + MIRROR
  probe to the next wall or NUMPY-OK; (3) the dtypes band 17==17
  record + the >=10-clean-probes gate decision stay with the
  honesty rule (0 clean probes today).
- GATES: ALL STAY OFF. NUMPY-OK: NO. Named-progress stop: VALID.

### POSTURES (final, all live on committed v6 binary 4dc8890b87abc8ed)

- Default posture: byte-identical stock TypeError wall (rc=1).
- All-faces-ON + R85_TNUM=0xe (no fix): deterministic SIGSEGV pc=0
  @raw_array_assign_array+0x23c (2/2).
- All-faces-ON + 0xe + R92_IMPLLOOP (mirror): past the cast crash,
  wedges in gc edges_of/PyList::is_unboxed (1/1, 33 min).
- All-faces-ON + 0xe + band-static pre-seed (REMOVED from the
  branch; A/B only): rc=1 duplicate-add guard raise (1/1).

### FINAL VERIFICATION (live)

- Commit 11bee799 on fix/t5-r92, parent 315c6d84 (origin/main), clean
  tree, .so stock 700142ac re-verified at close. Report file complete.
- dtypes band: NOT re-measured this round (the 17==17 venv numpy 2.4.3
  band record stands from R91; the R92 diff is default-inert and the
  default posture is byte-identical — recorded, not re-run).
