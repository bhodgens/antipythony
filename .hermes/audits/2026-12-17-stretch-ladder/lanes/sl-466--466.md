Filed 2026-12-17 from integration leaf 10 (T3 gate section; report .hermes/audits/2026-12-17-stretch-ladder/integration-10-report.md @ sl-int10). PRE-EXISTING (reproduces identically on ce85c1ef base binaries) - not introduced by the stretch-ladder campaign; it is the sole remaining T3 wall.

## Wall (exact)
t3chat S5 (rich render): property SET on a __slots__ class raises AttributeError. Rich's Text.from_markup writes t.spans; the write through a class-level property on a slots-backed class hits our instance_attr set path which rejects because the slots set lacks the name - CPython routes property setters BEFORE the slots check (data descriptor precedence).

## Reduction target
class P: __slots__=(); _x=0; @property def x(self): return self._x; @x.setter def x(self,v): self._x=v
p=P(); p.x=1 -> CPython sets; ours AttributeError (verify shape live; the exact rich attribute chain in the report).

## Suspect seam
crates/ap-run/src/interp.rs / classes.rs instance setattr: the property (data descriptor) arm must precede the __slots__ membership reject for slot-class instances. gh #445's rebind work touched adjacent arms - check for interaction.

## Acceptance
- The minimal property-set-on-slots shape byte-exact vs CPython 3.14.7.
- t3chat S5 on the pure-staging path byte-identical stdout vs oracle (closes T3).

## Revisit condition
T3 gate completion (post-campaign follow-up; campaign merges T3 at S0-S4B parity + documented S5 wall).
