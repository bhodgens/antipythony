# R72 hotfix-revert: the %s face introduced the intermittent SIGBUS (2026-12-25, main @ 6bfd315c)

REVERTED the R72 shim %s face on main (6bfd315c): my 10-run A/B proved the
face INTRODUCED the intermittent default-posture SIGBUS - pre-face binary
0/10 crashes, post-face binary 3/10, clamp-hotfixed binary 3/10 (the
unclamped-snprintf theory disproven). The revert restores the pre-R72
shim; the verified default posture is back to 0/10 crashes.

**The whole chain's other landings are unaffected** - the errtb R72 trace
diagnostic STAYS (env-gated, harmless); only the %s render face reverted.

**What the %s face needs before re-landing**: numpy's own code faults
storing through a near-NULL (far=0x9, x0=0x9) mid-import with the face ON
- the rendered char* handoff path needs a redesign, not a clamp. The
correct CPython posture: PyErr_Format %s builds the text INTERNALLY and
only the final formatted string crosses - our face renders into a stack
buffer and hands it onward; the fault is somewhere in that handoff under
timing/ASLR variation.

**The chain's honest state after R58-R72**: the numpy import probe with
all faces ON advances past _sanity_check into the _add_newdocs band but
is NONDETERMINISTIC (the intermittent SIGBUS now attributed to the %s
face - one suspect eliminated). R73 continues: fix the %s render path
properly, then the gate-flip proof sequence.

Battery on the reverted tip: default posture 0/10 crashes, all landings
intact.
