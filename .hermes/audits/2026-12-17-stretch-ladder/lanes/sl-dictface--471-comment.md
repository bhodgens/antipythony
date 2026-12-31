# gh #471 fix — capsule leg: subclass/weakref/type-name faces drifted

**Verdict: FIXED — leg byte-exact vs pin, removed from `known_red_reason`,
now enforcing.**

## Root cause: LOST WIRING, not drifted logic
The capsules.rs:14-16 documented posture (not subclassable / not
weakrefable / type name "PyCapsule" / destructor-at-dealloc) was fully
implemented and pinned by **8d6db7a5** (Plan 10 S2 slice 2, 2026-11-28).
4412a874 deleted the slices; fa6093c7 restored most files — but the
restore landed the NEW module files while the *wiring hunks in the
pre-existing files* (classes.rs base walk + display_type_name,
gcsupport.rs weakrefable arm + set_capsule_bridge call, the two seam impls)
were silently dropped by the merge that followed (755863d0 lineage,
2026-11-29). Live at tip: capsule mints carried the right Opaque name
(type(d).__name__ / repr worked — those arms live in builtins.rs, restored),
but:
- P6 `class Sub(type(d))` → subclass-ok (exec_class_def base walk lost its
  PyCapsule rejection arm)
- P7 `weakref.ref(d)` → weakref-ok (gcsupport::weakrefable lost its false arm)
- P8 AttributeError named 'object' (classes::display_type_name lost its
  PyCapsule arm — the message route uses display_type_name, not
  Value::type_name)
- P10 dtor never fired at GC (gcsupport::install lost the
  `ap_gc::set_capsule_bridge(capsule_has_dtor_pub, capsule_fire_dtor_pub)`
  call + both seam impls — ap-gc's has_del capsule probe then always
  answered false; the gcmod seeding/fire machinery itself was intact).

## Fix
Restored the four wirings verbatim from 8d6db7a5 (grep-anchored, with
gh #471 restore notes):
- crates/ap-run/src/classes.rs: exec_class_def `type 'PyCapsule' is not an
  acceptable base type` arm + display_type_name PyCapsule arm
- crates/ap-run/src/gcsupport.rs: weakrefable PyCapsule false arm +
  set_capsule_bridge install in `install()` + the two pub seam impls

## A/B evidence
- RED baseline: .scratch/dictface-red-baseline.log (P6/P7/P8/P10 rows)
- Live probe pre-fix: subclass-ok/weakref-ok/'object' + P10 0
- GREEN: `CE_S1_LEGS=capsule` → `PASS capsule` (post-fix binary)
- Capsule C-API faces (C1–C11, P1–P5) never regressed — unchanged.

## Non-regression
weakdict pin PASS, ceexc pin PASS (the err-state family), capsule_seam
ap-gc unit untouched, gcsupport weakrefable only gains the capsule false
arm (the Opaque default stays weakrefable for every other name).
