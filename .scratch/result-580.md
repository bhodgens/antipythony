# gh #580 — lazy `_py_warnings` load (2026-12-23)

## Problem

Engine startup eagerly imported `_py_warnings` from `build__warnings`
(builtins_modules.rs) because importlib._bootstrap_external imports
`_warnings` at startup. The vendored `_py_warnings.py:344` defines
`class _OptionError(Exception)`, which leaked into
`Exception.__subclasses__()` at STARTUP. CPython's `_warnings` is a C
module — its startup creates no Python-level subclass — so every
startup-face differential (Exception.__subclasses__ enumeration) diffed
by one class (corpus exceptions e002/e014 red vs oracle without
normalization).

## Fix shape

`build__warnings` no longer imports `_py_warnings`. The `_warnings` C
face is built from the static defaults only (gh #333 default-filters
priming kept as-is). The gh #323/#333 delegation contract moved to a
LAZY fill:

- `fill__warnings_from_pyw()` (builtins_modules.rs): imports
  `_py_warnings`, parks the Python `warn`/`warn_explicit`/
  `_filters_mutated`/`_filters_mutated_lock_held` function objects on
  the placeholder markers' `<delegate>` slots, copies the shared state
  (`filters`/`defaultaction`/`onceregistry`/`_warnings_context`/
  `_filters_version`/`_lock`) — THE SAME objects, one registry.
- Placeholder markers carry a `<lazy_pyw>` attr; `call_native_marker_impl`
  routes an unfilled placeholder through the fill before the `<delegate>`
  unwrap (identity contract preserved post-fill).
- Fill trigger sites (all guard on `sys_modules_get("_py_warnings")
  .is_none()`, so the import runs exactly once):
  - `interp::attr_get` + `attr_get_public` — any attribute read of the
    `_warnings` module face,
  - `importer::attr_on_module` — the from-import probe path
    (warnings.py's `from _warnings import warn, ...`),
  - `builtins_modules::get_or_make_module` — the cached-module resolve
    path,
  - `call_native`'s `_warnings` fallback arm.
- Startup import of `warnings` in antipythony: NOT triggered (verified
  `_py_warnings` absent from sys.modules at startup).

## Evidence

Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probes in /Volumes/tmp:

- probe580_subs.py — prints sorted Exception subclass names + sentinel
  flags. antipythony output BYTE-EXACT vs oracle (22 classes, no
  `_OptionError`, `_py_warnings` NOT in sys.modules). Before the fix
  the engine listed `_OptionError` and loaded `_py_warnings` at startup.
- probe580_endtoend.py — imports warnings, emits + catches a warning,
  exercises filterwarnings/_OptionError-adjacent paths, checks
  defaultaction/onceregistry faces. BYTE-EXACT vs oracle.
- probe580_kind.py — `type(warnings.warn)/type(_warnings.warn)`
  `builtin_function_or_method` on both faces. BYTE-EXACT vs oracle.
- cmp_warn_oracle.py — warnings face end-to-end (defaultaction,
  onceregistry kind, catch/record, filter ignore, kind faces).
  BYTE-EXACT vs oracle.
- trace_kind.py residual: `warnings.warn.__qualname__/__module__`
  metadata differs from the oracle (`_warnings.warn builtins` vs
  `warn _warnings`) — PRE-EXISTING on the unpatched binary (verified by
  stash + rebuild), unrelated to this fix; the shipped surface
  (no-trace startup + end-to-end warnings) is byte-exact.

## Gates

AP_CONFORM=/Volumes/tmp/aptarget/mainbuild/debug/ap-conform
APX_IMPL=/Volumes/tmp/aptarget/mainbuild/release/antipythony
APX_CLI=/Volumes/tmp/aptarget/mainbuild/release/antipythony

- tests/t09_binary: 139 passed, 0 failed (100.1s)
- tests/t17_closures: 21 passed, 0 failed (0.8s)
- Corpus spot checks (stdout triples): s033_warnings_format,
  s051_warnings_warn_explicit_paths, e002_hierarchy_structure,
  e014_full_tree_catchable — all OK; e002 full
  (out+err+rc) triple byte-exact vs the pinned expectation (which still
  carries `_OptionError` because the case imports warnings — pin
  unchanged, now correctly explained by the case's own import).

## Notes for follow-ups

- The corpus cases e002/e014 keep their `import warnings` normalization
  comments (they remain true: after importing warnings BOTH sides list
  _OptionError). A future cleanup may re-record them without the
  normalization — out of scope here.
- Sibling-session files (ap-cli/src/build.rs #612 staleness gate,
  t09 test parametrize flip, interp.rs #612 finalizer hunk) were in the
  worktree during this fix and were EXCLUDED from this commit (verified
  hunks: this commit touches only builtins_modules.rs, interp.rs
  (#580 hunks only), importer.rs).

[unsafe-ok: none]
