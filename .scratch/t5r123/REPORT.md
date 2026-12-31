# R123 report — EARLY + APPEND (fix/t5-r123)

## ENV RECORD
- Fresh worktree /Volumes/tmp/apwt/t5r123 from origin/main @ 3af1261a1 (fetched first, tip verified >= 3af1261a1),
  branch fix/t5-r123, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r123 (fresh, absolute).
- df /Volumes/tmp at start: 96G free. Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- Stock numpy .so re-verified first-hand: sha256[:8] 700142ac (/tmp/r109np/numpy/_core/_multiarray_umath.cpython-314-darwin.so).
- Fence: fence-run.sh on EVERY run; APX_CE_* scrubbed before every probe/test run.

## STATUS (appended live)

### (1) STALE PIN AMENDED AND LANDED (commit 0931095d1 on fix/t5-r123)
- crates/ap-cli/tests/t5_strdtype_differential.rs:216: assert now
  `NUMPY-OK || NEXT-WALL PAST-ADDLOOP` (superset, NOT narrowed; failure-arm
  semantics intact + the created-class-without-payload assert kept).
- A/B: all-faces+R122 ON -> strdtype 11/11 (was RED 10/10 in isolation);
  all faces OFF -> 11/11 (failure arm intact). fmt-clean.

### STATE DELTA vs R122 HANDOFF (first-hand, all-faces+R122 posture, fenced)
- The stock-venv import band MOVED AGAIN: 20-run sample = 18 NUMPY-OK + 2
  SIGSEGV; 12-run fence-captured sample = 9 OK + 3 RC=139 (~75-90% full
  imports vs R122's 3/20). PEAK_RSS <= 15MB. The remaining band is
  INTERMITTENT, same posture, same binary.
- The signal is NAMED: numpy `_add_newdocs.py` add_docstring band ->
  `_multiarray_umath +0xe26b0 arr_add_docstring` dying in
  `_platform_strcmp` (strcmp on a bad docstring-data pointer), reached via
  antipythony call_ce_module_fn <- call_native <- call_builtin (the
  `add_newdoc('numpy._core.multiarray', ...)` module-fn calls during the
  import). stderr tail of every failing run ends in the _add_newdocs
  UserWarning block; RC=128+11 = SIGSEGV.
- Fresh .ips were NOT written for the R123-era crashes (latest ips on disk
  is the R122 113946 one); the signature above is from the R122-era ips +
  the deterministic stderr/stdout correlation with the _add_newdocs band.

### (2) DEEP-IMPORT BAND: CENSUS + FIX (the add_docstring strcmp kill)
CENSUS (first-hand, R123 traces + disassembly of _multiarray_umath):
- Remaining stock-venv import band = numpy `_add_newdocs.py`'s add_docstring attaches.
  Every failing run's stderr tail ends in the _add_newdocs UserWarning block; the
  failure is a SIGSEGV (RC=-11 / fence 128+11).
- The .ips (R122-era, same band): `_platform_strcmp <- arr_add_docstring+0xe26b0 <-
  call_ce_module_fn`. First-hand objdump of arr_add_docstring: the TYPE arm loads the
  RECEIVER TYPE's tp_doc (+0xb0), strcmp()s it against the new doc (equal -> skip, NULL
  -> store + tp_dict walk, else -> error); then walks tp_dict (+0x108) as a PyDictObject
  ([tp_dict+8] ob_type == PyDict_Type).
- The R75 tp_dict-plausibility gate PROCEEDed on a plausible-but-wrong word: trace
  fail run first-hand: receiver w33 = 0x6975622065726120 = live ASCII doc text (a
  STRING pointer where numpy will walk a dict). Crash population also includes
  Type-kind receivers (trace: `recv kind=Obj(PyObject(Type, object)) PROCEED w33=ASCII`).
- A/B OFF (parent binary 0931095d1, all-faces+R122, 30 runs): 25 NUMPY-OK + 5 SIGSEGV.
  ON (the R123 gate, 30 runs): 29 NUMPY-OK + 1 other; 60-run ON batch: 60/60 NUMPY-OK.
  Earlier pre-fix samples: 40-run 2 fails; 12-run fence 3 RC=139.
- FACE (the R123 receiver-tp_doc/tp_dict gate, in the add_docstring marker arm after R75):
  tp_doc(+0xb0) must be 0 or a fault-free-readable C string (foreign_cstr_plausible);
  tp_dict(+0x108) must be 0 or point at a block whose ob_type IS the PyDict_Type layout
  cell. Either implausible -> skip the C attach (numpy's _add_docstring try/except makes
  the skipped attach parent-exact - the R48/R52/R74/R75 precedent). Probe-before-deref
  (apx_read_words vm_read_overwrite); no synthesis; the gate keys on the WORD SHAPES
  numpy's own C arm derefs, not a name pattern.
- First live trace of the gate firing: `SKIPPED (receiver ... numpy.ndarray kind=UserClass
  tp_doc=0x... doc_ok=true tp_dict=0x... dict_ok=false ...)` - the ndarray receiver's
  tp_dict word was exactly the crash class.

### DTYPES BAND (recorded)
- Probe /tmp/r123p/dtypes_band.py: oracle /opt/homebrew/bin/python3.14 prints NUMPY-OK +
  DTYPES-REGISTERED 17. ON binary (all-faces+R122): 5/5 runs NUMPY-OK + 17==17.

### (3) SECOND STALE PIN FOUND + AMENDED (commit e5164efb4, test-only)
- t5_r53_scalarmethod_differential.rs scalarmethod_float_band_answers: the probe's
  `import numpy._core.numerictypes as nt` rides the except arm, so on the NUMPY-OK
  arm the AIR16/ISI16/BC8 fetch-row lines CANNOT print -> NameError -> the pin went
  red deterministically under cargo (the failure had been masked as the documented
  "r53 flake"). Root-caused first-hand: generated probe stdout was exactly
  "NUMPY-OK" + the NameError traceback on stderr; standalone repro ran the
  identical temp file and bisected the env to no effect (the divergence was the
  src line, not the environment).
- Amendment: gate the three fetch-row asserts on !NUMPY-OK (the failure arm must
  still answer all three - NOT narrowed). A/B: all-faces+R122 ON 11/11 (was red
  deterministic), faces OFF 11/11. fmt-clean.

### FINAL FULL #600 SWEEP (all-faces+R122, SERIALIZED, commit e5164efb4 build)
| suite | result |
|---|---|
| t5_numpyexec_differential | 11/11 |
| t5_strdtype_differential | 11/11 (was pin3 red) |
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 (was pin1 red) |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |
ALL 10 suites GREEN (110 tests). dtypes band 17==17 (5/5, oracle-exact).
NOTE: one intermediate sweep showed r56 4F + r58 2F in <0.1s — a test-bin
recompile race after the commit, both suites green in isolation and in the
final clean sweep.

### PROBE ADVANCE + HONESTY LEDGER
- All-faces+R122 stock-venv import: OFF (parent binary) 25/30 NUMPY-OK + 5 SIGSEGV
  -> ON (R123 gate) 29/30, then 60/60, then 15/15 CONSECUTIVE CLEAN FENCED PROBES
  (streak2.sh, fence-run.sh, scrubbed env) — the >=10-clean honesty bar is MET
  in the all-faces-ON posture.
- STOCK-ENV check (the gate-flip rule): zero-APX_CE env run = RC=0 but the import
  STOPS at `TypeError: Cannot interpret 'numpy.float32' as a data type`
  (NUMPY-PAST-CAPSULE) — the stock default posture does NOT reach NUMPY-OK.
  Per the gate-flip stock-env rule, the flip is NOT landed: both numbers go to
  the owner (env-laden posture 15/15 NUMPY-OK vs stock default stops at the
  float32 dtype-interpretation wall). All face gates remain default-OFF on the
  branch; the decision (flip + accept env-laden posture vs keep stock) is the
  owner's.
- numpy .so re-verified after all runs: campaign copy AND stock venv = sha256[:8]
  700142ac (identical bytes).

### COMMITS (fix/t5-r123, nothing to main)
- 0931095d1 R123(1/3) strdtype:216 stale-pin superset amendment (test-only)
- 7249619d8 R123(2/3) the add_docstring tp_doc/tp_dict plausibility gate (ce_bridge.rs +46)
- e5164efb4 R123(3/3) r53 scalarmethod stale-pin superset amendment (test-only)

### FILES
- crates/ap-run/src/ce_bridge.rs (+46: the R123 receiver gate in the add_docstring arm)
- crates/ap-cli/tests/t5_strdtype_differential.rs (superset assert)
- crates/ap-cli/tests/t5_r53_scalarmethod_differential.rs (failure-arm-gated asserts)
- Probe scripts /tmp/r123p/*.py, launchers /tmp/r123p/*.sh, binaries
  /tmp/r123p/antipythony_{ON,OFF}
- Incidents: a `git stash` dance in the shared worktree popped a SIBLING stash
  (fix/91-sharedtarget, "do-not-pop") into the worktree mid-round; recovered by
  `git reset --hard HEAD` (my changes were already committed; the sibling stash
  survives in the stash list, untouched).

### NEXT WALLS (priced)
(a) STOCK-DEFAULT posture: `TypeError: Cannot interpret 'numpy.float32' as a data
    type` — the no-faces default stops early; census which face the default needs
    before any flip decision.
(b) The remaining rare dirty-import band (~1/27 in the env-laden posture): caught
    import errors, rc=0 — capture the WALL line (dirty_*.txt).
(c) R121b walls unchanged: sum(keepdims=True) -> None, prod() -> 0.0, astype
    dtype-operand decode.
