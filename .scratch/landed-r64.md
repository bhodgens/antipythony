# R64 landed - the wrap-write extent measured; the over-long copy fixed (2026-12-25, main @ e99282e0)

Landed e99282e0 (cherry-picked 283fa2f6, linear, fmt-clean). Verified
first-hand: default posture unchanged (the clean named-wall TypeError,
RC=1, no signal), R50 pin 11/11 green on the landed tip, full battery
108/0 green on the branch (serialized).

## The measured extent (corrects R63)
The wrap disasm (.scratch/t5r64/wrap_disasm.txt) shows
dtypemeta_wrap_legacy_descriptor writes exactly ONE word through the
descr pointer - `[descr+0x8]` (`str x20,[x21,#0x8]` @0x1088cc,
Py_SET_TYPE descr->meta). Every other store targets the wrap's OWN
malloc'd blocks (0x1f8 dt_slots + 0x3e8 meta). PyArray_Descr = 0x78
bytes (the band stride: FLOAT 0x2f5470 -> DOUBLE 0x2f54e8).

So R63's v2 0x4d8 RAW word-copy was OVER-LONG, not head-only: bytes
0x78..0x4d8 carried the next NINE static descrs' immortal-tag +
dyld-chained-fixup-encoded words - that was the R63 fix8 memcpy-fault
author. FIX landed: keep the 0x4d8 writable block (any store through the
answered descr pointer stays in-block = the full-extent guarantee) but
copy ONLY the measured 0x78-byte struct verbatim, ZERO the rest.

## The stability finding (honesty rule held)
REWIRE+METACLASS+WRITABLE all ON is UNSTABLE - 5/7 fenced runs SEGV
right after the last _add_newdocs line, 2/7 the clean TypeError;
ASLR/registry-order dependent. No gate flip (0 consecutive clean
probes). Two new named findings for R65:
- STOP 2: the failing runs' last IsSubtype query before the fault
  carries a/b = OUR-heap blocks (w0=0xffffffff immortal-class, +0x8
  self/neighbor word) - which mint products leak into type-pointer
  positions is the next question. APX_CE_R64_TRACE decline-site dump
  landed to name them.
- STOP 3 (side finding): with FULL APX_CE_TRACE the run can WEDGE -
  0%-CPU park in gc_register->flush_pending->collect_gen_guarded->
  edges_of->PyList::is_unboxed->pthread_mutex_lock (sample-verified 2
  runs) - a GC/mutex self-deadlock class for the lock sweep.
- New venv built (numpy 2.4.3, stock .so); full wrap disasm + extent
  table in .scratch/t5r64/.

## R65 priced
1. Use APX_CE_R64_TRACE to name the mint products leaking into
   type-pointer positions at the IsSubtype decline site.
2. Fix the leak; re-drive the all-faces-ON probes toward stability.
3. On >=10 consecutive clean runs: flip the gates, full #600 chain.
4. Side-queue: the GC/mutex self-deadlock under full trace (separate
   lock-sweep candidate, gh #591-adjacent).
