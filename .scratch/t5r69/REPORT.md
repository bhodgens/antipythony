# T5 R69 (gh #600) — the memoization round

STATUS: **STOP A RESOLVED (A/B-proven) — PROGRESS STOP at the NEXT named
wall**. The all-faces-ON chain no longer crashes: the fresh-process first
crossing now answers the memoized writable descr copy and numpy's
`PyArray_Empty_int` RECEIVES it. **GATE NOT FLIPPED** (honesty rule: the
chain stops at a NEW Python-visible TypeError, `_ArrayFunctionDispatcher`
not callable, before VERSION-BANNER-OK; 0 full-clean probes);
**NUMPY-OK NOT REACHED**; all six faces stay default-OFF.

- Worktree: /Volumes/tmp/apwt/t5r69 (origin/main @ 67aad1ec, tip >= R68
  verified); branch **fix/t5-r69**; nothing to main.
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r69 (absolute; /Volumes/tmp
  23G free at start).
- Oracle: /opt/homebrew/bin/python3.14; probe venv numpy 2.4.3,
  `_multiarray_umath…so` sha256[:8] **700142ac STOCK** re-verified after
  all probing.
- Every probe fenced (fence-run.sh, RSS poll + 3600s watchdog); the
  face set per run is named in the log. All-faces-ON posture:
  APX_CE_R59_REWIRE + R62_METACLASS + R63_WRITABLE_DESCR + R65_METACLASS_TYPE
  + R66_WRAPPROTO_BASEMRO + R66_PROPER_MRO (=1 each), scrubbed env
  otherwise.

## THE FIX (the mission deliverable — mechanism, bytes, A/B)

Three faces landed, all env-gated OFF by default (the R63_WRITABLE_DESCR
gate owns the warm posture):

1. **THE CONVERTER-BAND WARM** (`state.rs::warm_all_family_descr_copies`,
   called from `exports_dlopen.rs` after EVERY Py_mod_exec slot of
   `_multiarray_umath`): mints + memoizes the R63 writable per-family descr
   copy for all 17 numeric band families at the post-exec seam — after
   numpy's own legacy wrap completed, BEFORE any converter query. Trace
   (fence.err.FPb3): `[r69] post-exec converter-band warm: 17 family
   copies memoized`. This is the priced R68 fix ("consult the family->copy
   map in the converter band"): the memo is hot from the first crossing.

2. **THE SINGLETON-TAIL SELF-WIRE** (`state.rs` writable_descr_copy_for):
   when the band static's live +0x3a8 singleton tail is unwired (<=0x10000
   — the R58 root on this image), the copy answers ITSELF as the family
   singleton (`[dst+0x3a8] = dst`). Bytes: this is the actual Stop-A
   author. The w5 run (FAULTPC, fence.err.LCb7) proved the cold-memo Stop
   A was ALREADY gone — `_sanity_check`'s `empty(2, float32, "C")` reached
   `PyArray_Empty_int` WITH the copy as descr (R60_ARGS: arg1 handle ==
   the copy verbatim) and died **pc=0 at Empty_int+0x78** (0xf1eac; nm +
   otool -tV first-hand):
   ```
   0xf1e5c  ldr x2,[x3,#0x3a8]   ; the family singleton tail
   0xf1e60  cbz x2, 0xf1e9c      ; our copy carried 0 -> discover path
   0xf1e9c  ldr x8,[x3,#0x3c8]; ldr x8,[x8,#0x10]; blr x8   ; NULL -> pc=0
   ```
   Real numpy survives because [descr+0x3a8] is the family's WIRED
   singleton (live oracle read: 0x…a68, nonzero). The self-wire routes
   Empty_int down the singleton path; its refcnt probe decodes the
   static-immortal tag as skip; NewFromDescr_int receives the copy exactly
   as the already-proven faces do.

3. **THE OPAQUE-TOKEN WARM** (`state.rs::from_value` Opaque-token arm ->
   `warm_writable_descr_copy_for_family`): the second priced seam — any
   fresh crossing that rides the faithful-opaque arm warms the memo before
   the token mint.

### A/B (all-faces-ON, fenced, fresh binary each run)

| run | env | result |
|---|---|---|
| w3t (pre-fix tip + faces) | faces only | rc=139, far=0x50 NewFromDescr None-descr walk (deterministic Stop A, as R68 priced) |
| w4t (warm landed, no self-wire) | faces + FAULTPC | rc=139, **pc=0 Empty_int+0x78** (the blr-NULL above) — Stop A CONSUMED, one wall deeper |
| w5t (FAULTPC + R60_ARGS) | same | victim = the copy itself; walk named word-exact (see bytes above) |
| w6t (self-wire landed) | faces + FAULTPC + traces | **rc=1, ZERO signal** — `_sanity_check` ADVANCES past its crash line into `ones()`'s `copyto`; new wall: `'numpy._ArrayFunctionDispatcher' object is not callable` |
| c2 (wrap3: scrub + explicit faces) | faces only | rc=1 clean, PEAK 12.8 MB, deterministic named TypeError, zero signal |
| c1 (fwrap: scrubbed = default posture) | none | rc=1, clean named-wall TypeError `Cannot interpret '<class 'numpy.float32'>'`, PEAK 14.4 MB, zero signal — **default posture byte-identical to landed main** |

**Stop A is resolved: the descr answer flows on the first cold crossing.**
R67's "two mutually exclusive stops" and R68's single Stop A are both
CLOSED. The chain's wall moved from a deterministic SIGSEGV (rc=139) to a
Python-visible TypeError (rc=1) one band deeper (numpy/_core/numeric.py's
`ones()` NEP-18 wrapper).

## THE NEXT WALL (priced continuation)

`multiarray.copyto(a, 1, casting='unsafe')` ->
`TypeError: 'numpy._ArrayFunctionDispatcher' object is not callable`.

Ground truth: numpy 2.x `numpy/_core/multiarray.py:1085` builds
`copyto = _ArrayFunctionDispatcher(dispatcher, implementation)` at import.
The instance is constructed C-side (the ce-bridge generic class-call face
mints an OPAQUE instance carrying the class name; the ctor args — the
implementation fn — are LOST), so the round's two CPython-faithful faces
(classes.rs ctor park + interp.rs UserInstance call delegation, both
landed, trace-instrumented under APX_CE_R69_TRACE) fire but find no
`_implementation` attr: `[r69] dispatcher CALL FACE o.name=…
has_impl=false`; the CTOR FACE trace never prints — instantiate() is not
the construction route.

Priced fix (one round): intercept the construction in
`ce_bridge::runtime_pycall`'s generic class-call arm — when the callable
block's tp_name is `numpy._ArrayFunctionDispatcher`, answer a UserInstance
whose attrs park `_implementation` = to_value(args[1]) (the CPython tp_init
contract), and keep the interp.rs delegation face as the call half. The
implementation is the pure-Python `def copyto` in the same module, so the
delegation is CPython-exact for this chain.

## Band gates (this tip, release, SERIALIZED)

See battery.log appended below (this section updated at wrap-up).

## Round log (append-only)

- t0 worktree /Volumes/tmp/apwt/t5r69 @ origin/main 67aad1ec; release build.
- t1 default posture fenced: clean named-wall TypeError RC=1 (def1.log).
- t2 w1/w2: the from_value OPAQUE-arm warm alone does NOT warm before
  numpy's converter (no [r69] trace lines, Stop A unchanged) — the warm
  must run at the post-exec seam.
- t3 w4t: post-exec converter-band warm landed; Stop A consumed — the
  crash MOVED to pc=0 at PyArray_Empty_int+0x78 (fence.err.FPb3: 17
  copies memoized, then the blr-NULL). The copy's +0x3a8 singleton tail is
  0 on this image (the static's live word fails the R65 plausibility
  gate); Empty_int's `[x3+0x3a8]==0` path blrs [dt_slots+0x10] == 0
  (proto file word 0 — the R66 half-applied-wrap family).
- t4 w5t (FAULTPC + R60_ARGS): victim = the writable copy itself; walk
  named word-exact; oracle ctypes read proves real numpy's [descr+0x3a8]
  is the wired family singleton.
- t5 THE SELF-WIRE landed: w6t + c2 — rc=1, zero signal, deterministic
  named TypeError; `_sanity_check` advances past its crash line for the
  first time in the campaign. **STOP A RESOLVED.**
- t6 dispatcher faces (ctor park + call delegation) landed; c3/c4/c5:
  has_impl=false — the instance is constructed C-side (opaque mint), the
  args are lost before any Python-visible ctor runs. Named wall + priced
  fix (above). Honest stop: no full-clean probe, gate stays OFF.
- t7 battery SERIALIZED on this tip: 11+11+10+10+11+11+10+12+11+11 =
  **108 passed / 0 failed**, zero flakes (battery.log). fmt --all --check
  clean. .so stock 700142ac re-verified. Default posture: clean
  named-wall TypeError RC=1, zero signal, PEAK 14.4 MB (identical to
  landed main).

## HONESTY RULE (final)

- Consecutive clean all-faces-ON probes reaching VERSION-BANNER-OK: **0**
  (the chain stops at the _ArrayFunctionDispatcher TypeError — a clean,
  deterministic, Python-visible named wall, but not NUMPY-OK).
- **GATE NOT FLIPPED**: APX_CE_R59_REWIRE, R62_METACLASS,
  R63_WRITABLE_DESCR, R65_METACLASS_TYPE, R66_WRAPPROTO_BASEMRO,
  R66_PROPER_MRO all stay default-OFF. A named-progress stop is the
  deliverable.
- NUMPY-OK: **not reached**. dtypes band: default posture unchanged
  (clean named wall); all-faces-ON posture advanced from deterministic
  SIGSEGV to a Python-visible TypeError one band deeper.

## Commit

**fix/t5-r69 @ 08b78e5c** (parent origin/main 67aad1ec verified; nothing
to main). Probe + battery artifacts: /Volumes/tmp/apwt/t5r69/.probe_scratch/
(def1/w1..w6t/c1..c5 logs, battery.log, disp.py, probe.py) and
.scratch/t5r69/probe_artifacts/ (fence.err.FPb3 + fence.err.LCb7 crash
evidence copied in-round).
