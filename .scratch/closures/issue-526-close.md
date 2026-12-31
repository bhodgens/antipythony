Landed on origin/main **0e327518** (fix(objmodel) gh #526).

Root cause found: the WRITE side was already correct (gh470_name_slot_set -> TypeRef::set_name_slot -> slots.qualname; the AttributeError message emitter reads the live slot, which is why the message rendered REWRITTEN) but the READ arms of class_attr_get fell back to the RAW mint-time fields (t.qualname / t.name) - fields a slot write never touches. Two faces of the same object disagreed.

Fix: the `__name__` / `__qualname__` read arms answer `t.eff_name()` / `t.eff_qualname()` (the gh #470 live-slot readers) as the fallback. All-None slots degenerate to the mint-time fields, so unrenamed classes are byte-unchanged.

Evidence (first-hand at 0e327518):
- The pin flips GREEN: `attrs_faces_differential` 18/0 - first green run since #470 landed (red on every prior main tip).
- Bonus: `union_member_identity_differential` 9/4 -> **13/0** - the metaclass-rename rows (t1_metaclass_rename_identity: post-mint `tp_dict.__name__ = 'Example'` now shows through type()/repr/instance faces; t2_name_slot_write_semantics: slot write + dict-entry absence + read stickiness) were the same read-side gap.
- RW probe byte-exact vs oracle 3.14.7 (message + slot read).
- Regression sweep: ap-run lib 37/0, add_note 22/0, traceback_lifecycle 15/0, async_with 24/0/1, ap-obj lib 62/0, ap-ce lib 28/0, fmt clean.