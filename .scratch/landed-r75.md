# R75 landed - the intermittent import SIGSEGV/BUS fixed (2026-12-27, main @ e83bc366)

Landed e83bc366 (cherry-picked 278772d1, linear, fmt-clean, push
verified). Verified first-hand on the merged tip: **30/30 clean
default-posture probes** (was 3/10 intermittent before this face).

## TWO crash classes named, both fixed with read-only plausibility gates
1. OUR PyDict_SetItemString export +1548 <- numpy set_typeinfo+0x3350:
   the [vh+0xf0] tp_members TABLE WORD passed the >=0x1000 clause and the
   row-0 name read faulted on unmapped garbage 0x50000c0000000 (.ips
   235539 + lldb catch, live x8 regs). FIX: foreign_block_word_dump gate
   on BOTH table words (+0xf0 tp_members, +0xf8 tp_getset) before the
   row walks, plus foreign_cstr_plausible on every row name_ptr.
2. _platform_strcmp x0=0x6 at the _add_newdocs.py:5100 tail (6/7 lldb
   catches): the receivers falling through every skip are the 72/import
   UserClass Values (numpy._ArrayFunctionDispatcher family); from_value
   mints a FRESH PyTypeObject-shaped token block and NO mint writes
   tp_dict (+0x108) - the word is allocator garbage (usually 0, sometimes
   stale 0x6) and numpy's arr_add_docstring walk faults intermittently -
   the allocator-garbage distribution IS the ~5-15% flake. FIX: the
   ce_bridge add_docstring arm skips the C call for every fall-through
   receiver whose round-trip block's +0x108 tp_dict word is <0x1000
   (trace APX_CE_R75_TRACE; skipped attach is parent-exact via numpy's
   _add_docstring try/except).
- Side finding: the R52 note_junk_tp_dict_block registration is DEAD CODE
  (zero callers) - recorded in the report.

Gates: 30/30 clean default posture; all 20+ T5 suites green serialized
(numpyexec, strdtype, addtype, npband, R50, R53, R55, R56, R58, R59,
mphase, genalloc, cppfn, ctypes, heaptype, forkexec, fs93, entries,
openfd, smoke); dtypes 17==17; .so stock. Cleanup: branch/worktree/
target reclaimed (61G free).

## R70's staged-skip NUMPY-OK should now be CLEAN
The two crash classes fixed were the reason the R70 round needed staged
venv skips. Re-run the clean chain (stock venv, all faces ON) to confirm
NUMPY-OK without skips.
