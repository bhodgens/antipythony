# gh #266 — pre-existing vs fix-attributable failures (gh232 tempfile)

Baseline: f1805ebf (fix-189 stack tip, pre-#266-fix), fresh target dir
/tmp/fix266-baseline-t, debug ap-run-eval.
Fix tree: fix-266-getunhashable (same commit + gh266 changes).

gh232_tempfile_differential: 9 passed / 6 failed on BOTH trees (2.37s/2.35s).
Failing on baseline (pre-existing, NOT introduced by the #266 fix):
- gh232_tempdir_override_differential
- gh232_mkstemp_mkdtemp_kwargs_differential
- gh232_mktemp_shape_differential
- gh232_seven_names_present_differential
- gh232_temp_and_spooled_differential
- gh232_named_temp_file_cycle_differential

Sample failure (baseline): `tempfile.gettempprefix` — AttributeError, module
'tempfile' has no attribute 'gettempprefix'. The f1805ebf wholesale-augment
repair made tempfile flow through wholesale augment; the suite's 15 cases
include 6 whose surfaces the current vendored tempfile face does not carry.
This predates the gh #266 work entirely (the #266 fix touches only the
d.get dispatch routes: interp.rs fused arm, methods.rs call_method dict-get
arm, bytecode_interp.rs LoadAttrCall arm, jit_hook.rs tier-1 seams,
builtins_modules.rs ("pydict","get") dotted-marker arm — no importer or
tempfile code).

Gate accounting: the task's "gh232 tempfile 15/15" pin is NOT green on the
base we were told to land on. 9/15 both sides = no regression, honest delta
recorded here. Fixing the 6 pre-existing tempfile face gaps is separate
gh-able scope (surface gap: gettempprefix/gettempprefixb/gettempdirb/mktemp/
TMP_MAX/template presence + mkstemp kwargs).
