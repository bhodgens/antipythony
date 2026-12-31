# R96 landed - the setitem census corrected (+0x120 not +0x110); the wire
landed inert; the OBJECT mis-resolution named to the probe chain
(2026-12-28, main @ 30385ef30)

Landed 30385ef30 (cherry-picked f9fbbde69, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (unchanged).

## The round's headline: census-corrected setitem + the mis-resolution
named to the probe chain
THE WIP PREMISE DISPROVED by oracle ctypes census (dladdr-named):
dt_slots+0x110 reads 0x0 (UNUSED) on real numpy 2.4.3; the setitem word
is +0x120 = _OBJECT_legacy_setitem (0x17ed4 rel); nm's _OBJECT_setitem
0xdc24 is the ndim-1 fallback fn that never occupies a dt_slots word.
Disasm corroboration: strided_to_strided_any_to_object @0x10d214 reads
the WRITE callback from auxdata+0x28 (sibling of R94's auxdata+0x20
getitem read).

THE FIX: wire_objsetitem (APX_CE_R96_OBJSETITEM default-OFF) -
walk_slots+0x120 := base+_OBJECT_legacy_setitem, probe-before-STORE,
never-clobber, per-image symtab re-derivation. Live-verified firing
every run ([r96] walk_slots+0x120 0 -> ...ed4).

A/B (fenced, scrubbed, R81_DESCRTOKEN included - the round's first OFF
batch crashed on a missing R81 face, documented lesson): face OFF =
standing NoneType*NoneType wall deterministic rc=1; face ON =
byte-identical wall, rc-identical, 0 faults in 10 wall runs - the wire
is INERT at the standing wall because numpy's dot path answers OBJECT
dtype upstream before any cast fill consults our shell.

## THE MIS-RESOLUTION NAMED from disasm (first-hand)
PyArray_MatrixProduct2 @0x133e00 -> _PyArray_ObjectType @0xe8830
(dtype-agnostic) -> _PyArray_DTypeFromObject ->
_discover_dtype_from_pyobject @0xd4bf8, whose FIRST probe is ob_type ->
meta -> dt_slots+0x8 is_known_scalar_type (cbz-skip @0xd4c2c-0xd4c3c) -
zero on the walk-slots shell -> declines -> answers 0x19/NPY_OBJECT for
float32 x float32 -> OBJECT branch -> None-filled temp ->
NoneType*NoneType.

## R97 priced
(1) shape-gate wire walk_slots+0x8 := numpy's legacy is_known_scalar_type
fn (the R76 +0x10/+0x18 bridge source family), then re-probe. (2) Two
pre-existing intermittent crash classes observed OFF-only (pc=
libsystem_platform+0x4738 far=0x6 in call_ce_module_fn/native_attr band;
pc=Arc<PyDict>::drop_slow via collect_gen_guarded<-flush_pending<-
gc_register<-PyObject::new<-native_attr), 0/10 in ON wall runs.

Battery 108/0; stock .so 700142ac re-verified. Cleanup done (48G free).
Note: the leaf's run ended in a model-output repetition loop AFTER
commit/gates/report were complete - the orchestrator verified the branch
state first-hand and landed.
