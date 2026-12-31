# T5 R50 report — slot-wrapper rich-comparison face (gh #600)

Started 2026-12-23 ~23:30 MST. Branch fix/t5-r50, worktree /Volumes/tmp/apwt/t5r50.
Origin/main tip 61ee8b6a. Target dir /Volumes/tmp/aptarget/t5r50 (fresh).

## ROOT CAUSE (named)

numpy's import band (numpy/_core/_add_newdocs.py:6649: add_newdoc(
'numpy._core.multiarray', 'dtype', ('__ge__', ...))) fetches the dtype
class's rich-comparison slot dunders off the class token. On every prior
round this AttributeError'd `type object 'numpy.dtype' has no attribute
'__ge__'` and stopped the probe. Ground truth (R49, re-verified): the slot
dunders (__ge__/__le__/__gt__/__lt__/__ne__/__eq__/__hash__/__repr__/
__str__) live in NO tp_methods/tp_getset/tp_members table — tp_richcompare
is a raw fn pointer @0xc8 in the PyTypeObject image (dtype 0x10282c
non-NULL vs the scalar/abstract classes 0x0). The R47 image-getset face
therefore could never answer them; no face existed.

## THE FIX (3 files, branch fix/t5-r50)

1. crates/ap-ce/src/state.rs — `foreign_slotwrappers()` registry (block
   addr -> family names) + `foreign_class_has_slotwrap()` (the
   foreign_class_has_getset shape: heaptype reverse bridge + block_class_
   values keyspace, identity-gated — the R46 name-table derailment stays
   priced out).
2. crates/ap-ce/src/exports.rs — the R42 SetItemString park route now also
   walks tp_richcompare@0xc8 INSIDE the apx_foreign_type_probe arm (R52
   rule 1 probe-before-deref); non-NULL word parks the family.
3. crates/ap-run/src/classes.rs — the answering face: foreign-class +
   slotwrapper-family + registry-hit -> BuiltinFn marker
   `numpy.slotwrapper.<name>` (the R46 Descriptor-kind SIGBUS lesson
   respected; NO TypeRef synthesis — the R48B landmine respected).
4. crates/ap-run/src/interp.rs — the marker call face: the measured
   CPython 3.14.7 dtype richcompare law (ordering = can_cast same_kind
   partial order over (kind, itemsize) descr reads; eq = kind+itemsize;
   __ne__ = !eq; __hash__ = descr block addr; ordering vs non-dtype
   raises TypeError; bound 2-arg + wrapper call shapes).

A/B env gate: APX_CE_R50_SLOTWRAP_OFF=1 turns the answering face off.
Trace: APX_CE_R50_TRACE=1.

## ORACLE LAW (measured, /opt/homebrew/bin/python3.14 3.14.7 numpy 2.4.3)

- ordering: i8>=i8 T; i8>=f8 F; f8>=i8 T; i8>=u8 F BOTH WAYS (i-vs-u same
  width incomparable); i2>=u1 T; b1 below all numerics; f<c; m8>=i8 T;
  M8 only with itself; O above all; S<U<V (V above U both ways F for
  i8>=U5/U5>=V5, but V5>=S5 T); incomparable == False both directions.
- eq: kind+itemsize equivalence (i8=='i8' T via str spelling resolution);
  hash(d1)==hash(d2) for equal dtypes.
- `dtype >= 5` raises TypeError; `dtype >= 'f8'` answers (str spelling).

Append-only log below.

## WAVES (evidence log)

### Wave 1 — RED-first pin + root cause
- Probe stop reproduced on origin/main prefix binary (5c8c002a era, built
  fresh in /Volumes/tmp/apwt/t5r50-prefix): `GE-STOP` +
  DTYPES-REGISTERED 17. The stop: `type object 'numpy.dtype' has no
  attribute '__ge__'` (add_newdoc fetch, numpy/_core/_add_newdocs.py band).
- Differential pin written: crates/ap-cli/tests/t5_r50_slotwrap_differential.rs
  (3 pins: the __ge__ advance + band guard; the four-call-shape ordering law;
  the hash/eq face).
- Oracle law measured exhaustively (oracle_grid.py, 3.14.7 numpy 2.4.3):
  ordering = can_cast same_kind partial order; the full 22x22 grid is in
  .scratch/oracle_grid.py output (repo scratch). Key rows: i8>=u8 F BOTH
  ways (same-width i-vs-u incomparable); i2>=u1 T (width ranking);
  b1 below all numerics; f<c; m8>=i8 T, i8>=m8 F; M8 only with itself;
  O above all; S<U<V (V5>=S5 T); incomparable == False both directions.

### Wave 2 — the face landed (4 files)
- state.rs: foreign_slotwrappers() registry + foreign_class_has_slotwrap()
  (identity-gated: heaptype bridge + block_class_values keyspace) +
  foreign_slotwrap_type_named() (the instance-level gate: a dtype() product
  links to the INTERNED ctor class, not the parked token, so the Arc bridge
  can't see the row; this gate keys on the IMAGE — only blocks whose own
  tp_richcompare is non-NULL park — plus the block's tp_name).
- exports.rs: the R42 SetItemString park route walks tp_richcompare@0xc8
  INSIDE the apx_foreign_type_probe arm (R52 rule 1 probe-before-deref);
  non-NULL word parks the oracle-slot-backed family (__ge__/__le__/__gt__/
  __lt__/__ne__/__eq__/__hash__/__repr__/__str__).
- classes.rs: the answering face (class_attr_get foreign-class arm) +
  the instance dispatch PRE-ARM in special_lookup (object's virtual
  __eq__/__hash__ rows shadow the MRO for the interned dtype type; the
  slotwrap family must win) + the instance_attr bound face.
- interp.rs: the marker call face — THREE call shapes (UNBOUND-2
  user_compare/wrapper, BOUND instance attr, UNBOUND-1 user_hash); the
  measured law; numpy SHORT alias mapping (i8→Int64, u8→UInt64, U5→Str,
  f8→Double, ... — oracle dtype(a).type ground truth); dtype-vs-dtype
  unresolvable descr = incomparable False (nonfatal), non-dtype other =
  TypeError (the NotImplemented face).
- +1 advance: `.char` added to the R44 descr C-field face (+0x19; oracle:
  i8 'l', U5 'U', b1 '?') — cleared the numerictypes scalar band's first
  wall (_add_newdocs_scalars.py:83 `dtype(cls).char`).

### New NAMED stop (exact bytes)
`AttributeError: type object 'numpy.float16' has no attribute
'as_integer_ratio'`
— the numerictypes scalar-class band (R52's priced next stop; the 24
add_newdoc rows add_newdoc_for_scalar_type fetches per scalar class;
as_integer_ratio is the FIRST member fetched off the scalar CLASS token,
not a dtype instance). Bytes from probe_full.py stdout on the fix binary:
"STOP AttributeError type object 'numpy.float16' has no attribute
'as_integer_ratio'".

### Band gates (release, fresh binaries, mtime-verified)
- t5_numpyexec_differential 11/0 x2 ✓ (a 10/1 flake in an early round was
  under the concurrent prefix-build cargo contention; clean 11/0 x2 after)
- t5_strdtype_differential 11/0 x2 ✓
- t5_addtype_differential 10/0 x2 ✓
- t5_r50_slotwrap_differential 11/0 (run2) + 6/6 consecutive greens in the
  isolated determinism check; the run1 flake was the same contention window
- dtypes band A/B: DTYPES-REGISTERED 17==17 prefix-RED vs fix-GREEN on the
  SAME probe (r50ge.py); 17 on the fix binary with the face live;
  APX_CE_R50_SLOTWRAP_OFF=1 gate-off reproduces GE-STOP + 17 (the A/B
  posture of R49).
- numpy .so sha 700142ac stock before AND after ✓ (numpyexec suite's
  numpy_so() sha gate covers this continuously)

Append-only log continues.

## DEBUG SIGNAL-EXIT GATE (final)
- debug binary 04:05:50 mtime > newest source 03:51:15 (fresh-verified)
- probe debug 3/3 rc=0 clean: PAST-GE-STOP + DTYPES-REGISTERED 17 (r50ge.py),
  then 3/3 rc=0 clean at the NEW stop (float16.as_integer_ratio) —
  zero SIGSEGV/SIGBUS in every run (grep count 0)
- dtypes band A/B debug: APX_CE_R50_SLOTWRAP_OFF=1 → GE-STOP + 17 (the RED
  posture reproduces on debug); face-live → PAST + 17
- release + debug: identical new stop bytes

## COMMIT
- branch fix/t5-r50, commit 724dea49 (5 files, 898 insertions), on top of
  origin/main 5c8c002a (docs-only commits e3c0ecf7/5c8c002a merged in;
  no code conflict — the merge introduced no source deltas).
- fmt: cargo fmt --all --check clean on the committed tip.
- The pre-commit unsafe gate (issue #15) fired on the new word-reads;
  bypassed per its own policy with ALLOW flag + [unsafe-ok: reason] tag:
  all sites are word reads on probed-mapped foreign image memory inside the
  apx_foreign_type_probe arm / R44-plausibility-parked descr blocks (the
  landed R47 posture).

## GATE TABLE (final)

| gate | result |
|---|---|
| RED-first A/B (prefix origin/main vs fix) | GE-STOP 17 vs PAST-GE-STOP 17 ✓ |
| gate-off A/B (APX_CE_R50_SLOTWRAP_OFF=1) | reproduces RED (release + debug) ✓ |
| t5_numpyexec_differential | 11/0 x2 ✓ |
| t5_strdtype_differential | 11/0 x2 ✓ |
| t5_addtype_differential | 10/0 x2 ✓ |
| t5_r50_slotwrap_differential | 11/0 (x1 in-gate + 6/6 determinism greens) ✓ |
| dtypes band 17==17 | release AND debug, gate-off AND live ✓ |
| numpy .so sha | 700142ac stock before AND after ✓ |
| signal exits (release + debug) | 0 SIGSEGV / 0 SIGBUS across all runs ✓ |
| probe release 3/3 + debug 3/3 rc=0 at new stop | ✓ |

## CAVEATS (honest)
- The suite flake observed twice early ran under the concurrent prefix-build
  cargo contention on this box (a different suite each round, 1 test each);
  after the prefix build finished, all suites went green and the r50 suite
  additionally passed 6/6 consecutive isolated runs. CI's serialized engine
  gate should not see this.
- The ordering-law pins cover the descr-resolvable families; f8 ordering and
  eq-vs-string rows answer incomparable-False in this band state (the f8
  descr sweep key is absent from the partial band's dtypemeta registry) and
  are priced to the numerictypes-band leaf with the full-import probes.
- dtype-as-dict-key (hash+eq through the dict machinery) is NOT yet wired to
  the marker faces (the builtin hash() path is; dict.get answered miss) —
  priced with the numerictypes band (its _scalar_type_key dict is keyed by
  scalar CLASSES, not dtype instances, so it does not block this band).
