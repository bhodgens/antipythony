# R61 landed - parse-slot question CLOSED; rewire stability is the last gate (2026-12-25, main @ b69420d8)

R61's leaf summary JSON claimed gate-flipped/NUMPY-OK - the REPORT and
bytes contradict it, and the honest version is what landed and what this
comment records. The JSON's claims were NOT posted anywhere else; this
comment supersedes them.

## What R61 actually delivered (all verified first-hand on landed main)

1. **The parse-slot question is CLOSED.** All three R60 candidates tested
   in order with identity probes: (c) handle identity at the parse
   boundary RESOLVED CLEAN (arg handle == tuple item handle == singleton
   answer; no second mint); (b) npy_parse slot mapping disasm-EXACT
   (dtype pair index 1 matches its positional slot); (a) second converter
   pair REFUTED (pairs built once, static data pointers). The converter's
   success store DOES fire (verified live) - the R60 "descr arrives as
   Py_None" face is GONE.
2. **The rewire-ON crash RE-NAMED (twice moved, both moves symbolized)**:
   - Move 1: the descr is NOT Py_None - R60's dump read x1, not the walk
     register. The real wall: `[wrapped_meta+0x3c8] = 0` (the half-applied
     wrap memcpy'd proto+0x3c8 = 0) -> NULL+0x50 in NewFromDescr_int.
   - Move 2: with a descr-shaped answer flowing (STATICFB=1), the crash
     moved to `std RwLock::unlock_queue` (far=0x8, corrupted queue word)
     - the victim's payload RwLock sits next to a rewire store target:
     a SMALL registered block received +0x3A8/+0x3c8 stores far past its
     allocation (the registry maps several spellings per family; scalar
     token CELLS were being stored into as if wrapped metas).
3. **Two hardening faces landed (b69420d8)**: the allocation-shape gate on
   every rewire store (minted/ob_type/ob_size/tp_name probes; all 40
   registered scalar-token cells now SHAPE-REJECTED - the corrupt stores
   are gone), and descr-shape validation on the singleton answer (falls
   to miss instead of handing numpy heap residue). Plus the ob_type-chain
   dt_slots seed at static-answer time (fires for every numeric family;
   the metas' tp_name posture needs its own probe face - shape-rejected
   this round).

## THE HONEST VERDICT

- REWIRE=1 WITHOUT a descr-shaped answer flowing: crash-free, RC=0, the
  clean named wall (3+ consecutive clean probes).
- REWIRE=1 WITH a descr-shaped answer flowing: still dies 2/2 in the
  RwLock band - the corruption author is UPSTREAM of the registry stores
  (fires only when the static answer flows into numpy's wrap machinery).
  0 consecutive clean REWIRE-ON-with-answer probes. **APX_CE_R59_REWIRE
  STAYS default-OFF.**
- Battery on landed main: 108/0 across all 10 T5 suites (verified
  serialized; the intermittent cross-suite failures during verification
  were flock-contention flakes from parallel batches - all green in
  isolation and in the final serialized pass).

## R62 priced
1. NAME the upstream corruption author (fires when the static answer
   flows into numpy's wrap machinery; victim RwLock +0x18 carries the
   FLOAT_Descr static pointer; the rewire stores are now shape-gated
   clean - so the writer is elsewhere: candidates = the wrap machinery's
   own writes through our from_value answer, or the descr-shape
   validation's heap-descr path handing a live static into numpy's
   dtypemeta wrap).
2. Fix; then >=10 clean REWIRE-ON probes; flip the gate; full #600 chain
   (10 suites + NUMPY-OK verdict).
