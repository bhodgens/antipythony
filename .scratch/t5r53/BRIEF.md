# Leaf brief: T5 R53 - numerictypes scalar band (gh #600, continues from R50's landing)

## Mission
The R50 slot-wrapper face landed (9a73a9ad) and numpy import advanced past
__ge__ to the numerictypes scalar-class band. Continue: land the faces the
next band needs and iterate toward numpy import completing (the #600 gate's
first requirement).

## Current measured state (orchestrator-verified live on pushed tip 9a73a9ad, 2026-12-24)
- Probe: `sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")`;
  `import numpy; print("NUMPY-OK", numpy.__version__)`. Stock numpy 2.4.3.
- Stop (byte-identical release AND debug):
  `AttributeError: type object 'numpy.float16' has no attribute 'as_integer_ratio'`
  at numpy/_core/_add_newdocs_scalars.py:320 (the `for float_name in
  ('half','single','double','longdouble')` loop -> add_newdoc ->
  getattr(new, attr) where attr = as_integer_ratio and ~24 sibling rows).
- Reference: /opt/homebrew/bin/python3.14 (3.14.7, absolute) prints
  NUMPY-OK 2.4.3.

## The priced shape (extend the landed R50 face - read it first)
- R50 landed: crates/ap-ce/src/exports.rs (tp_richcompare@0xc8 walk parking
  the slotwrapper family) + crates/ap-run/src/classes.rs (numpy.slotwrapper.
  <name> BuiltinFn markers; class face in class_attr_get, instance face in
  instance_attr, operator dispatch in interp.rs) + state.rs registry
  (foreign_class_has_slotwrap / foreign_slotwrap_type_named).
- The numerictypes band needs the same identity-gated posture extended to
  the scalar classes' surface: as_integer_ratio/is_integer rows + whatever
  the following add_newdoc rows fetch. R52's own gate saw this exact stop
  with 60/60 clean - read `git show 1da5539a` (R52) for what its env-gated
  harness did and which faces it exercised.
- LESSONS THAT ARE NON-NEGOTIABLE (from R46-R52):
  - BuiltinFn-kind markers ONLY (Descriptor-kind SIGBUS in add_docstring).
  - probe-before-deref on every foreign image word load (R52 rule 1).
  - junk-tp_dict skip in ce_bridge add_docstring already on main - keep it.
  - NO TypeRef synthesis on foreign tokens (debug SIGSEGV class).
  - Identity gate: registry entry for the block + the R49 name-shape
    contract (short __name__ answers; dotted answers rekey numpy's own
    registrations - the APX_CE_R49_DOTTEDNAME experiment proved 17->8).

## Waves
1. RED-first pin: extend crates/ap-cli/tests/t5_r50_slotwrap_differential.rs
   (or a new t5_r53 file) with the float16.as_integer_ratio presence +
   value row, byte-compared vs the oracle.
2. Land the face(s); probe 3/3 release AND debug rc=0 clean at the NEW
   stop; name the stop with exact bytes.
3. Band gates after each wave: t5_numpyexec 11/0, t5_strdtype 11/0,
   t5_addtype 10/0 (x2, fresh test binaries), dtypes band 17==17 A/B,
   numpy .so sha d9c3921b stock (record changes), zero SIGSEGV/SIGBUS.
4. Iterate toward NUMPY-OK as far as safely reachable; every stop NAMED.
   If numpy import completes: immediately re-run the full #600 probe chain
   (dtypes band, numpyexec, and the t5_npband gate) and report.

## Discipline (binding)
- Load skill software-development/antipythany first (skill_view).
- Own worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t5r53 --detach origin/main (fetch first; tip >=
  9a73a9ad). CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r53 (absolute,
  fresh; export it EXPLICITLY in every cargo invocation - inherited env
  CARGO_TARGET_DIR caused three stale-binary incidents; mtime-verify the
  binary before every probe).
- RELEASE builds for probes; one debug run per wave for the signal gate.
- Branch fix/t5-r53; commit on YOUR branch only (pathspec, fmt-clean,
  ALLOW_UNSAFE_COMMIT with [unsafe-ok:] tag if the hook demands - mirror
  the R50 commit message); commit NOTHING to main.
- Fence every antipythony run (bash ~/.hermes/skills/software-development/
  antipythany/scripts/fence-run.sh). Oracle absolute path.
- Report EARLY and APPEND: /Users/caimlas/git/antipythony/.scratch/t5r53/REPORT.md
- Budget: 3h wall, ~400 tool calls.
