# R91 landed - THE WRITER NAMED: our own R85 walk-shell wire; the 0xe value fix CLEARS the cast wall (2026-12-28, main @ 315c6d84)

Landed 315c6d84 (cherry-picked 486a6516, linear, fmt-clean, push
verified). Verified: default posture clean named-wall TypeError
(unchanged).

## The round's headline: the writer is OURS, and the value fix advances
The 0x15 re-write writer is OUR OWN R85/R86 walk-shell type_num wire
(crates/ap-ce/src/state.rs ~2792: probe_store_u32(walk_meta+0x3b0,
0x15) inside APX_CE_R85_SHELLTYNUM, the R86 control experiment left
landed default-OFF). NOT numpy - R90's "numpy re-asserts in the wrap→GSCF
gap" premise DISPROVED. Proof: live face bisect (R85 alone reproduces
tnum=0x15; without it reads 0x0; 0x15 never appears in default posture
across 263 seam crossings). The lldb watchpoint route was named-blocked
(python bp callbacks never fire in --batch on this host) - the exported
APX_R91_* statics make the word anchorable interactively.

## VALUE FIX A/B'd live: APX_CE_R85_TNUM=0xe (env-selectable store
added, default 0x15 unchanged) CLEARS the numeric_cast wall - 0x15:
TypeError 5/5; 0xe: TypeError 0/2. The all-faces-ON chain ADVANCES past
the cast band through _add_newdocs/_add_newdocs_scalars (259
add_newdoc warnings; 263 IsSubtype seam crossings) to a NEW named stop.

## Landed (env-gated default-OFF)
- APX_CE_R85_TNUM env-selectable store (the value fix).
- r91_note_face.rs (APX_R91_BROKEN/_STAT/_BASE no_mangle statics +
  raise-seam hook, default-OFF, reads-only) - the anchor statics.
- APX_CE_R91_CFLOATFIX (clone healthy cdouble meta, patch cfloat
  identity) - live-A/B'd inert-by-window at all 4 seams (decline 18/18:
  healthy metas minted between our last crossing and the failing pair),
  kept default-OFF as the R92 diagnostic.

## NEW named stop
All-faces-ON + R85_TNUM=0xe: deterministic SIGSEGV rc=139 in the
post-_add_newdocs_scalars band (900s verification run; no FAULTPC - not
armed in that posture). R92 priced: (1) arm APX_CE_R79_FAULTPC in the
0xe posture to name the crash pc/descr; (2) eager wrap-emulation for
cfloat from file bytes (the R86 verbatim-0x178-copy rule); (3) the
per-family shell-clone question (the 0xe-shared-shell leg is Class-X-risky).

Battery spot-check serialized (numpyexec 11/0, npband 10/0, strdtype
11/0 x2 isolated); default posture byte-identical; .so stock. Cleanup
done (63G free).
