# R94 landed - the ArrayMethod layout decoded; the pc=0 wall re-attributed
(base-shift); ONE word wire advances the probe to the dot-result crossing
(2026-12-28, main @ 3a66fbe48)

Landed 3a66fbe48 (cherry-picked d323b3439, rebased over 32e9764ac,
fmt-clean, push verified). Verified: default posture rc=0 named-wall
(unchanged).

## The round's headline: a base-shift re-attribution + a one-word fix
CRITICAL RE-ATTRIBUTION: the R92/R93 crash attribution was base-shifted
by 0x33788 - prior rounds derived base from the fault lr assuming a
raw_array_assign_array+0x23c frame. The TRUE dladdr slide maps the fault
lr to file 0x10d28c = _strided_to_strided_any_to_object+0x78 (after its
blr x8 @0x10d288). The pc=0 wall: any_to_object_get_loop fills
[auxdata+0x20] from [descr ob_type -> meta +0x3c8 dt_slots -> +0x118]
(the OBJECT DType getitem; oracle = base+_OBJECT_getitem 0x17ea4); on
our image that chain lands on the walk_slots shell whose +0x118 is 0 ->
NULL blr. The SECOND declined population was HEALTHY real ArrayMethods
needing NO wire - correctly declined by the narrow R92 gate, irrelevant
to the crash.

## THE FIX: ONE probe-before-STORE word wire
walk_slots+0x118 := base+_OBJECT_getitem (new face wire_objgetitem in
state.rs, env-gated APX_CE_R94_OBJGETITEM default-OFF, per-image
LC_SYMTAB re-derivation with 700142ac fallback, riding the two
proven-live wire_castfn_window seams - no OnceLock re-entry per gh
#448).

A/B (fenced, same binary): face OFF = pc=0 crash 3/3; face ON = crash
0/4. The import runs past the cast band + _add_newdocs/
_add_newdocs_scalars to numpy/__init__.py:822 _sanity_check where
x.dot(x) EXECUTES and stops at a deterministic VALUE-level wall: dot's
result crossing answers None -> NoneType*NoneType TypeError 4/4 (the
R72-era result round-trip class).

## NEW named stop - THE single remaining wall before NUMPY-OK
R95 target: the dot result crossing. The product ndarray crossing back
through call_foreign_tpmethod's from_value mint-park round-trip answers
None; the caller does None*None -> TypeError, reached deterministically
4/4 in ~4.2s fenced runs.

Also landed: the full PyArrayMethodObject layout decoded (arm64, +0x00
.. +0x98, verified against array_method.h + live ctypes oracle reads
with exact symbol matches). Battery 108/0; stock .so re-verified
700142ac. Note: one unreproduced transient SIGSEGV in a default-posture
sweep (1 of 4, absent in 3/3 clean re-runs) - recorded, watched.
