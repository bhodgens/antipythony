# R85 landed - the shell-wire face; the cast band cleared to the unaligned-loop wall (2026-12-27, main @ 58213d5b)

Landed 58213d5b (cherry-picked 32eee948, linear, fmt-clean, push
verified). Verified: default posture unchanged (the clean named-wall
TypeError).

## Landed
APX_CE_R85_SHELLTYNUM (default-OFF, R77 probe-before-STORE posture):
walk-shell +0x3b0 := 0x21 so the (shell, twin) GetCastingImpl pair takes
numpy's own AddLegacyWrapping @e6198 table-free route. A/B: the R83
'Cannot cast array data from <foreign> to <foreign> per <str-bad>' wall
GONE 4/4, clean rc=0-through-import-body, zero signal exits.

## New deterministic wall
`TypeError: Must provide unaligned strided inner loop when using
NPY_METH_SUPPORTS_UNALIGNED flag (in method: numeric_cast)` - raised
during `. import _multiarray_umath` in PyArray_InitializeCasts'
numeric-cast registration; raiser `PyArrayMethod_FromSpec_int` @0xd7908.
Root branch census-derived: our 0x21 type_num exceeds
`PyArray_GetStridedNumericCastFn`'s jump-table range guard
(`type_num <= 0x17`), so the WSR=8 slot resolves NULL.

Battery 108/0 serialized zero-flake; default posture byte-identical;
.so stock. Cleanup done (8.9G free - aptarget sweep needed).

## R86 priced
In-range type_num family vs GetCastingImpl route-arm; do-not-reland
ledger unchanged.
