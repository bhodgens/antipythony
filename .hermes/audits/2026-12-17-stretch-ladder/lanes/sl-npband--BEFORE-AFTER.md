# gh #448 numpy legacy-wrap band — BEFORE/AFTER matrix (leaf sl-npband)

Binary BEFORE: /Volumes/tmp/aptarget/sl-npband/release/antipythony @ d2ae3f78 tip,
pre-fix build (sha bb29f25f), runs 05:05-05:16.
Binary AFTER: same path, post-fix (rebuilds 05:40 / 05:50), driver
.scratch/npband/{np_arm.py,np_direct.py,torch_r8_stage_import}.

## BEFORE (pre-fix composed tip bb29f25f)
- homebrew numpy 2.4.6 (sha e664840d) np_arm: rc=139 SIGSEGV
  .ips 050346: pc=+0xc0000000 (immortal tag blr) <- PyArray_Pack+0xd4df0
  <- get_initial_from_ufunc <- PyArray_NewLegacyWrappingArrayMethod (class A)
- homebrew torch_r8: rc=139 .ips 050635: faulting frame OUR
  seed_cast_info_loop_slot, fault 0x50000c0000038 (class A, +0x38-through-tag)
- venv numpy 2.4.3 (sha 700142ac) np_arm: rc=0 clean named stop
  (TypeError 'arg is not a code object' — pure-Python stop BEFORE the C band)
  NOTE: the prewalls 'venv SIGBUS +0xd106f' class did NOT reproduce on the
  venv image with this composed tip (the landed R-stack repaired the 2.4.3
  posture); the SAME class re-manifested on the homebrew image at the
  SHIFTED address np+0xd149b via the torch chain (see t3 run: SIGBUS
  EXC_ARM_DA_ALIGN discover_descriptor_from_pylong — class B, shifted).
- trunk sl-wave1 binary: identical homebrew rc=139 / venv rc=0 (control).

## AFTER (post-fix)
- homebrew np_arm: rc=0 NUMPY-FAIL TypeError arg is not a code object DONE
- venv np_arm: rc=0 (unchanged, clean named stop)
- torch_r8_stage_import x3: rc=0 TORCH-FAIL RuntimeError 'pybind11::error_already_set
  called while Python error indicator not set' 3/3 — NO signal exits; the
  chain now advances PAST the whole numpy legacy-wrap band to the deeper
  torch._C/pybind named stop (exactly the pre-#444 masked posture).
- .npband trace line (APX_CE_TRACE=1): per-image symtab derivation
  complete=true; homebrew derived long=0x2f5220 discover=0xd1464 cell_lo=0x2f5a18
  (vs hardcoded 0x2f5218/0xd1038/0x2f5a10 = the class-A root cause).

## Root causes fixed
A: descr-band constants (LONG_Descr 0x2f5218 etc.) were derived ONCE on the
   venv 2.4.3 image; the homebrew 2.4.6 build shifts them (+8 data, +0x42c
   text). Stale reads handed the CFLOAT immortal-TAG word through the
   heap-shape gates -> [tag+0x38]/blr-tag crashes. Fix: live per-image
   Mach-O LC_SYMTAB re-derivation (crates/ap-ce/src/numpy_image.rs,
   derive at the dlopen seam) + immortal-tag class decline (top byte 0x5)
   in every heap-block shape gate BEFORE deref (R44 rule).
B: the discover-label repair window was hardcoded (entry 0xd1038, extent
   0x78, tagged==0b111 exact) — the 2.4.6 relocated label is +0x37 (0b011)
   in a SHIFTED window. Fix: entry+extent live-derived (next-symbol
   distance clamped [0x40,0x200]), gate widened to ANY unaligned word
   inside the window (aligned fn pointers still untouched).
En-route: numpy_walk_shells() OnceLock POISONED itself with (0,0) when first
   called before the image base was anchored (torch chain ordering) — every
   later caller saw 'shells unavailable' and the wrap fell through to the
   raw prototype posture. Fix: never cache the base-unknown answer.
