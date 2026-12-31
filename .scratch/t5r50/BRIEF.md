# Leaf brief: T5 R50 - the slot-wrapper rich-comparison face (gh #600 head wall)

## Mission
Land the priced R50 slot-wrapper face so numpy's `_add_newdocs.py:6649`
`add_newdoc('numpy._core.multiarray', 'dtype', ('__ge__', ...))` stops
failing with `AttributeError: type object 'numpy.dtype' has no attribute
'__ge__'`. This is the documented head wall of the reopened T5 target
(gh #600). Land it, prove the probe advances to the NEXT named stop, and
re-run the band gates. GREEN for this leaf = the probe advances past the
__ge__ band with the dtypes registration band intact and zero signal exits.

## Ground truth (verified live 2026-12-23 by the orchestrator)
- Current origin/main tip (61ee8b6a era): probe stops at `__ge__` (fresh
  release build, mtime-verified). The R47/R48B/R49/R52 commits are all ON
  main; the slot-wrapper face itself has NEVER landed.
- Probe recipe: probe.py does
  `sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")`;
  `import numpy; print("NUMPY-OK", numpy.__version__)`; stock numpy 2.4.3
  from that venv; NO APX_EXT_DIR. Save as your worktree probe and run
  fenced.
- Reference: /opt/homebrew/bin/python3.14 (3.14.7, absolute path) - the
  same probe prints NUMPY-OK 2.4.3.

## The priced shape (NEXT-T5-SCALAR-R49.md R50 section + R52 hardening)
- Identity gate: foreign-token class Value + an R47-style registry entry
  for its own block (the `foreign_class_has_getset` shape in
  crates/ap-ce/src/state.rs:2525 - mirror it as
  `foreign_class_has_slotwrap` or reuse a combined registry).
- Names restricted to the oracle-slot-backed family:
  __ge__/__le__/__gt__/__lt__/__ne__/__eq__/__hash__/__repr__/__str__.
- BuiltinFn-kind marker named `numpy.slotwrapper.<name>` (Descriptor-kind
  markers SIGBUS in add_docstring's Py_TYPE dispatch - the R46 lesson,
  non-negotiable).
- The slot dunders live in NO tp_methods/tp_getset/tp_members table (R49
  ground truth: tp_richcompare is a raw fn pointer @0xc8). The face must
  key off the tp_richcompare POINTER BEING NON-NULL in the block image
  (dtype 0x10282c non-NULL vs scalar/abstract classes 0x0 per the R48
  trace file-words) + the identity gate, NOT a name table.
- Image-table walk precedent: the R47 tp_getset@0xf8 / tp_members@0xf0
  walks in crates/ap-ce/src/exports.rs:969/1019 (PyGetSetDef=40B,
  NULL-name sentinel). tp_richcompare@0xc8 offset is already
  cross-validated. Mirror the probe-before-deref posture (R52 rule 1:
  apx_foreign_type_probe before word loads) and the junk-tp_dict skip
  (R52 rule 2: ce_bridge add_docstring skips Type-kind receivers whose
  block is registered junk - already on main; do not regress it).
- The answering side precedent: crates/ap-run/src/classes.rs:6886/6979
  (numpy.getset.<name> BuiltinFn markers served when the block's own
  image table carries the row). Mirror for slotwrapper: serve
  `numpy.slotwrapper.<name>` when tp_richcompare is non-NULL AND the
  identity gate holds. The marker must answer as a BOUND comparison
  method: calling it compares two dtype instances by identity/category
  per CPython's dtype richcompare semantics (dtype == dtype compares
  equivalence; ordering = total ordering by _typenum). Probe CPython
  live for the exact semantics of `np.dtype('i8') >= np.dtype('i8')`
  (True) and mixed comparisons before writing the impl.
- R48B landmine: do NOT synthesize TypeRefs on foreign tokens mid-band
  (debug-binary SIGSEGV class). No class_ref population (the R46
  regression's other half stays reverted).

## Waves (iterative, report after each)
1. RED-first: capture the current stop bytes + write the differential pin
   (crates/ap-cli/tests/ - mirror t5_npband_differential.rs style) for
   `numpy.dtype.__ge__` presence + `np.dtype('i8') >= np.dtype('i8')`.
2. Land the tp_richcompare walk (registry side) + answering face behind
   NO env gate unless A/B demands one; probe 3/3 release AND 3/3 debug
   rc=0 clean at the NEW stop.
3. Band gates after each wave: t5_numpyexec_differential 11/0,
   t5_strdtype_differential 11/0, t5_addtype_differential 10/0 (x2 runs,
   fresh test binaries), dtypes registration band A/B (DTYPES-REGISTERED
   17==17 gate-off AND arm-live, release AND debug), numpy .so sha
   d9c3921b stock (record any change), zero SIGSEGV/SIGBUS.
4. Iterate: the probe will hit the NEXT stop (R52's gate saw
   `as_integer_ratio` - the numerictypes scalar-class band 24 add_newdoc
   rows). Continue landing slotwrapper faces / extend the family as far
   as the round safely reaches; every stop must be NAMED with bytes.

## Discipline (binding)
- Load skill software-development/antipythany first (skill_view) - follow
  its execution discipline in full (fence every run, absolute oracle
  path, mtime-verify binaries, fmt-clean).
- Own worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t5r50 --detach origin/main (fetch first; tip >=
  61ee8b6a). CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r50 (absolute,
  fresh - disk is 100G free). RELEASE builds for probes; one debug run
  for the signal-exit gate per wave.
- Commit on YOUR branch fix/t5-r50 only (explicit pathspec, fmt-clean);
  commit NOTHING to main. Do NOT touch sibling worktrees or the main
  checkout's target-r20.
- Report EARLY and APPEND: /Users/caimlas/git/antipythony/.scratch/t5r50/REPORT.md
- Budget: 3h wall, ~400 tool calls. This is a deep round - prioritize a
  clean landing of the __ge__ band over breadth.
