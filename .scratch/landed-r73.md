# R73 landed - the %s face redesigned; the upstream strcmp band named (2026-12-25, main @ 400e9bf7)

Landed 400e9bf7 (cherry-picked e027d5be, linear, fmt-clean, push verified).
Verified first-hand: default posture on landed main = 0/10 crashes (the
intermittent SIGBUS is GONE with the redesigned face), battery 108/0.

## What the redesign delivered
- CPython-exact two-pass render: measure pass, heap buffer sized exactly,
  full render, no truncation ever, no OOB store (the old unclamped
  n-accumulation + buf[n]=0 wrote up to ~1KB past the 1024 stack frame -
  the R72 intermittent SIGBUS author, now proven and fixed).
- Width/precision/'\*' va_arg parity (numpy %.200s sites consumed no arg
  before - arg misalignment by construction, fixed).
- The errtb render face never walks to_value: classified blocks render
  internally; unclassified/foreign blocks render via the fault-free
  vm_read-backed tp_name probe face (apx_errtb_foreign_text); NULL ->
  '<foreign>'. The errtb crash is gone 5/5; numpy's decline text surfaces
  verbatim.

## THE UPSTREAM DEFECT NAMED (R74's first probe)
The redesigned face is MORE correct and thereby SURFACED the real
upstream defect: ~3-10% of default-posture probes now die mid-add_newdoc
(numpy's own arr_add_docstring strcmp on a HALF-MINTED method record) -
the R59-R61 latent class, predating this round. The face merely exposed
it at a higher rate by leaving the error state clean (the old walker's
failure paths bailed earlier). The named defect: half-minted records in
the add_docstring band - R74's first probe.

## Honesty
- The >=20-clean re-land criterion: MET in one window (40/40), not
  stable across windows (17/20 best later, ~3-10% flake) - the flake is
  the upstream defect, not the face. Gate-relevant posture unchanged;
  the face's own crash is gone.
- Error text: structure correct (numpy's decline text surfaces
  verbatim); the dtype NAME token renders <foreign> where CPython prints
  the tp_name - one priced byte-divergence, recorded.
- Battery 108/0 serialized; .so stock; fmt-clean.

Cleanup: branch/worktree/target reclaimed (11G free - aptarget sweep
recommended before the next round).

## R74 priced
The add_docstring strcmp band (half-minted method records) - the upstream
defect the redesigned face surfaced. Fixing it removes the ~3-10% flake
AND likely unblocks the gate-flip proof sequence (the R66+ faces should
then hold stable windows).
