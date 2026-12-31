# T5 R72 — gh #600, the result-crossing round — FINAL REPORT

STATUS: **NAMED-PROGRESS STOP.** The R71-priced wall was RE-ATTRIBUTED with
crash-report ground truth (the SEGV was never in the result crossing — it is
in numpy's own ERROR-REPORTING path inside the dot call), the error-path half
is FIXED and landed (`97f33e45` on `fix/t5-r72`, battery 108/0 green, default
posture byte-identical), and the NEXT wall is named: after the fix the
all-faces-ON run survives the errtb crash but is **nondeterministic** in the
_docstring/operator band (SIGBUS / GC-mutex hang at varying points) — the
R59-R61 intermittent-crash class. **GATES NOT FLIPPED** (honesty rule: 0 clean
all-faces-ON probes; NUMPY-OK not reached).

## Posture

- Worktree `/Volumes/tmp/apwt/t5r72`, branch `fix/t5-r72`, commit `97f33e45`
  (parent = origin/main 70801c38 = R71 tip; nothing to main).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r72` (seeded warm 1.7G from the
  t5r68 dir; incremental builds only; disk stayed ≥13G free).
- venv `/Volumes/tmp/t5r64-venv` numpy 2.4.3, `.so` sha **700142ac — STOCK,
  re-verified after all probing**.
- Oracle `/opt/homebrew/bin/python3.14`. Every engine run fenced
  (`fence-run.sh`); every run started with the APX_CE scrub; fmt-clean at
  commit.

## THE RE-ATTRIBUTION (the round's decisive finding)

R71 priced the next face as "the result-array mint needs defining-park +
data-plausibility" from a bare `SIGSEGV after INSTANCE-ROUNDTRIP ×2` reading.
The macOS crash reports say otherwise
(antipythony-2026-12-26-030417.ips, `EXC_BAD_ACCESS 0x4`):

```
_platform_memmove                                   <- fault
ap_ce::state::CePayload::Clone::clone +564
ap_ce::value_conv::to_value_impl +4940
apx_errtb_obj_text +40
PyErr_Format +496
_multiarray_umath…so PyArray_ObjectType +124
_multiarray_umath…so PyArray_MatrixProduct2 +72
_multiarray_umath…so array_dot +212
ap_run::ce_bridge::call_foreign_tpmethod +504
```

Reading: numpy's own `array_dot` is still INSIDE the call (the two
`INSTANCE-ROUNDTRIP` lines in R71's log are the SELF and ARG crossings), it
DECLINES the call in `PyArray_ObjectType`, raises a Python error, and formats
the message with `PyErr_Format`. Our shim's `'s'` conversion handed the
**char\*** arg (CPython's `%s` is a C string, not an object — the
do_signtable) into `apx_errtb_obj_text` → `to_value`, which payload-borrowed
the C string as a CeObject → the memmove fault. The live `[r72] ERRTB` trace
caught it byte-exact: `h=0xabf68a1b0 words=[b'numpy.bool', …, b'pystr.ls',
b'trip'…]` — string DATA deref'd as a handle. **The result mint was never
reached; defining-park/data-plausibility on it is not the missing face.**

## THE FIX (landed 97f33e45)

1. **apx_shim.c `PyErr_Format` — the `%s` char\* face** (not env-gated; a
   shim-contract correction): `case 's'` renders `va_arg(char*)` directly
   with snprintf (NULL → `"NULL"`); `%S` stays object-shaped; `%A`/`%N` are
   split out and pinned to the pre-face str posture (`use_repr=0`) after the
   repr-face walk Bus-errored 2/2 in the docstring band (a priced follow-up:
   CPython wants repr text for `%A`; the str face is the only walk proven
   safe on this image).
2. **exports_errtb.rs — the gated `APX_CE_R72_TRACE` probe**: fault-free
   word dump + registry classification of every handle reaching
   `apx_errtb_obj_text` BEFORE any deref. This diagnostic grounded the
   attribution (the default posture runs it never; zero cost when unset).

## A/B PROOF (same binary pairs, fenced)

| run | posture | result |
|---|---|---|
| base_allfaces.log | R59–R70 ON, R71 OFF | `__init__.py:822 AttributeError: type object 'heaptype' has no attribute 'dot'`, RC=1, zero signal — the R70 wall byte-exact |
| fix_r71on_trace.log (pre-fix) | +R71 +TRACE | tp_new PARK → HEAPTYPE-CLASS → METHOD-CALL dot → INSTANCE-ROUNDTRIP ×2 → SIGSEGV 11 (crash report: array_dot+212 → PyErr_Format → errtb → clone) |
| fix_r72_errtb.log (post-fix, R71 ON) | +R71 +TRACE | the errtb memmove SEGV **GONE** — but the run is nondeterministic past that site (see below) |
| default_sfix.log | default (all OFF), post-fix | clean named-wall `TypeError: Cannot interpret '<class 'numpy.float32'>'` RC=1, RSS 13MB — byte-identical to landed main |

## THE NEXT WALL (named, exact bytes)

Post-fix all-faces-ON runs (5 samples) do NOT crash deterministically:
SIGBUS (RC=138) after `_add_newdocs.py:6789` (busdaycalendar weekmask) ×2,
SIGSEGV/BUS after `_add_newdocs.py:6946` ×2, and one **GC-mutex hang** in the
import band — sampled live: `interp::subscript_get → PyList::from_vec →
gc_register → flush_pending → collect_gen → edges_of → PyList::is_unboxed →
pthread_mutex_firstfit_lock_wait` (0% CPU, wedged). Pre-fix, the errtb SEGV
always fired FIRST and masked this band entirely; the %s fix unmasked it.
**R73's first probe is this nondeterministic docstring/operator-band
corruption**, not the result mint. Honest note: whether numpy's dot decline
ITSELF (the reason `PyArray_ObjectType` rejects an arg crossing as a real
ndarray) is one defect or several, the decline is now at least SURFACED —
the error path no longer dies inside our bridge.

## BAND GATES (commit 97f33e45, release, serialized, default posture)

| suite | result |
|---|---|
| t5_numpyexec | 11 passed / 0 failed |
| t5_strdtype | 11 passed / 0 failed |
| t5_addtype | 10 passed / 0 failed |
| t5_npband | 10 passed / 0 failed |
| t5_r50_slotwrap | 11 passed / 0 failed (batch flake 1, green on isolated rerun — the documented environmental class) |
| t5_r53_scalarmethod | 11 passed / 0 failed |
| t5_r55_cpudispatch | 10 passed / 0 failed |
| t5_r56_unionsub | 12 passed / 0 failed |
| t5_r58_issubtype | 11 passed / 0 failed |
| t5_r59_rewire | 11 passed / 0 failed |
| **total** | **108 passed / 0 failed** |

- dtypes band 17==17: **BLOCKED by the named stop** (the count leg runs after
  the dot band inside the same import; all-faces posture does not reach it).
- Zero signal exits in default posture: verified (default_sfix.log RC=1).
- numpy .so stock **700142ac** re-verified after all probing.

## HONESTY RULE (final)

- Consecutive clean all-faces-ON probes reaching VERSION-BANNER-OK: **0**.
- NUMPY-OK: **NOT reached**.
- **GATES NOT FLIPPED**: every face stays default-OFF; the landed change is a
  shim-contract correction + a trace-gated diagnostic, not a face flip.
- The R72 brief's priced fix (result-mint defining-park/data-plausibility)
  was built on a WRONG attribution; the correction is the deliverable. Four
  hours' hazard list: (a) lldb on this host WEDGES (debugserver/dyld open,
  0% CPU) — crash reports + `sample` are the tooling; (b) a broad
  to_value-level `!is_minted` early-return face was TRIED AND REVERTED (it
  returned Str tokens where numpy PyInit's `set_typeinfo` dict stores depend
  on the None/garbage-payload path — startup crash at
  `PyDict_SetItemString` ← `set_typeinfo`, 0x00050000c0000000 = the immortal
  refcnt constant deref'd); the fix belongs in the shim, not in to_value.

## Files

- Branch `fix/t5-r72` @ 97f33e45 (worktree /Volumes/tmp/apwt/t5r72):
  `crates/ap-ce/c/apx_shim.c`, `crates/ap-ce/src/exports_errtb.rs`.
- Probe artifacts (untracked, in the worktree): base_allfaces.log,
  fix_r71on.log, fix_r71on_trace.log, fix_r72_errtb.log, fix_r72_pct_s.log,
  norep1/2.log, sonly1.log, default_sfix.log, basepost_sfix.log,
  rep1.log, lldb*.log (the lldb wedge evidence).
- Crash reports cited:
  ~/Library/Logs/DiagnosticReports/antipythony-2026-12-26-030417.ips (the
  pre-fix SEGV), -034757.ips (the reverted to_value-face startup crash),
  -034957.ips (post-fix-position SEGV).
