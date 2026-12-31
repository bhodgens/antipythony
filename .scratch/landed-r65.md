# R65 landed - the "mint leak" disproven; metaclass-query faces landed (2026-12-25, main @ 01a715a8)

R65's headline is a DISPROOF: the R64 "mint products leaking into
type-pointer positions" hypothesis was wrong. Live-traced failing runs
with hardened fault-free diagnostics (8-word dumps + mint-origin +
is_minted + cell-identity + tp_name reads) decode the last pre-SEGV query
as `IsSubtype(numpy's own live wrapped scalar META, OUR PyType_Type
layout cell)` - the 0xffffffff word is the cell's u32::MAX immortal
refcnt encoding, not a mint. Since numpy's dlopen rebinds PyType_Type to
the host export, these are metaclass queries whose true CPython answer is
TRUE; we answered 0 and sent numpy's conversion band into the SEGV walk.

## Landed (01a715a8, env-gated APX_CE_R65_METACLASS_TYPE)
- (a/b) PADTMeta-identity metaclass arms answer 1.
- (c) our builtin cells answer 0 - fixing a second named bug where the
  foreign tp_base walk wrongly answered TRUE for `IsSubtype(object,
  type)`.
- Plus the writable-descr READ-TAIL fix: the R64 zeroed tail dropped
  numpy's +0x3a8/+0x3c8 read faces - now wired.

Crash moved deeper across each fix (int8 band -> _array_converter ->
float32 scalar band) but 0 clean end-to-end probes - the gate stays OFF.
Next wall named: wrapped metas' zero tp_base/tp_mro (the R60 finding, one
band deeper).

Battery: 10 T5 suites serialized, 108/0 green on the landed tip; fmt
clean; default posture unchanged; .so stock 700142ac. Cleanup: branch +
worktree + target dir reclaimed.

## R66 priced
The zero tp_base/tp_mro words on numpy's wrapped metas are now THE
blocking defect - every face downstream of them (converter gates,
IsSubtype walks, seed posture) compensates for that one gap. The priced
fix: repair the wrap-copy SOURCE words (proto+0x100 tp_base /
proto+0x158 tp_mro) at mint time, per the R21/R22 repair-face precedent
already proven for other offsets. One face, one band, and the
compensation arms become unnecessary.
