## Progress (2026-12-22, str/Enum wall LANDED - 50aee682)

**The shared wall is fixed and on trunk.** The W110 synthesized-builtin-base
route now preserves native-base identity: `B.__bases__[0] is str` -> True,
`_member_type_ is str` -> True, `getattr(str, '__new__')` answers a real
per-type marker, and str-mixin Enum members render 'B.A' via class __str__.
The sibling sweep found int/bytes/dict/tuple were ALL broken the same way -
fixed in the same commit, identity rows pinned (gh599_strenum_differential,
12 tests).

Verification (orchestrator re-verified first-hand on merged trunk):
- Fresh release build of the pushed tip; 4-line repro byte-identical vs
  CPython 3.14.7: `ok B.A a True`.
- gh599_strenum_differential 12/12 on the pushed tree.
- fmt-clean (the leaf's raw commit needed fmt; applied at amend).
- Suites on the leaf branch: ap-run 1757 passed / 0 failed;
  stdlib_modules_differential 60/60.

**Ladder movement:**
- T4: S3 PaymentCardBrand PASSES byte-identical (bases-ok, members,
  faces, mtype-is-str rows). Next stop filed: #613 (Protocol-metaclass
  wall, pre-existing).
- T3: S2 `from pydantic import BaseModel` PASSES; ladder advances to
  S2-instantiate. Next stop filed: #614 (validate_python field-population).
- Sibling residual filed: #615 (tuple/list-derived instance repr).

Ladder order next: #614 (T3), then #613 (T4), then #600's R50 slot-wrapper
band (numpy dtype.__ge__) - serialized build lane unless the gh441 target
dir (13G, verified absorbed) is reclaimed.
