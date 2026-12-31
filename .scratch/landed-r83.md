# R83 landed - the dtf live-meta twin; the decline cleared, ONE band deeper (2026-12-27, main @ 9181ef21)

Landed 9181ef21 (cherry-picked e652a80c, linear, fmt-clean, push
verified). Verified first-hand on the landed tip with all faces ON +
R83_DTF_TWIN: the R82 NPY_DT_is_legacy decline is GONE; the chain
advances to `TypeError: Cannot cast array data from <foreign> to
<foreign> according to the rule <str-bad>` - the cast-safety band INSIDE
the dot (promotion now SUCCEEDS).

## Landed
THE DTF LIVE-META TWIN (state.rs::numpy_dtf_live_meta_twin, gated
APX_CE_R83_DTF_TWIN, default-OFF): ONE leaked heap twin of dtf per
process, dtf itself NEVER written (R82 proved byte-patching it harmful
both ways). Twin = verbatim 0x78 type-head word-copy of dtf (tp_basicsize
0x58 -> __PyObject_New allocates correctly; DescrNew products inherit the
twin as ob_type), word0 := 0x50000c0000000 (immortal tag - CommonDType's
lsr30 refcnt fast path skips), +0x3c0 := 0x9 (THE fix byte: every
DescrNew product now classifies LEGACY), +0x3c8 := walk_slots with
walk_slots+0x18 := base+0xd1218 (float_common_dtype - the 2.4.3 layout
proved by live ctypes census), +0x3b0 := 0x21 (user-class type_num skips
GetCastingImpl's builtin-cast-table band), +0x3a8 := the FLOAT band
static, +0x100 := dtf (IsSubtype base-chain identity). The copy mint
seeds [copy+0x8] := the twin when gated; plain-dtf fallback ungated.

## NEW NAMED WALL (R84)
`(shell, twin)` pair hits walk_slots+0x68 = 0 -> the dict lookup crosses
our PyDict export with a NULL dict -> None impl -> can't-cast. R84
priced: wire the SHELL's +0x3b0 := 0x21 probe-first (the same user-class
word the twin carries) so the (shell, twin) pair takes the @e6198
AddLegacyWrapping table-free route; the minted-dict alternative is
A/B-proven SEGV (v7).

## A/B HAZARD LEDGER (do-not-reland, live)
v1/v2/v3 walk_slots-singleton shapes pc=0 in PromoteTypes' default_descr
blr @e7b3c (DescrFromType's table = base+0x2f58a8+w*8+0x168 = the CELL
band, NOT the descr band); v7 minted-dict at walk_slots+0x68 SEGV
pc=garbage in _get_cast_safety_from_castingimpl blr [impl+0x38] - the
AddLegacyWrapping product leaves +0x38 unwired.

Battery 108/0; fmt clean; .so stock; cleanup done (36G free).

## R84 priced
Shell +0x3b0 wire -> the AddLegacyWrapping route -> iterate toward
NUMPY-OK.
