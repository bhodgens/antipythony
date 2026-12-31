# T5 R76 report - the dtype-arg crossing at PyArray_ObjectType (gh #600)

Round: R76. Worktree: /Volumes/tmp/apwt/t5r76, branch fix/t5-r76 @ **68db589b** (base e83bc366, commit fmt-clean, nothing pushed to main).
Target dir: /Volumes/tmp/aptarget/t5r76. Oracle /opt/homebrew/bin/python3.14 (3.14.7, 2.4.3 venv twin).
Fence on every run; APX_CE scrub before every run; binaries mtime-verified.

## ROUND VERDICT: NAMED-PROGRESS STOP (valid deliverable per the brief)

The round's TARGET — the dtype-arg crossing at PyArray_ObjectType — is
ROOT-CAUSED, FIXED, and A/B-PROVEN. The probe advances 3 bands past it
(the TypeError is gone: PyArray_ObjectType completes, PromoteTypes runs
its legacy fast path, CommonDType executes the common-dtype call). The
remaining wall is numpy's InitOperators-band PyArray_Pack setitem
transfer; SIX bisects completed; no gate flipped (honesty rule holds).

## ROOT CAUSE — LOCALIZED (2026-12-27)

The brief's pricing ("the converter must recognize the R63 writable descr
COPY as a descr — its ob_type must chain to PyArrayDescr_TypeFull") was
DISPROVED live: with APX_CE_R58_TRACE+R62+R63+R64+R65 on, NO
IsSubtype(ob_type, PyArrayDescr_TypeFull) query fires at the dot crossing.
The last IsSubtype query before the raise is `a=heap-block b=meta`,
answered 1 by the R62 metaclass-identity face — then numpy raises anyway.

The REAL wall (numpy v2.4.3 tag source fetched first-hand,
convert_datatype.c:1900-1918): PyArray_ObjectType's decline is
`!NPY_DT_is_legacy(NPY_DTYPE(dtype))` —
- NPY_DTYPE(descr) = descr->typeobj = THE DESCR'S ob_type (+0x10);
- NPY_DT_is_legacy(meta) = meta->flags & NPY_DT_LEGACY (1<<0);
- DTypeMeta.flags lives at meta+0x3c0 (ndarraytypes.h internal layout:
  PyHeapTypeObject super | singleton@0x3a8 | type_num@0x3b0 |
  scalar_type@0x3b8 | flags@0x3c0 | dt_slots@0x3c8).
Oracle-verified live values (ctypes string_at, first-hand): every built-in
numeric family meta flags = 0x9 (LEGACY|NUMERIC), datetime/str/bytes/void
0x5, object 0x1; meta word0 = 0x50000c0000000 (the static-immortal tag);
dt_slots block word0 = the discover fn, +0x18 = common_dtype fn, +0x10 =
default_descr fn, +0x08 = is_known_scalar_type, +0x30 = setitem.
On OUR image the half-applied wrap leaves the meta flags 0 → numpy
classifies OUR OWN native float32 descr as a USER dtype and raises
"This function currently only supports native NumPy dtypes..." with %S
rendering <foreign> (our PyErr_Format face can't render the descr's
tp_name — display artifact only).

## THE FIX (env-gated APX_CE_R76_METAFACE; faces live in
`writable_descr_copy_for` + the walk_slots shell wiring in state.rs)

1. meta flags@0x3c0 := 0x9 (probe-first, only when 0) — the legacy gate.
2. descr kind@0x18/type@0x19 (per family), byteorder@0x1a '=' —
   PromoteTypes' fast path reads descr->byteorder == '=' (otool 0xe7b08).
3. meta type_num@0x3b0 (i32, family table) when 0.
4. meta word0 := the immortal tag 0x50000c0000000 — CommonDType's
   same-dtype fast path (otool @0xe4d04) reads meta word0 as REFCNT
   (lsr 30 <= 2 => incref branch); the tag = immortal, the real image's
   posture; also defeats tbnz #0x1f immortality checks (@0xd4acc).
5. meta +0x3a8 := the copy (self-singleton; the R69 economy) when unwired.
6. meta +0x3c8 := the shared walk_slots shell when unwired; shell words
   wired from numpy's own float32 live dt_slots: +0x00 discover,
   +0x08 is_known_scalar_type, +0x10 default_descr, +0x18 common_dtype,
   +0x30 setitem — covers CommonDType ([+0x18] blr 0xe4c90), PromoteTypes'
   default-dt chain ([+0x10] blr 0xe7b3c), Pack's setitem tail ([+0x30]
   br 0xd4aec).
7. PACK-band rescan (A/B APX_CE_R76_RESCAN_OFF): band statics' ob_type
   metas with UNWIRED +0x3c8 get the seed (heap metas accepted).
8. STATIC-BAND +0x3c8 MIRROR (A/B APX_CE_R76_MIRROR_OFF): band statics'
   own +0x3c8 (the 0x78-stride overlap slot, tag-shaped on our image)
   -> shell when not plausible.
9. DESCR-HANDOUT WALK (A/B APX_CE_R76_HANDOUT_OFF): descr->ob_type gets
   faces 1/4/5/6 applied at mint completion.

## A/B GROUND TRUTH (all fenced, mtime-verified binaries)

| run | posture | result |
|---|---|---|
| base (default) | all OFF | clean named wall "Cannot interpret 'numpy.float32' as a data type" RC=1 — byte-identical to landed main |
| ab_r76on.log | faces ON, pre-fix | the TypeError at _sanity_check:822 (the round's target) |
| ab_r76on_v2.log | +flags face | **PAST the TypeError**; dies PyArray_CommonDType pc=0 (.ips 010734) |
| ab_r76on_v5.log | +tag+bridge | **PAST CommonDType**; dies PyArray_Pack blr-through-tag (.ips 011414, InitOperators band) |
| ab_r76on_v8/9/10.log | +rescan/mirror/shell words | same Pack crash (.ips 011841/011954/012219) |
| ab_r76on_v11.log | +descr-handout walk | RC=139, RSS 14400, NO new .ips — the Pack profile stopped being produced |
| ab_r76on_v13.log | face 8 OFF | same early stop — mirror NOT the author |
| ab_v14_handoutoff.log | face 9 OFF | same early stop — handout NOT the author |
| ab_r76on_v16.log | shell +0x30 OFF | same early stop — setitem word NOT the author |
| ab_v19_rescanoff.log | face 7 OFF | same early stop — rescan NOT the author |
| ab_v20_no7no8.log | faces 7+8 OFF | same early stop |
| ab_v21_onlycopy.log | faces 7+8+9 ALL OFF (only the in-block copy faces 1-6 active) | RC=139 RSS 15264, dies at the same unnamed early band, still no new .ips |

THE TYPEERROR IS SOLVED AND PROVEN (see above). The early-stop author is
NOT any of faces 7/8/9 and NOT the shell +0x30 word — the bisect matrix
localizes it to the IN-BLOCK copy faces themselves (1-6): the tag flip
(face 4) or the dt_slots seed (face 6) applied at copy-mint changes what
numpy's own InitOperators-band walks read, and one of those reads now
faults in a frame class the crash reporter does not capture (the reporter
wrote 5 profiles for the identical pre-v9 crash and zero since; a SIGSEGV
the fence catches as RC=139 with no .ips means the fault is likely INSIDE
our own Rust code — our stores probe SOURCE words but not the DESTINATION
mapping, and faces 4/6/7/8/9 store into in-image/heap metas that vm_read
would have declined).

## PRICED NEXT WAVE (the continuation's map)

1. FAULT-FREE STORES: route every R76 write_unaligned through a
   vm_read-backed destination probe (probe-before-STORE; the R52 rule's
   store half — currently only sources are probed). This is the highest-
   probability author: faces 4/6 write into metas whose mapping we never
   verified (an in-image meta block can sit on a read-only page — the
   static band is __DATA_CONST for the cell table!).
2. Re-run with faces 4 (tag) alone OFF — isolates the tag flip vs the
   dt_slots seed as the early-stop author (a 2-run A/B on the committed
   binary; the gates are per-face env-able in one more pass).
3. Once the store class is fixed, re-run the v5 posture (the last posture
   WITH a Pack .ips) and confirm the Pack crash returns/persists, then
   continue the wave (the setitem transfer needs the array data pointer
   handoff — the R71 instance round-trip pattern).
4. lldb wedges on this host (R72 lesson); use crash reports + `sample`.

BUDGET/HONESTY (final):
- Gate flip: NO (0 clean all-faces-ON probes; all faces stay OFF by
  default; default posture byte-identical to landed main — RC=1 named wall).
- dtypes band 17==17: NOT RUN (import dies before numeric.py:233).
- 10 T5 suites: NOT RUN on this branch.
- venv numpy .so: READ-ONLY all round (ctypes reads + fence-runs only);
  sha re-verified post-probing: **700142ac — STOCK**.
- Named-progress stop: VALID DELIVERABLE per the brief (wave-by-wave).

## Files

- Branch fix/t5-r76 (worktree /Volumes/tmp/apwt/t5r76):
  crates/ap-ce/src/state.rs — the R76 face block (writable_descr_copy_for)
  + the walk_slots shell word wiring (numpy_walk_shells).
- Probe artifacts (worktree): ab_r76on.log, ab_r76on_v2..v17.log,
  ab_v12.log, ab_v14_handoutoff.log, ab_v18_traced.log,
  ab_v19_rescanoff.log, ab_v20_no7no8.log, ab_v21_onlycopy.log,
  ab_mu.log, ab_arr.log, r76_trace.log; /tmp/probe_r76_dot.py;
  /tmp/r76_oracle*.py (oracle layout proofs); /tmp/r76_ips*.py.
- Crash reports cited: -010734 (CommonDType pc=0), -011414 (Pack first),
  -011841/-011954/-012219 (Pack persists; newest on disk).
