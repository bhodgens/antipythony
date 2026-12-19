Head wall of the T5 chain ON CURRENT trunk binaries (leaf sl-t5pre, 2026-12-17: .hermes/audits/2026-12-17-stretch-ladder/t5-prewalls-verdict.md). Deterministic, 3/3 on both tested lineages (ce85c1ef builds + fx-t5r51):

- numpy 2.4.6 (homebrew, sha e664840d): SIGSEGV rc=139, FAULTING FRAME IS OURS: seed_cast_info_loop_slot <- runtime_pycall (ce_bridge.rs:233/:1805/:2218) <- _multiarray_umath+0x1c56c4 get_initial_from_ufunc <- PyArray_NewLegacyWrappingArrayMethod. PAC failure at 0x00050000c0000038 - a blr target equal to an IMMORTAL-TAG value read as a code pointer.
- numpy 2.4.3 (venv, sha 700142ac, stock): SIGBUS EXC_ARM_DA_ALIGN at np+0xd106f discover_descriptor_from_pylong - the R13-era +0x78-stride legacy-wrap posture hole; same fault on fx-t5r51 binary.

Consequence: this band runs INSIDE numpy exec, BEFORE torch._C dlopen, so it currently MASKS the graceful #444 PyInit stop. #444 stays open but is not the head until this is cleared. R48 (slot-wrapper __ge__ face) is fix-189-only (not on main); R48B/R47 are.

Required: live word-offset re-derivation for the two images (R52-class round), fix the slot-wrapper/cast-info seeding posture so a tagged immortal word can never reach blr. Signal-exit rule: crash-class finding, fix before further numpy-chain pricing.

Revisit condition: immediate T5 work - it is the current head wall of the numpy/torch campaign.