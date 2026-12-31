# R62 landed - FIVE corruption authors named+fixed; numpy reaches InitOperators (2026-12-25, main @ e6346fe9)

R62 named FIVE distinct corruption authors behind the rewire-ON crash,
each with live byte ground truth, and fixed all five on the branch
(landed e6346fe9, linear, fmt-clean, verified first-hand):

- (A1) the tp_name `&7==0` alignment clause in both shape gates rejected
  every real tp_name (numpy's string-pool C strings sit at byte-granular
  addresses; Int8 0x...4dc &7=4). Fixed: the R18 fault-free
  vm_read_overwrite cstr probe (new foreign_cstr_plausible).
- (A2) the [ob_type+8]>0x10000 refcnt probe failed on band statics AND
  PADTMeta itself (refcnt words are 0 - the half-applied wrap). Fixed:
  tp_basicsize [+0x20] probe + the static-immortal posture.
- (A3) the dt_slots live-word gate CLOBBERED numpy's own wired in-image
  tails - the runtime itself was the heap-corruption author. Fixed:
  never-clobber-a-wired-word (any plausible in-image pointer kept).
- (A4) the ob_type-chain dt_slots seed only ran in the STATICFB arm.
  Fixed: it now also runs at the singleton-answer arm.
- (A5) the converter decline: Py_TYPE(static descr) is the heap meta with
  tp_base/tp_mro = 0. Fixed: the METACLASS-IDENTITY SUBTYPE FACE in the
  R58 PyType_IsSubtype export (env-gated APX_CE_R62_METACLASS) -
  CPython-faithful, probe-before-deref.

**VERIFIED FIRST-HAND on landed main (REWIRE=1 + METACLASS=1)**: numpy
gets past _sanity_check (the R58-named wall), through the whole
_add_newdocs_scalars band, into InitOperators - deeper than any prior
round. Battery: R59 pin 11/11, R58 pin 11/11, stdlib 60/60, dtypes band
held, .so stock, zero signal exits in the default posture.

**NEW NAMED WALL (R63's first probe)**: the run exits rc=0 SILENTLY at
the InitOperators band (numpy's generated code writes a corrupted descr
word 0xffffffffb0000000; FAULTPC x1 UNREADABLE; a runtime-frame reader
then derefs it, SEGV far=0x80 at runtime anon +0x605d8/+0x623fc, zero
numpy frames in the trace). NUMPY-OK not reached; the gate stays OFF
until the silent-exit is diagnosed (the honesty rule held - 0 clean
REWIRE-ON-with-answer runs).

Battery on landed tip: R59 pin 11/11, R58 pin 11/11, stdlib 60/60.
Cleanup: branch/worktree/target dir reclaimed.

## R63 priced
1. Diagnose the InitOperators silent exit: corrupted descr word
   0xffffffffb0000000 - find the writer (numpy's InitOperators generated
   code path through our ce faces).
2. Fix; verify the run reaches the version banner or the next named stop.
3. Iterate; on NUMPY-OK run the full #600 chain.
