# stdfix6 landed - gh #668/#669 REDs fixed: str is* unicode digit
classes + posixpath expandvars/defpath (2026-12-30, main @ 98d0f3cc3)

Landed 98d0f3cc3 (cherry-picked cf4b45d77 from fix/stdfix6-str-ospath,
linear, fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified
via HEAD:main - the shared main worktree sits on the stdfix5 branch, so
main-ref pushes would have been stale).

## The flips (all byte-exact differential A/B vs 3.14.7)
- gh #668 st15 GREEN: new py_str_digitlike(cp, table) predicate over the
  gh214 UCD DIGIT/DECIMAL tables - str.isdigit flipped from ASCII
  0x30..=0x39 to the DIGIT table, str.isdecimal from the is_ascii_digit
  conjunct to the DECIMAL table (strict Nd preserved); census-verified
  oracle-exact over the FULL code-point space (788 digit / 660 decimal).
- gh #669 op06 GREEN: (1) importer.rs VENDORED_WINS band += expandvars +
  defpath (posixpath-scoped) - the native identity-fn expandvars and ':'
  defpath flip to the pristine vendored bodies; (2) the vendored
  expandvars' environ snapshot was stale (the augment-exec import context
  missed the user's sys.modules insert) - fixed in the DEVIATED os.py
  helper face (_Environ.__getitem__ live os.getenv fallback on snapshot
  miss; DEVIATIONS row refreshed; provenance --check OK) plus widened
  putenv/unsetenv environ sync (os_environ_faces(), both os faces + both
  environ shapes).

## Probe results on the landed tree
probe-strmethods 20/20 (st15 flipped), probe-ospath 9/12 (op06 flipped;
op01/op03/op05 verified UNCHANGED - outside this issue's named scope).

## Remaining (priced, outside the named scope)
- op01: zero-arg os.path.join() returns b'' instead of TypeError
  (native join arm arg-count check).
- op03/op05: module-qualified AttributeError misses the stderr caret
  band (tb_caret.rs attr_error_name needs the
  `module '<name>' has no attribute '<attr>'` form - shared tb_caret
  file, own leaf).
- The multi-os-face duplication root cause (augment-exec import context
  missing the user's sys.modules insert) stays open - the live-env
  fallback fixes the observable divergence only.

Pin suite gh668_gh669_str_ospath_differential.rs 16/0 (guards: isnumeric
face, sibling is* faces, rest-of-posixpath native callables,
posixpath-is-os.path identity). Gates serialized green. fmt clean.
Cleanup done.
