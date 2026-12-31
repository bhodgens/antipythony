Cleanup audit 2026-12-19/20 found live T5-scalar state that the repo sweep deliberately did NOT touch, because another agent is likely mid-campaign. DO-NOT-DELETE list + what a handoff must do:

## Protected state (untouched)
- Shared repo stash (23 entries): stash@{2}..~{14} = T5 scalar-round WIP chain r31..r36 (APX_CE_R31_WALK/APX_CE_R36_MINTTRACE instruments, answer-path audit, PC-block provenance arms). Exists nowhere else - no commits, no branches. Round commit messages name it explicitly ('faces stashed as r31 WIP ... stash chain r22..r30 intact').
- Worktrees: /Volumes/tmp/apwt/fx-t5r48, r49, r51, r52 (11 dirty files), r52-base, r53 (8 commits ahead, unlanded) + /Users/caimlas/git/antipythony/.worktrees/fix-t5-r22 (head of r22..r30 chain, detached 030d6c11).
- Branches: fix-t5-r48/r49/r51/r52/r53 kept. Tag archive-note-gh361 + 12 other worktrees were the ONLY sweep casualties (all content-verified on main).

## Follow-up for the T5 owner (when the lane pauses or ends)
1. git stash branch t5-rNN-wip stash@{N} per entry to convert WIP into real commits; push a fix/t5-wip-archive branch.
2. Land-or-drop the unlanded round faces: R48 slot-wrapper __ge__ + R49 dotted-__name__ gate + R51/52/53 (NEXT-T5-SCALAR-R49.md pricing: R50 identity-gate family).
3. Only then remove the worktrees; aptarget/ is already empty (69G reclaimed).

## Revisit condition
When the T5 scalar campaign completes or explicitly stops.
