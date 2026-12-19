# NEXT-T5-NP448 — session record (gh #448 leaf sl-npband: BOTH numpy
# legacy-wrap crash classes KILLED — the numpy import leg now terminates at a
# clean named stop on BOTH local images, rel+dbg 3/3, and the torch chain
# advances past the entire band to the pybind/torch._C named stop rc=0)

Date: 2026-12-17. Branch sl/npband-448 (worktree /Volumes/tmp/apwt/sl-npband,
CARGO_TARGET_DIR /Volumes/tmp/aptarget/sl-npband). Base: d2ae3f78 (the
composed stretch-ladder tip carrying #440/#447/#438/#441/#445/#450).

## Verdict

The head wall of the prewalls verdict (gh #442 measurement) is CLOSED:
- Class A (homebrew numpy 2.4.6, sha e664840d): SIGSEGV rc=139, faulting
  frame OUR `seed_cast_info_loop_slot`, PAC fault 0x50000c0000038 = the
  immortal TAG read as code. REPRODUCED 3/3 on the pre-fix build (.scratch
  runs 05:03-05:16; .ips 050346/050635), KILLED — import leg rc=0.
- Class B (venv numpy 2.4.3, sha 700142ac): SIGBUS EXC_ARM_DA_ALIGN at
  np+0xd106f discover_descriptor_from_pylong. NOT live on the composed tip
  via `import numpy` (the landed R-stack repairs the 2.4.3 posture — the
  venv arm was ALREADY rc=0 at the prewalls-era pure-Python stop BEFORE
  this leaf). The SAME crash CLASS re-manifested SHIFTED on the homebrew
  image via the torch chain: np+0xd149b (= derived discover 0xd1464+0x37)
  SIGBUS, reproduced on my first-fix build (.ips 054214) — and killed by
  the live-window gate widening below.
- Post-fix: torch_r8_stage_import rc=0 x3 release + x3 debug, named stop
  `RuntimeError pybind11::error_already_set called while Python error
  indicator not set` (torch._C/pybind band — deeper than the whole numpy
  legacy-wrap band; the prewalls claim "the chain stops INSIDE
  _multiarray_umath exec" no longer holds: the band passes silently and
  exec COMPLETES — the stop is now the torch import itself).

## Root causes + fixes

1. CLASS A ROOT CAUSE: every descr-band word offset in the campaign was
   derived ONCE on the venv 2.4.3 image (LONG_Descr 0x2f5218, PyLongArrType
   0x2f9828, TypeFull 0x301510, proto 0x302080, slots 0x2ffd78, cache
   0x32c9c8, discover 0xd1038, guard 0xd8448, arrtype_call 0x8c4b8, cell
   table 0x2f5a10, band 0x2f4ec8..0x2f5ad0). The homebrew 2.4.6 build
   shifts them ALL (data statics +8, text +0x42c/0x43c — verified live via
   nm -n on both images this leaf). The stale reads handed the CFLOAT_Descr
   immortal-TAG word (0x50000c0000000) through the heap-block shape gates
   (aligned + out-of-image passes; tag+0x38 = 0x50000c0000038 was then
   deref'd/blr'd — exactly both observed fault addrs).
   FIX: `crates/ap-ce/src/numpy_image.rs` (new) — a pure-std Mach-O
   LC_SYMTAB parser that re-derives EVERY offset BY SYMBOL NAME from the
   actual .so file at the dlopen seam (`derive_and_set(path, trace)` called
   in exports_dlopen.rs BEFORE any wire face, i.e. the R21/R44 live
   re-derivation discipline made mechanical). Fallback = the 2.4.3 constants
   (bit-identical old posture on parse failure; the venv pins prove the
   parser reproduces every constant exactly on that image).
2. The heap-block SHAPE GATES accepted immortal-TAG-class words as blocks.
   FIX: `(blk >> 56) == 0x5 || blk >= 0x1000000000000` decline BEFORE any
   deref, in repair_numpy_long_descr_block, repair_all_numpy_descr_blocks,
   and ce_bridge seed_cast_info_loop_slot (the R44
   pointer-shape-before-deref rule; a legit heap pointer on this host is
   < 2^48, so the decline is sound).
3. CLASS B gate hole (homebrew manifestation): the R23 repair window was
   hardcoded `entry 0xd1038, extent 0x78, tagged = low3 == 0b111`. The 2.4.6
   relocated mid-function label is discover+0x37 = 0xd149b (low3 = 0b011) —
   the exact-tag test SKIPPED it (the campaign's "one-word repair-gate
   holes" lesson, now generalized). FIX: entry + extent LIVE-DERIVED
   (extent = next same-section symbol distance, clamped [0x40,0x200] —
   resolves to 0x78 on BOTH images, matching the R22 lldb symbol ground
   truth), and the gate widened to ANY unaligned word whose untagged base
   lies inside the window (aligned fn pointers remain untouched — the R37
   mid_entry arm already repairs aligned in-window labels).
4. EN-ROUTE BUG FOUND LIVE (walk shells poisoned): `numpy_walk_shells()`
   cached (0,0) in its OnceLock when first called BEFORE the numpy image
   base was anchored (the torch chain reaches it during the earlier numpy
   pure-Python leg). Every later caller saw "walk shells unavailable" for
   the whole process — on the homebrew image that meant the LONG tail
   stayed on the raw prototype-copy posture (the class-B blr). FIX: never
   cache the base-unknown answer (return (0,0) WITHOUT poisoning; init
   happens on the first base-known call).
5. Parser bounds bug caught by the live A/B: the first build logged
   "symtab parse FAILED" for the homebrew .so (`symoff.checked_mul(16)`
   should be `symoff + nsyms*16 > len`); fixed, and the
   `[npband] offsets derived ... complete=true` trace line is now PINNED
   per image (test 2 below) so a silent fallback can never land again.

## Differential pin (RED-first -> GREEN)

`crates/ap-cli/tests/t5_npband_differential.rs` (2 tests, per-image arms
skip-guarded on site-packages existence):
1. `npband_numpy_import_leg_never_signal_exits` — the numpy import leg on
   the release binary per image: rc MUST be 0 and reach NPBAND-DONE
   (signal-exit rule: a crash is a failure even when the band advances).
   RED on the TRUNK binary (sl-wave1, homebrew arm rc=-11), GREEN on this
   branch (both arms).
2. `npband_per_image_offsets_derived_complete` — the [npband] derivation
   line fires with complete=true per image (the fallback-constants
   silent-crash class cannot hide). RED on trunk (no line), GREEN on branch.
Plus the two ap-ce lib pins (numpy_image::tests): the parser reproduces
EVERY 2.4.3 constant on the venv image and derives the shifted 2.4.6
values on the homebrew image (nm -n ground truth, this leaf).

## Gates (final builds: release sha 4e1d2339…, debug d0f13ff8…, mtime-verified)

- BEFORE (pre-fix bb29f25f): homebrew np_arm rc=-11 (class A), homebrew
  torch rc=-11 seed_cast_info_loop_slot; venv rc=0 (prewalls class-B
  SIGBUS already repaired on the composed tip — recorded honestly).
  Full matrix + .ips decodes: worktree `.scratch/npband/BEFORE-AFTER.md`.
- AFTER: homebrew rc=0, venv rc=0; torch_r8 rc=0 3/3 RELEASE and 3/3 DEBUG
  at the pybind/torch._C named stop (no signal exits anywhere).
- t5_npband_differential 2/0 (RED-verified vs trunk binary first-hand).
- numpy family + t5 suite battery: numpy189 3/0, numpyexec 3/0, detach 2/0,
  release_chain_smoke 1/0, strdtype/addtype/heaptype/docstr/cppfn/descfunc/
  entries/openfd/forkexec/genalloc/build_ext_gate all ok (same totals as
  the pre-leaf baseline on this composed tree).
- ap-ce lib 16/0 (incl. the 2 new numpy_image pins); ap-run lib 37/0;
  stdlib_modules_differential 60/0.
- cargo fmt: clean on every file this leaf touched (the one --check diff
  remaining on the tree is pre-existing in interp.rs; untouched).

## NEXT STOP (unmasked by this leaf)

The torch chain now reaches `torch/_C` and dies with the NAMED
`RuntimeError: pybind11::error_already_set called while Python error
indicator not set` (rc=0) — i.e. gh #444's PyInit/multi-phase stop region
is the head again, as the prewalls predicted ("#444 remains open but is
NOT the head" is now superseded: it IS reachable and is the head). Next
leaf: name WHICH PyInit/dlopen call raises-without-indicator (the
error_already_set ctor path means a Python error was set then cleared
before the C++ throw observed it — the err_peek/both-machines discipline
from #189 applies). Also still open from prewalls: the pure-Python
`inspect.getargs`/`__code__` gap (the numpy-import-leg named stop on BOTH
images: TypeError 'arg is not a code object') — worth its own issue; this
leaf's pins assert NO-SIGNAL + clean-stop, and the stop itself is that
TypeError (pre-existing, unrelated to the band crash classes).

## Files

- crates/ap-ce/src/numpy_image.rs (new; the symtab re-derivation + pins)
- crates/ap-ce/src/lib.rs (+mod)
- crates/ap-ce/src/state.rs (derived constants; tag-decline gates; widened
  repair window; walk-shells poison fix)
- crates/ap-ce/src/exports_dlopen.rs (derive_and_set at the seam)
- crates/ap-ce/src/exports_containers.rs, crates/ap-run/src/ce_bridge.rs
  (derived constants + tag-decline gate)
- crates/ap-cli/tests/t5_npband_differential.rs (new; 2 pins)
- tests/t5-probe/npband_numpy_import_arm.py (per-image numpy-import driver)
