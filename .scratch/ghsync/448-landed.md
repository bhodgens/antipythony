Landed 2026-12-17 on branch stretch-ladder-202612 (merged 1be28928; reaches main at closeout).

## Root causes (all proven live on the images, records: plans/antipythony/05-ecosystem-t2/NEXT-T5-NP448.md)
- Class A (homebrew numpy 2.4.6 SIGSEGV): every descr-band word offset in the campaign was HARDCODED from the venv 2.4.3 image; the 2.4.6 build shifts symbols (data +8, text +0x42c) - stale offsets fed the CFLOAT immortal-TAG word through the heap-block shape gates -> blr through the tag. Reproduced 3/3 pre-fix.
- Class B: the venv 2.4.3 SIGBUS was already repaired by the landed R-stack (venv arm rc=0 before this leaf - recorded honestly); the class re-manifested SHIFTED on 2.4.6 (np+0xd149b) because the R23 repair gate tested low3==0b111 with a hardcoded 0xd1038+0x78 window and the 2.4.6 label is +0x37.
- En-route: numpy_walk_shells() OnceLock self-poisoned with (0,0) when touched before the image base anchored, disabling tail wires process-wide.

## Fix shape
crates/ap-ce/src/numpy_image.rs: pure-std Mach-O LC_SYMTAB parser re-deriving all ~14 offsets BY SYMBOL NAME per image at the dlopen seam (fallback = 2.4.3 constants); immortal-tag-class decline before deref in 3 heap gates (R44 rule); repair window live-derived (entry + next-symbol extent) and widened to any unaligned in-window word; poison fix. ~50 hardcoded call sites converted.

## Evidence (orchestrator re-ran at the merged tip)
t5_npband_differential 10/0 (RED on trunk binary / GREEN on branch, per-image arm). numpy import leg rc=0 BOTH images (BEFORE homebrew rc=139); torch_r8 rc=0 x3 release + x3 debug at a NAMED pybind stop - zero signal exits. Battery: numpy189 3/0, numpyexec 3/0, detach 2/0, ap-cli stdlib 60/0, ap-ce 16/0, ap-run lib 37/0, t5 family suites, build_ext_gate, release_chain_smoke. fmt clean.

## Consequence
The band no longer masks gh #444 - torch._C's init-surface region is the T5 head wall again, at the deeper named pybind11::error_already_set stop (priced in the session record). #444 impl lane dispatched.