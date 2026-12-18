Discovered during the gh #450 leaf gates (2026-12-17): crates/ap-run/tests/fw2_misc_faces pin vs posix._readlink_flags.

The posix face gained _readlink_flags via an ancestor commit of the #438 staging merges; fw2_misc_pins_vs_cpython_314's 256-name pin list is stale and now reds (A/B on clean tip: failure pre-exists the #450 diff, which never touches builtins_modules.rs).

Fix: extend the pin list for the new name (face-owner scope, one-row change) — owned by the posix-face/stdlib-surface lane, not the stretch-ladder tree.

Revisit condition: next CI/full-suite run of ap-run.