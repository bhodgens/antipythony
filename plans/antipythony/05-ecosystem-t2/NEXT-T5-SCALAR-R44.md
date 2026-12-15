# T5 SCALAR ROUND 44 — SESSION RECORD

Date: 2026-12-15 (MST). Worktree: **fix-t5-r44** branched at 275c33b2
(the R43 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r44). numpy .so sha256 **700142ac** stock
verified before AND after all runs (the site-packages tree untouched —
every face is on OUR side of the boundary).

VERDICT: **WALL ADVANCED PAST THE .kind STOP — NEXT STOP NAMED.**
The R43 stop ('numpy.dtype' object has no attribute 'kind') is DEAD;
the probe now dies at a NEW named non-signal stop:

    TypeError: function takes exactly 14 arguments (1 given)

3/3 rel clean rc=0 AND 3/3 debug clean rc=0, deterministic text, no
signal exit. Suites at baseline (numpyexec 11/0, strdtype 11/0,
addtype 10/0). NUMPY-PAST-CAPSULE True throughout.

## THE PRODUCER (named, this round — the R43 pricing asked for exactly this)

The kind-reading dtype() calls resolve through BOTH R43 faces — the
foreign-class-token ctor arm (classes.rs:5960, `dtype(<scalar class>)`
with the class VALUE a foreign-type token) AND the alloc_instance arm
(classes.rs:6456) — with the _scalar_type_key sweep order
dict.fromkeys(sctypeDict.values()) = bool, float16..longdouble,
complex64..clongdouble, bytes_, str_, void, object_, datetime64,
timedelta64, int8..ulonglong. The kind-reading producer was NEVER a
third path: it was the SAME faces declining at the PLAUSIBILITY GATE
for three families — complex64, bytes_, timedelta64.

## THE THREE STACKED DEFECTS (all live-traced, watchpoint-free)

1. THE PARK MIS-HIT SEGV (latent, this round's crash): the timedelta64
   registry mis-hit parked a NON-POINTER tail word (0x665a) and the
   name-tail ASCII singleton (0x72616c6163732072) through the
   >0x1000-only park gate; the attr face's plausibility gate then
   loaded [block+0x8] on the ASCII word => SEGV (the probe probe was
   NOT fault-free for non-pointer blocks). FIX: pointer-shape gate
   (8-aligned + range) BEFORE the ob_type load, in the attr face AND
   at every park site (descr_singleton_plausible).
2. THE NONDETERMINISTIC SWEEP: the registry carries wrap-alias keys
   for EVERY numpy.<Name> class (value_conv cc arm: Complex64,
   Complex64DType, complex64...), HashMap iter order raced — c128 won
   a plausible block, c64 lost. FIX: sorted-key iteration
   (validated_singleton_for_spelling) + a dtypeMETA SHAPE GATE
   (registry_block_is_dtypemeta: is_dtypemeta_block) before any
   +0x3A8 tail read — Broadcast/Busdaycalendar/Flagsobj/Flatiter
   over-registrations (NOT dtypemetas) were getting their +0x3A8 read
   past the allocation (the V5 instrument SEGV under trace).
3. THE WRAP-COPY OB_TYPE (the actual .kind wall): Complex64's descr
   singleton's ob_type is the legacy-wrap HEAP COPY — word0 = the
   discover fn (base+0xd1038, the R14-repaired prototype posture),
   word1 = image-internal — a dt_slots-shaped block, NOT a type, so
   foreign_type_name(tp_name) declines it while c128's static meta
   passes. FIX (descr_singleton_plausible second/third faces): accept
   when ob_type word0 is a plausible CODE pointer (image-band,
   4-aligned, not the immortal tag — the R13 slots0 gate inverted)
   or refcnt-class (word1 metatype pointer). The attr face now uses
   the SHARED validator instead of its own tp_name-only probe.

En-route: wire_dtypemeta_static_tail's (b) gate bare-returned on an
unwired dt_slots word; now falls through to the harmless stores
(self-singleton + ob_type) — the exact slots0-decline shape already
present one branch later. Plus the descr-instance CLUSTER face
(validated_singleton_from_descr_cluster: family-match through the
R43 to_value-crossed descr tokens) as a sweep fallback — it answers
for families whose static metas are unwired.

## WALL LEDGER THIS ROUND

'numpy.dtype' has no .kind (R43 stop)
  -> ALL 24 _scalar_type_key kind/itemsize reads PASS
     (trace: resolved=Some through numpy.ulonglong, plausibility
     ok=true incl. the c64 wrap-copy face)
  -> TypeError function takes exactly 14 arguments (1 given)
     (CURRENT stop — the first consumer AFTER the numerictypes band
     completes; set_typeDict(nargs=1) logged just before; the 14-arg
     module_fn face is R45's named producer)

## R45 PRICED (the new wall)

The 14-arg TypeError fires immediately after the numerictypes band
completes (all sctypeDict/sctypes/ScalarType work done — the .kind
sweep fully passes). Name the module_fn first (the twice-validated
rule): APX_CE_TRACE at the stop names the fn via the module_fn trace
line (set_typeDict logged nargs=1 just before; the failing callee is
the NEXT import-band call). Candidates: a _multiarray_umath module_fn
with a 14-arg signature (array/matrix ctor family) called with 1 arg
through a shim va-contract mismatch — the gh f6b48d67 va-'s' lesson
family (prove shim va-arg contracts with a BUILT cc extension, not
docs). The remaining numpy/__init__ tail stays one face deep.

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL TypeError function
  takes exactly 14 arguments (1 given); NUMPY-PAST-CAPSULE True)
- probe debug **3/3 rc=0 clean** (same stop, same text) — the R43
  debug re-run debt PAID
- numpyexec **11 passed / 0 failed** (baseline)
- strdtype **11 passed / 0 failed** (baseline)
- addtype **10 passed / 0 failed** (baseline)
- numpy .so sha256 **700142ac** stock before AND after
- no zombie probes on the host during gates (swept; one stale gh-run
  watcher bash from another session, unrelated)
- /Volumes/tmp disk-full en-route: freed fx-t5r34..38 target dirs
  (~24G) — the terminal cwd zombie (infra-ci2 deleted dir) was the
  SAME disk-full face; future leaves should check `df` before builds
