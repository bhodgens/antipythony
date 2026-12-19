# T5 SCALAR ROUND 52 — SESSION RECORD

Date: 2026-12-18 (MST). Worktree: **/Volumes/tmp/apwt/fx-t5r52**, branch
**fix-t5-r52** cut at b7e22cf1 (the R48/R51 fix-189 stack tip; R49
a8dcbd61 + R48B 25884fa2 ancestors). CARGO_TARGET_DIR=/Volumes/tmp/
aptarget/fx-t5r52 (release 17:06, debug 17:08 — both post-date every
source edit; `find crates -newer <bin>` = 0 for both profiles).
numpy 2.4.3 stock (_multiarray_umath sha d9c3921b — unchanged;
site-packages untouched). Pricing doc: NEXT-T5-SCALAR-R52.md on
docs-t5-r52-pricing; gh #436.

## VERDICT: **THE __char__ STOP IS DEAD — the dtype INSTANCE-ATTR band
face LANDED. The probe advanced to a NEW named stop:**

    AttributeError: 'type' object has no attribute 'as_integer_ratio'

(the numerictypes SCALAR-CLASS band — 24 add_newdoc rows attach on the
way; the 'type' receiver is a scalar class token whose Python surface
is missing the method). Release AND debug rc=0 clean at that stop,
deterministic (fresh-binary sweeps below). Zero signal exits in every
determinism sweep after the two en-route crash families were closed;
one residual silent SIGSEGV remains at ~1/60 (see RESIDUAL).

## THE FACE (what landed — the dtype instance-attr band)

crates/ap-run/src/interp.rs — the R43/R44 descr-instance/UserInstance
arm gains the family rows, all behind **APX_CE_R52_OFF** (the R49 gate
pattern; face-off restores the parent-exact declines):

- **char** — the legacy typechar at descr+0x19. Ground truth FIRST-HAND:
  header-compiled `_PyArray_LegacyDescr` against live 3.14.7 headers
  (kind@0x18, **type@0x19**, byteorder@0x1a, type_num@0x1c, flags@0x20
  (@32 legacy ABI), elsize@0x28, alignment@0x30, metadata@0x38,
  fields@0x60, names@0x68) — char is the 'type' BYTE, NOT kind: live
  oracle dtype('f8').char=='d' kind=='f'.
- **num**@0x1c (legacy codepoint: dtype('g').num==13 though char=='g'
  and name=='float64').
- **flags**@0x20; **hasobject** = flags bit 0x1 bit-test (live oracle
  hasobject True EXACTLY on dtype('O'), flags 63 — bit-test, never the
  raw word).
- **metadata** = None on every descr (oracle 2.4.3: None on ALL probe
  rows incl. M8[s]).
- **str** = '<'+kind+elsize; only '=' maps to '<', '|' stays ('|b1').
- **name** = str-derived, '|' prefix suppressed (the R49 use-matching
  note is IN the code comment; no consumer read .name in-band before
  the new stop).
- **newbyteorder** = BoundMethod marker (the R46 BuiltinFn-kind lesson;
  band-safe by construction).

Oracle surface captured first-hand (r52logs/oracle_capture.py/.txt):
23 public names on dtype('f8') (dir() minus dunders) — the full oracle
dir() surface is 54 incl. dunders; served-by-face now 20 of 23 public
(unserved: base, isalignedstruct — not read by the band before the new
stop; descr/fields/names/subdtype keep the existing None/shape faces).

## THE EN-ROUTE CRASH ARC (two distinct families, both A/B'd, both dead)

1. **The metadata to_value crash** (.ips 2026-12-18-164202,
   foreign_type_name+28, ~7.5% of face-live runs): the first metadata
   arm answered the descr's +0x38 metadata word through to_value — a
   foreign block whose type word is junk drove the error-formatting
   path (PyErr_Format -> apx_errtb_obj_text -> to_value ->
   foreign_type_name) through a NULL/page-0 deref. The arm is DROPPED
   (None on every descr; oracle-exact).
2. **The foreign_type_name HEAD crash** (same .ips class; A/B-attributed
   PRE-EXISTING on the parent tip: base binary 2/40 silent runs vs fix
   5/40, same silent empty-stdout signature — the face's longer band
   only raises exposure): the +0x18 tp_name load in
   ap_ce::exports_pyfunc::foreign_type_name was a RAW deref of the
   receiver head BEFORE any probe (the R48 probe-before-deref rule at
   the one unhardened site). FIX: the whole head is now probed
   fault-free via apx_foreign_type_probe (vm_read-backed) before the
   word loads; readable-string receivers answer byte-identically.
3. **The junk-tp_dict consumer crash** (.ips 2026-12-18-165609: strcmp
   INSIDE arr_add_docstring+248 on the add_newdoc-for-scalar-class
   band — the second C entry on the same receiver class, exposed once
   family 2 removed the PyErr_Format route): the ce_bridge
   add_docstring face now resolves a Type-kind receiver through
   from_value and SKIPS the C call when the block is registered junk
   (is_junk_tp_dict_block) — THE consumer the R48 doc priced ("price a
   tp_dict-plausibility consumer for any future face that reads
   [foreign block+0x108]"); numpy's _add_docstring try/except makes
   the skipped attach parent-exact. After 1+2+3: 60/60, 40/40, 40/40,
   20/20, 120/120 clean (see GATE).

## RESIDUAL (honest, priced to R53)

A silent SIGSEGV remains at ~1/100 face-live runs across BOTH
binaries (measured: release face-live 1/139 visible + 1/60 + 0/40 +
0/120 + 0/100 + debug face-live 1/56-visible; face-OFF release 0/70).
NO .ips is produced (checked DiagnosticReports AND Retired after each
hit — the reporter emits nothing for this crash; GuardMalloc aborts
the whole process immediately on unrelated guards so libgmalloc is
not usable whole-process). Post-hardening rate ~1/100 vs the measured
parent-tip base ~2/40 (5%): the R52 heads are hardening, NOT the
residual — treat the residual as OPEN with its own attribution
question (it may be a THIRD latent crash, lower-rate, unrelated to
both decoded families). Next-round instrument: env-gated in-runtime
sigaction fault catcher (re-derive uc_mcontext offsets live) or a
targeted lldb batch attach loop; do NOT re-run libgmalloc
whole-process.

## GATE (final; both binaries mtime-verified newer than all sources)

- probe face-live release **3/3 rc=0 clean** at the NEW stop ('type'
  object has no attribute 'as_integer_ratio'; NUMPY-PAST-CAPSULE True)
- probe face-live debug **3/3 rc=0 clean** (same stop, same text)
- probe face-OFF release **3/3 rc=0 clean** at the PARENT stop ('char')
  — the A/B flip restores parent-exact behavior
- probe face-OFF debug **3/3 rc=0 clean** (same)
- determinism sweeps (fresh binaries): release face-live 40/40 + 120/120
  + debug face-live 40/40 + debug face-OFF 20/20 + release face-OFF
  20/20 rc=0 (the one residual SIG is priced above)
- dtypes registration band A/B: DTYPES-REGISTERED **17==17** on
  release face-OFF / release face-LIVE / debug face-OFF / debug
  face-LIVE, and **17** on the freshly-built parent-tip binary
  (fx-t5r52base @ b7e22cf1, release) — the name-shaped answer did NOT
  derail the band (the R49 hazard check)
- t5 gate trio x2: numpyexec **11/0**, strdtype **11/0**, addtype
  **10/0** (both passes)
- numpy .so sha d9c3921b stock before AND after
- zombies: only pre-existing foreign-worktree procs (sl-minigc,
  sl-slicesc; untouched, 0.0 CPU)

## WALL LEDGER THIS ROUND

AttributeError 'numpy.dtype' object has no attribute 'char' (R48 stop)
  -> the instance-attr face answers char/num/flags/hasobject/metadata/
     str/name/newbyteorder (APX_CE_R52_OFF-gated)
  -> en-route: the metadata to_value crash (dropped arm), the
     foreign_type_name head crash (pre-existing; hardened), the
     junk-tp_dict consumer crash (the priced consumer face)
  -> AttributeError 'type' object has no attribute 'as_integer_ratio'
     (CURRENT stop — the numerictypes scalar-class band; _add_newdocs_
     scalars.py attaching is_integer to 'integer' reads the method off
     the class token. Priced to R53: the scalar-CLASS method face for
     number/integer/unsignedinteger/floating/complexfloating or the
     junk-receiver identity the band actually fetches.)

## R53 PRICED (if the face moves the wall — it did)

- The numerictypes scalar-CLASS band: the new stop reads a METHOD
  ('as_integer_ratio') off a type token. Ground-truth the consumer by
  the add_newdoc trace (APX_CE_R48_TRACE) + file-bytes before touching
  a class-protocol face — the R46 class-attr regression RULE applies
  (class-protocol answering on foreign type tokens derailed the dtypes
  band once; the R47 registry-entry identity gate is the band-safe
  posture to reuse).
- The residual silent SIGSEGV (~1/60-1/120): instrument BEFORE any new
  face work (it is above noise for a 3/3-only gate).
- Unserved family rows (base, isalignedstruct) stay unserved until a
  band consumer reads them (band-safe by omission).

## COORDINATION

Single-lane round; no sibling ownership conflicts (fix-t5-r48/r48b/r49
work all landed before this round started). Branch pushed after every
green commit: b7e22cf1 -> bee4858b (face) -> fe6870c9 (crash families)
-> this doc. [unsafe-ok: env-gated eprintln diagnostics only; bounded
plausibility-gated reads on probed foreign blocks (the R43/R44/R48
posture); zero new unsafe operations]