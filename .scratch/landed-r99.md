# R99 landed - the GCSFC pc=0 fault CLEARED; the R98 mirror ungated-receiver
defect fixed; the posture back at the standing value wall (5/5 clean)
(2026-12-28, main @ d51839102)

Landed d51839102 (cherry-picked c270b3769, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (unchanged).

## The round's headline: the R98-introduced crash cleared; the wall
isolated
THE CENSUS (oracle ctypes + stock 700142ac disasm first-hand): the
oracle OBJECT dt_slots+0x60 = object_to_object_cast, a real
PyArrayMethodObject (+0x38 resolve = _default_resolve_descriptors,
+0x40 = _object_to_object_get_loop) - GCSFC blr's the ANSWER's +0x38
(@0xe66f4 `ldr x8,[x0,#0x38]; blr x8`). Every legacy family carries a
real method at +0x60; numpy's ONLY +0x60 writer is the same-dtype arm
of AddCastingImplementation @0xe8db4..0xe8e20. Bonus: numpy's own
InitializeCasts products object_to_any_cast/any_to_object_cast are
POPULATED on our image - the mirror source used.

THE ROOT CAUSE of the R98 pc=0 named: the R98 mirror-shape lookup was
UNGATED on the receiver - GetCastingImpl's dict path asks
GetItemRef(casting_dict, TO_META), the wrap-product key matched, and
the gptd row VALUE (a meta) was served as the CASTING IMPL; GCSFC
blr'd [meta+0x38]=0. Fixed with ONE receiver-gate clause (mp ==
gptd_dict_word()) on the R98 arm.

THE FIX (APX_CE_R99_CASTMETHOD, default-OFF): repair_shortcut_shape +
repair_sweep - walk the 24 band descr statics, and when [ds+0x60]
carries a non-ArrayMethod word, store numpy's OWN object_to_any_cast
there (probe_store_u64, never clobbers a real method). 5 repairs fired
live, census-confirmed at the wall moment.

A/B: OFF = standing wall (2 gptd MISS rows); ON = THE GCSFC pc=0 FAULT
CLEARED - 5/5 consecutive clean fenced all-faces-ON probes, 0 signal
exits, posture back at the standing R95-era value wall
(NoneType*NoneType at numpy/__init__.py:822) with x.dot(x) executing.

## R100 priced
The cast band and the gptd walk are now CLEAN under
R98+R99+receiver-gate, isolating the wall to the dot RESULT round-trip
(the value-level None answer inside array_dot). Battery 108/0; dtypes
band oracle 17==17; .so stock; fmt-clean. Cleanup done (40G free).
Gates stay OFF (honesty rule).
