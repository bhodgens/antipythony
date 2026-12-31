# R92 landed - the pc=0 SIGSEGV named to the instruction; the registration MIRROR face kills the crash (2026-12-28, main @ ba715908)

Landed ba715908 (cherry-picked 11bee799, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (byte-identical,
re-verified live).

## The round's headline: the crash named to the instruction, the fix
proven live
SIGSEGV pc=0x0 far=0x0 x21=0x4, fp-chain raw_array_assign_array+0x23c
<- PyArray_AssignArray <- FromArray <- FromAny <- MatrixProduct2 <-
array_dot. The instruction is file offset 0xd9b04 `blr x8`, x8 =
[cast_info+0x0] - the transfer fn GetDTypeTransferFunction was supposed
to fill. Mechanism (disasm first-hand, stock 700142ac .so):
GetCastingImpl's same-dtype shortcut @0xe5f64 reads the casting
sentinel [[meta+0x3c8]+0x60] = 0 on our half-applied image; GDTS blrs
[impl+0x40]=_npy_default_get_strided_loop, which answers loop=
[impl+0x60]=0, writes 0 into the out struct, returns 0; GDTS `tbnz
w0,#31` treats 0 as SUCCESS, copies the zeroed cast_info, returns 1;
the caller blrs NULL.

## THE FIX: the registration MIRROR (APX_CE_R92_IMPLLOOP, default-OFF)
When numpy registers a cast into the walk_slots casting dict via our
PyDict_SetItem/pydict_setitem_served arms, mirror numpy's OWN first
registered impl into [walk_slots+0x60] - preserving numpy's own order
and its duplicate-add guard semantics.

A/B ledger (all live, fence-verified): no-fix crash 2/2; band-static
PRE-SEED trips numpy's duplicate-add guard @0xe8db4 ("A cast was
already added") 1/1 - DO-NOT-RELAND; wiring inside the shells' init
closure wedges in recursive OnceLock get_or_init 1/1 -
DO-NOT-RELAND; the mirror kills the SIGSEGV and the guard raise live
but hands the chain to a NEW wedge in our own GC (edges_of ->
PyList::is_unboxed, the R67 self-contention class) - 1/1 at 33 min.

## NEW named stop
All-faces-ON + R85_TNUM=0xe + R92-mirror: past BOTH the pc=0 cast blr
AND numpy's duplicate-add guard; the import then WEDGES in our gc
collector (gc edges_of -> PyObj::PyList::is_unboxed under
collect_gen_inner; RSS frozen 394MB, CPU 0.0). R93 target: that GC
lock re-entrancy, after which the all-faces-ON probe resumes toward
NUMPY-OK.

Battery on the final v6 binary, serialized + scrubbed: 108/0
effective, zero signal exits. Stock .so 700142ac re-verified. Cleanup
done (61G free).
