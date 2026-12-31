# R84's cast-dict + ERRMASK faces landed (2026-12-28, main @ b00ac97a)

Landed b00ac97a (cherry-picked 82baa8bf from fix/t5-r84, linear,
fmt-clean, push verified). This brings R84's two faces onto main:
1. The lazy-mint casting dict at walk_slots+0x68 (serving GetCastingImpl's
   @e5f38/@e60bc seams; the v7 SEGV avoided because numpy's own FromSpec
   code writes the wrap product's real fn slots).
2. APX_CE_R84_ERRMASK (CheckSignals clears the wrap seam's stale
   SystemError, the CPython else-arm mirror).
Plus the default posture verified clean named-wall TypeError (unchanged),
battery pins green (r50 11/11 + r59 11/11 isolated), fmt-clean.

Note: R85's shell-tynum wire (58213d5b, already on main) and R84's
cast-dict face are complementary, not conflicting - R84 disproved the
shell WIRE in R84's posture, R85 landed it in R85's (different face
stacks); both are env-gated default-OFF so the coexistence is safe.

Cleanup: fix/t5-r84 branch + worktree reclaimed (39G free).
